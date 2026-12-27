use bimb_core::{Annotation, Project, StyleSpec};
use std::fmt::Write as _;
use std::path::PathBuf;

/// Returns deterministic HyperFrames system guidance suitable for passing to a
/// BYO agent CLI (e.g. Claude Code `--append-system-prompt`).
pub fn default_system_prompt() -> String {
    [
        "You are editing a local Bimb Studio short-form video project (9:16, 1080x1920) compiled to HyperFrames HTML.",
        "Follow the deterministic HyperFrames render contract strictly:",
        "1. Work only inside the current project directory (`project.json`, `index.html`, and local project assets).",
        "2. Preserve the root composition contract: `#root` with `data-composition-id=\"bimb-reel\"`, `data-root=\"true\"`, `data-start=\"0\"`, `data-width`, `data-height`, `data-fps`, and `data-duration`.",
        "3. Drive all animations from a single paused GSAP timeline (`gsap.timeline({ paused: true })`) registered on `window.__timelines[\"bimb-reel\"]`.",
        "4. Never animate `.clip` visibility/autoAlpha directly; animate inner child elements with `fromTo` or `set`.",
        "5. Never use `requestAnimationFrame`, `setInterval`, `Date.now()`, or `Math.random()` in composition scripts; every frame must be seek-safe and deterministic.",
        "6. Keep `project.json` in sync whenever cuts, transcript deletions, captions, annotations, or `active_style_id` change.",
    ]
    .join("\n")
}

