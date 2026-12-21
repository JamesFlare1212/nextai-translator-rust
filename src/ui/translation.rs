use super::*;
use nsh_base::{
    OpenChangeReason, ScrollbarLook, ScrollbarMode, ScrollbarTheme, resizable_panel,
    text_view::text_view, v_resizable,
};
use nsh_core::time::now;
use tokio::sync::watch;

enum Message {
    Retrying,
    Replace(String),
    Delta(String),
    Finished(Result<(), String>),
}

const DETECTION_DELAY: Duration = Duration::from_millis(200);
const STREAM_CAPACITY: usize = 128;
const STREAM_FRAME: Duration = Duration::from_millis(24);

pub(super) struct TranslationTask {
    stop: watch::Sender<bool>,
    inbox: async_channel::Receiver<Message>,
}

impl Drop for TranslationTask {
    fn drop(&mut self) {
        self.stop.send_replace(true);
        self.inbox.close();
    }
}

fn editor_scrollbar() -> ScrollbarTheme {
    let mut bar = ScrollbarLook::default();
    bar.class = Some("absolute top-0 bottom-0 right-0 w-[10px] px-[3px] py-[6px]".into());
    bar.thumb_class = Some(
        "w-full rounded-full bg-foreground/50 hover:bg-foreground/65 active:bg-foreground/75"
            .into(),
    );
    bar.accessibility_label = Some("原文滚动条".into());
    let mut theme = ScrollbarTheme::default();
    theme.mode = ScrollbarMode::Hover;
    theme.motion.idle = 700.;
    theme.motion.exit = 300.;
    theme.min_thumb_length = px(24.);
    theme.vertical = Some(bar);
    theme
}

impl Translator {
    pub(super) fn reset(self) {
        self.cancel_preview();
        self.translation.replace(None);
        self.status.set(Status::Idle);
        self.output.set(String::new());
        self.request.set(None);
        self.result_scroll.scroll_to(point(px(0.), px(0.)), false);
        self.notice.set(None);
    }

    pub(super) fn stop(self) {
        if self.status.with(Status::is_running) {
            self.translation.replace(None);
            self.status.set(Status::Stopped);
        }
    }

    fn edit(self, value: &str) {
        self.input.set(value.into());
        if value.is_empty() {
            self.reset();
        }
        self.preview_direction();
    }

    pub(super) fn apply_direction(self, detected: Option<&'static str>) {
        self.detected_source
            .set(detected.filter(|_| self.source.get() == AUTO.0));
        if !self.manual_target.get()
            && let Some(preferred) = self.preferences.with(|p| language(&p.target))
        {
            self.target.set(automatic_target(
                detected,
                preferred.0,
                self.reverse_language(),
            ));
        }
    }

    pub(super) fn cancel_preview(self) {
        if let Some(task) = self.preview.replace(None) {
            task.cancel();
        }
    }

    pub(super) fn preview_direction(self) {
        self.cancel_preview();
        if self.page.get() != Page::Translator || self.source.get() != AUTO.0 {
            return;
        }
        if self.input.with(String::is_empty) {
            self.apply_direction(None);
            return;
        }
        self.preview.replace(Some(self.owner.run(|| {
            spawn(async move {
                timer(DETECTION_DELAY).await;
                let detector = self.detector.get();
                let text = self
                    .input
                    .with(|s| s.chars().take(4096).collect::<String>());
                if let Ok(detected) = blocking(move || detector.detect(text.chars())).await {
                    self.apply_direction(detected);
                }
            })
        })));
    }

    fn submit(self) {
        self.cancel_preview();
        let text = self.input.get();
        if text.trim().is_empty() {
            return;
        }
        let source = self.source.get();
        let detected = if source == AUTO.0 {
            self.detector.get().detect(text.chars())
        } else {
            Some(source)
        };
        self.apply_direction(detected);
        let target = self.target.get();
        if target.is_empty() {
            self.notice
                .set(Some("请先在设置中启用至少一种语言。".into()));
            return;
        }
        self.start(Request {
            source: detected.unwrap_or(AUTO.0),
            target,
            detected,
            text: text.into(),
        });
    }

