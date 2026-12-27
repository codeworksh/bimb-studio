pub mod catalog;
pub mod clone_style;

pub use catalog::{CatalogFilter, CatalogItem, ComponentCatalog, Shortlist};
pub use clone_style::{
    extract_style_from_reference, extract_style_from_reference_into, infer_style_from_analysis,
    save_style_spec,
};

use anyhow::{Context, Result, bail};
use bimb_core::{CaptionStyle, PacingRules, StyleSpec};
use std::fs;
use std::path::{Path, PathBuf};

/// Loads `#Style` presets from a local `library/styles/` directory, falling back
/// to built-in defaults so Bimb Studio works from any working directory.
#[derive(Debug, Clone)]
pub struct StyleLibrary {
    styles: Vec<StyleSpec>,
}

impl StyleLibrary {
    pub fn load_default() -> Self {
        let candidates = [
            PathBuf::from("library/styles"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library/styles"),
        ];
        for dir in candidates {
            if dir.is_dir() {
                if let Ok(lib) = Self::load_from_dir(&dir) {
                    if !lib.styles.is_empty() {
                        return lib;
                    }
                }
            }
        }
        Self {
            styles: builtin_styles(),
        }
    }

    pub fn load_from_dir(styles_dir: &Path) -> Result<Self> {
        let mut styles = Vec::new();
        for entry in fs::read_dir(styles_dir)
            .with_context(|| format!("failed to read styles dir {}", styles_dir.display()))?
        {
            let entry = entry?;
            let path = entry.path().join("style.json");
            if path.is_file() {
                let raw = fs::read_to_string(&path)?;
                let spec: StyleSpec = serde_json::from_str(&raw)
                    .with_context(|| format!("invalid style.json at {}", path.display()))?;
                styles.push(spec);
            }
        }
        styles.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(Self { styles })
    }

    pub fn list(&self) -> &[StyleSpec] {
        &self.styles
    }

    pub fn get(&self, id: &str) -> Result<&StyleSpec> {
        let normalized = id.trim_start_matches('#').to_lowercase();
        self.styles
            .iter()
            .find(|s| s.id.to_lowercase() == normalized)
            .ok_or_else(|| {
                let available: Vec<&str> = self.styles.iter().map(|s| s.id.as_str()).collect();
                anyhow::anyhow!(
                    "style '{}' not found (available: {})",
                    id,
                    available.join(", ")
                )
            })
    }
}

pub fn builtin_styles() -> Vec<StyleSpec> {
    vec![
        StyleSpec {
            id: "marker-pop".into(),
            display_name: "#Marker-Pop".into(),
            description: "High-energy talking-head creator style with tight jump cuts and yellow marker word highlights.".into(),
            pacing: PacingRules {
                silence_threshold_db: -32.0,
                min_silence_duration_s: 0.35,
                breath_padding_s: 0.08,
                min_segment_duration_s: 0.25,
                punch_in_scale: 1.06,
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
                bottom_offset_px: 320,
                max_words_per_cue: 4,
                uppercase: true,
            },
        },
        StyleSpec {
            id: "editorial-minimal".into(),
            display_name: "#Editorial-Minimal".into(),
            description: "Clean documentary & founder talking-head style with calm pacing and crisp lower-third subtitles.".into(),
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
                font_size_px: 56,
                font_weight: 600,
                text_color: "#F4F4F5".into(),
                active_text_color: "#FFFFFF".into(),
                highlight_bg: "rgba(18, 18, 22, 0.78)".into(),
                stroke_color: "transparent".into(),
                bottom_offset_px: 260,
                max_words_per_cue: 6,
                uppercase: false,
            },
        },
        StyleSpec {
            id: "neon-kinetic".into(),
            display_name: "#Neon-Kinetic".into(),
            description: "Bold dark-studio creator style with snappy cuts and electric cyan active-word pops.".into(),
            pacing: PacingRules {
                silence_threshold_db: -30.0,
                min_silence_duration_s: 0.30,
                breath_padding_s: 0.06,
                min_segment_duration_s: 0.22,
                punch_in_scale: 1.08,
            },
            caption: CaptionStyle {
                template: "neon-kinetic".into(),
                font_family: "system-ui, -apple-system, BlinkMacSystemFont, sans-serif".into(),
                font_size_px: 78,
                font_weight: 900,
                text_color: "#E4E4E7".into(),
                active_text_color: "#09090B".into(),
                highlight_bg: "#22D3EE".into(),
                stroke_color: "#09090B".into(),
                bottom_offset_px: 340,
                max_words_per_cue: 3,
                uppercase: true,
            },
        },
    ]
}

#[allow(dead_code)]
fn _ensure_bail_used() -> Result<()> {
    if false {
        bail!("unreachable");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_starter_styles() {
        let lib = StyleLibrary::load_default();
        assert!(lib.list().len() >= 3);
        assert_eq!(lib.get("#marker-pop").unwrap().id, "marker-pop");
        assert_eq!(lib.get("editorial-minimal").unwrap().id, "editorial-minimal");
    }
}
