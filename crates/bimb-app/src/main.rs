mod icons;
mod workspace;
use icons::icon;
use workspace::Page;
mod theme;

use bimb_core::{CaptionCue, CutSegment, Project, StyleSpec, compile_hyperframes};
use bimb_library::StyleLibrary;
use gpui::{
    App, Application, Bounds, Context, FontWeight, SharedString, TitlebarOptions, Window,
    WindowBounds, WindowOptions, div, point, prelude::*, px, rgb, size,
};
use std::fs;
use std::path::PathBuf;
use theme::Theme;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RightTab {
    Agent,
    Transcript,
}

struct BimbStudio {
    page: Page,
    style_return: Page,
    draft_style: String,
    footage: Option<PathBuf>,
    notice: String,
    importing: bool,
    project_dir: Option<PathBuf>,
    project: Project,
    library: StyleLibrary,
    status_message: String,
    sidebar_open: bool,
    timeline_expanded: bool,
    right_tab: RightTab,
    selected_agent: &'static str,
    selected_cue_idx: usize,
    is_playing: bool,
}

impl BimbStudio {
    fn new(project_dir: Option<PathBuf>) -> Self {
        let library = StyleLibrary::load_default();
        let mut studio = Self {
            page: Page::New,
            style_return: Page::New,
            draft_style: library
                .get("marker-pop")
                .unwrap_or(&library.list()[0])
                .id
                .clone(),
            footage: None,
            notice: String::new(),
            importing: false,
            project_dir: None,
            project: demo_project(),
            library,
            status_message: "Demo reel".into(),
            sidebar_open: true,
            timeline_expanded: true,
            right_tab: RightTab::Agent,
            selected_agent: "Claude Code",
            selected_cue_idx: 0,
            is_playing: false,
        };
        if let Some(dir) = project_dir {
            studio.open_project(dir);
        }
        studio
    }

    fn active_style(&self) -> &StyleSpec {
        self.library
            .get(&self.project.active_style_id)
            .unwrap_or_else(|_| &self.library.list()[0])
    }

    fn select_style(&mut self, style_id: String, cx: &mut Context<Self>) {
        self.project.active_style_id = style_id.clone();
        self.status_message = format!("Applied style #{style_id}");
        cx.notify();
    }

    fn cycle_agent(&mut self, cx: &mut Context<Self>) {
        self.selected_agent = match self.selected_agent {
            "Claude Code" => "Codex CLI",
            "Codex CLI" => "Gemini CLI",
            _ => "Claude Code",
        };
        cx.notify();
    }

    fn build_composition(&mut self, cx: &mut Context<Self>) {
        let style = self.active_style().clone();
        let html = compile_hyperframes(&self.project, &style);
        if let Some(dir) = &self.project_dir {
            match fs::write(dir.join("index.html"), html) {
                Ok(()) => {
                    self.project.version += 1;
                    let _ = self.project.save(dir);
                    let _ = self
                        .project
                        .snapshot_version(dir, format!("Built with {}", style.display_name));
                    self.status_message = format!(
                        "Built v{} ({}) → index.html",
                        self.project.version, style.display_name
                    );
                }
                Err(err) => {
                    self.status_message = format!("Build error: {err}");
                }
            }
        } else {
            self.project.version += 1;
            self.status_message = format!(
                "Compiled v{} ({}) · {} bytes HyperFrames HTML",
                self.project.version,
                style.display_name,
                html.len()
            );
        }
        cx.notify();
    }