    fn retry(self) {
        if let Some(request) = self.request.get() {
            if self
                .preferences
                .with(|p| allowed_source(&p.enabled_sources, request.target))
                == AUTO.0
            {
                self.notice
                    .set(Some("原目标语言已关闭，请重新选择目标语言后翻译。".into()));
                return;
            }
            self.start(request);
        }
    }

    fn start(self, request: Request) {
        self.reset();
        self.request.set(Some(request.clone()));
        self.status.set(Status::Running);
        let (stop, cancel) = watch::channel(false);
        let settings = self.settings.get();
        let (tx, rx) = async_channel::bounded(STREAM_CAPACITY);
        let worker = std::thread::Builder::new()
            .name("translation".into())
            .spawn(move || {
                let result = engine::translate_with_recovery(
                    &settings,
                    request.source,
                    request.target,
                    &request.text,
                    &cancel,
                    |update| {
                        let _ = tx.send_blocking(match update {
                            engine::StreamUpdate::Append(s) => Message::Delta(s.to_owned()),
                            engine::StreamUpdate::Replace(s) => Message::Replace(s.to_owned()),
                            engine::StreamUpdate::Retrying => Message::Retrying,
                        });
                    },
                );
                let _ = tx.send_blocking(Message::Finished(result));
            });

        if let Err(e) = worker {
            self.status.set(Status::Error(e.to_string()));
            return;
        }
        self.listen(stop, rx);
    }

    fn listen(self, stop: watch::Sender<bool>, inbox: async_channel::Receiver<Message>) {
        let cancel = stop.subscribe();
        let rx = inbox.clone();
        self.translation
            .replace(Some(TranslationTask { stop, inbox }));
        self.owner.run(|| {
            spawn(async move {
                let mut next_frame = now();
                loop {
                    let first = rx
                        .recv()
                        .await
                        .unwrap_or_else(|_| Message::Finished(Err("翻译线程已退出。".into())));
                    if next_frame > now() && !matches!(first, Message::Finished(_)) {
                        timer_until(next_frame).await;
                    }
                    if *cancel.borrow() {
                        break;
                    }
                    let batch = std::iter::once(first)
                        .chain((1..STREAM_CAPACITY).map_while(|_| rx.try_recv().ok()));
                    if !self.apply_batch(batch) {
                        break;
                    }
                    next_frame = now() + STREAM_FRAME;
                }
            })
        });
    }

    fn apply_batch(self, batch: impl Iterator<Item = Message>) -> bool {
        for message in batch {
            match message {
                Message::Retrying => self.status.set(Status::Retrying),
                Message::Replace(text) => {
                    self.status.set(Status::Running);
                    self.output.set(text);
                }
                Message::Delta(text) => self.output.update(|s| s.push_str(&text)),
                Message::Finished(result) => {
                    self.finish(result);
                    return false;
                }
            }
        }
        true
    }

    fn finish(self, result: Result<(), String>) {
        self.translation.replace(None);
        self.status.set(match result {
            Err(error) => Status::Error(error),
            Ok(()) => {
                if let Some(r) = self.request.get() {
                    let entry = Entry {
                        source: r.detected.unwrap_or(r.source).into(),
                        target: r.target.into(),
                        original: r.text.to_string(),
                        translated: self.output.get(),
                    };
                    if let Err(e) = history::record(entry) {
                        self.notice.set(Some(e));
                    } else if self.page.get() == Page::History {
                        self.load_history();
                    }
                }
                Status::Done
            }
        });
    }

