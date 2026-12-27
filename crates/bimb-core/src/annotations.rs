use crate::model::{Annotation, BoundingBox, Project};
use uuid::Uuid;

fn clamp_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn sanitize_time(seconds: f64) -> f64 {
    if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    }
}

/// Clamps a normalized bounding box so `x`, `y`, `w`, and `h` each lie in `0.0..=1.0`.
pub fn clamp_bbox(bbox: BoundingBox) -> BoundingBox {
    BoundingBox {
        x: clamp_unit(bbox.x),
        y: clamp_unit(bbox.y),
        w: clamp_unit(bbox.w),
        h: clamp_unit(bbox.h),
    }
}

/// Formats a timestamp in seconds as `M:SS.t` (e.g. `0:04.2`, `1:12.5`).
pub fn format_timestamp(seconds: f64) -> String {
    let s = sanitize_time(seconds);
    let total_tenths = (s * 10.0).round() as u64;
    let mins = total_tenths / 600;
    let secs = (total_tenths % 600) / 10;
    let tenths = total_tenths % 10;
    format!("{mins}:{secs:02}.{tenths}")
}

/// Adds a VBASE-style spatial frame annotation at `timestamp_s` with normalized `0.0..=1.0` bbox.
pub fn add_spatial_annotation<'a>(
    project: &'a mut Project,
    timestamp_s: f64,
    bbox: BoundingBox,
    note: impl Into<String>,
) -> &'a Annotation {
    let annotation = Annotation {
        id: Uuid::new_v4().to_string(),
        timestamp_s: sanitize_time(timestamp_s),
        end_s: None,
        bbox: Some(clamp_bbox(bbox)),
        note: note.into(),
        resolved: false,
    };
    project.annotations.push(annotation);
    project
        .annotations
        .last()
        .expect("annotation was just pushed")
}

/// Adds a Chop-style timed range annotation, normalizing `start_s <= end_s`.
pub fn add_range_annotation<'a>(
    project: &'a mut Project,
    start_s: f64,
    end_s: f64,
    note: impl Into<String>,
) -> &'a Annotation {
    let a = sanitize_time(start_s);
    let b = sanitize_time(end_s);
    let (start, end) = if a <= b { (a, b) } else { (b, a) };

    let annotation = Annotation {
        id: Uuid::new_v4().to_string(),
        timestamp_s: start,
        end_s: Some(end),
        bbox: None,
        note: note.into(),
        resolved: false,
    };
    project.annotations.push(annotation);
    project
        .annotations
        .last()
        .expect("annotation was just pushed")
}

/// Marks a single annotation as resolved by ID. Returns `true` if found.
pub fn resolve_annotation(project: &mut Project, id: &str) -> bool {
    if let Some(ann) = project.annotations.iter_mut().find(|a| a.id == id) {
        ann.resolved = true;
        true
    } else {
        false
    }
}

/// Marks all currently open annotations as resolved and returns how many were resolved.
pub fn resolve_all_open(project: &mut Project) -> usize {
    let mut count = 0;
    for ann in &mut project.annotations {
        if !ann.resolved {
            ann.resolved = true;
            count += 1;
        }
    }
    count
}

/// Deletes an annotation by ID. Returns `true` if an annotation was removed.
pub fn delete_annotation(project: &mut Project, id: &str) -> bool {
    let before = project.annotations.len();
    project.annotations.retain(|a| a.id != id);
    project.annotations.len() < before
}

/// Returns references to all unresolved annotations in project order.
pub fn open_annotations(project: &Project) -> Vec<&Annotation> {
    project.annotations.iter().filter(|a| !a.resolved).collect()
}