    fn render_top_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.active_style();
        div()
            .h(px(46.0)).flex_none().window_control_area(gpui::WindowControlArea::Drag)
            .w_full()
            .px(px(16.0))
            .bg(Theme::bg_canvas())
            .border_b_1()
            .border_color(Theme::border())
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        icon("folder",16.),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Theme::text_primary())
                            .max_w(px(180.)).truncate().child(self.project.name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(Theme::text_muted())
                            .child("/"),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(999.0))
                            .bg(Theme::bg_pill())
                            .border_1()
                            .border_color(Theme::border())
                            .text_xs()
                            .text_color(Theme::text_secondary())
                            .child(format!("v{} · {}", self.project.version, style.display_name)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("build-html-btn")
                            .px(px(11.0))
                            .py(px(5.0))
                            .rounded(px(8.0))
                            .bg(Theme::bg_card())
                            .hover(|s| s.bg(Theme::bg_card_hover()))
                            .border_1()
                            .border_color(Theme::border())
                            .cursor_pointer()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Theme::text_primary())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.build_composition(cx);
                            }))
                            .child("Build HTML"),
                    )
                    .child(
                        div()
                            .id("export-mp4-btn")
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded(px(8.0))
                            .bg(Theme::text_primary())
                            .hover(|s| s.bg(rgb(0x474549)))
                            .cursor_pointer()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::bg_sidebar())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.status_message =
                                    "Run `bimb export <dir> -o reel.mp4` for full HyperFrames render"
                                        .to_string();
                                cx.notify();
                            }))
                            .child("Export 9:16"),
                    ),
            )
    }

    fn render_stage(&self, height: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.active_style().clone();
        let total_dur = self.project.total_duration_s();
        let active_cue = self.project.captions.get(self.selected_cue_idx);
        let caption_text = active_cue
            .map(|c| {
                c.words
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_else(|| "No captions".to_string());
        let caption_display = if style.caption.uppercase {
            caption_text.to_uppercase()
        } else {
            caption_text
        };

        let highlight_bg = Theme::parse_hex(&style.caption.highlight_bg, 0x212125);
        let active_fg = Theme::parse_hex(&style.caption.active_text_color, 0x111114);
        let current_time = active_cue.map(|c| c.start_s).unwrap_or(0.0);

        div()
            .flex_1()
            .h_full()
            .bg(Theme::bg_stage_well())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.0))
            .p(px(16.0))
            // 9:16 Phone Canvas
            .child(
                div()
                    .w(px(height * 9. / 16.))
                    .h(px(height))
                    .rounded(px(22.0))
                    .bg(rgb(0x16181f))
                    .border_1()
                    .border_color(Theme::border_strong())
                    .relative()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .when_some(
                        self.project_dir
                            .as_ref()
                            .map(|dir| dir.join("cache/preview.png"))
                            .filter(|p| p.is_file()),
                        |el, path| {
                            el.child(
                                gpui::img(path)
                                    .absolute()
                                    .inset_0()
                                    .size_full()
                                    .object_fit(gpui::ObjectFit::Cover),
                            )
                        },
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(12.))
                            .left(px(12.))
                            .text_xs()
                            .text_color(rgb(0xffffff))
                            .bg(gpui::rgba(0x11111488))
                            .rounded_md()
                            .px_2()
                            .py_1()
                            .child("9:16  ·  Preview"),
                    )
                    // Safe-zone Kinetic Caption Preview
                    .child(
                        div()
                            .relative()
                            .mx(px(12.))
                            .mb(px(44.0))
                            .px(px(12.0))
                            .py(px(7.0))
                            .rounded(px(10.0))
                            .bg(highlight_bg)
                            .text_color(active_fg)
                            .font_weight(FontWeight::BOLD)
                            .text_center()
                            .child(caption_display),
                    ),
            )
            // Floating Transport Pill (minimal control bar)
            .child(
                div()
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(999.0))
                    .bg(Theme::bg_card())
                    .border_1()
                    .border_color(Theme::border())
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .id("play-toggle")
                            .cursor_pointer()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.is_playing = !this.is_playing;
                                cx.notify();
                            }))
                            .child(if self.is_playing {
                                "❚❚  Pause"
                            } else {
                                "▶  Play"
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(Theme::text_muted())
                            .child(format!("{current_time:05.2}s / {total_dur:05.2}s")),
                    ),
            )
    }

    fn render_right_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.active_style().clone();
        let is_agent = self.right_tab == RightTab::Agent;

        let mut transcript_chips = Vec::new();
        for (cue_idx, cue) in self.project.captions.iter().enumerate() {
            let active = cue_idx == self.selected_cue_idx;
            for (w_idx, w) in cue.words.iter().enumerate() {
                transcript_chips.push(
                    div()
                        .id(SharedString::from(format!("word-{cue_idx}-{w_idx}")))
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .bg(if active {
                            Theme::accent_soft()
                        } else {
                            Theme::bg_card()
                        })
                        .border_1()
                        .border_color(if active {
                            Theme::accent()
                        } else {
                            Theme::border()
                        })
                        .text_sm()
                        .text_color(Theme::text_primary())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selected_cue_idx = cue_idx;
                            cx.notify();
                        }))
                        .child(w.text.clone()),
                );
            }
        }

        div()
            .w(px(350.0)).flex_none()
            .h_full()
            .bg(Theme::bg_canvas())
            .border_l_1()
            .border_color(Theme::border())
            .flex()
            .flex_col()
            .justify_between()
            // Top segmented tab bar (Agent | Transcript)
            .child(
                div()
                    .px(px(14.0))
                    .py(px(10.0))
                    .border_b_1()
                    .border_color(Theme::border())
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .p(px(3.0))
                            .rounded(px(9.0))
                            .bg(Theme::bg_sidebar())
                            .border_1()
                            .border_color(Theme::border())
                            .flex()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id("tab-agent")
                                    .px(px(10.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .bg(if is_agent {
                                        Theme::bg_card()
                                    } else {
                                        Theme::bg_sidebar()
                                    })
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if is_agent {
                                        Theme::text_primary()
                                    } else {
                                        Theme::text_secondary()
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.right_tab = RightTab::Agent;
                                        cx.notify();
                                    }))
                                    .child("Agent"),
                            )
                            .child(
                                div()
                                    .id("tab-transcript")
                                    .px(px(10.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .bg(if !is_agent {
                                        Theme::bg_card()
                                    } else {
                                        Theme::bg_sidebar()
                                    })
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if !is_agent {
                                        Theme::text_primary()
                                    } else {
                                        Theme::text_secondary()
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.right_tab = RightTab::Transcript;
                                        cx.notify();
                                    }))
                                    .child("Transcript"),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(Theme::text_muted())
                            .child("Local"),
                    ),
            )
            // Middle scrollable content area (clean borderless prose + step pills)
            .child(
                div()
                    .id("details").flex_1().min_h_0().overflow_y_scroll()
                    .p(px(16.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .when(is_agent, |pane| {
                        pane
                            // Step status checklist (style)
                            .child(
                                div()
                                    .p(px(12.0))
                                    .rounded(px(12.0))
                                    .bg(Theme::bg_card())
                                    .border_1()
                                    .border_color(Theme::border())
                                    .flex()
                                    .flex_col()
                                    .gap(px(7.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_secondary())
                                            .child("REEL PIPELINE"),
                                    )
                                    .child(step_row(
                                        true,
                                        format!(
                                            "Auto-cut silences → {} segments ({:.2}s)",
                                            self.project.cuts.len(),
                                            self.project.total_duration_s()
                                        ),
                                    ))
                                    .child(step_row(
                                        true,
                                        format!(
                                            "Synced {} kinetic caption cues ({})",
                                            self.project.captions.len(),
                                            style.display_name
                                        ),
                                    ))
                                    .child(step_row(
                                        false,
                                        "Build HTML to save a new version"
                                            .to_string(),
                                    )),
                            )
                            // Assistant prose
                            .child(
                                div()
                                    .px(px(2.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(Theme::text_primary())
                                            .child(self.status_message.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(Theme::text_secondary())
                                            .child("Choose Styles to change the look, or click a caption on the timeline to preview it."),
                                    ),
                            )
                    })
                    .when(!is_agent, |pane| {
                        pane.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(6.0))
                                .children(transcript_chips),
                        )
                    }),
            )
            // Bottom Floating Composer Card
            .child(
                div().p(px(14.0)).child(
                    div()
                        .p(px(12.0))
                        .rounded(px(16.0))
                        .bg(Theme::bg_card())
                        .border_1()
                        .border_color(Theme::border_strong())
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_sm()
                                .text_color(Theme::text_muted())
                                .child("Build the current composition"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .id("agent-switcher")
                                                .px(px(9.0))
                                                .py(px(4.0))
                                                .rounded(px(999.0))
                                                .bg(Theme::bg_pill())
                                                .hover(|s| s.bg(Theme::bg_card_hover()))
                                                .border_1()
                                                .border_color(Theme::border())
                                                .cursor_pointer()
                                                .text_xs()
                                                .text_color(Theme::text_secondary())
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cycle_agent(cx);
                                                }))
                                                .child(format!("{} ▾", self.selected_agent)),
                                        )
                                        .child(
                                            div()
                                                .px(px(8.0))
                                                .py(px(4.0))
                                                .rounded(px(999.0))
                                                .bg(Theme::bg_pill())
                                                .text_xs()
                                                .text_color(Theme::text_secondary())
                                                .child(style.display_name),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("build-composition")
                                        .w(px(28.0))
                                        .h(px(28.0))
                                        .rounded(px(999.0))
                                        .bg(Theme::text_primary())
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(Theme::bg_sidebar())
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.build_composition(cx);
                                        }))
                                        .child("↑"),
                                ),
                        ),
                ),
            )
    }

    fn render_timeline(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let total_dur = self.project.total_duration_s();
        let height = if self.timeline_expanded { 132.0 } else { 34.0 };

        div()
            .h(px(height))
            .w_full()
            .bg(Theme::bg_sidebar())
            .border_t_1()
            .border_color(Theme::border())
            .px(px(14.0))
            .py(px(8.0))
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
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_secondary())
                                    .child("TIMELINE"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(Theme::text_muted())
                                    .child(format!(
                                        "{:.2}s · {} cuts · {} captions",
                                        total_dur,
                                        self.project.cuts.len(),
                                        self.project.captions.len()
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .id("toggle-timeline")
                            .cursor_pointer()
                            .text_xs()
                            .text_color(Theme::text_muted())
                            .hover(|s| s.text_color(Theme::text_primary()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.timeline_expanded = !this.timeline_expanded;
                                cx.notify();
                            }))
                            .child(if self.timeline_expanded {
                                "Hide ▾"
                            } else {
                                "Show ▴"
                            }),
                    ),
            )
            .when(self.timeline_expanded, |dock| {
                dock
                    // Track 1: Captions
                    .child(
                        div()
                            .id("captions-track")
                            .overflow_x_scroll()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .w(px(64.0))
                                    .flex_none()
                                    .text_xs()
                                    .text_color(Theme::text_muted())
                                    .child("Captions"),
                            )
                            .children(self.project.captions.iter().enumerate().map(
                                |(idx, cue)| {
                                    let selected = idx == self.selected_cue_idx;
                                    div()
                                        .id(SharedString::from(format!("tl-cue-{idx}")))
                                        .flex_none()
                                        .whitespace_nowrap()
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(7.0))
                                        .cursor_pointer()
                                        .bg(if selected {
                                            Theme::accent_soft()
                                        } else {
                                            Theme::clip_caption()
                                        })
                                        .border_1()
                                        .border_color(if selected {
                                            Theme::accent()
                                        } else {
                                            Theme::clip_caption_border()
                                        })
                                        .text_xs()
                                        .text_color(Theme::text_primary())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.selected_cue_idx = idx;
                                            cx.notify();
                                        }))
                                        .child(format!(
                                            "{:.1}s  {}",
                                            cue.start_s,
                                            cue.words
                                                .iter()
                                                .map(|w| w.text.as_str())
                                                .collect::<Vec<_>>()
                                                .join(" ")
                                        ))
                                },
                            )),
                    )
                    // Track 0: A-Roll Video Cuts
                    .child(
                        div()
                            .id("cuts-track")
                            .overflow_x_scroll()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .w(px(64.0))
                                    .flex_none()
                                    .text_xs()
                                    .text_color(Theme::text_muted())
                                    .child("A-Roll"),
                            )
                            .children(self.project.cuts.iter().map(|cut| {
                                div()
                                    .flex_none()
                                    .whitespace_nowrap()
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .rounded(px(7.0))
                                    .bg(Theme::clip_video())
                                    .border_1()
                                    .border_color(Theme::clip_video_border())
                                    .text_xs()
                                    .text_color(Theme::text_primary())
                                    .child(format!("{}  ·  {:.2}s", cut.id, cut.duration_s()))
                            })),
                    )
            })
    }
}