    fn reverse_language(self) -> &'static str {
        self.preferences.with(|prefs| {
            let default = if prefs.source != AUTO.0 {
                &prefs.source
            } else if prefs.target != ENGLISH {
                ENGLISH
            } else {
                CHINESE
            };
            preferred_target(&prefs.enabled_sources, default, &prefs.target).unwrap_or("")
        })
    }

    fn swap(self) {
        let text = self.input.get();
        let old_source = self.source.get();
        let old_target = self.target.get();
        if old_target.is_empty() {
            return;
        }
        let request = self.request.get();
        let translated_current = self.status.get() == Status::Done
            && request.as_ref().is_some_and(|r| r.text == text.as_str());
        let reverse = if old_source != AUTO.0 {
            Some(old_source)
        } else if text.trim().is_empty() {
            Some(automatic_target(
                Some(old_target),
                self.preferences
                    .with(|p| language(&p.target).map_or(CHINESE, |l| l.0)),
                self.reverse_language(),
            ))
        } else if translated_current {
            request.and_then(|r| r.detected)
        } else {
            self.detector.get().detect(text.chars())
        };
        let Some(target) = reverse else {
            self.notice
                .set(Some("请先选择原文语言，再交换方向。".into()));
            return;
        };
        if self
            .preferences
            .with(|p| allowed_source(&p.enabled_sources, target))
            == AUTO.0
        {
            self.notice
                .set(Some("请先在设置中启用要交换到的目标语言。".into()));
            return;
        }
        self.source.set(old_target);
        self.detected_source.set(None);
        self.target.set(target);
        self.manual_target.replace(true);
        if translated_current {
            self.input.set(self.output.get());
        }
        self.editor.focus();
        self.submit();
    }

    fn auto_title(self) -> String {
        let Some(lang) = self.detected_source.get().and_then(language) else {
            return AUTO.1.into();
        };
        let name = if lang.0 == ENGLISH { "英文" } else { lang.1 };
        format!("{} - {name}", AUTO.1)
    }

    fn header(self) -> View {
        let running = move || self.status.with(Status::is_running);
        let opened = stored(false);
        let confirm = move |target: bool| {
            move |change: &nsh_base::SelectEvent| {
                if let nsh_base::SelectEvent::OpenChange(open, reason) = change {
                    opened.replace(*open);
                    if !open && *reason == OpenChangeReason::Select {
                        if target {
                            self.manual_target.replace(true);
                        }
                        self.submit();
                    }
                }
            }
        };
        let source = language_picker(
            "source",
            "原文语言",
            PickerLayout::Toolbar,
            self.preferences,
            Some(move || self.auto_title()),
            move || self.source.get().into(),
            move |source| {
                self.source.set(source);
                self.detected_source.set(None);
                if !opened.get() {
                    self.submit();
                }
            },
        )
        .on_open_change(confirm(false));
        let target = language_picker(
            "target",
            "译文语言",
            PickerLayout::Toolbar,
            self.preferences,
            None::<fn() -> String>,
            move || self.target.get().into(),
            move |target| {
                self.manual_target.replace(true);
                self.target.set(target);
                if !opened.get() {
                    self.submit();
                }
            },
        )
        .on_open_change(confirm(true));
        row()
            .w_full()
            .flex_shrink_0()
            .h(px(64.))
            .px(px(18.))
            .gap(px(16.))
            .border_b_1()
            .border_color(border)
            .child(
                row()
                    .flex_1()
                    .gap(px(8.))
                    .child(source.flex_1().min_w(px(0.)).max_w(px(240.)).h(px(32.)))
                    .child(
                        icon_button(
                            "swap",
                            IconName::ArrowLeftRight,
                            "交换语言",
                            move || self.swap(),
                        )
                        .size(px(32.))
                        .disabled(running),
                    )
                    .child(target.flex_1().min_w(px(0.)).max_w(px(240.)).h(px(32.))),
            )
            .child(dynamic(move || {
                let running = running();
                let label = if running { "停止" } else { "翻译" };
                primary("translate", label, move || {
                    if running { self.stop() } else { self.submit() }
                })
                .w(px(80.))
                .h(px(32.))
                .tooltip(hint(if running {
                    "停止翻译 (Esc)"
                } else {
                    "翻译 (Enter)"
                }))
                .disabled(move || !running && self.input.with(|s| s.trim().is_empty()))
                .child(icon(if running {
                    IconName::Square
                } else {
                    IconName::Languages
                }))
                .child(control_text(label))
            }))
    }

    fn source_panel(self) -> View {
        let font = move || self.preferences.with(|p| p.font_size) as f32;
        let acrylic = launch().acrylic;
        view()
            .size_full()
            .focusable(false)
            .px(px(18.))
            .pt(px(16.))
            .pb(px(5.))
            .gap(px(3.))
            .child(
                input()
                    .test_id("editor")
                    .label("原文")
                    .element_ref(&self.editor)
                    .multiline(true)
                    .scrollbar(editor_scrollbar())
                    .auto_focus(self.page.get_untracked() == Page::Translator)
                    .submit_behavior(SubmitBehavior::Submit)
                    .value(self.input)
                    .placeholder("输入要翻译的文本…")
                    .placeholder_color(|| color(muted()))
                    .on_change(move |value: &str| self.edit(value))
                    .on_submit(move |value: &str| {
                        self.input.set(value.into());
                        self.submit();
                    })
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .p(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(border)
                    .focus(|s| s.border_color(focus_border))
                    .text_size(move || px(font()))
                    .line_height(move || px(font() * 1.5))
                    .bg(move || {
                        if acrylic {
                            field_background()
                        } else {
                            theme().secondary.opacity(0.6)
                        }
                    }),
            )
            .child(
                row()
                    .h(px(28.))
                    .flex_shrink_0()
                    .gap(px(3.))
                    .child(when(
                        move || {
                            self.input.with(|s| {
                                !s.is_empty()
                                    && self
                                        .request
                                        .with(|r| r.as_ref().is_none_or(|r| r.text != s.as_str()))
                            })
                        },
                        || {
                            text("Enter 翻译 · Shift+Enter 换行")
                                .text_size(px(11.))
                                .text_color(muted)
                        },
                    ))
                    .child(view().flex_1())
                    .child(when(
                        move || !self.input.with(String::is_empty),
                        move || {
                            row()
                                .gap(px(3.))
                                .child(copy_button("copy-source", "复制原文", self.input))
                                .child(icon_button(
                                    "clear",
                                    IconName::Eraser,
                                    "清空原文和译文",
                                    move || {
                                        self.edit("");
                                        self.editor.focus();
                                    },
                                ))
                        },
                    )),
            )
    }

    fn divider(self, state: nsh_base::ResizeHandleState) -> View {
        let status = dynamic(move || {
            let state = self.status.get();
            let (label, mark) = match state {
                Status::Idle => ("等待译文", None),
                Status::Retrying => ("正在自动重试", Some(IconName::RotateCw)),
                Status::Running => ("正在翻译", Some(IconName::LoaderCircle)),
                Status::Done => ("已翻译", Some(IconName::Check)),
                Status::Stopped => ("已停止", Some(IconName::Square)),
                Status::Error(_) => ("翻译失败", Some(IconName::CircleAlert)),
            };
            let mut chip = row()
                .h(px(24.))
                .gap(px(5.))
                .px(px(14.))
                .rounded(px(12.))
                .bg(|| theme().secondary)
                .text_color(if matches!(state, Status::Error(_)) {
                    danger()
                } else {
                    muted()
                })
                .child(text(label).text_size(px(11.)));
            if let Some(mark) = mark {
                chip = chip.child(
                    icon(mark)
                        .size(px(12.))
                        .when(state.is_running() && !reduce_motion(), |mark| {
                            mark.animate_spin()
                        }),
                );
            }
            chip
        });
        let rule = || {
            view().flex_1().h(px(1.)).bg(match state {
                nsh_base::ResizeHandleState::Idle => border(),
                nsh_base::ResizeHandleState::Hovered => muted(),
                _ => theme().primary,
            })
        };
        row()
            .w_full()
            .absolute()
            .top(px(-12.))
            .pointer_events(PointerEvents::None)
            .child(rule())
            .child(status)
            .child(rule())
    }

    fn result_text(self) -> impl IntoElement {
        let font = move || self.preferences.with(|p| p.font_size) as f32;
        when(
            move || {
                self.request
                    .with(|r| r.as_ref().is_some_and(|r| engine::possible_word(&r.text)))
            },
            move || {
                text_view()
                    .test_id("dictionary-entry")
                    .html(move || Some(self.output.with(|s| dictionary::html(s).into())))
                    .context_menu(vec![])
                    .render_image(|_| view())
                    .selectable(true)
                    .text_size(move || px(font()))
                    .line_height(move || px(font() * 1.55))
            },
        )
        .otherwise(move || {
            text(move || SharedString::from(self.output.get()))
                .test_id("translation")
                .text_size(move || px(font()))
                .line_height(move || px(font() * 1.55))
                .selectable(true)
        })
    }

    fn result_panel(self) -> View {
        view().size_full().pt(px(12.)).child(when(
            move || self.status.get() != Status::Idle,
            move || self.result_body(),
        ))
    }

    fn result_body(self) -> impl IntoElement {
        let has_output = move || !self.output.with(String::is_empty);
        scroll()
            .test_id("result-scroll")
            .element_ref(&self.result_scroll)
            .flex_1()
            .min_h(px(0.))
            .child(
                view()
                    .w_full()
                    .px(px(18.))
                    .py(px(12.))
                    .gap(px(8.))
                    .child(when(has_output, move || self.result_text()))
                    .child(dynamic(move || match self.status.get() {
                        Status::Error(message) => Some(error_banner("translation-error", message)),
                        _ => None,
                    }))
                    .child(
                        row()
                            .justify_end()
                            .gap(px(4.))
                            .child(when(
                                move || !self.status.with(Status::is_running),
                                move || {
                                    icon_button(
                                        "retry",
                                        IconName::RotateCw,
                                        "重新翻译",
                                        move || self.retry(),
                                    )
                                },
                            ))
                            .child(when(has_output, move || {
                                copy_button("copy-target", "复制译文", self.output)
                            })),
                    ),
            )
    }

    pub(super) fn translator(self) -> impl IntoElement {
        let active = move || self.page.get() == Page::Translator;
        view()
            .size_full()
            .style_when(move || !active(), |s| s.hidden())
            .child(when(active, move || self.header()))
            .child(
                v_resizable()
                    .flex_1()
                    .min_h(px(0.))
                    .handle_accessibility_label("调整原文和译文区域大小")
                    .render_handle(move |handle| self.divider(handle.state))
                    .child(
                        resizable_panel()
                            .size(move || Some(self.editor_height.get()))
                            .min_size(px(118.))
                            .on_resize(move |height: &Points| {
                                self.editor_height.set(*height);
                            })
                            .child(self.source_panel()),
                    )
                    .child(
                        resizable_panel()
                            .min_size(px(82.))
                            .child(self.result_panel()),
                    ),
            )
            .child(when(active, move || self.notice()))
            .child(
                row()
                    .h(px(42.))
                    .flex_shrink_0()
                    .px(px(14.))
                    .gap(px(9.))
                    .border_t_1()
                    .border_color(border)
                    .child(icon_button(
                        "settings",
                        IconName::Settings,
                        "设置 (Ctrl+,)",
                        move || self.show_settings(),
                    ))
                    .child(
                        text(move || {
                            self.settings
                                .with(|s| SharedString::from(format!("Powered by  {}", s.model)))
                        })
                        .flex_1()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(muted),
                    )
                    .child(when(
                        move || self.update.actionable(),
                        move || {
                            action("update-notice", "软件更新", move || {
                                self.show_settings()
                            })
                            .child(control_text("软件更新"))
                        },
                    ))
                    .child(icon_button(
                        "history",
                        IconName::RotateCcwClock,
                        "翻译历史",
                        move || self.show_history(),
                    )),
            )
    }
}

#[cfg(test)]
#[path = "translation_tests.rs"]
mod tests;
