use bimb_core::{CaptionCue, CutSegment, Project, StyleSpec, compile_hyperframes};
use bimb_library::StyleLibrary;
use gpui::{
    App, Application, Bounds, Context, SharedString, Window, WindowBounds, WindowOptions,
    prelude::*, px, rgb, size,
};
use std::fs;
use std::path::PathBuf;

struct BimbStudio {
    project_dir: Option<PathBuf>,
    project: Project,
    library: StyleLibrary,
    status_message: String,
    timeline_expanded: bool,
}

impl BimbStudio {
    fn new(project_dir: Option<PathBuf>) -> Self {
        let library = StyleLibrary::load_default();
        let (project, status_message) = match &project_dir {
            Some(dir) => match Project::load(dir) {
                Ok(p) => (
                    p,
                    format!("Loaded project from {}", dir.display()),
                ),
                Err(err) => (
                    demo_project(),
                    format!("Demo mode (failed to load {}: {err})", dir.display()),
                ),
            },
            None => (
                demo_project(),
                "Demo project loaded — pass a project directory to open a local reel".to_string(),
            ),
        };

        Self {
            project_dir,
            project,
            library,
            status_message,
            timeline_expanded: true,
        }
    }

    fn active_style(&self) -> &StyleSpec {
        self.library
            .get(&self.project.active_style_id)
            .unwrap_or_else(|_| &self.library.list()[0])
    }

    fn select_style(&mut self, style_id: String, cx: &mut Context<Self>) {
        self.project.active_style_id = style_id.clone();
        self.status_message = format!("Switched active style to #{style_id}");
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
                        "Compiled v{} ({}) -> {}/index.html",
                        self.project.version,
                        style.display_name,
                        dir.display()
                    );
                }
                Err(err) => {
                    self.status_message = format!("Build error: {err}");
                }
            }
        } else {
            self.project.version += 1;
            self.status_message = format!(
                "Compiled v{} in memory ({} bytes HTML)",
                self.project.version,
                html.len()
            );
        }
        cx.notify();
    }

    fn toggle_timeline(&mut self, cx: &mut Context<Self>) {
        self.timeline_expanded = !self.timeline_expanded;
        cx.notify();
    }
}

