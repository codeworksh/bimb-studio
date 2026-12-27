mod ingest;
pub mod playback;
pub use ingest::ingest;
pub use playback::{
    AudioPreviewPlayer, extract_frame_cached, frame_cache_filename, map_timeline_to_source,
    quantize_time_ms,
};

use anyhow::{Context, Result, bail};
use bimb_core::{SilenceSpan, WordTimestamp};
use serde::Deserialize;
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone)]
pub struct MediaProbe {
    pub duration_s: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_audio: bool,
}

#[derive(Deserialize)]
struct FfprobeOutput {
    streams: Option<Vec<FfprobeStream>>,
    format: Option<FfprobeFormat>,
}

#[derive(Deserialize)]
struct FfprobeStream {
    codec_type: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    r_frame_rate: Option<String>,
    duration: Option<String>,
}

#[derive(Deserialize)]
struct FfprobeFormat {
    duration: Option<String>,
}

pub fn probe_media(path: &Path) -> Result<MediaProbe> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
        .with_context(|| format!("failed to invoke ffprobe on {}", path.display()))?;

    if !output.status.success() {
        bail!(
            "ffprobe failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let parsed: FfprobeOutput = serde_json::from_slice(&output.stdout)?;
    let streams = parsed.streams.unwrap_or_default();

    let video = streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("video"));
    let has_audio = streams
        .iter()
        .any(|s| s.codec_type.as_deref() == Some("audio"));

    let duration_s = parsed
        .format
        .and_then(|f| f.duration)
        .or_else(|| video.and_then(|v| v.duration.clone()))
        .and_then(|d| d.parse::<f64>().ok())
        .unwrap_or(0.0);

    let width = video.and_then(|v| v.width).unwrap_or(1080);
    let height = video.and_then(|v| v.height).unwrap_or(1920);
    let fps = video
        .and_then(|v| v.r_frame_rate.as_deref())
        .map(parse_fps)
        .unwrap_or(30.0);

    Ok(MediaProbe {
        duration_s,
        width,
        height,
        fps,
        has_audio,
    })
}

fn parse_fps(raw: &str) -> f64 {
    if let Some((num, den)) = raw.split_once('/') {
        let n = num.parse::<f64>().unwrap_or(30.0);
        let d = den.parse::<f64>().unwrap_or(1.0);
        if d > 0.0 {
            return (n / d * 100.0).round() / 100.0;
        }
    }
    raw.parse::<f64>().unwrap_or(30.0)
}

/// Runs FFmpeg `silencedetect` and parses silence spans from stderr.
pub fn detect_silences(
    path: &Path,
    threshold_db: f32,
    min_duration_s: f64,
) -> Result<Vec<SilenceSpan>> {
    let filter = format!("silencedetect=noise={threshold_db}dB:d={min_duration_s:.3}");
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-i"])
        .arg(path)
        .args(["-af", &filter, "-f", "null", "-"])
        .output()
        .with_context(|| format!("failed to run ffmpeg silencedetect on {}", path.display()))?;

    let stderr = String::from_utf8_lossy(&output.stderr);
    Ok(parse_silencedetect_log(&stderr))
}

pub fn parse_silencedetect_log(log: &str) -> Vec<SilenceSpan> {
    let mut spans = Vec::new();
    let mut open_start: Option<f64> = None;

    for line in log.lines() {
        if let Some(pos) = line.find("silence_start:") {
            let val = line[pos + "silence_start:".len()..]
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<f64>().ok());
            if let Some(start_s) = val {
                open_start = Some(start_s);
            }
        } else if let Some(pos) = line.find("silence_end:") {
            let val = line[pos + "silence_end:".len()..]
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<f64>().ok());
            if let (Some(start_s), Some(end_s)) = (open_start.take(), val) {
                spans.push(SilenceSpan { start_s, end_s });
            }
        }
    }

    spans
}

