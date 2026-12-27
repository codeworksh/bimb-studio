use anyhow::{Context, Result};
use bimb_core::CutSegment;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Quantizes a source timestamp (in seconds) to the nearest 100ms bucket (in milliseconds).
pub fn quantize_time_ms(source_time_s: f64) -> u64 {
    let clamped = if source_time_s.is_finite() {
        source_time_s.max(0.0)
    } else {
        0.0
    };
    ((clamped * 10.0).round() as u64) * 100
}

/// Builds a deterministic cache filename for a media path and quantized timestamp.
pub fn frame_cache_filename(media_path: &Path, quantized_ms: u64) -> String {
    let mut hasher = DefaultHasher::new();
    media_path.to_string_lossy().hash(&mut hasher);
    let path_hash = hasher.finish();
    format!("frame_{path_hash:016x}_{quantized_ms:07}ms.png")
}

/// Option A local frame cache helper: extracts and caches a preview PNG quantized to 100ms buckets
/// so timeline scrubbing and playback stay snappy without re-invoking FFmpeg on cache hits.
pub fn extract_frame_cached(
    media_path: &Path,
    source_time_s: f64,
    cache_dir: &Path,
) -> Result<PathBuf> {
    fs::create_dir_all(cache_dir)
        .with_context(|| format!("failed to create frame cache dir {}", cache_dir.display()))?;

    let quantized_ms = quantize_time_ms(source_time_s);
    let cache_path = cache_dir.join(frame_cache_filename(media_path, quantized_ms));
    if cache_path.is_file() {
        return Ok(cache_path);
    }

    let quantized_s = quantized_ms as f64 / 1000.0;
    let tmp_path = cache_dir.join(format!(
        ".tmp_{}_{}_{}.png",
        std::process::id(),
        quantized_ms,
        cache_path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
    ));

    crate::extract_preview_frame(media_path, quantized_s, &tmp_path)?;
    if let Err(err) = fs::rename(&tmp_path, &cache_path) {
        // Another concurrent extractor may have populated the same bucket.
        if cache_path.is_file() {
            let _ = fs::remove_file(&tmp_path);
            return Ok(cache_path);
        }
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| {
            format!(
                "failed to finalize cached frame {}",
                cache_path.display()
            )
        });
    }

    Ok(cache_path)
}

/// Maps an output timeline timestamp (seconds) onto `(media_id, source_time_s)`.
pub fn map_timeline_to_source(cuts: &[CutSegment], timeline_s: f64) -> Option<(String, f64)> {
    if cuts.is_empty() || !timeline_s.is_finite() || timeline_s < 0.0 {
        return None;
    }

    for cut in cuts {
        let start = cut.timeline_start_s;
        let dur = cut.duration_s();
        let end = start + dur;
        if timeline_s >= start && timeline_s < end {
            let source_s = (cut.source_start_s + (timeline_s - start)).clamp(
                cut.source_start_s,
                cut.source_end_s,
            );
            return Some((cut.media_id.clone(), round3(source_s)));
        }
    }

    // Handle exact end-of-timeline boundary on the last cut.
    if let Some(last) = cuts.last() {
        let end = last.timeline_start_s + last.duration_s();
        if (timeline_s - end).abs() <= 1e-6 {
            return Some((last.media_id.clone(), round3(last.source_end_s)));
        }
    }

    None
}

/// Lightweight local audio preview player backed by `ffplay` (or `afplay` on macOS).
/// Always kills and reaps any spawned child process on `stop()` or `Drop`.
#[derive(Debug, Default)]
pub struct AudioPreviewPlayer {
    child: Option<Child>,
}

impl AudioPreviewPlayer {
    pub fn new() -> Self {
        Self { child: None }
    }