fn step_row(done: bool, label: String) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .w(px(16.0))
                .h(px(16.0))
                .rounded(px(999.0))
                .bg(if done {
                    Theme::success_soft()
                } else {
                    Theme::bg_pill()
                })
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(if done {
                    Theme::success()
                } else {
                    Theme::text_muted()
                })
                .child(if done { "✓" } else { "○" }),
        )
        .child(
            div()
                .text_xs()
                .text_color(if done {
                    Theme::text_primary()
                } else {
                    Theme::text_secondary()
                })
                .child(label),
        )
}

impl Render for BimbStudio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.workspace(window, cx)
    }
}

fn demo_project() -> Project {
    let mut project = Project::new("launch-reel", "marker-pop");
    project.cuts = vec![
        CutSegment {
            id: "cut-1".into(),
            media_id: "m1".into(),
            source_start_s: 0.4,
            source_end_s: 2.6,
            timeline_start_s: 0.0,
        },
        CutSegment {
            id: "cut-2".into(),
            media_id: "m1".into(),
            source_start_s: 3.3,
            source_end_s: 5.8,
            timeline_start_s: 2.2,
        },
    ];
    project.captions = vec![
        CaptionCue {
            id: "cue-1".into(),
            start_s: 0.1,
            end_s: 2.0,
            words: vec![
                bimb_core::CueWord {
                    text: "Edit".into(),
                    start_s: 0.1,
                    end_s: 0.5,
                },
                bimb_core::CueWord {
                    text: "reels".into(),
                    start_s: 0.55,
                    end_s: 1.0,
                },
                bimb_core::CueWord {
                    text: "at".into(),
                    start_s: 1.05,
                    end_s: 1.3,
                },
                bimb_core::CueWord {
                    text: "120fps.".into(),
                    start_s: 1.35,
                    end_s: 2.0,
                },
            ],
        },
        CaptionCue {
            id: "cue-2".into(),
            start_s: 2.25,
            end_s: 4.5,
            words: vec![
                bimb_core::CueWord {
                    text: "Built".into(),
                    start_s: 2.25,
                    end_s: 2.8,
                },
                bimb_core::CueWord {
                    text: "with".into(),
                    start_s: 2.85,
                    end_s: 3.1,
                },
                bimb_core::CueWord {
                    text: "Bimb".into(),
                    start_s: 3.15,
                    end_s: 3.8,
                },
                bimb_core::CueWord {
                    text: "Studio".into(),
                    start_s: 3.85,
                    end_s: 4.5,
                },
            ],
        },
    ];
    project
}

fn main() {
    let project_dir = std::env::args().nth(1).map(PathBuf::from);
    Application::new()
        .with_assets(icons::Icons)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1320.0), px(820.0)), cx);
            let dir = project_dir.clone();
            cx.open_window(
                WindowOptions {
                    window_min_size: Some(size(px(940.), px(640.))),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: None,
                        appears_transparent: true,
                        traffic_light_position: Some(point(px(14.0), px(14.0))),
                    }),
                    ..Default::default()
                },
                |_, cx| cx.new(|_| BimbStudio::new(dir)),
            )
            .expect("failed to open Bimb Studio window");
            cx.activate(true);
        });
}
