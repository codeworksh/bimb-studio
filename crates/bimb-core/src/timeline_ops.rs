use anyhow::{Result, bail};

use crate::cuts::{group_words_into_cues, remap_words_to_timeline};
use crate::model::{CutSegment, Project};

/// Minimum allowed duration for any cut segment (in seconds).
pub const MIN_CUT_DURATION_S: f64 = 0.05;

/// Default maximum words per caption cue when recalculating after an edit.
pub const DEFAULT_MAX_WORDS_PER_CUE: usize = 4;

const DEFAULT_MAX_CUE_DURATION_S: f64 = 2.5;

/// Trims a cut segment's source in/out bounds, then recalculates timeline timing and captions.
pub fn trim_cut(
    project: &mut Project,
    cut_id: &str,
    new_source_start_s: f64,
    new_source_end_s: f64,
) -> Result<()> {
    let Some(idx) = project.cuts.iter().position(|c| c.id == cut_id) else {
        bail!("cut '{cut_id}' not found");
    };

    let media_duration = project
        .media
        .iter()
        .find(|m| m.id == project.cuts[idx].media_id)
        .map(|m| m.duration_s)
        .filter(|d| *d > 0.0);

    let clamped_start = new_source_start_s.max(0.0);
    let clamped_end = match media_duration {
        Some(max_dur) => new_source_end_s.min(max_dur),
        None => new_source_end_s,
    };

    if clamped_end - clamped_start < MIN_CUT_DURATION_S {
        bail!(
            "trimmed cut '{cut_id}' would be shorter than {MIN_CUT_DURATION_S:.2}s ({clamped_start:.3}s..{clamped_end:.3}s)"
        );
    }

    project.cuts[idx].source_start_s = round3(clamped_start);
    project.cuts[idx].source_end_s = round3(clamped_end);

    recalculate_timeline(project, DEFAULT_MAX_WORDS_PER_CUE);
    Ok(())
}

/// Splits a cut segment at `split_timeline_s` into two contiguous cuts and recalculates the timeline.
/// Returns the ID of the newly created right-hand cut segment.
pub fn split_cut(project: &mut Project, cut_id: &str, split_timeline_s: f64) -> Result<String> {
    let Some(idx) = project.cuts.iter().position(|c| c.id == cut_id) else {
        bail!("cut '{cut_id}' not found");
    };

    let cut = project.cuts[idx].clone();
    let cut_start = cut.timeline_start_s;
    let cut_end = cut.timeline_start_s + cut.duration_s();

    if split_timeline_s <= cut_start + MIN_CUT_DURATION_S
        || split_timeline_s >= cut_end - MIN_CUT_DURATION_S
    {
        bail!(
            "split time {split_timeline_s:.3}s must be strictly inside cut '{cut_id}' ({cut_start:.3}s..{cut_end:.3}s)"
        );
    }

    let offset_s = split_timeline_s - cut_start;
    let split_source_s = round3(cut.source_start_s + offset_s);
    let new_id = next_cut_id(&project.cuts);

    project.cuts[idx].source_end_s = split_source_s;
    let right_cut = CutSegment {
        id: new_id.clone(),
        media_id: cut.media_id,
        source_start_s: split_source_s,
        source_end_s: cut.source_end_s,
        timeline_start_s: round3(split_timeline_s),
    };
    project.cuts.insert(idx + 1, right_cut);

    recalculate_timeline(project, DEFAULT_MAX_WORDS_PER_CUE);
    Ok(new_id)
}

/// Removes a cut segment and ripples all following cuts left to close the gap.
/// Returns the removed `CutSegment`.
pub fn ripple_delete_cut(project: &mut Project, cut_id: &str) -> Result<CutSegment> {
    let Some(idx) = project.cuts.iter().position(|c| c.id == cut_id) else {
        bail!("cut '{cut_id}' not found");
    };

    let removed = project.cuts.remove(idx);
    recalculate_timeline(project, DEFAULT_MAX_WORDS_PER_CUE);
    Ok(removed)
}