/// Assembles a deterministic, structured turn prompt containing HyperFrames editing
/// rules, project summary, word transcript, active `#Style`, queued spatial/timed
/// annotations, shortlisted library paths, and the user's instruction.
pub fn build_turn_prompt(
    project: &Project,
    style: &StyleSpec,
    user_prompt: &str,
    queued_annotations: &[Annotation],
    shortlisted_paths: &[PathBuf],
) -> String {
    let mut out = String::new();

    let _ = writeln!(out, "# Bimb Studio Edit Turn");
    let _ = writeln!(out);

    // 1. Deterministic HyperFrames Editing Rules
    let _ = writeln!(out, "## HyperFrames Editing Contract");
    let _ = writeln!(
        out,
        "- Single paused GSAP timeline registered on `window.__timelines[\"bimb-reel\"]`."
    );
    let _ = writeln!(
        out,
        "- Seek-safe & deterministic only (no `requestAnimationFrame`, timers, or randomness)."
    );
    let _ = writeln!(
        out,
        "- Never animate `.clip` visibility/autoAlpha directly; animate inner wrappers with `fromTo`/`set`."
    );
    let _ = writeln!(
        out,
        "- Keep `project.json` and `index.html` consistent inside this project directory."
    );
    let _ = writeln!(out);

    // 2. Project Summary
    let _ = writeln!(out, "## Project Summary");
    let _ = writeln!(
        out,
        "- Name: {} (id: {}, version: v{})",
        project.name, project.id, project.version
    );
    let _ = writeln!(
        out,
        "- Canvas: {}x{} @ {}fps | Timeline Duration: {:.2}s",
        project.width,
        project.height,
        project.fps,
        project.total_duration_s()
    );
    let _ = writeln!(
        out,
        "- Counts: {} media, {} cuts, {} words, {} caption cues",
        project.media.len(),
        project.cuts.len(),
        project.words.len(),
        project.captions.len()
    );

    if !project.media.is_empty() {
        let _ = writeln!(out, "- Media Assets:");
        for m in &project.media {
            let _ = writeln!(
                out,
                "  - `{}` -> `{}` ({}x{}, {:.2}s, audio={})",
                m.id, m.relative_path, m.width, m.height, m.duration_s, m.has_audio
            );
        }
    }

    if !project.cuts.is_empty() {
        let _ = writeln!(out, "- Cuts:");
        for c in &project.cuts {
            let _ = writeln!(
                out,
                "  - `{}` (media `{}`): timeline [{:.2}s..{:.2}s] <- source [{:.2}s..{:.2}s]",
                c.id,
                c.media_id,
                c.timeline_start_s,
                c.timeline_start_s + c.duration_s(),
                c.source_start_s,
                c.source_end_s
            );
        }
    }
    let _ = writeln!(out);

    // 3. Active #Style
    let _ = writeln!(out, "## Active Style");
    let _ = writeln!(
        out,
        "- {} (`{}`): {}",
        style.display_name, style.id, style.description
    );
    let _ = writeln!(
        out,
        "- Pacing: silence_threshold={:.1}dB, min_silence={:.2}s, breath_padding={:.2}s, punch_in_scale={:.2}",
        style.pacing.silence_threshold_db,
        style.pacing.min_silence_duration_s,
        style.pacing.breath_padding_s,
        style.pacing.punch_in_scale
    );
    let _ = writeln!(
        out,
        "- Captions: template=`{}`, font=`{}` {}px (weight {}), text={}, active={}, highlight_bg={}, bottom_offset={}px, max_words={}, uppercase={}",
        style.caption.template,
        style.caption.font_family,
        style.caption.font_size_px,
        style.caption.font_weight,
        style.caption.text_color,
        style.caption.active_text_color,
        style.caption.highlight_bg,
        style.caption.bottom_offset_px,
        style.caption.max_words_per_cue,
        style.caption.uppercase
    );
    let _ = writeln!(out);

    // 4. Word Transcript
    let _ = writeln!(out, "## Word Transcript");
    let active_words: Vec<_> = project.words.iter().filter(|w| !w.deleted).collect();
    if active_words.is_empty() {
        let _ = writeln!(out, "(no active transcript words)");
    } else {
        for w in active_words {
            match (w.timeline_start_s, w.timeline_end_s) {
                (Some(ts), Some(te)) => {
                    let _ = writeln!(out, "- [{ts:.2}s-{te:.2}s] {}", w.text);
                }
                _ => {
                    let _ = writeln!(
                        out,
                        "- [src {:.2}s-{:.2}s] {}",
                        w.source_start_s, w.source_end_s, w.text
                    );
                }
            }
        }
    }
    let _ = writeln!(out);

    // 5. Queued Spatial / Timed Annotations
    let _ = writeln!(out, "## Queued Annotations");
    let pending: Vec<_> = queued_annotations
        .iter()
        .filter(|a| !a.resolved)
        .collect();
    if pending.is_empty() {
        let _ = writeln!(out, "(none)");
    } else {
        for ann in pending {
            let time_span = match ann.end_s {
                Some(end_s) => format!("{:.2}s..{:.2}s", ann.timestamp_s, end_s),
                None => format!("{:.2}s", ann.timestamp_s),
            };
            let spatial = match ann.bbox {
                Some(b) => format!(
                    " | bbox(x={:.3}, y={:.3}, w={:.3}, h={:.3})",
                    b.x, b.y, b.w, b.h
                ),
                None => String::new(),
            };
            let _ = writeln!(out, "- `{}` @ {}{}: {}", ann.id, time_span, spatial, ann.note);
        }
    }
    let _ = writeln!(out);

    // 6. Shortlisted Library Paths
    let _ = writeln!(out, "## Shortlisted Library Paths");
    if shortlisted_paths.is_empty() {
        let _ = writeln!(out, "(none)");
    } else {
        for path in shortlisted_paths {
            let _ = writeln!(out, "- `{}`", path.display());
        }
    }
    let _ = writeln!(out);

    // 7. User Instruction
    let _ = writeln!(out, "## User Request");
    let _ = writeln!(out, "{}", user_prompt.trim());

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimb_core::{BoundingBox, CutSegment, MediaAsset, WordTimestamp};
    use bimb_library::StyleLibrary;

    #[test]
    fn assembles_complete_deterministic_turn_prompt() {
        let library = StyleLibrary::load_default();
        let style = library.get("marker-pop").unwrap();

        let mut project = Project::new("launch-reel", &style.id);
        project.media.push(MediaAsset {
            id: "m1".into(),
            relative_path: "media/source.mp4".into(),
            duration_s: 12.0,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            waveform_peaks: vec![],
        });
        project.cuts.push(CutSegment {
            id: "cut-1".into(),
            media_id: "m1".into(),
            source_start_s: 1.0,
            source_end_s: 4.5,
            timeline_start_s: 0.0,
        });
        project.words.push(WordTimestamp {
            text: "Hello".into(),
            source_start_s: 1.1,
            source_end_s: 1.4,
            timeline_start_s: Some(0.1),
            timeline_end_s: Some(0.4),
            deleted: false,
        });
        project.words.push(WordTimestamp {
            text: "um".into(),
            source_start_s: 1.5,
            source_end_s: 1.7,
            timeline_start_s: Some(0.5),
            timeline_end_s: Some(0.7),
            deleted: true,
        });

        let annotations = vec![
            Annotation {
                id: "ann-1".into(),
                timestamp_s: 1.25,
                end_s: Some(2.5),
                bbox: Some(BoundingBox {
                    x: 0.1,
                    y: 0.2,
                    w: 0.5,
                    h: 0.15,
                }),
                note: "Add callout badge here".into(),
                resolved: false,
            },
            Annotation {
                id: "ann-2".into(),
                timestamp_s: 0.5,
                end_s: None,
                bbox: None,
                note: "Already handled".into(),
                resolved: true,
            },
        ];

        let shortlisted = vec![
            PathBuf::from("library/broll/city-timelapse.mp4"),
            PathBuf::from("library/sfx/whoosh-01.wav"),
        ];

        let prompt = build_turn_prompt(
            &project,
            style,
            "Insert the city B-roll at the callout and punch in slightly.",
            &annotations,
            &shortlisted,
        );

        assert!(prompt.contains("window.__timelines[\"bimb-reel\"]"));
        assert!(prompt.contains("Name: launch-reel"));
        assert!(prompt.contains("#Marker-Pop (`marker-pop`)"));
        assert!(prompt.contains("[0.10s-0.40s] Hello"));
        assert!(!prompt.contains("] um"));
        assert!(prompt.contains("`ann-1` @ 1.25s..2.50s | bbox(x=0.100, y=0.200, w=0.500, h=0.150): Add callout badge here"));
        assert!(!prompt.contains("Already handled"));
        assert!(prompt.contains("library/broll/city-timelapse.mp4"));
        assert!(prompt.contains("library/sfx/whoosh-01.wav"));
        assert!(prompt.contains("Insert the city B-roll at the callout"));
    }
}
