use anyhow::{Context, Result, bail};
use bimb_core::{CaptionStyle, PacingRules, SilenceSpan, StyleSpec};
use std::fs;
use std::path::{Path, PathBuf};

/// Analyzes a reference video's silence cadence via `bimb-media` (falling back cleanly
/// to probe metadata or sensible defaults if FFmpeg/FFprobe cannot decode the file),
/// infers tight vs. calm pacing rules, and saves a reusable `library/styles/<id>/style.json`.
pub fn extract_style_from_reference(
    reference_video_path: &Path,
    style_id: &str,
    display_name: &str,
) -> Result<StyleSpec> {
    let styles_root = default_styles_root();
    extract_style_from_reference_into(reference_video_path, style_id, display_name, &styles_root)
}

/// Same as `extract_style_from_reference`, writing `<styles_root>/<id>/style.json`.
pub fn extract_style_from_reference_into(
    reference_video_path: &Path,
    style_id: &str,
    display_name: &str,
    styles_root: &Path,
) -> Result<StyleSpec> {
    if !reference_video_path.exists() {
        bail!(
            "reference video does not exist: {}",
            reference_video_path.display()
        );
    }

    let normalized_id = normalize_style_id(style_id)?;
    let normalized_name = normalize_display_name(display_name, &normalized_id);

    let (duration_s, fps, silences) = match bimb_media::probe_media(reference_video_path) {
        Ok(probe) => {
            let spans = if probe.has_audio {
                bimb_media::detect_silences(reference_video_path, -32.0, 0.25).unwrap_or_default()
            } else {
                Vec::new()
            };
            (probe.duration_s, probe.fps, spans)
        }
        Err(_) => (30.0, 30.0, Vec::new()),
    };

    let spec = infer_style_from_analysis(&normalized_id, &normalized_name, duration_s, fps, &silences);
    save_style_spec(&spec, styles_root)?;
    Ok(spec)
}

/// Pure cadence-to-style inference helper.
///
/// Tight cadence (high silence/cut density, short pauses, or short high-fps reels)
/// yields snappy jump-cut pacing and energetic punch-in captions.
/// Calm cadence (sparse or long pauses, or longer editorial videos) yields gentler
/// breath padding and clean minimal subtitles.
pub fn infer_style_from_analysis(
    style_id: &str,
    display_name: &str,
    duration_s: f64,
    fps: f64,
    silences: &[SilenceSpan],
) -> StyleSpec {
    let safe_duration = duration_s.max(1.0);
    let silence_count = silences.len();

    let is_tight = if silence_count > 0 {
        let total_silence_s: f64 = silences
            .iter()
            .map(|s| (s.end_s - s.start_s).max(0.0))
            .sum();
        let avg_silence_s = total_silence_s / silence_count as f64;
        let silences_per_min = (silence_count as f64 / safe_duration) * 60.0;
        // Frequent brief pauses or dense jump-cut rhythm => tight creator pacing.
        silences_per_min >= 12.0 || avg_silence_s <= 0.45
    } else {
        // Fallback on probe metadata: short vertical clips or high-fps clips lean tight.
        safe_duration <= 45.0 || fps >= 50.0
    };

    if is_tight {
        StyleSpec {
            id: style_id.to_string(),
            display_name: display_name.to_string(),
            description: format!(
                "Cloned tight-paced #Style ({display_name}) inferred from reference cadence ({safe_duration:.1}s, {silence_count} silence cues)."
            ),
            pacing: PacingRules {
                silence_threshold_db: -31.0,
                min_silence_duration_s: 0.30,
                breath_padding_s: 0.07,
                min_segment_duration_s: 0.24,
                punch_in_scale: 1.07,
            },
            caption: CaptionStyle {
                template: "marker-pop".into(),
                font_family: "system-ui, -apple-system, BlinkMacSystemFont, sans-serif".into(),
                font_size_px: 74,
                font_weight: 900,
                text_color: "#FFFFFF".into(),
                active_text_color: "#111114".into(),
                highlight_bg: "#FACC15".into(),
                stroke_color: "#000000".into(),
                bottom_offset_px: 325,
                max_words_per_cue: 4,
                uppercase: true,
            },
        }
    } else {
        StyleSpec {
            id: style_id.to_string(),
            display_name: display_name.to_string(),
            description: format!(
                "Cloned calm-paced #Style ({display_name}) inferred from reference cadence ({safe_duration:.1}s, {silence_count} silence cues)."
            ),
            pacing: PacingRules {
                silence_threshold_db: -35.0,
                min_silence_duration_s: 0.55,
                breath_padding_s: 0.14,
                min_segment_duration_s: 0.35,
                punch_in_scale: 1.0,
            },
            caption: CaptionStyle {
                template: "editorial-minimal".into(),
                font_family: "Georgia, ui-serif, serif".into(),
                font_size_px: 58,
                font_weight: 600,
                text_color: "#F4F4F5".into(),
                active_text_color: "#FFFFFF".into(),
                highlight_bg: "rgba(18, 18, 22, 0.78)".into(),
                stroke_color: "transparent".into(),
                bottom_offset_px: 260,
                max_words_per_cue: 6,
                uppercase: false,
            },
        }
    }
}

