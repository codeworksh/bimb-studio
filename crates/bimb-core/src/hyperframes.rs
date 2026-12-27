use crate::model::{Project, StyleSpec};
use std::collections::HashMap;
use std::fmt::Write as _;

/// Compiles a `Project` + active `StyleSpec` into a deterministic, lint-clean
/// HyperFrames standalone `index.html` composition (1080x1920).
pub fn compile_hyperframes(project: &Project, style: &StyleSpec) -> String {
    let media_map: HashMap<&str, (&str, bool)> = project
        .media
        .iter()
        .map(|m| (m.id.as_str(), (m.relative_path.as_str(), m.has_audio)))
        .collect();

    let total_duration = project.total_duration_s().max(1.0);
    let comp_id = "bimb-reel";

    let mut video_nodes = String::new();
    let mut video_tweens = String::new();

    for (idx, cut) in project.cuts.iter().enumerate() {
        let Some((rel_path, has_audio)) = media_map.get(cut.media_id.as_str()) else {
            continue;
        };
        let audio_attr = if *has_audio {
            r#"data-has-audio="true""#
        } else {
            "muted"
        };
        let vid_id = format!("video-{}", idx + 1);
        let _ = writeln!(
            video_nodes,
            r#"      <video id="{vid_id}" src="{src}" playsinline {audio_attr} data-start="{start:.3}" data-duration="{dur:.3}" data-media-start="{mstart:.3}" data-track-index="0" data-volume="1"></video>"#,
            src = escape_attr(rel_path),
            start = cut.timeline_start_s,
            dur = cut.duration_s(),
            mstart = cut.source_start_s,
        );

        // Optional alternating punch-in zoom driven strictly by GSAP (no CSS transform conflict).
        if style.pacing.punch_in_scale > 1.001 && idx % 2 == 1 {
            let _ = writeln!(
                video_tweens,
                r##"      tl.set("#{vid_id}", {{ scale: {scale:.3}, transformOrigin: "50% 42%" }}, {start:.3});"##,
                scale = style.pacing.punch_in_scale,
                start = cut.timeline_start_s,
            );
        }
    }

    let mut caption_nodes = String::new();
    let mut caption_tweens = String::new();

    for cue in &project.captions {
        let mut word_spans = String::new();
        for (w_idx, w) in cue.words.iter().enumerate() {
            let word_id = format!("{}-w{}", cue.id, w_idx + 1);
            let display = if style.caption.uppercase {
                w.text.to_uppercase()
            } else {
                w.text.clone()
            };
            let _ = write!(
                word_spans,
                r#"<span id="{word_id}" class="word">{text}</span>"#,
                text = escape_html(&display)
            );

            // Highlight active word during its exact [start_s, end_s] window.
            let _ = writeln!(
                caption_tweens,
                r##"      tl.set("#{word_id}", {{ backgroundColor: "{bg}", color: "{fg}" }}, {start:.3});"##,
                bg = escape_js(&style.caption.highlight_bg),
                fg = escape_js(&style.caption.active_text_color),
                start = w.start_s,
            );
            let reset_t = (w.end_s - 0.015).max(w.start_s + 0.02);
            let _ = writeln!(
                caption_tweens,
                r##"      tl.set("#{word_id}", {{ backgroundColor: "transparent", color: "{fg}" }}, {end:.3});"##,
                fg = escape_js(&style.caption.text_color),
                end = reset_t,
            );
        }

        let inner_id = format!("{}-inner", cue.id);
        let _ = writeln!(
            caption_nodes,
            r#"      <div id="{id}" class="clip caption-clip" data-start="{start:.3}" data-duration="{dur:.3}" data-track-index="1" data-layout-allow-caption-zone>
        <div id="{inner_id}" class="caption-line">{word_spans}</div>
      </div>"#,
            id = cue.id,
            start = cue.start_s,
            dur = cue.duration_s(),
        );

        // Animate inner node (never .clip autoAlpha/visibility) using fromTo.
        let pop_dur = cue.duration_s().min(0.14);
        let _ = writeln!(
            caption_tweens,
            r##"      tl.fromTo("#{inner_id}", {{ y: 18, opacity: 0 }}, {{ y: 0, opacity: 1, duration: {pop_dur:.3}, ease: "power2.out" }}, {start:.3});"##,
            start = cue.start_s,
        );
    }

    let text_shadow = if style.caption.stroke_color == "transparent" {
        "0 4px 18px rgba(0, 0, 0, 0.55)".to_string()
    } else {
        let c = &style.caption.stroke_color;
        format!("0 4px 0 {c}, 0 -2px 0 {c}, 2px 0 0 {c}, -2px 0 0 {c}, 0 8px 24px rgba(0,0,0,0.6)")
    };

    format!(
        r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width={width}, height={height}" />
    <title>{title} — Bimb Studio</title>
    <script src="https://cdn.jsdelivr.net/npm/gsap@3.14.2/dist/gsap.min.js"></script>
    <style>
      * {{
        box-sizing: border-box;
      }}
      html,
      body {{
        margin: 0;
        padding: 0;
        width: 100%;
        height: 100%;
        background: #09090b;
        overflow: hidden;
        font-family: {font_family};
      }}
      #root {{
        position: relative;
        width: 100%;
        height: 100%;
        overflow: hidden;
        background: #09090b;
      }}
      video {{
        position: absolute;
        inset: 0;
        width: 100%;
        height: 100%;
        object-fit: cover;
      }}
      .caption-clip {{
        position: absolute;
        left: 72px;
        right: 72px;
        bottom: {bottom_offset}px;
        display: flex;
        justify-content: center;
        align-items: center;
        pointer-events: none;
        z-index: 20;
      }}
      .caption-line {{
        display: flex;
        flex-wrap: wrap;
        justify-content: center;
        gap: 10px 14px;
        text-align: center;
        line-height: 1.18;
      }}
      .word {{
        display: inline-block;
        padding: 6px 14px;
        border-radius: 14px;
        font-size: {font_size}px;
        font-weight: {font_weight};
        color: {text_color};
        background-color: transparent;
        text-shadow: {text_shadow};
        letter-spacing: -0.02em;
      }}
    </style>
  </head>
  <body>
    <div
      id="root"
      data-composition-id="{comp_id}"
      data-root="true"
      data-start="0"
      data-width="{width}"
      data-height="{height}"
      data-fps="{fps}"
      data-duration="{total_duration:.3}"
    >
{video_nodes}{caption_nodes}    </div>
    <script>
      const tl = gsap.timeline({{ paused: true }});
{video_tweens}{caption_tweens}      window.__timelines["{comp_id}"] = tl;
    </script>
  </body>
