use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub active_style_id: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub media: Vec<MediaAsset>,
    pub cuts: Vec<CutSegment>,
    pub words: Vec<WordTimestamp>,
    pub captions: Vec<CaptionCue>,
    pub annotations: Vec<Annotation>,
}

impl Project {
    pub fn new(name: impl Into<String>, active_style_id: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            name: name.into(),
            version: 1,
            width: 1080,
            height: 1920,
            fps: 30,
            active_style_id: active_style_id.into(),
            created_at: now,
            updated_at: now,
            media: Vec::new(),
            cuts: Vec::new(),
            words: Vec::new(),
            captions: Vec::new(),
            annotations: Vec::new(),
        }
    }

    pub fn total_duration_s(&self) -> f64 {
        self.cuts
            .iter()
            .map(|c| c.timeline_start_s + c.duration_s())
            .fold(0.0_f64, f64::max)
    }

    pub fn load(project_dir: &Path) -> Result<Self> {
        let path = project_dir.join("project.json");
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        serde_json::from_str(&raw).with_context(|| format!("failed to parse {}", path.display()))
    }

    pub fn save(&mut self, project_dir: &Path) -> Result<()> {
        self.updated_at = Utc::now();
        fs::create_dir_all(project_dir)?;
        let path = project_dir.join("project.json");
        let json = serde_json::to_string_pretty(self)?;
        fs::write(&path, json).with_context(|| format!("failed to write {}", path.display()))?;
        Ok(())
    }

    pub fn snapshot_version(&self, project_dir: &Path, summary: impl Into<String>) -> Result<VersionSnapshot> {
        let versions_dir = project_dir.join("versions");
        fs::create_dir_all(&versions_dir)?;
        let snapshot = VersionSnapshot {
            version: self.version,
            created_at: Utc::now(),
            summary: summary.into(),
            project: self.clone(),
        };
        let path = versions_dir.join(format!("v{}.json", self.version));
        fs::write(&path, serde_json::to_string_pretty(&snapshot)?)?;
        Ok(snapshot)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaAsset {
    pub id: String,
    /// Path relative to the project directory (e.g., "media/source.mp4")
    pub relative_path: String,
    pub duration_s: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_audio: bool,
    pub waveform_peaks: Vec<f32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct SilenceSpan {
    pub start_s: f64,
    pub end_s: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CutSegment {
    pub id: String,
    pub media_id: String,
    /// Offset in the source media file (seconds)
    pub source_start_s: f64,
    /// End offset in the source media file (seconds)
    pub source_end_s: f64,
    /// Start offset on the output timeline (seconds)
    pub timeline_start_s: f64,
}

impl CutSegment {
    pub fn duration_s(&self) -> f64 {
        (self.source_end_s - self.source_start_s).max(0.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WordTimestamp {
    pub text: String,
    /// Start in source media (seconds)
    pub source_start_s: f64,
    /// End in source media (seconds)
    pub source_end_s: f64,
    /// Remapped start on the cut timeline (seconds), if included in a cut
    pub timeline_start_s: Option<f64>,
    /// Remapped end on the cut timeline (seconds), if included in a cut
    pub timeline_end_s: Option<f64>,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CaptionCue {
    pub id: String,
    pub start_s: f64,
    pub end_s: f64,
    pub words: Vec<CueWord>,
}

impl CaptionCue {
    pub fn duration_s(&self) -> f64 {
        (self.end_s - self.start_s).max(0.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CueWord {
    pub text: String,
    pub start_s: f64,
    pub end_s: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Annotation {
    pub id: String,
    pub timestamp_s: f64,
    pub end_s: Option<f64>,
    pub bbox: Option<BoundingBox>,
    pub note: String,
    pub resolved: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct BoundingBox {
    /// Normalized 0.0..=1.0 coordinates on the 9:16 stage
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionSnapshot {
    pub version: u32,
    pub created_at: DateTime<Utc>,
    pub summary: String,
    pub project: Project,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StyleSpec {
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub pacing: PacingRules,
    pub caption: CaptionStyle,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PacingRules {
    pub silence_threshold_db: f32,
    pub min_silence_duration_s: f64,
    pub breath_padding_s: f64,
    pub min_segment_duration_s: f64,
    pub punch_in_scale: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptionStyle {
    pub template: String,
    pub font_family: String,
    pub font_size_px: u32,
    pub font_weight: u32,
    pub text_color: String,
    pub active_text_color: String,
    pub highlight_bg: String,
    pub stroke_color: String,
    pub bottom_offset_px: u32,
    pub max_words_per_cue: usize,
    pub uppercase: bool,
}