    /// Starts playing audio from `media_path` at `source_start_s`, optionally stopping after `duration_s`.
    pub fn play(
        &mut self,
        media_path: &Path,
        source_start_s: f64,
        duration_s: Option<f64>,
    ) -> Result<()> {
        self.stop();

        if !media_path.is_file() {
            return Ok(());
        }

        let start = source_start_s.max(0.0);
        let mut ffplay = Command::new("ffplay");
        ffplay
            .args([
                "-nodisp",
                "-autoexit",
                "-loglevel",
                "quiet",
                "-ss",
                &format!("{start:.3}"),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        if let Some(dur) = duration_s.filter(|d| *d > 0.0) {
            ffplay.args(["-t", &format!("{dur:.3}")]);
        }
        ffplay.arg(media_path);

        match ffplay.spawn() {
            Ok(child) => {
                self.child = Some(child);
                return Ok(());
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                // Fall back to macOS `afplay` if `ffplay` is not installed.
            }
            Err(err) => {
                return Err(err).context("failed to spawn ffplay for audio preview");
            }
        }

        #[cfg(target_os = "macos")]
        {
            let mut afplay = Command::new("afplay");
            if let Some(dur) = duration_s.filter(|d| *d > 0.0) {
                afplay.args(["-t", &format!("{dur:.3}")]);
            }
            afplay
                .arg(media_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());

            if let Ok(child) = afplay.spawn() {
                self.child = Some(child);
            }
        }

        Ok(())
    }

    /// Stops any active audio preview process and reaps it cleanly.
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Returns `true` if a preview process is still running.
    pub fn is_playing(&mut self) -> bool {
        let Some(child) = self.child.as_mut() else {
            return false;
        };
        match child.try_wait() {
            Ok(None) => true,
            _ => {
                self.child = None;
                false
            }
        }
    }
}

impl Drop for AudioPreviewPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_cuts() -> Vec<CutSegment> {
        vec![
            CutSegment {
                id: "cut-1".into(),
                media_id: "m1".into(),
                source_start_s: 1.0,
                source_end_s: 3.0,
                timeline_start_s: 0.0,
            },
            CutSegment {
                id: "cut-2".into(),
                media_id: "m2".into(),
                source_start_s: 5.5,
                source_end_s: 8.0,
                timeline_start_s: 2.0,
            },
        ]
    }

    #[test]
    fn maps_timeline_to_source_across_cuts() {
        let cuts = sample_cuts();
        assert_eq!(map_timeline_to_source(&cuts, 0.0), Some(("m1".into(), 1.0)));
        assert_eq!(map_timeline_to_source(&cuts, 1.25), Some(("m1".into(), 2.25)));
        assert_eq!(map_timeline_to_source(&cuts, 2.0), Some(("m2".into(), 5.5)));
        assert_eq!(map_timeline_to_source(&cuts, 3.5), Some(("m2".into(), 7.0)));
        // Exact end of last cut (4.5s) clamps to source_end_s (8.0s)
        assert_eq!(map_timeline_to_source(&cuts, 4.5), Some(("m2".into(), 8.0)));
        // Out of bounds
        assert_eq!(map_timeline_to_source(&cuts, -0.1), None);
        assert_eq!(map_timeline_to_source(&cuts, 4.6), None);
        assert_eq!(map_timeline_to_source(&[], 0.0), None);
    }

    #[test]
    fn quantizes_cache_keys_to_100ms_buckets() {
        assert_eq!(quantize_time_ms(-0.5), 0);
        assert_eq!(quantize_time_ms(0.0), 0);
        assert_eq!(quantize_time_ms(0.04), 0);
        assert_eq!(quantize_time_ms(0.06), 100);
        assert_eq!(quantize_time_ms(1.24), 1200);
        assert_eq!(quantize_time_ms(1.26), 1300);

        let a = frame_cache_filename(Path::new("/tmp/a.mp4"), quantize_time_ms(1.24));
        let b = frame_cache_filename(Path::new("/tmp/a.mp4"), quantize_time_ms(1.21));
        let c = frame_cache_filename(Path::new("/tmp/b.mp4"), quantize_time_ms(1.24));
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.ends_with("_0001200ms.png"));
    }
}