</html>
"#,
        width = project.width,
        height = project.height,
        fps = project.fps,
        title = escape_html(&project.name),
        font_family = style.caption.font_family,
        bottom_offset = style.caption.bottom_offset_px,
        font_size = style.caption.font_size_px,
        font_weight = style.caption.font_weight,
        text_color = style.caption.text_color,
        text_shadow = text_shadow,
    )
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_attr(s: &str) -> String {
    escape_html(s).replace('"', "&quot;")
}

fn escape_js(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    #[test]
    fn emits_valid_hyperframes_composition() {
        let mut project = Project::new("demo-reel", "marker-pop");
        project.media.push(MediaAsset {
            id: "m1".into(),
            relative_path: "media/raw.mp4".into(),
            duration_s: 5.0,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            waveform_peaks: vec![],
        });
        project.cuts.push(CutSegment {
            id: "cut-1".into(),
            media_id: "m1".into(),
            source_start_s: 0.5,
            source_end_s: 3.5,
            timeline_start_s: 0.0,
        });
        project.captions.push(CaptionCue {
            id: "cue-1".into(),
            start_s: 0.2,
            end_s: 1.4,
            words: vec![
                CueWord {
                    text: "Bimb".into(),
                    start_s: 0.2,
                    end_s: 0.7,
                },
                CueWord {
                    text: "Studio".into(),
                    start_s: 0.75,
                    end_s: 1.4,
                },
            ],
        });

        let style = StyleSpec {
            id: "marker-pop".into(),
            display_name: "#Marker-Pop".into(),
            description: "test".into(),
            pacing: PacingRules {
                silence_threshold_db: -32.0,
                min_silence_duration_s: 0.35,
                breath_padding_s: 0.08,
                min_segment_duration_s: 0.25,
                punch_in_scale: 1.06,
            },
            caption: CaptionStyle {
                template: "marker-pop".into(),
                font_family: "system-ui, sans-serif".into(),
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
        };

        let html = compile_hyperframes(&project, &style);
        assert!(html.contains(r#"data-composition-id="bimb-reel""#));
        assert!(html.contains(r#"data-media-start="0.500""#));
        assert!(html.contains(r#"data-has-audio="true""#));
        assert!(html.contains(r#"window.__timelines["bimb-reel"] = tl;"#));
        assert!(!html.contains("crossorigin"));
    }
}
