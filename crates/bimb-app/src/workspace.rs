use super::*;
use gpui::{Div, ExternalPaths, PathPromptOptions, WindowControlArea};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    New,
    Library,
    Styles,
    Editor,
}

fn row() -> Div {
    div().flex().items_center().gap(px(9.))
}
fn style_name(style: &StyleSpec) -> String {
    style.display_name.trim_start_matches('#').replace('-', " ")
}

impl BimbStudio {
    fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.importing {
            return;
        }
        if self.page == Page::Editor && page != Page::Editor {
            self.stop_playback_silent();
        }
        if page == Page::Styles && self.page != Page::Styles {
            self.style_return = self.page
        }
        self.page = page;
        self.notice.clear();
        cx.notify();
    }

    pub(super) fn open_project(&mut self, dir: PathBuf) {
        match Project::load(&dir) {
            Ok(project) => self.enter_editor(project, dir),
            Err(e) => self.notice = format!("Couldn’t open project. {e}"),
        }
    }

    fn enter_editor(&mut self, project: Project, dir: PathBuf) {
        self.stop_playback_silent();
        self.status_message = format!("Opened {}", project.name);
        self.selected_cut_id = project.cuts.first().map(|c| c.id.clone());
        self.project = project;
        self.project_dir = Some(dir);
        self.page = Page::Editor;
        self.selected_cue_idx = 0;
        self.playhead_s = 0.0;
        self.preview_frame_path = None;
        self.last_frame_bucket = None;
        self.right_tab = RightTab::Agent;
        self.notice.clear();
    }

    fn choose(&mut self, folder: bool, cx: &mut Context<Self>) {
        if self.importing {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: Some(if folder { "Open project" } else { "Add video" }.into()),
        });
        cx.spawn(async move |this, cx| {
            let result = picker.await;
            let _ = this.update(cx, |studio, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            if folder {
                                studio.open_project(path)
                            } else {
                                studio.attach(path)
                            }
                        }
                    }
                    Ok(Ok(None)) => return,
                    _ => studio.notice = "Couldn’t open the file picker.".into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn attach(&mut self, path: PathBuf) {
        if path.is_file() {
            self.footage = Some(path);
            self.notice.clear();
        } else {
            self.notice = "Choose a single video file.".into()
        }
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        if self.importing {
            return;
        }
        let Some(input) = self.footage.clone() else {
            return;
        };
        let Ok(style) = self.library.get(&self.draft_style).cloned() else {
            return;
        };
        let name = format!(
            "{} Reel",
            input.file_stem().unwrap_or_default().to_string_lossy()
        );
        let picker = cx.prompt_for_new_path(
            input.parent().unwrap_or(std::path::Path::new(".")),
            Some(&name),
        );
        self.importing = true;
        self.notice = "Choose a name and location for your project folder.".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let choice = picker.await;
            let result = match choice {
                Ok(Ok(Some(dir))) => {
                    let _ = this.update(cx, |studio, cx| {
                        studio.notice = "Importing footage and preparing cuts…".into();
                        cx.notify();
                    });
                    cx.background_executor()
                        .spawn(async move {
                            use anyhow::Context as _;
                            fs::create_dir(&dir).context("Choose a new, unused folder name")?;
                            let project = bimb_media::ingest(&dir, &input, &style, None, false)?;
                            Ok(Some((project, dir)))
                        })
                        .await
                }
                Ok(Ok(None)) => Ok(None),
                _ => Err(anyhow::anyhow!("Couldn’t choose a destination.")),
            };
            let _ = this.update(cx, |studio, cx| {
                studio.importing = false;
                studio.notice.clear();
                match result {
                    Ok(Some((project, dir))) => {
                        studio.enter_editor(project, dir);
                        studio.footage = None;
                    }
                    Ok(None) => {}
                    Err(err) => studio.notice = format!("Import failed. {err}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let mut nav = div().flex().flex_col().gap(px(3.)).px(px(7.));
        for (page, glyph, title) in [
            (Page::New, "new", "New video"),
            (Page::Library, "library", "Library"),
            (Page::Styles, "styles", "Styles"),
            (Page::Editor, "play", self.project.name.as_str()),
        ] {
            let selected = self.page == page;
            if page == Page::Editor && self.sidebar_open {
                nav = nav.child(
                    div()
                        .mt(px(22.))
                        .px(px(10.))
                        .mb(px(3.))
                        .text_xs()
                        .text_color(Theme::text_muted())
                        .child(if self.project_dir.is_some() {
                            "Current project"
                        } else {
                            "Demo project"
                        }),
                );
            }
            nav = nav.child(
                row()
                    .id(glyph)
                    .h(px(38.))
                    .px(px(10.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .hover(|s| s.bg(gpui::rgba(0xffffff88)))
                    .when(selected, |s| {
                        s.bg(Theme::bg_card())
                            .shadow_sm()
                            .text_color(Theme::text_primary())
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .on_click(cx.listener(move |studio, _, _, cx| studio.navigate(page, cx)))
                    .child(icon(glyph, 18.).text_color(Theme::text_muted()))
                    .when(self.sidebar_open, |r| {
                        r.child(div().flex_1().truncate().child(title.to_owned()))
                    })
                    .when(!self.sidebar_open, |r| r.justify_center()),
            );
        }
        div()
            .w(px(if self.sidebar_open { 216. } else { 82. }))
            .flex_none()
            .flex()
            .flex_col()
            .text_color(Theme::text_secondary())
            .child(
                row()
                    .window_control_area(WindowControlArea::Drag)
                    .h(px(50.))
                    .when(self.sidebar_open, |r| r.pl(px(83.)))
                    .when(!self.sidebar_open, |r| r.mt(px(27.)).justify_center())
                    .child(
                        div()
                            .id("toggle")
                            .p(px(5.))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_pill()))
                            .on_click(cx.listener(|studio, _, _, cx| {
                                studio.sidebar_open = !studio.sidebar_open;
                                cx.notify()
                            }))
                            .child(icon("panel", 18.)),
                    ),
            )
            .child(nav)
            .when(self.sidebar_open, |s| {
                s.child(div().flex_1()).child(
                    row()
                        .p(px(17.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Theme::text_muted())
                        .child(icon("mark", 18.))
                        .child("Bimb Studio"),
                )
            })
    }

    fn composer(&self, cx: &mut Context<Self>) -> Div {
        let ready = self.footage.is_some() && !self.importing;
        let title = self
            .footage
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Drop a video here or choose a file…".into());
        let style = self
            .library
            .get(&self.draft_style)
            .unwrap_or(&self.library.list()[0]);
        let panel = div()
            .id("composer")
            .w_full()
            .bg(Theme::bg_card())
            .border_1()
            .border_color(Theme::border())
            .rounded(px(21.))
            .shadow_sm()
            .p(px(15.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .drag_over::<ExternalPaths>(|s, _, _, _| {
                s.border_color(Theme::accent()).bg(Theme::bg_pill())
            })
            .on_drop(cx.listener(|studio, paths: &ExternalPaths, _, cx| {
                if studio.importing {
                    return;
                }
                if let [path] = paths.paths() {
                    studio.attach(path.clone())
                } else {
                    studio.notice = "Add one video at a time.".into()
                }
                cx.notify();
            }))
            .child(
                row()
                    .px(px(5.))
                    .pt(px(4.))
                    .child(
                        row()
                            .id("pick")
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .text_size(px(16.))
                            .text_color(if ready {
                                Theme::text_primary()
                            } else {
                                Theme::text_muted()
                            })
                            .hover(|s| s.text_color(Theme::text_primary()))
                            .on_click(cx.listener(|studio, _, _, cx| studio.choose(false, cx)))
                            .child(icon("film", 18.))
                            .child(div().flex_1().truncate().child(title)),
                    )
                    .when(ready, |r| {
                        r.child(
                            div()
                                .id("remove")
                                .cursor_pointer()
                                .on_click(cx.listener(|studio, _, _, cx| {
                                    studio.footage = None;
                                    studio.notice.clear();
                                    cx.notify()
                                }))
                                .child(icon("close", 16.)),
                        )
                    }),
            )
            .child(
                row()
                    .text_color(Theme::text_secondary())
                    .child(
                        row()
                            .id("preset")
                            .cursor_pointer()
                            .rounded_md()
                            .p(px(5.))
                            .hover(|s| s.bg(Theme::bg_pill()))
                            .on_click(
                                cx.listener(|studio, _, _, cx| studio.navigate(Page::Styles, cx)),
                            )
                            .child(style_name(style))
                            .child(icon("down", 13.)),
                    )
                    .child(row().gap(px(5.)).child(icon("frame", 15.)).child("9:16"))
                    .child(div().text_color(Theme::text_muted()).child("1080 × 1920"))
                    .child(div().flex_1())
                    .when(ready, |r| r.child("Create reel"))
                    .child(
                        row()
                            .id("create")
                            .size(px(33.))
                            .justify_center()
                            .rounded_full()
                            .bg(Theme::bg_pill())
                            .text_color(rgb(0xaaa8aa))
                            .when(ready, |r| {
                                r.bg(Theme::accent())
                                    .text_color(Theme::bg_card())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(Theme::text_secondary()))
                                    .on_click(cx.listener(|studio, _, _, cx| studio.create(cx)))
                            })
                            .child(icon("up", 19.).text_color(if ready {
                                Theme::bg_card()
                            } else {
                                rgb(0xaaa8aa)
                            })),
                    ),
            );
        let mut cards = row().w_full().gap(px(12.));
        for (glyph, label, detail, action) in [
            ("film", "Media", "Choose a video file", "plus"),
            ("folder", "Open project", "Select a Bimb folder", "right"),
        ] {
            cards = cards.child(
                row()
                    .id(label)
                    .flex_1()
                    .h(px(78.))
                    .px(px(16.))
                    .gap(px(14.))
                    .rounded(px(16.))
                    .border_1()
                    .border_color(Theme::border())
                    .bg(gpui::rgba(0xffffff60))
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_card()).shadow_sm())
                    .on_click(
                        cx.listener(move |studio, _, _, cx| studio.choose(glyph == "folder", cx)),
                    )
                    .child(icon(glyph, 31.).text_color(Theme::text_primary()))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(Theme::text_muted())
                                    .child(detail),
                            ),
                    )
                    .child(icon(action, 18.).text_color(Theme::text_secondary())),
            );
        }
        div()
            .w_full()
            .max_w(px(652.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(18.))
            .pb(px(68.))
            .child(icon("mark", 64.).text_color(rgb(0xdcdad9)).mb(px(22.)))
            .child(panel)
            .child(cards)
    }

    fn collection(&self, cx: &mut Context<Self>) -> Div {
        let styles = self.page == Page::Styles;
        let mut list = div()
            .w_full()
            .max_w(px(652.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .mb(px(10.))
                    .child(if styles { "Styles" } else { "Library" }),
            );
        if styles {
            let editing = self.style_return == Page::Editor;
            let active = if editing {
                &self.project.active_style_id
            } else {
                &self.draft_style
            };
            for style in self.library.list() {
                let id = style.id.clone();
                list = list.child(
                    row()
                        .id(SharedString::from(id.clone()))
                        .p(px(16.))
                        .gap(px(16.))
                        .bg(Theme::bg_card())
                        .rounded(px(15.))
                        .border_1()
                        .border_color(Theme::border())
                        .cursor_pointer()
                        .hover(|s| s.border_color(Theme::text_muted()))
                        .on_click(cx.listener(move |studio, _, _, cx| {
                            if editing {
                                studio.select_style(id.clone(), cx)
                            } else {
                                studio.draft_style = id.clone()
                            }
                            studio.navigate(studio.style_return, cx);
                        }))
                        .child(
                            row()
                                .w(px(85.))
                                .flex_none()
                                .h(px(58.))
                                .justify_center()
                                .bg(rgb(0x212125))
                                .rounded_md()
                                .child(
                                    div()
                                        .bg(Theme::parse_hex(&style.caption.highlight_bg, 0x212125))
                                        .text_color(Theme::parse_hex(
                                            &style.caption.active_text_color,
                                            0xffffff,
                                        ))
                                        .text_lg()
                                        .font_weight(FontWeight::BOLD)
                                        .px_2()
                                        .rounded_md()
                                        .child(if style.caption.uppercase {
                                            "BIMB"
                                        } else {
                                            "Bimb"
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .max_w(px(480.))
                                .flex()
                                .flex_col()
                                .gap(px(5.))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_sm()
                                        .child(style_name(style)),
                                )
                                .child(
                                    div()
                                        .text_color(Theme::text_secondary())
                                        .w_full()
                                        .whitespace_normal()
                                        .child(style.description.clone()),
                                ),
                        )
                        .when(&style.id == active, |r| r.child(icon("check", 18.))),
                );
            }
        } else {
            list = list
                .child(
                    row()
                        .id("open")
                        .p_4()
                        .bg(Theme::bg_card())
                        .rounded_xl()
                        .cursor_pointer()
                        .hover(|s| s.shadow_sm())
                        .on_click(cx.listener(|studio, _, _, cx| studio.choose(true, cx)))
                        .child(icon("folder", 21.))
                        .child("Open project folder…"),
                )
                .child(
                    row()
                        .id("resume")
                        .p_4()
                        .bg(Theme::bg_card())
                        .rounded_xl()
                        .cursor_pointer()
                        .hover(|s| s.shadow_sm())
                        .on_click(cx.listener(|studio, _, _, cx| studio.navigate(Page::Editor, cx)))
                        .child(icon("play", 21.))
                        .child(div().flex_1().truncate().child(self.project.name.clone()))
                        .child(div().text_color(Theme::text_muted()).child(format!(
                            "{}  ·  {:.1}s",
                            if self.project_dir.is_some() {
                                "Current project"
                            } else {
                                "Demo"
                            },
                            self.project.total_duration_s()
                        ))),
                );
        }
        list
    }

    pub(super) fn workspace(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let height = (f32::from(window.viewport_size().height)
            - if self.timeline_expanded { 282. } else { 184. })
        .clamp(250., 520.);
        let mut canvas = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(Theme::bg_canvas())
            .rounded(px(13.))
            .border_1()
            .border_color(Theme::border())
            .overflow_hidden()
            .shadow_sm();
        if self.page == Page::Editor {
            canvas = canvas
                .child(self.render_top_header(cx))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(self.render_stage(height, cx))
                        .child(self.render_right_pane(cx)),
                )
                .child(self.render_timeline(cx));
        } else {
            canvas = canvas
                .child(
                    row()
                        .window_control_area(WindowControlArea::Drag)
                        .h(px(46.))
                        .flex_none()
                        .px_4()
                        .text_color(Theme::text_secondary())
                        .child(
                            row()
                                .id("project-picker")
                                .rounded_md()
                                .p_1()
                                .cursor_pointer()
                                .hover(|s| s.bg(Theme::bg_pill()))
                                .on_click(cx.listener(|studio, _, _, cx| studio.choose(true, cx)))
                                .child(icon("folder", 16.))
                                .child("Open project")
                                .child(icon("down", 13.)),
                        ),
                )
                .child(
                    div().id("scroll").flex_1().overflow_y_scroll().child(
                        div()
                            .min_h(window.viewport_size().height - px(58.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .p_5()
                            .child(if self.page == Page::New {
                                self.composer(cx)
                            } else {
                                self.collection(cx)
                            })
                            .when(!self.notice.is_empty(), |el| {
                                el.child(
                                    div()
                                        .max_w(px(640.))
                                        .mt_3()
                                        .text_color(Theme::text_secondary())
                                        .child(self.notice.clone()),
                                )
                            }),
                    ),
                );
        }
        div()
            .size_full()
            .flex()
            .bg(Theme::bg_sidebar())
            .text_color(Theme::text_primary())
            .text_size(px(13.))
            .pr(px(5.))
            .py(px(5.))
            .child(self.sidebar(cx))
            .child(canvas)
    }
}
