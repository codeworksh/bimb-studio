use crate::theme::Theme;
use bimb_core::{Annotation, clamp_bbox, format_timestamp};
use gpui::{FontWeight, IntoElement, div, prelude::*, px, relative, rgb, rgba};

/// Time window (seconds) around a point spatial annotation's timestamp during which its
/// bounding box remains visible on the 9:16 preview stage.
pub const STAGE_ANNOTATION_WINDOW_S: f64 = 0.5;

fn spatial_fill() -> gpui::Rgba {
    rgba(0x4f46e524)
}

fn spatial_border() -> gpui::Rgba {
    rgb(0x4f46e5)
}

fn spatial_badge_bg() -> gpui::Rgba {
    rgba(0x4f46e51c)
}

fn range_fill() -> gpui::Rgba {
    rgba(0xd9770626)
}

fn range_border() -> gpui::Rgba {
    rgb(0xd97706)
}

fn range_badge_bg() -> gpui::Rgba {
    rgba(0xd977061c)
}

fn is_active_at(ann: &Annotation, current_time_s: f64) -> bool {
    if ann.resolved {
        return false;
    }
    match ann.end_s {
        Some(end_s) => {
            let start = ann.timestamp_s.min(end_s);
            let end = ann.timestamp_s.max(end_s);
            current_time_s >= start && current_time_s <= end
        }
        None => (current_time_s - ann.timestamp_s).abs() <= STAGE_ANNOTATION_WINDOW_S,
    }
}

/// Renders VBASE-style translucent bounding boxes and numbered pins directly on top of the
/// 9:16 GPUI preview stage for open spatial annotations active near `current_time_s`.
pub fn render_stage_annotations(
    annotations: &[Annotation],
    current_time_s: f64,
    stage_width: f32,
    stage_height: f32,
) -> impl IntoElement {
    let w_stage = stage_width.max(0.0);
    let h_stage = stage_height.max(0.0);

    let active_boxes: Vec<_> = annotations
        .iter()
        .filter(|a| !a.resolved)
        .enumerate()
        .filter_map(|(open_idx, ann)| {
            if !is_active_at(ann, current_time_s) {
                return None;
            }
            let bbox = clamp_bbox(ann.bbox?);
            let left = (bbox.x * w_stage).clamp(0.0, w_stage);
            let top = (bbox.y * h_stage).clamp(0.0, h_stage);
            let width = (bbox.w * w_stage).clamp(16.0_f32.min(w_stage), (w_stage - left).max(0.0));
            let height =
                (bbox.h * h_stage).clamp(16.0_f32.min(h_stage), (h_stage - top).max(0.0));
            let number = open_idx + 1;

            Some(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(width))
                    .h(px(height))
                    .rounded(px(6.0))
                    .bg(spatial_fill())
                    .border_2()
                    .border_color(spatial_border())
                    .child(
                        div()
                            .absolute()
                            .top(px(-10.0))
                            .left(px(-10.0))
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded(px(999.0))
                            .bg(spatial_border())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xffffff))
                            .child(format!("{number}")),
                    ),
            )
        })
        .collect();

    div()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .w(px(w_stage))
        .h(px(h_stage))
        .children(active_boxes)
}

