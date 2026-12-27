use super::*;
use bimb_core::{
    recalculate_timeline, ripple_delete_cut, split_cut, toggle_word_deleted, trim_cut,
};
use bimb_media::{extract_frame_cached, map_timeline_to_source, quantize_time_ms};
use std::time::{Duration, Instant};

const PLAYBACK_TICK_MS: u64 = 33;
const TRIM_STEP_S: f64 = 0.10;

impl BimbStudio {
    pub(super) fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        if self.is_playing {
            self.pause_playback(cx);
        } else {
            self.start_playback(cx);
        }
    }

    pub(super) fn start_playback(&mut self, cx: &mut Context<Self>) {
        let total = self.project.total_duration_s();
        if total <= 0.0 {
            self.status_message = "No cuts on timeline to play".into();
            cx.notify();
            return;
        }

        if self.playhead_s >= total - 0.05 {
            self.playhead_s = 0.0;
        }

        self.is_playing = true;
        self.playback_generation = self.playback_generation.wrapping_add(1);
        let generation = self.playback_generation;

        self.sync_selection_to_playhead();
        self.start_audio_for_playhead();
        self.refresh_preview_frame(cx);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let mut last_tick = Instant::now();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(PLAYBACK_TICK_MS))
                    .await;

                let now = Instant::now();
                let dt = (now - last_tick).as_secs_f64().clamp(0.0, 0.25);
                last_tick = now;

                let keep_going = this
                    .update(cx, |studio, cx| {
                        if !studio.is_playing || studio.playback_generation != generation {
                            return false;
                        }

                        let total_dur = studio.project.total_duration_s();
                        if total_dur <= 0.0 {
                            studio.pause_playback(cx);
                            return false;
                        }

                        let prev_cut_id = studio.cut_id_at(studio.playhead_s);
                        studio.playhead_s = (studio.playhead_s + dt).min(total_dur);
                        let next_cut_id = studio.cut_id_at(studio.playhead_s);

                        studio.sync_selection_to_playhead();

                        if studio.playhead_s >= total_dur {
                            studio.playhead_s = total_dur;
                            studio.refresh_preview_frame(cx);
                            studio.pause_playback(cx);
                            return false;
                        }

                        if prev_cut_id != next_cut_id {
                            studio.start_audio_for_playhead();
                        }

                        studio.refresh_preview_frame(cx);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);

                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn pause_playback(&mut self, cx: &mut Context<Self>) {
        self.stop_playback_silent();
        cx.notify();
    }

    pub(super) fn stop_playback_silent(&mut self) {
        self.is_playing = false;
        self.playback_generation = self.playback_generation.wrapping_add(1);
        self.audio_player.stop();
    }

    pub(super) fn seek_to(&mut self, timeline_s: f64, cx: &mut Context<Self>) {
        let total = self.project.total_duration_s();
        self.playhead_s = if total > 0.0 {
            timeline_s.clamp(0.0, total)
        } else {
            0.0
        };
        self.sync_selection_to_playhead();
        if self.is_playing {
            self.start_audio_for_playhead();
        }
        self.refresh_preview_frame(cx);
        cx.notify();
    }

    pub(super) fn select_cut(&mut self, cut_id: String, cx: &mut Context<Self>) {
        let target_time = self
            .project
            .cuts
            .iter()
            .find(|c| c.id == cut_id)
            .map(|c| c.timeline_start_s);
        self.selected_cut_id = Some(cut_id);
        if let Some(t) = target_time {
            self.seek_to(t, cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn selected_cut(&self) -> Option<&CutSegment> {
        if let Some(id) = &self.selected_cut_id {
            if let Some(cut) = self.project.cuts.iter().find(|c| &c.id == id) {
                return Some(cut);
            }
        }
        self.project.cuts.first()
    }

    pub(super) fn active_cue(&self) -> Option<&CaptionCue> {
        self.project
            .captions
            .iter()
            .find(|c| self.playhead_s >= c.start_s && self.playhead_s <= c.end_s)
            .or_else(|| self.project.captions.get(self.selected_cue_idx))
    }

    pub(super) fn current_preview_image(&self) -> Option<PathBuf> {
        if let Some(path) = self.preview_frame_path.as_ref().filter(|p| p.is_file()) {
            return Some(path.clone());
        }
        self.project_dir
            .as_ref()
            .map(|dir| dir.join("cache/preview.png"))
            .filter(|p| p.is_file())
    }

    fn cut_id_at(&self, timeline_s: f64) -> Option<String> {
        for cut in &self.project.cuts {
            let start = cut.timeline_start_s;
            let end = start + cut.duration_s();
            if timeline_s >= start && timeline_s < end {
                return Some(cut.id.clone());
            }
        }
        self.project.cuts.last().map(|c| c.id.clone())
    }

    pub(super) fn sync_selection_to_playhead(&mut self) {
        if let Some(cue_idx) = self
            .project
            .captions
            .iter()
            .position(|c| self.playhead_s >= c.start_s && self.playhead_s <= c.end_s)
        {
            self.selected_cue_idx = cue_idx;
        } else if !self.project.captions.is_empty() {
            let nearest = self
                .project
                .captions
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    (a.start_s - self.playhead_s)
                        .abs()
                        .total_cmp(&(b.start_s - self.playhead_s).abs())
                })
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.selected_cue_idx = nearest;
        } else {
            self.selected_cue_idx = 0;
        }

        if let Some(cut_id) = self.cut_id_at(self.playhead_s) {
            self.selected_cut_id = Some(cut_id);
        } else {
            self.selected_cut_id = None;
        }
    }

    pub(super) fn start_audio_for_playhead(&mut self) {
        let Some(project_dir) = &self.project_dir else {
            return;
        };
        let Some((media_id, source_s)) =
            map_timeline_to_source(&self.project.cuts, self.playhead_s)
        else {
            self.audio_player.stop();
            return;
        };

        let Some(asset) = self.project.media.iter().find(|m| m.id == media_id) else {
            return;
        };
        if !asset.has_audio {
            return;
        }

        let remaining_in_cut = self
            .project
            .cuts
            .iter()
            .find(|c| {
                let end = c.timeline_start_s + c.duration_s();
                self.playhead_s >= c.timeline_start_s && self.playhead_s < end
            })
            .map(|c| (c.timeline_start_s + c.duration_s() - self.playhead_s).max(0.05));

        let media_path = project_dir.join(&asset.relative_path);
        let _ = self
            .audio_player
            .play(&media_path, source_s, remaining_in_cut);
    }

    pub(super) fn refresh_preview_frame(&mut self, cx: &mut Context<Self>) {
        let Some(project_dir) = self.project_dir.clone() else {
            return;
        };
        let Some((media_id, source_s)) =
            map_timeline_to_source(&self.project.cuts, self.playhead_s)
        else {
            return;
        };
        let Some(asset) = self.project.media.iter().find(|m| m.id == media_id) else {
            return;
        };

        let media_path = project_dir.join(&asset.relative_path);
        if !media_path.is_file() {
            return;
        }

        let bucket = (media_id, quantize_time_ms(source_s));
        if self.last_frame_bucket.as_ref() == Some(&bucket) && self.preview_frame_path.is_some() {
            return;
        }
        self.last_frame_bucket = Some(bucket.clone());

        let cache_dir = project_dir.join("cache/frames");
        cx.spawn(async move |this, cx| {
            let extracted = cx
                .background_executor()
                .spawn(async move { extract_frame_cached(&media_path, source_s, &cache_dir) })
                .await;

            if let Ok(frame_path) = extracted {
                let _ = this.update(cx, |studio, cx| {
                    if studio.last_frame_bucket.as_ref() == Some(&bucket) {
                        studio.preview_frame_path = Some(frame_path);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn toggle_word(&mut self, word_idx: usize, cx: &mut Context<Self>) {
        match toggle_word_deleted(&mut self.project, word_idx) {
            Ok(deleted) => {
                let word_text = self
                    .project
                    .words
                    .get(word_idx)
                    .map(|w| w.text.clone())
                    .unwrap_or_default();
                let verb = if deleted { "Cut" } else { "Restored" };
                self.persist_timeline_edit(format!("{verb} word \"{word_text}\""), cx);
            }
            Err(err) => {
                self.status_message = format!("Word edit error: {err}");
                cx.notify();
            }
        }
    }

    pub(super) fn trim_selected_cut_start(&mut self, delta_s: f64, cx: &mut Context<Self>) {
        let Some(cut) = self.selected_cut().cloned() else {
            return;
        };
        let new_start = cut.source_start_s + delta_s;
        match trim_cut(&mut self.project, &cut.id, new_start, cut.source_end_s) {
            Ok(()) => {
                self.persist_timeline_edit(
                    format!("Trimmed {} in by {:+.2}s", cut.id, delta_s),
                    cx,
                );
            }
            Err(err) => {
                self.status_message = format!("Trim error: {err}");
                cx.notify();
            }
        }
    }

    pub(super) fn trim_selected_cut_end(&mut self, delta_s: f64, cx: &mut Context<Self>) {
        let Some(cut) = self.selected_cut().cloned() else {
            return;
        };
        let new_end = cut.source_end_s + delta_s;
        match trim_cut(&mut self.project, &cut.id, cut.source_start_s, new_end) {
            Ok(()) => {
                self.persist_timeline_edit(
                    format!("Trimmed {} out by {:+.2}s", cut.id, delta_s),
                    cx,
                );
            }
            Err(err) => {
                self.status_message = format!("Trim error: {err}");
                cx.notify();
            }
        }
    }

    pub(super) fn split_selected_cut(&mut self, cx: &mut Context<Self>) {
        let Some(cut) = self.selected_cut().cloned() else {
            return;
        };
        let cut_start = cut.timeline_start_s;
        let cut_end = cut.timeline_start_s + cut.duration_s();

        // Split at playhead if it is strictly inside the selected cut; otherwise split at midpoint.
        let split_at = if self.playhead_s > cut_start + 0.06 && self.playhead_s < cut_end - 0.06 {
            self.playhead_s
        } else {
            cut_start + cut.duration_s() * 0.5
        };

        match split_cut(&mut self.project, &cut.id, split_at) {
            Ok(new_id) => {
                self.selected_cut_id = Some(new_id.clone());
                self.playhead_s = split_at;
                self.persist_timeline_edit(
                    format!("Split {} → {} at {:.2}s", cut.id, new_id, split_at),
                    cx,
                );
            }
            Err(err) => {
                self.status_message = format!("Split error: {err}");
                cx.notify();
            }
        }
    }

    pub(super) fn ripple_delete_selected_cut(&mut self, cx: &mut Context<Self>) {
        let Some(cut) = self.selected_cut().cloned() else {
            return;
        };
        match ripple_delete_cut(&mut self.project, &cut.id) {
            Ok(removed) => {
                self.selected_cut_id = self.project.cuts.first().map(|c| c.id.clone());
                self.persist_timeline_edit(format!("Ripple-deleted {}", removed.id), cx);
            }
            Err(err) => {
                self.status_message = format!("Delete error: {err}");
                cx.notify();
            }
        }
    }

    pub(super) fn trim_step_s() -> f64 {
        TRIM_STEP_S
    }

    fn persist_timeline_edit(&mut self, summary: String, cx: &mut Context<Self>) {
        let style = self.active_style().clone();
        recalculate_timeline(&mut self.project, style.caption.max_words_per_cue);

        let total = self.project.total_duration_s();
        if total > 0.0 {
            self.playhead_s = self.playhead_s.clamp(0.0, total);
        } else {
            self.playhead_s = 0.0;
            self.stop_playback_silent();
        }

        self.sync_selection_to_playhead();
        self.last_frame_bucket = None;

        let html = compile_hyperframes(&self.project, &style);
        if let Some(dir) = &self.project_dir {
            self.project.version += 1;
            let write_html = fs::write(dir.join("index.html"), html);
            let save_proj = self.project.save(dir);
            match (write_html, save_proj) {
                (Ok(()), Ok(())) => {
                    self.status_message = format!("{summary} · saved v{}", self.project.version);
                }
                (Err(err), _) => {
                    self.status_message = format!("{summary} (HTML write error: {err})");
                }
                (_, Err(err)) => {
                    self.status_message = format!("{summary} (save error: {err})");
                }
            }
        } else {
            self.project.version += 1;
            self.status_message = format!("{summary} · v{} (demo)", self.project.version);
        }

        if self.is_playing {
            self.start_audio_for_playhead();
        }
        self.refresh_preview_frame(cx);
        cx.notify();
    }
}
