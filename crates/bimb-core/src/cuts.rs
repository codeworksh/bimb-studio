use crate::model::{CaptionCue, CueWord, CutSegment, PacingRules, SilenceSpan, WordTimestamp};

/// Converts detected silence spans into contiguous non-silent `CutSegment`s
/// with breath padding and back-to-back timeline start times.
pub fn compute_cut_segments(
    media_id: &str,
    total_duration_s: f64,
    silences: &[SilenceSpan],
    pacing: &PacingRules,
) -> Vec<CutSegment> {
    if total_duration_s <= 0.0 {
        return Vec::new();
    }

    let mut sorted = silences.to_vec();
    sorted.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));

    // Collect raw speech intervals between silences.
    let mut intervals: Vec<(f64, f64)> = Vec::new();
    let mut cursor = 0.0_f64;

    for s in sorted {
        let s_start = s.start_s.clamp(0.0, total_duration_s);
        let s_end = s.end_s.clamp(0.0, total_duration_s);
        if s_start > cursor {
            intervals.push((cursor, s_start));
        }
        if s_end > cursor {
            cursor = s_end;
        }
    }
    if cursor < total_duration_s {
        intervals.push((cursor, total_duration_s));
    }

    // Apply breath padding and merge overlapping padded intervals.
    let pad = pacing.breath_padding_s.max(0.0);
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (start, end) in intervals {
        let p_start = (start - pad).max(0.0);
        let p_end = (end + pad).min(total_duration_s);
        if p_end - p_start < pacing.min_segment_duration_s {
            continue;
        }
        if let Some(last) = merged.last_mut() {
            if p_start <= last.1 + 0.02 {
                last.1 = last.1.max(p_end);
                continue;
            }
        }
        merged.push((p_start, p_end));
    }

    // Fallback: if everything was filtered out, keep the full clip.
    if merged.is_empty() {
        merged.push((0.0, total_duration_s));
    }

    let mut timeline_cursor = 0.0_f64;
    merged
        .into_iter()
        .enumerate()
        .map(|(idx, (source_start_s, source_end_s))| {
            let seg = CutSegment {
                id: format!("cut-{}", idx + 1),
                media_id: media_id.to_string(),
                source_start_s: round3(source_start_s),
                source_end_s: round3(source_end_s),
                timeline_start_s: round3(timeline_cursor),
            };
            timeline_cursor += seg.duration_s();
            seg
        })
        .collect()
}

/// Remaps word-level source timestamps onto the post-silence-cut timeline.
pub fn remap_words_to_timeline(words: &mut [WordTimestamp], cuts: &[CutSegment]) {
    for word in words.iter_mut() {
        if word.deleted {
            word.timeline_start_s = None;
            word.timeline_end_s = None;
            continue;
        }
        let midpoint = 0.5 * (word.source_start_s + word.source_end_s);
        let matched = cuts
            .iter()
            .find(|c| midpoint >= c.source_start_s && midpoint <= c.source_end_s);

        if let Some(cut) = matched {
            let rel_start = (word.source_start_s - cut.source_start_s).max(0.0);
            let rel_end = (word.source_end_s - cut.source_start_s)
                .clamp(rel_start + 0.05, cut.duration_s());
            word.timeline_start_s = Some(round3(cut.timeline_start_s + rel_start));
            word.timeline_end_s = Some(round3(cut.timeline_start_s + rel_end));
        } else {
            word.timeline_start_s = None;
            word.timeline_end_s = None;
        }
    }
}