/// Renders Chop-style amber (range) and indigo (spatial) annotation pills along the timeline.
pub fn render_timeline_range_markers(
    annotations: &[Annotation],
    total_duration_s: f64,
) -> impl IntoElement {
    let duration = total_duration_s.max(0.001);
    let open: Vec<(usize, &Annotation)> = annotations
        .iter()
        .filter(|a| !a.resolved)
        .enumerate()
        .collect();

    let markers: Vec<_> = open
        .into_iter()
        .map(|(idx, ann)| {
            let number = idx + 1;
            let is_range = ann.end_s.is_some();
            let start_frac = ((ann.timestamp_s / duration) as f32).clamp(0.0, 1.0);
            let end_s = ann.end_s.unwrap_or(ann.timestamp_s);
            let end_frac = ((end_s / duration) as f32).clamp(start_frac, 1.0);
            let span_frac = (end_frac - start_frac).max(0.04).min(1.0 - start_frac);

            let (fill, border) = if is_range {
                (range_fill(), range_border())
            } else {
                (spatial_fill(), spatial_border())
            };

            div()
                .absolute()
                .left(relative(start_frac))
                .w(relative(span_frac))
                .min_w(px(22.0))
                .h(px(20.0))
                .top(px(2.0))
                .px(px(6.0))
                .rounded(px(999.0))
                .bg(fill)
                .border_1()
                .border_color(border)
                .flex()
                .items_center()
                .overflow_hidden()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(border)
                .child(format!("#{number}"))
        })
        .collect();

    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .w_full()
        .child(
            div()
                .w(px(64.0))
                .flex_none()
                .text_xs()
                .text_color(Theme::text_muted())
                .child("Notes"),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .h(px(24.0))
                .rounded(px(6.0))
                .bg(Theme::bg_pill())
                .border_1()
                .border_color(Theme::border())
                .children(markers),
        )
}

/// Renders the right-pane queued notes card with timestamp badges (`[0:04.2]`),
/// spatial/range indicators, and a count badge ready for batch-sending.
pub fn render_annotation_queue_card(annotations: &[Annotation]) -> impl IntoElement {
    let open: Vec<&Annotation> = annotations.iter().filter(|a| !a.resolved).collect();
    let open_count = open.len();

    let rows: Vec<_> = open
        .into_iter()
        .enumerate()
        .map(|(idx, ann)| {
            let number = idx + 1;
            let time_label = match ann.end_s {
                Some(end_s) => format!(
                    "[{}–{}]",
                    format_timestamp(ann.timestamp_s),
                    format_timestamp(end_s)
                ),
                None => format!("[{}]", format_timestamp(ann.timestamp_s)),
            };

            let (kind_label, kind_bg, kind_fg) = if ann.bbox.is_some() {
                ("Box", spatial_badge_bg(), spatial_border())
            } else if ann.end_s.is_some() {
                ("Range", range_badge_bg(), range_border())
            } else {
                ("Pin", Theme::bg_pill(), Theme::text_secondary())
            };

            let coords_line = ann.bbox.map(|raw| {
                let b = clamp_bbox(raw);
                format!("[{:.2}, {:.2}, {:.2}, {:.2}]", b.x, b.y, b.w, b.h)
            });

            div()
                .p(px(8.0))
                .rounded(px(8.0))
                .bg(Theme::bg_canvas())
                .border_1()
                .border_color(Theme::border())
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .w(px(18.0))
                                        .h(px(18.0))
                                        .rounded(px(999.0))
                                        .bg(kind_fg)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0xffffff))
                                        .child(format!("{number}")),
                                )
                                .child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded(px(5.0))
                                        .bg(Theme::bg_pill())
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::text_primary())
                                        .child(time_label),
                                ),
                        )
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(999.0))
                                .bg(kind_bg)
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(kind_fg)
                                .child(kind_label),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(Theme::text_primary())
                        .child(ann.note.clone()),
                )
                .when_some(coords_line, |card, coords| {
                    card.child(
                        div()
                            .text_xs()
                            .text_color(Theme::text_muted())
                            .child(coords),
                    )
                })
        })
        .collect();

    let count_label = if open_count == 1 {
        "1 queued".to_string()
    } else {
        format!("{open_count} queued")
    };

    div()
        .p(px(12.0))
        .rounded(px(12.0))
        .bg(Theme::bg_card())
        .border_1()
        .border_color(Theme::border())
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_secondary())
                        .child("REVIEW NOTES"),
                )
                .child(
                    div()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(999.0))
                        .bg(if open_count > 0 {
                            spatial_badge_bg()
                        } else {
                            Theme::bg_pill()
                        })
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if open_count > 0 {
                            spatial_border()
                        } else {
                            Theme::text_muted()
                        })
                        .child(count_label),
                ),
        )
        .when(open_count == 0, |card| {
            card.child(
                div()
                    .text_xs()
                    .text_color(Theme::text_muted())
                    .child("No open notes — mark a frame region or timeline range to queue edits."),
            )
        })
        .children(rows)
}
