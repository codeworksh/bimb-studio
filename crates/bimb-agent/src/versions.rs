use anyhow::{Context, Result};
use bimb_core::{Project, VersionSnapshot, compile_hyperframes};
use bimb_library::StyleLibrary;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersionDiff {
    pub from_version: u32,
    pub to_version: u32,
    pub style_changed: Option<(String, String)>,
    pub duration_delta_s: f64,
    pub cuts_added: usize,
    pub cuts_removed: usize,
    pub cuts_modified: usize,
    pub captions_added: usize,
    pub captions_removed: usize,
    pub captions_modified: usize,
    pub words_deleted_delta: isize,
    pub annotations_added: usize,
    pub annotations_resolved_delta: isize,
}

impl VersionDiff {
    pub fn is_empty(&self) -> bool {
        self.style_changed.is_none()
            && self.duration_delta_s.abs() < 1e-6
            && self.cuts_added == 0
            && self.cuts_removed == 0
            && self.cuts_modified == 0
            && self.captions_added == 0
            && self.captions_removed == 0
            && self.captions_modified == 0
            && self.words_deleted_delta == 0
            && self.annotations_added == 0
            && self.annotations_resolved_delta == 0
    }

    pub fn summary(&self) -> String {
        if self.is_empty() {
            return format!("v{} -> v{}: no changes", self.from_version, self.to_version);
        }
        let mut parts = Vec::new();
        if let Some((ref old_s, ref new_s)) = self.style_changed {
            parts.push(format!("style {old_s} -> {new_s}"));
        }
        if self.duration_delta_s.abs() >= 0.005 {
            parts.push(format!("duration {:+.2}s", self.duration_delta_s));
        }
        if self.cuts_added > 0 || self.cuts_removed > 0 || self.cuts_modified > 0 {
            parts.push(format!(
                "cuts +{} -{} ~{}",
                self.cuts_added, self.cuts_removed, self.cuts_modified
            ));
        }
        if self.captions_added > 0 || self.captions_removed > 0 || self.captions_modified > 0 {
            parts.push(format!(
                "captions +{} -{} ~{}",
                self.captions_added, self.captions_removed, self.captions_modified
            ));
        }
        if self.words_deleted_delta != 0 {
            parts.push(format!("deleted_words {:+}", self.words_deleted_delta));
        }
        if self.annotations_added > 0 || self.annotations_resolved_delta != 0 {
            parts.push(format!(
                "annotations +{} resolved {:+}",
                self.annotations_added, self.annotations_resolved_delta
            ));
        }
        format!(
            "v{} -> v{}: {}",
            self.from_version,
            self.to_version,
            parts.join(", ")
        )
    }
}

/// Lists all saved `VersionSnapshot`s in `<project_dir>/versions/v*.json`, sorted by version ascending.
pub fn list_versions(project_dir: &Path) -> Result<Vec<VersionSnapshot>> {
    let versions_dir = project_dir.join("versions");
    if !versions_dir.is_dir() {
        return Ok(Vec::new());
    }

    let mut snapshots = Vec::new();
    for entry in fs::read_dir(&versions_dir)
        .with_context(|| format!("failed to read {}", versions_dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with('v') || !name.ends_with(".json") {
            continue;
        }
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("failed to read snapshot {}", path.display()))?;
        let snapshot: VersionSnapshot = serde_json::from_str(&raw)
            .with_context(|| format!("failed to parse snapshot {}", path.display()))?;
        snapshots.push(snapshot);
    }

    snapshots.sort_by_key(|s| s.version);
    Ok(snapshots)
}

/// Loads a specific version snapshot (`<project_dir>/versions/v{version}.json`).
pub fn load_version(project_dir: &Path, version: u32) -> Result<VersionSnapshot> {
    let path = project_dir.join("versions").join(format!("v{version}.json"));
    let raw = fs::read_to_string(&path)
        .with_context(|| format!("version v{version} not found at {}", path.display()))?;
    serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse version snapshot {}", path.display()))
}