/// Formats open annotations into a crisp, structured Markdown batch prompt ready for
/// Claude, Codex, or Gemini. Resolved annotations are excluded.
pub fn format_annotations_batch(annotations: &[Annotation]) -> String {
    let open: Vec<&Annotation> = annotations.iter().filter(|a| !a.resolved).collect();
    if open.is_empty() {
        return String::new();
    }

    let mut out = String::new();
    let noun = if open.len() == 1 { "note" } else { "notes" };
    out.push_str(&format!(
        "## Review Notes ({} open {noun})\n\n",
        open.len()
    ));
    out.push_str(
        "Apply the following review notes to the composition (spatial coordinates are normalized `[x, y, w, h]` on the 9:16 stage):\n\n",
    );

    for (idx, ann) in open.iter().enumerate() {
        let num = idx + 1;
        let time_badge = match ann.end_s {
            Some(end) => format!(
                "[{}–{}]",
                format_timestamp(ann.timestamp_s),
                format_timestamp(end)
            ),
            None => format!("[{}]", format_timestamp(ann.timestamp_s)),
        };

        let mut tags = Vec::new();
        if let Some(bbox) = ann.bbox {
            let b = clamp_bbox(bbox);
            tags.push(format!(
                "spatial `[{:.2}, {:.2}, {:.2}, {:.2}]`",
                b.x, b.y, b.w, b.h
            ));
        }
        if ann.end_s.is_some() {
            tags.push("range".to_string());
        }

        if tags.is_empty() {
            out.push_str(&format!("{num}. **{time_badge}** — {}\n", ann.note.trim()));
        } else {
            out.push_str(&format!(
                "{num}. **{time_badge}** ({}) — {}\n",
                tags.join(", "),
                ann.note.trim()
            ));
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_project() -> Project {
        Project::new("Test Reel", "marker-pop")
    }

    #[test]
    fn spatial_annotation_clamps_normalized_bbox_and_time() {
        let mut project = test_project();
        let ann = add_spatial_annotation(
            &mut project,
            -2.5,
            BoundingBox {
                x: -0.25,
                y: 1.4,
                w: 1.8,
                h: f32::NAN,
            },
            "Move caption higher",
        );

        assert_eq!(ann.timestamp_s, 0.0);
        assert!(ann.end_s.is_none());
        assert!(!ann.resolved);
        assert_eq!(ann.note, "Move caption higher");

        let bbox = ann.bbox.expect("spatial annotation must have bbox");
        assert_eq!(bbox.x, 0.0);
        assert_eq!(bbox.y, 1.0);
        assert_eq!(bbox.w, 1.0);
        assert_eq!(bbox.h, 0.0);
    }

    #[test]
    fn range_annotation_normalizes_inverted_bounds() {
        let mut project = test_project();
        let ann = add_range_annotation(&mut project, 12.4, 8.2, "Tighten pacing here");

        assert_eq!(ann.timestamp_s, 8.2);
        assert_eq!(ann.end_s, Some(12.4));
        assert!(ann.bbox.is_none());
        assert!(!ann.resolved);
        assert_eq!(ann.note, "Tighten pacing here");
    }

    #[test]
    fn resolve_and_delete_annotations() {
        let mut project = test_project();
        let id1 = add_spatial_annotation(
            &mut project,
            4.2,
            BoundingBox {
                x: 0.1,
                y: 0.2,
                w: 0.3,
                h: 0.4,
            },
            "Fix shadow",
        )
        .id
        .clone();
        let id2 = add_range_annotation(&mut project, 5.0, 7.5, "Cut breath pause")
            .id
            .clone();
        let id3 = add_range_annotation(&mut project, 10.0, 12.0, "Add punch-in")
            .id
            .clone();

        assert_eq!(open_annotations(&project).len(), 3);

        // Resolving unknown ID returns false
        assert!(!resolve_annotation(&mut project, "missing-id"));

        // Resolving one leaves two open
        assert!(resolve_annotation(&mut project, &id1));
        assert_eq!(open_annotations(&project).len(), 2);

        // Deleting one open annotation leaves one open
        assert!(!delete_annotation(&mut project, "missing-id"));
        assert!(delete_annotation(&mut project, &id2));
        let remaining = open_annotations(&project);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, id3);

        // Resolving all open resolves the remaining 1
        assert_eq!(resolve_all_open(&mut project), 1);
        assert_eq!(resolve_all_open(&mut project), 0);
        assert!(open_annotations(&project).is_empty());
    }

    #[test]
    fn format_annotations_batch_produces_structured_markdown_for_open_only() {
        let mut project = test_project();
        let resolved_id = add_range_annotation(&mut project, 1.0, 2.0, "Already done")
            .id
            .clone();
        resolve_annotation(&mut project, &resolved_id);

        add_spatial_annotation(
            &mut project,
            4.2,
            BoundingBox {
                x: 0.15,
                y: 0.62,
                w: 0.70,
                h: 0.18,
            },
            "Increase caption contrast",
        );
        add_range_annotation(&mut project, 65.5, 70.0, "Speed up B-roll transition");

        let prompt = format_annotations_batch(&project.annotations);
        assert!(prompt.contains("## Review Notes (2 open notes)"));
        assert!(!prompt.contains("Already done"));
        assert!(prompt.contains(
            "1. **[0:04.2]** (spatial `[0.15, 0.62, 0.70, 0.18]`) — Increase caption contrast"
        ));
        assert!(prompt.contains("2. **[1:05.5–1:10.0]** (range) — Speed up B-roll transition"));
    }

    #[test]
    fn format_annotations_batch_returns_empty_when_no_open_notes() {
        let mut project = test_project();
        let id = add_range_annotation(&mut project, 2.0, 3.0, "Done")
            .id
            .clone();
        resolve_annotation(&mut project, &id);
        assert!(format_annotations_batch(&project.annotations).is_empty());
    }
}