/// Persists a `StyleSpec` to `<styles_root>/<spec.id>/style.json`.
pub fn save_style_spec(spec: &StyleSpec, styles_root: &Path) -> Result<PathBuf> {
    let dir = styles_root.join(&spec.id);
    fs::create_dir_all(&dir)
        .with_context(|| format!("failed to create style directory {}", dir.display()))?;
    let path = dir.join("style.json");
    let json = serde_json::to_string_pretty(spec)?;
    fs::write(&path, json)
        .with_context(|| format!("failed to write style spec to {}", path.display()))?;
    Ok(path)
}

fn default_styles_root() -> PathBuf {
    let cwd_styles = PathBuf::from("library/styles");
    if cwd_styles.is_dir() {
        return cwd_styles;
    }
    let manifest_styles = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library/styles");
    if manifest_styles.is_dir() {
        return manifest_styles;
    }
    cwd_styles
}

fn normalize_style_id(raw: &str) -> Result<String> {
    let cleaned: String = raw
        .trim()
        .trim_start_matches('#')
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-').to_string();
    if trimmed.is_empty() {
        bail!("style_id must contain at least one alphanumeric character");
    }
    Ok(trimmed)
}

fn normalize_display_name(raw: &str, fallback_id: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return format!("#{fallback_id}");
    }
    if trimmed.starts_with('#') {
        trimmed.to_string()
    } else {
        format!("#{trimmed}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StyleLibrary;

    #[test]
    fn infers_tight_pacing_from_dense_short_silences() {
        let silences = vec![
            SilenceSpan { start_s: 1.0, end_s: 1.3 },
            SilenceSpan { start_s: 3.0, end_s: 3.35 },
            SilenceSpan { start_s: 5.5, end_s: 5.8 },
            SilenceSpan { start_s: 8.0, end_s: 8.3 },
        ];
        let spec = infer_style_from_analysis("creator-fast", "#Creator-Fast", 15.0, 30.0, &silences);
        assert_eq!(spec.id, "creator-fast");
        assert_eq!(spec.display_name, "#Creator-Fast");
        assert!(spec.pacing.min_silence_duration_s <= 0.35);
        assert!(spec.pacing.punch_in_scale > 1.0);
        assert!(spec.caption.uppercase);
    }

    #[test]
    fn infers_calm_pacing_from_long_sparse_silences() {
        let silences = vec![
            SilenceSpan { start_s: 12.0, end_s: 13.1 },
            SilenceSpan { start_s: 28.0, end_s: 29.2 },
        ];
        let spec = infer_style_from_analysis("founder-calm", "#Founder-Calm", 60.0, 24.0, &silences);
        assert_eq!(spec.id, "founder-calm");
        assert!(spec.pacing.min_silence_duration_s >= 0.5);
        assert!((spec.pacing.punch_in_scale - 1.0).abs() < f32::EPSILON);
        assert!(!spec.caption.uppercase);
    }

    #[test]
    fn falls_back_cleanly_and_saves_loadable_style_json() {
        let temp_root = std::env::temp_dir().join(format!(
            "bimb-clone-style-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&temp_root);
        fs::create_dir_all(&temp_root).unwrap();

        let dummy_video = temp_root.join("reference.mp4");
        fs::write(&dummy_video, b"not-a-real-mp4").unwrap();

        let styles_dir = temp_root.join("styles");
        let spec = extract_style_from_reference_into(
            &dummy_video,
            "#My Cloned Style",
            "My Cloned Style",
            &styles_dir,
        )
        .unwrap();

        assert_eq!(spec.id, "my-cloned-style");
        assert_eq!(spec.display_name, "#My Cloned Style");

        let saved_path = styles_dir.join("my-cloned-style/style.json");
        assert!(saved_path.is_file());

        let reloaded = StyleLibrary::load_from_dir(&styles_dir).unwrap();
        assert_eq!(reloaded.get("#my-cloned-style").unwrap().id, "my-cloned-style");

        let _ = fs::remove_dir_all(&temp_root);
    }
}