/// Computes a structural diff between two project version snapshots.
pub fn diff_versions(a: &VersionSnapshot, b: &VersionSnapshot) -> VersionDiff {
    let pa = &a.project;
    let pb = &b.project;

    let style_changed = if pa.active_style_id != pb.active_style_id {
        Some((pa.active_style_id.clone(), pb.active_style_id.clone()))
    } else {
        None
    };

    let duration_delta_s = pb.total_duration_s() - pa.total_duration_s();

    let cuts_a: HashMap<&str, _> = pa.cuts.iter().map(|c| (c.id.as_str(), c)).collect();
    let cuts_b: HashMap<&str, _> = pb.cuts.iter().map(|c| (c.id.as_str(), c)).collect();
    let cuts_added = cuts_b.keys().filter(|id| !cuts_a.contains_key(*id)).count();
    let cuts_removed = cuts_a.keys().filter(|id| !cuts_b.contains_key(*id)).count();
    let cuts_modified = cuts_b
        .iter()
        .filter(|(id, cb)| cuts_a.get(*id).is_some_and(|ca| *ca != **cb))
        .count();

    let caps_a: HashMap<&str, _> = pa.captions.iter().map(|c| (c.id.as_str(), c)).collect();
    let caps_b: HashMap<&str, _> = pb.captions.iter().map(|c| (c.id.as_str(), c)).collect();
    let captions_added = caps_b.keys().filter(|id| !caps_a.contains_key(*id)).count();
    let captions_removed = caps_a.keys().filter(|id| !caps_b.contains_key(*id)).count();
    let captions_modified = caps_b
        .iter()
        .filter(|(id, cb)| caps_a.get(*id).is_some_and(|ca| *ca != **cb))
        .count();

    let deleted_a = pa.words.iter().filter(|w| w.deleted).count() as isize;
    let deleted_b = pb.words.iter().filter(|w| w.deleted).count() as isize;

    let ann_ids_a: HashMap<&str, bool> = pa
        .annotations
        .iter()
        .map(|ann| (ann.id.as_str(), ann.resolved))
        .collect();
    let annotations_added = pb
        .annotations
        .iter()
        .filter(|ann| !ann_ids_a.contains_key(ann.id.as_str()))
        .count();
    let resolved_a = pa.annotations.iter().filter(|ann| ann.resolved).count() as isize;
    let resolved_b = pb.annotations.iter().filter(|ann| ann.resolved).count() as isize;

    VersionDiff {
        from_version: a.version,
        to_version: b.version,
        style_changed,
        duration_delta_s,
        cuts_added,
        cuts_removed,
        cuts_modified,
        captions_added,
        captions_removed,
        captions_modified,
        words_deleted_delta: deleted_b - deleted_a,
        annotations_added,
        annotations_resolved_delta: resolved_b - resolved_a,
    }
}