/// Extracts 16kHz mono PCM WAV required by `whisper-cli`.
pub fn extract_audio_wav(input: &Path, wav_out: &Path) -> Result<()> {
    if let Some(parent) = wav_out.parent() {
        fs::create_dir_all(parent)?;
    }
    let output = Command::new("ffmpeg")
        .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(input)
        .args(["-vn", "-acodec", "pcm_s16le", "-ar", "16000", "-ac", "1"])
        .arg(wav_out)
        .output()
        .with_context(|| format!("failed to extract wav from {}", input.display()))?;

    if !output.status.success() {
        bail!(
            "ffmpeg wav extraction failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}

#[derive(Deserialize)]
struct WhisperJson {
    transcription: Option<Vec<WhisperSegment>>,
}

#[derive(Deserialize)]
struct WhisperSegment {
    offsets: Option<WhisperOffsets>,
    text: Option<String>,
    tokens: Option<Vec<WhisperToken>>,
}

#[derive(Deserialize)]
struct WhisperToken {
    text: Option<String>,
    offsets: Option<WhisperOffsets>,
}

#[derive(Deserialize)]
struct WhisperOffsets {
    from: u64,
    to: u64,
}

/// Runs local `whisper-cli` (`whisper.cpp`) and extracts word-level timestamps.
pub fn transcribe_words(
    wav_path: &Path,
    model_path: &Path,
    output_prefix: &Path,
) -> Result<Vec<WordTimestamp>> {
    if let Some(parent) = output_prefix.parent() {
        fs::create_dir_all(parent)?;
    }
    let output = Command::new("whisper-cli")
        .args(["-m"])
        .arg(model_path)
        .args(["-f"])
        .arg(wav_path)
        .args(["-ojf", "-ml", "1", "-of"])
        .arg(output_prefix)
        .output()
        .context("failed to execute whisper-cli (install whisper-cpp via brew)")?;

    if !output.status.success() {
        bail!(
            "whisper-cli failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let json_path = Path::new(&format!("{}.json", output_prefix.display())).to_path_buf();
    let raw = fs::read_to_string(&json_path)
        .with_context(|| format!("failed to read whisper output {}", json_path.display()))?;
    parse_whisper_json(&raw)
}

pub fn parse_whisper_json(raw: &str) -> Result<Vec<WordTimestamp>> {
    let parsed: WhisperJson = serde_json::from_str(raw)?;
    let mut words = Vec::new();

    for seg in parsed.transcription.unwrap_or_default() {
        if let Some(tokens) = seg.tokens {
            let mut acc_text = String::new();
            let mut acc_start: Option<f64> = None;
            let mut acc_end: f64 = 0.0;

            let flush_word = |acc_text: &mut String,
                              acc_start: &mut Option<f64>,
                              acc_end: f64,
                              words: &mut Vec<WordTimestamp>| {
                let cleaned = acc_text.trim().to_string();
                if let Some(start_s) = acc_start.take() {
                    if !cleaned.is_empty() {
                        words.push(WordTimestamp {
                            text: cleaned,
                            source_start_s: start_s,
                            source_end_s: acc_end.max(start_s + 0.05),
                            timeline_start_s: None,
                            timeline_end_s: None,
                            deleted: false,
                        });
                    }
                }
                acc_text.clear();
            };

            for tok in tokens {
                let Some(t) = tok.text else { continue };
                if t.starts_with("[_") && t.ends_with(']') {
                    continue;
                }
                let Some(off) = tok.offsets else { continue };
                let s = off.from as f64 / 1000.0;
                let e = off.to as f64 / 1000.0;

                if t.starts_with(' ') && !acc_text.is_empty() {
                    flush_word(&mut acc_text, &mut acc_start, acc_end, &mut words);
                }
                if acc_start.is_none() {
                    acc_start = Some(s);
                }
                acc_text.push_str(&t);
                acc_end = acc_end.max(e);
            }
            flush_word(&mut acc_text, &mut acc_start, acc_end, &mut words);
        } else if let (Some(text), Some(off)) = (seg.text, seg.offsets) {
            let cleaned = text.trim();
            if !cleaned.is_empty() {
                words.push(WordTimestamp {
                    text: cleaned.to_string(),
                    source_start_s: off.from as f64 / 1000.0,
                    source_end_s: off.to as f64 / 1000.0,
                    timeline_start_s: None,
                    timeline_end_s: None,
                    deleted: false,
                });
            }
        }
    }

    Ok(words)
}

/// Computes normalized audio waveform peaks (0.0..=1.0) for GPUI timeline rendering.
pub fn extract_waveform_peaks(path: &Path, bucket_count: usize) -> Result<Vec<f32>> {
    if bucket_count == 0 {
        return Ok(Vec::new());
    }
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-vn", "-ac", "1", "-ar", "4000", "-f", "s16le", "pipe:1"])
        .output()
        .context("failed to extract waveform PCM via ffmpeg")?;

    if !output.status.success() || output.stdout.len() < 2 {
        return Ok(vec![0.0; bucket_count]);
    }

    let samples: Vec<f32> = output
        .stdout
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs() as f32 / 32768.0)
        .collect();

    let chunk_size = (samples.len() / bucket_count).max(1);
    let peaks: Vec<f32> = samples
        .chunks(chunk_size)
        .take(bucket_count)
        .map(|chunk| chunk.iter().copied().fold(0.0_f32, f32::max))
        .collect();

    Ok(peaks)
}

/// Extracts a single PNG preview frame at `timestamp_s` for the GPUI stage.
pub fn extract_preview_frame(path: &Path, timestamp_s: f64, png_out: &Path) -> Result<()> {
    if let Some(parent) = png_out.parent() {
        fs::create_dir_all(parent)?;
    }
    let output = Command::new("ffmpeg")
        .args(["-y", "-hide_banner", "-loglevel", "error", "-ss"])
        .arg(format!("{timestamp_s:.3}"))
        .args(["-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", "scale=540:-2"])
        .arg(png_out)
        .output()
        .context("failed to extract preview frame via ffmpeg")?;

    if !output.status.success() {
        bail!(
            "ffmpeg frame extraction failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffmpeg_silencedetect_stderr() {
        let log = "\
[silencedetect @ 0x1] silence_start: 0.02\n\
[silencedetect @ 0x1] silence_end: 1.15 | silence_duration: 1.13\n\
[silencedetect @ 0x1] silence_start: 4.50\n\
[silencedetect @ 0x1] silence_end: 5.20 | silence_duration: 0.70\n";
        let spans = parse_silencedetect_log(log);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].start_s, 0.02);
        assert_eq!(spans[0].end_s, 1.15);
        assert_eq!(spans[1].start_s, 4.5);
        assert_eq!(spans[1].end_s, 5.2);
    }

    #[test]
    fn parses_whisper_token_json() {
        let raw = r#"{
          "transcription": [{
            "offsets": {"from": 100, "to": 900},
            "text": " Bimb Studio",
            "tokens": [
              {"text": " Bi", "offsets": {"from": 100, "to": 300}},
              {"text": "mb", "offsets": {"from": 300, "to": 450}},
              {"text": " Studio", "offsets": {"from": 500, "to": 900}}
            ]
          }]
        }"#;
        let words = parse_whisper_json(raw).unwrap();
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "Bimb");
        assert_eq!(words[0].source_start_s, 0.1);
        assert_eq!(words[0].source_end_s, 0.45);
        assert_eq!(words[1].text, "Studio");
    }
}