/// Groups remapped words into punchy short-form caption cues.
pub fn group_words_into_cues(
    words: &[WordTimestamp],
    max_words_per_cue: usize,
    max_cue_duration_s: f64,
) -> Vec<CaptionCue> {
    let max_words = max_words_per_cue.max(1);
    let mut cues: Vec<CaptionCue> = Vec::new();
    let mut current: Vec<CueWord> = Vec::new();

    let flush = |current: &mut Vec<CueWord>, cues: &mut Vec<CaptionCue>| {
        if current.is_empty() {
            return;
        }
        let start_s = current.first().unwrap().start_s;
        let end_s = current.last().unwrap().end_s.max(start_s + 0.12);
        let idx = cues.len() + 1;
        cues.push(CaptionCue {
            id: format!("cue-{idx}"),
            start_s: round3(start_s),
            end_s: round3(end_s),
            words: std::mem::take(current),
        });
    };

    for w in words {
        if w.deleted {
            continue;
        }
        let (Some(start_s), Some(end_s)) = (w.timeline_start_s, w.timeline_end_s) else {
            continue;
        };
        let text = w.text.trim();
        if text.is_empty() {
            continue;
        }

        if let Some(first) = current.first() {
            let last_end = current.last().unwrap().end_s;
            let gap = start_s - last_end;
            let span = end_s - first.start_s;
            if current.len() >= max_words || span > max_cue_duration_s || gap > 0.45 {
                flush(&mut current, &mut cues);
            }
        }

        current.push(CueWord {
            text: text.to_string(),
            start_s,
            end_s,
        });

        if text.ends_with('.') || text.ends_with('?') || text.ends_with('!') {
            flush(&mut current, &mut cues);
        }
    }

    flush(&mut current, &mut cues);
    cues
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_pacing() -> PacingRules {
        PacingRules {
            silence_threshold_db: -32.0,
            min_silence_duration_s: 0.35,
            breath_padding_s: 0.08,
            min_segment_duration_s: 0.25,
            punch_in_scale: 1.06,
        }
    }

    #[test]
    fn computes_non_silent_cuts_with_padding() {
        let silences = vec![
            SilenceSpan {
                start_s: 0.0,
                end_s: 1.0,
            },
            SilenceSpan {
                start_s: 3.0,
                end_s: 4.5,
            },
        ];
        let cuts = compute_cut_segments("m1", 6.0, &silences, &test_pacing());
        assert_eq!(cuts.len(), 2);
        assert_eq!(cuts[0].source_start_s, 0.92);
        assert_eq!(cuts[0].source_end_s, 3.08);
        assert_eq!(cuts[0].timeline_start_s, 0.0);
        assert_eq!(cuts[1].source_start_s, 4.42);
        assert_eq!(cuts[1].source_end_s, 6.0);
        assert_eq!(cuts[1].timeline_start_s, 2.16);
    }

    #[test]
    fn remaps_words_and_groups_into_cues() {
        let cuts = vec![
            CutSegment {
                id: "cut-1".into(),
                media_id: "m1".into(),
                source_start_s: 1.0,
                source_end_s: 3.0,
                timeline_start_s: 0.0,
            },
            CutSegment {
                id: "cut-2".into(),
                media_id: "m1".into(),
                source_start_s: 5.0,
                source_end_s: 7.0,
                timeline_start_s: 2.0,
            },
        ];

        let mut words = vec![
            WordTimestamp {
                text: "Hello".into(),
                source_start_s: 1.2,
                source_end_s: 1.5,
                timeline_start_s: None,
                timeline_end_s: None,
                deleted: false,
            },
            WordTimestamp {
                text: "Bimb".into(),
                source_start_s: 1.55,
                source_end_s: 1.9,
                timeline_start_s: None,
                timeline_end_s: None,
                deleted: false,
            },
            WordTimestamp {
                text: "Studio!".into(),
                source_start_s: 5.2,
                source_end_s: 5.7,
                timeline_start_s: None,
                timeline_end_s: None,
                deleted: false,
            },
        ];

        remap_words_to_timeline(&mut words, &cuts);
        assert_eq!(words[0].timeline_start_s, Some(0.2));
        assert_eq!(words[2].timeline_start_s, Some(2.2));

        let cues = group_words_into_cues(&words, 4, 2.5);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].words.len(), 2);
        assert_eq!(cues[1].words[0].text, "Studio!");
    }
}