/// Toggles the `deleted` flag on the word at `word_idx` and recalculates caption cues.
/// Returns the new `deleted` state (`true` if deleted, `false` if restored).
pub fn toggle_word_deleted(project: &mut Project, word_idx: usize) -> Result<bool> {
    let Some(word) = project.words.get_mut(word_idx) else {
        bail!(
            "word index {word_idx} out of bounds (total words: {})",
            project.words.len()
        );
    };

    word.deleted = !word.deleted;
    let now_deleted = word.deleted;
    recalculate_timeline(project, DEFAULT_MAX_WORDS_PER_CUE);
    Ok(now_deleted)
}

/// Re-packs contiguous `timeline_start_s` on all cuts, remaps words onto the timeline,
/// and rebuilds `CaptionCue`s.
pub fn recalculate_timeline(project: &mut Project, max_words_per_cue: usize) {
    let mut cursor = 0.0_f64;
    for cut in &mut project.cuts {
        cut.source_start_s = round3(cut.source_start_s.max(0.0));
        cut.source_end_s = round3(cut.source_end_s.max(cut.source_start_s));
        cut.timeline_start_s = round3(cursor);
        cursor += cut.duration_s();
    }

    remap_words_to_timeline(&mut project.words, &project.cuts);
    project.captions = group_words_into_cues(
        &project.words,
        max_words_per_cue.max(1),
        DEFAULT_MAX_CUE_DURATION_S,
    );
}