impl Render for BimbStudio {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.active_style().clone();
        let styles: Vec<StyleSpec> = self.library.list().to_vec();
        let total_dur = self.project.total_duration_s();
        let active_caption = self
            .project
            .captions
            .first()
            .map(|c| {
                c.words
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_else(|| "DROP FOOTAGE TO BEGIN".to_string());

        let caption_display = if style.caption.uppercase {
            active_caption.to_uppercase()
        } else {
            active_caption
        };

        // Top Bar
        let top_bar = gpui::div()
            .h(px(48.0))
            .w_full()
            .bg(rgb(0x141418))
            .border_b_1()
            .border_color(rgb(0x27272a))
            .px(px(16.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        gpui::div()
                            .text_color(rgb(0xf4f4f5))
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("BIMB STUDIO"),
                    )
                    .child(
                        gpui::div()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .bg(rgb(0x27272a))
                            .text_color(rgb(0xa1a1aa))
                            .text_sm()
                            .child(format!("{} · v{}", self.project.name, self.project.version)),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .children(styles.into_iter().map(|s| {
                        let is_active = s.id == self.project.active_style_id;
                        let id_clone = s.id.clone();
                        gpui::div()
                            .id(SharedString::from(format!("style-{}", s.id)))
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(999.0))
                            .cursor_pointer()
                            .bg(if is_active { rgb(0xfacc15) } else { rgb(0x27272a) })
                            .text_color(if is_active { rgb(0x09090b) } else { rgb(0xd4d4d8) })
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_style(id_clone.clone(), cx);
                            }))
                            .child(s.display_name)
                    }))
                    .child(
                        gpui::div()
                            .id("build-btn")
                            .ml(px(8.0))
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded(px(8.0))
                            .cursor_pointer()
                            .bg(rgb(0xf4f4f5))
                            .text_color(rgb(0x09090b))
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.build_composition(cx);
                            }))
                            .child("Build HTML"),
                    ),
            );

        // Left Panel: Media & Transcript
        let left_panel = gpui::div()
            .w(px(280.0))
            .h_full()
            .bg(rgb(0x111114))
            .border_r_1()
            .border_color(rgb(0x27272a))
            .p(px(14.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                gpui::div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(0x71717a))
                    .child("TRANSCRIPT & MEDIA"),
            )
            .child(
                gpui::div()
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(rgb(0x18181b))
                    .border_1()
                    .border_color(rgb(0x27272a))
                    .text_sm()
                    .text_color(rgb(0xd4d4d8))
                    .child(format!(
                        "{} clip(s) · {} cuts · {:.2}s",
                        self.project.media.len(),
                        self.project.cuts.len(),
                        total_dur
                    )),
            )
            .child(
                gpui::div()
                    .flex_1()
                    .flex()
                    .flex_wrap()
                    .content_start()
                    .gap(px(6.0))
                    .children(self.project.captions.iter().flat_map(|cue| {
                        cue.words.iter().map(|w| {
                            gpui::div()
                                .px(px(6.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .bg(rgb(0x1f1f24))
                                .text_sm()
                                .text_color(rgb(0xe4e4e7))
                                .child(w.text.clone())
                        })
                    })),
            );

        // Center Stage: 9:16 Preview Canvas (Option A GPU Stage)
        let center_stage = gpui::div()
            .flex_1()
            .h_full()
            .bg(rgb(0x09090b))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.0))
            .child(
                gpui::div()
                    .w(px(270.0))
                    .h(px(480.0))
                    .rounded(px(18.0))
                    .bg(rgb(0x18181b))
                    .border_1()
                    .border_color(rgb(0x3f3f46))
                    .relative()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .p(px(16.0))
                    .child(
                        gpui::div()
                            .flex()
                            .justify_between()
                            .text_xs()
                            .text_color(rgb(0x71717a))
                            .child("9:16 STAGE · 1080×1920")
                            .child(style.display_name.clone()),
                    )
                    .child(
                        gpui::div()
                            .mb(px(48.0))
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .bg(rgb(0xfacc15))
                            .text_color(rgb(0x09090b))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_center()
                            .child(caption_display),
                    ),
            )
            .child(
                gpui::div()
                    .text_xs()
                    .text_color(rgb(0x71717a))
                    .child(self.status_message.clone()),
            );

        // Right Panel: BYO Agent & Frame Notes Dock
        let right_panel = gpui::div()
            .w(px(300.0))
            .h_full()
            .bg(rgb(0x111114))
            .border_l_1()
            .border_color(rgb(0x27272a))
            .p(px(14.0))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        gpui::div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(0x71717a))
                            .child("AGENT & FRAME NOTES (PHASE 2)"),
                    )
                    .child(
                        gpui::div()
                            .p(px(10.0))
                            .rounded(px(8.0))
                            .bg(rgb(0x18181b))
                            .border_1()
                            .border_color(rgb(0x27272a))
                            .text_sm()
                            .text_color(rgb(0xa1a1aa))
                            .child("Connect Claude Code, Codex CLI, or Gemini CLI to edit index.html with spatial frame notes and #Styles."),
                    ),
            )
            .child(
                gpui::div()
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(rgb(0x18181b))
                    .border_1()
                    .border_color(rgb(0x27272a))
                    .text_xs()
                    .text_color(rgb(0x71717a))
                    .child("Active engine: HyperFrames + Option A GPU Stage"),
            );

        // Bottom Timeline Dock
        let timeline_height = if self.timeline_expanded { 148.0 } else { 34.0 };
        let bottom_timeline = gpui::div()
            .h(px(timeline_height))
            .w_full()
            .bg(rgb(0x141418))
            .border_t_1()
            .border_color(rgb(0x27272a))
            .px(px(14.0))
            .py(px(8.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        gpui::div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(0xa1a1aa))
                            .child(format!(
                                "TIMELINE · {:.2}s · {} CUTS · {} CAPTIONS",
                                total_dur,
                                self.project.cuts.len(),
                                self.project.captions.len()
                            )),
                    )
                    .child(
                        gpui::div()
                            .id("toggle-timeline")
                            .cursor_pointer()
                            .text_xs()
                            .text_color(rgb(0x71717a))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_timeline(cx);
                            }))
                            .child(if self.timeline_expanded {
                                "Collapse ▾"
                            } else {
                                "Expand ▴"
                            }),
                    ),
            )
            .when(self.timeline_expanded, |this| {
                this.child(
                    gpui::div()
                        .flex()
                        .gap(px(6.0))
                        .children(self.project.captions.iter().map(|cue| {
                            gpui::div()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(rgb(0x3f3f46))
                                .text_xs()
                                .text_color(rgb(0xfef08a))
                                .child(format!(
                                    "{:.1}s {}",
                                    cue.start_s,
                                    cue.words
                                        .iter()
                                        .map(|w| w.text.as_str())
                                        .collect::<Vec<_>>()
                                        .join(" ")
                                ))
                        })),
                )
                .child(
                    gpui::div()
                        .flex()
                        .gap(px(6.0))
                        .children(self.project.cuts.iter().map(|cut| {
                            gpui::div()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(6.0))
                                .bg(rgb(0x1d4ed8))
                                .text_xs()
                                .text_color(rgb(0xffffff))
                                .child(format!("{} ({:.2}s)", cut.id, cut.duration_s()))
                        })),
                )
            });

        gpui::div()
            .size_full()
            .bg(rgb(0x09090b))
            .text_color(rgb(0xf4f4f5))
            .flex()
            .flex_col()
            .child(top_bar)
            .child(
                gpui::div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .child(left_panel)
                    .child(center_stage)
                    .child(right_panel),
            )
            .child(bottom_timeline)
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
                    text: "Powered".into(),
                    start_s: 2.25,
                    end_s: 2.8,
                },
                bimb_core::CueWord {
                    text: "by".into(),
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
    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1240.0), px(780.0)), cx);
        let dir = project_dir.clone();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(|_| BimbStudio::new(dir)),
        )
        .expect("failed to open Bimb Studio window");
    });
}