/// Restores `project.json` from snapshot `v{version}`, recompiles `index.html` using
/// `style_lib`, bumps the version counter, and snapshots the rollback as a new version.
pub fn rollback_to_version(
    project_dir: &Path,
    version: u32,
    style_lib: &StyleLibrary,
) -> Result<Project> {
    let target = load_version(project_dir, version)?;
    let existing = list_versions(project_dir)?;
    let max_snapshot_version = existing.iter().map(|s| s.version).max().unwrap_or(0);
    let current_version = Project::load(project_dir)
        .map(|p| p.version)
        .unwrap_or(0);
    let next_version = max_snapshot_version.max(current_version) + 1;

    let mut restored = target.project;
    restored.version = next_version;

    let style_spec = style_lib.get(&restored.active_style_id)?;
    let html = compile_hyperframes(&restored, style_spec);
    fs::write(project_dir.join("index.html"), html)
        .with_context(|| format!("failed to write {}", project_dir.join("index.html").display()))?;

    restored.save(project_dir)?;
    restored.snapshot_version(project_dir, format!("Rollback to v{version}"))?;

    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimb_core::{Annotation, CaptionCue, CueWord, CutSegment, MediaAsset, WordTimestamp};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_project_dir(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("bimb-agent-test-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_project() -> Project {
        let mut p = Project::new("test-reel", "marker-pop");
        p.media.push(MediaAsset {
            id: "m1".into(),
            relative_path: "media/raw.mp4".into(),
            duration_s: 10.0,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            waveform_peaks: vec![],
        });
        p.cuts.push(CutSegment {
            id: "cut-1".into(),
            media_id: "m1".into(),
            source_start_s: 0.0,
            source_end_s: 4.0,
            timeline_start_s: 0.0,
        });
        p.words.push(WordTimestamp {
            text: "Hello".into(),
            source_start_s: 0.1,
            source_end_s: 0.5,
            timeline_start_s: Some(0.1),
            timeline_end_s: Some(0.5),
            deleted: false,
        });
        p.captions.push(CaptionCue {
            id: "cue-1".into(),
            start_s: 0.1,
            end_s: 0.5,
            words: vec![CueWord {
                text: "Hello".into(),
                start_s: 0.1,
                end_s: 0.5,
            }],
        });
        p
    }

    #[test]
    fn lists_loads_diffs_and_rolls_back_versions() {
        let dir = make_temp_project_dir("versions");
        let style_lib = StyleLibrary::load_default();

        // Empty initially
        assert!(list_versions(&dir).unwrap().is_empty());

        // Save v1
        let mut p = sample_project();
        p.save(&dir).unwrap();
        let v1 = p.snapshot_version(&dir, "Initial ingest").unwrap();

        // Mutate and save v2
        p.version = 2;
        p.active_style_id = "neon-kinetic".into();
        p.cuts.push(CutSegment {
            id: "cut-2".into(),
            media_id: "m1".into(),
            source_start_s: 5.0,
            source_end_s: 7.5,
            timeline_start_s: 4.0,
        });
        p.words[0].deleted = true;
        p.annotations.push(Annotation {
            id: "a1".into(),
            timestamp_s: 1.0,
            end_s: None,
            bbox: None,
            note: "Punch in".into(),
            resolved: false,
        });
        p.save(&dir).unwrap();
        let v2 = p.snapshot_version(&dir, "Switched to neon-kinetic").unwrap();

        // List & load
        let listed = list_versions(&dir).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].version, 1);
        assert_eq!(listed[1].version, 2);

        let loaded_v1 = load_version(&dir, 1).unwrap();
        assert_eq!(loaded_v1.summary, "Initial ingest");
        assert_eq!(loaded_v1.project.active_style_id, "marker-pop");

        // Diff v1 -> v2
        let diff = diff_versions(&v1, &v2);
        assert!(!diff.is_empty());
        assert_eq!(
            diff.style_changed,
            Some(("marker-pop".to_string(), "neon-kinetic".to_string()))
        );
        assert!((diff.duration_delta_s - 2.5).abs() < 1e-6);
        assert_eq!(diff.cuts_added, 1);
        assert_eq!(diff.cuts_removed, 0);
        assert_eq!(diff.words_deleted_delta, 1);
        assert_eq!(diff.annotations_added, 1);
        assert!(diff.summary().contains("style marker-pop -> neon-kinetic"));

        // Rollback to v1 -> creates v3, restores project.json, recompiles index.html
        let rolled = rollback_to_version(&dir, 1, &style_lib).unwrap();
        assert_eq!(rolled.version, 3);
        assert_eq!(rolled.active_style_id, "marker-pop");
        assert_eq!(rolled.cuts.len(), 1);
        assert!(!rolled.words[0].deleted);

        let on_disk = Project::load(&dir).unwrap();
        assert_eq!(on_disk.version, 3);
        assert_eq!(on_disk.active_style_id, "marker-pop");

        let html = fs::read_to_string(dir.join("index.html")).unwrap();
        assert!(html.contains(r#"data-composition-id="bimb-reel""#));
        assert!(html.contains("#FACC15")); // marker-pop highlight color

        let all_versions = list_versions(&dir).unwrap();
        assert_eq!(all_versions.len(), 3);
        assert_eq!(all_versions[2].version, 3);
        assert_eq!(all_versions[2].summary, "Rollback to v1");

        let _ = fs::remove_dir_all(&dir);
    }
}