fn next_cut_id(cuts: &[CutSegment]) -> String {
    let max_num = cuts
        .iter()
        .filter_map(|c| c.id.strip_prefix("cut-"))
        .filter_map(|suffix| suffix.parse::<usize>().ok())
        .max()
        .unwrap_or(cuts.len());
    let mut candidate = max_num + 1;
    loop {
        let id = format!("cut-{candidate}");
        if cuts.iter().all(|c| c.id != id) {
            return id;
        }
        candidate += 1;
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MediaAsset, WordTimestamp};

    fn sample_project() -> Project {
        let mut p = Project::new("test-reel", "marker-pop");
        p.media.push(MediaAsset {
            id: "m1".into(),
            relative_path: "media/source.mp4".into(),
            duration_s: 10.0,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            waveform_peaks: vec![0.5; 10],
        });
        p.cuts = vec![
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
                source_end_s: 8.0,
                timeline_start_s: 2.0,
            },
        ];
        p.words = vec![
            WordTimestamp {
                text: "Hello".into(),
                source_start_s: 1.1,
                source_end_s: 1.5,
                timeline_start_s: None,
                timeline_end_s: None,
                deleted: false,
            },
            WordTimestamp {
                text: "world".into(),
                source_start_s: 1.6,
                source_end_s: 2.2,
                timeline_start_s: None,
                timeline_end_s: None,
                deleted: false,
            },
            WordTimestamp {
                text: "Bimb".into(),
                source_start_s: 5.2,
                source_end_s: 5.7,
                timeline_start_s: None,
                timeline_end_s: None,
                deleted: false,
            },
            WordTimestamp {
                text: "Studio!".into(),
                source_start_s: 6.0,
                source_end_s: 6.8,
                timeline_start_s: None,
                timeline_end_s: None,
                deleted: false,
            },
        ];
        recalculate_timeline(&mut p, 4);
        p
    }

    #[test]
    fn trim_cut_repacks_timeline_and_remaps_words() {
        let mut project = sample_project();
        // Trim cut-1 from [1.0, 3.0] to [1.5, 2.5] (duration becomes 1.0s)
        trim_cut(&mut project, "cut-1", 1.5, 2.5).unwrap();

        assert_eq!(project.cuts[0].source_start_s, 1.5);
        assert_eq!(project.cuts[0].source_end_s, 2.5);
        assert_eq!(project.cuts[0].timeline_start_s, 0.0);
        // cut-2 should shift left from 2.0s to 1.0s
        assert_eq!(project.cuts[1].timeline_start_s, 1.0);
        assert!((project.total_duration_s() - 4.0).abs() < 1e-6);

        // "Hello" (midpoint 1.3) is now outside cut-1 [1.5, 2.5]
        assert_eq!(project.words[0].timeline_start_s, None);
        // "world" (1.6..2.2) is remapped to 0.1..0.7
        assert_eq!(project.words[1].timeline_start_s, Some(0.1));
        // "Bimb" (5.2..5.7) in cut-2 shifts to 1.2..1.7
        assert_eq!(project.words[2].timeline_start_s, Some(1.2));
    }

    #[test]
    fn trim_cut_rejects_too_short_or_missing_cut() {
        let mut project = sample_project();
        assert!(trim_cut(&mut project, "cut-1", 2.0, 2.02).is_err());
        assert!(trim_cut(&mut project, "cut-999", 0.0, 1.0).is_err());
    }

    #[test]
    fn split_cut_creates_two_contiguous_segments() {
        let mut project = sample_project();
        // Split cut-2 (timeline 2.0..5.0, source 5.0..8.0) at timeline 3.5s
        let new_id = split_cut(&mut project, "cut-2", 3.5).unwrap();
        assert_eq!(new_id, "cut-3");
        assert_eq!(project.cuts.len(), 3);

        assert_eq!(project.cuts[1].id, "cut-2");
        assert_eq!(project.cuts[1].source_start_s, 5.0);
        assert_eq!(project.cuts[1].source_end_s, 6.5);
        assert_eq!(project.cuts[1].timeline_start_s, 2.0);

        assert_eq!(project.cuts[2].id, "cut-3");
        assert_eq!(project.cuts[2].source_start_s, 6.5);
        assert_eq!(project.cuts[2].source_end_s, 8.0);
        assert_eq!(project.cuts[2].timeline_start_s, 3.5);
        assert!((project.total_duration_s() - 5.0).abs() < 1e-6);
    }

    #[test]
    fn split_cut_rejects_out_of_bounds_split_point() {
        let mut project = sample_project();
        assert!(split_cut(&mut project, "cut-1", 0.0).is_err());
        assert!(split_cut(&mut project, "cut-1", 2.0).is_err());
        assert!(split_cut(&mut project, "cut-1", 3.5).is_err());
    }

    #[test]
    fn ripple_delete_cut_closes_gap_and_updates_captions() {
        let mut project = sample_project();
        let removed = ripple_delete_cut(&mut project, "cut-1").unwrap();
        assert_eq!(removed.id, "cut-1");
        assert_eq!(project.cuts.len(), 1);
        assert_eq!(project.cuts[0].id, "cut-2");
        assert_eq!(project.cuts[0].timeline_start_s, 0.0);
        assert!((project.total_duration_s() - 3.0).abs() < 1e-6);

        // Words from cut-1 are no longer mapped; words from cut-2 start at 0.2s
        assert_eq!(project.words[0].timeline_start_s, None);
        assert_eq!(project.words[2].timeline_start_s, Some(0.2));
        assert_eq!(project.captions.len(), 1);
        assert_eq!(project.captions[0].words.len(), 2);
        assert_eq!(project.captions[0].words[0].text, "Bimb");
    }

    #[test]
    fn toggle_word_deleted_hides_and_restores_word_in_captions() {
        let mut project = sample_project();
        let initial_word_count: usize = project.captions.iter().map(|c| c.words.len()).sum();
        assert_eq!(initial_word_count, 4);

        // Delete "world" (index 1)
        let deleted = toggle_word_deleted(&mut project, 1).unwrap();
        assert!(deleted);
        assert!(project.words[1].deleted);
        assert_eq!(project.words[1].timeline_start_s, None);

        let after_delete: Vec<&str> = project
            .captions
            .iter()
            .flat_map(|c| c.words.iter().map(|w| w.text.as_str()))
            .collect();
        assert_eq!(after_delete, vec!["Hello", "Bimb", "Studio!"]);

        // Restore "world"
        let deleted_again = toggle_word_deleted(&mut project, 1).unwrap();
        assert!(!deleted_again);
        assert!(!project.words[1].deleted);
        assert_eq!(project.words[1].timeline_start_s, Some(0.6));

        let after_restore: Vec<&str> = project
            .captions
            .iter()
            .flat_map(|c| c.words.iter().map(|w| w.text.as_str()))
            .collect();
        assert_eq!(after_restore, vec!["Hello", "world", "Bimb", "Studio!"]);
    }
}
