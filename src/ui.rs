mod controls;
mod dictionary;
mod host;
mod language;
mod preferences;
mod translation;
mod updates;

use crate::{
    config::{self, Preferences, Profiles},
    engine::{self, Settings},
    history::{self, Entry},
};
use controls::*;
use gpui_kit::assets::IconName;
pub use host::view as window_view;
use language::{AUTO, CHINESE, Detector, ENGLISH, Language, automatic_target, language, languages};
use nsh_base::{button, input, theme};
use nsh_core::prelude::*;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

type Loaded = Result<(Settings, Preferences, Profiles), String>;

struct Launch {
    loaded: Mutex<Option<Loaded>>,
    fonts: Vec<String>,
    commands: async_channel::Sender<host::Command>,
    acrylic: bool,
    check_updates: bool,
}

fn launch() -> Arc<Launch> {
    engine_context::<Launch>().expect("Missing translator window context")
}

type EnabledSources = std::collections::BTreeSet<String>;
fn enabled_languages(enabled: &EnabledSources) -> impl Iterator<Item = Language> {
    languages().filter(|l| enabled.contains(l.2))
}

fn allowed_source(enabled: &EnabledSources, name: &str) -> &'static str {
    enabled_languages(enabled)
        .find(|l| l.0 == name)
        .map_or(AUTO.0, |l| l.0)
}
fn preferred_target(enabled: &EnabledSources, name: &str, avoid: &str) -> Option<&'static str> {
    let find = |n: &str| enabled_languages(enabled).find(|l| l.0 == n);
    find(name)
        .or_else(|| enabled_languages(enabled).find(|l| l.0 != avoid))
        .or_else(|| enabled_languages(enabled).next())
        .map(|l| l.0)
}

fn normalize(prefs: &mut Preferences) {
    prefs
        .enabled_sources
        .retain(|code| languages().any(|l| l.2 == code));
    prefs.source = allowed_source(&prefs.enabled_sources, &prefs.source).into();
    let target =
        preferred_target(&prefs.enabled_sources, &prefs.target, &prefs.source).unwrap_or("");
    if target != prefs.target && target == prefs.source {
        prefs.source = AUTO.0.into();
    }
    prefs.target = target.into();
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Page {
    Translator,
    Settings,
    History,
}

#[derive(PartialEq, Eq, Clone, Debug)]
enum Status {
    Idle,
    Running,
    Retrying,
    Done,
    Stopped,
    Error(String),
}

impl Status {
    fn is_running(&self) -> bool {
        matches!(self, Self::Running | Self::Retrying)
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Request {
    source: &'static str,
    target: &'static str,
    detected: Option<&'static str>,
    text: SharedString,
}

#[derive(Clone, Copy)]
struct Translator {
    owner: Owner,
    page: Signal<Page>,
    editor: ElementRef,
    result_scroll: ElementRef,
    reading_stream: Stored<bool>,
    input: Signal<String>,
    source: Signal<&'static str>,
    target: Signal<&'static str>,
    manual_target: Stored<bool>,
    detected_source: Signal<Option<&'static str>>,
    detector: Stored<Arc<Detector>>,
    preview: Stored<Option<Spawned<()>>>,
    preferences: Signal<Preferences>,
    profiles: Stored<Profiles>,
    settings: Signal<Settings>,
    status: Signal<Status>,
    request: Signal<Option<Request>>,
    output: Signal<String>,
    translation: Stored<Option<translation::TranslationTask>>,
    notice: Signal<Option<String>>,
    entries: Signal<Vec<Entry>>,
    update: updates::Updater,
    editor_height: Signal<Points>,
}

#[component]
fn PageRoot() -> impl IntoElement {
    let host = launch();
    let loaded = host
        .loaded
        .lock()
        .unwrap()
        .take()
        .unwrap_or_else(config::load);
    let app = Translator::new(loaded);
    if host.check_updates {
        app.check_update();
    }
    content(app)
}

fn content(app: Translator) -> impl IntoElement {
    let host = launch();
    on_key("mod+,", move |_| app.show_settings());
    on_key_with(
        "escape",
        KeyOptions {
            when: nsh_core::keymap::When::Always,
            ..Default::default()
        },
        move |_| {
            if app.page.get() == Page::Translator {
                app.stop();
            } else {
                app.back();
            }
        },
    );
    view()
        .size_full()
        .text_color(|| theme().foreground)
        .text_size(px(14.))
        .font_family(move || -> SharedString {
            app.preferences.with(|prefs| {
                host.fonts
                    .iter()
                    .find(|s| s.eq_ignore_ascii_case(&prefs.font_family))
                    .cloned()
                    .unwrap_or_else(|| ".SystemUIFont".into())
                    .into()
            })
        })
        .child(app.translator())
        .child(when(
            move || app.page.get() == Page::Settings,
            move || app.settings_page(),
        ))
        .child(when(
            move || app.page.get() == Page::History,
            move || app.history_page(),
        ))
}

impl Translator {
    fn new(loaded: Loaded) -> Self {
        let ((settings, mut preferences, profiles), notice) = match loaded {
            Ok(s) => (s, None),
            Err(e) => (Default::default(), Some(e)),
        };
        normalize(&mut preferences);
        if preferences.source == preferences.target {
            preferences.source = AUTO.0.into();
        }
        let page = if notice.is_some() {
            Page::Settings
        } else {
            Page::Translator
        };
        Self {
            owner: Owner::current(),
            page: signal(page),
            editor: element_ref(),
            result_scroll: element_ref(),
            reading_stream: stored(false),
            input: signal(String::new()),
            source: signal(AUTO.0),
            target: signal(language(&preferences.target).map_or("", |l| l.0)),
            manual_target: stored(false),
            detected_source: signal(None),
            detector: stored(Arc::new(Detector::new(&preferences.enabled_sources))),
            preview: stored(None),
            preferences: signal(preferences),
            profiles: stored(profiles),
            settings: signal_with(settings, SignalEquals::Never),
            status: signal(Status::Idle),
            request: signal(None),
            output: signal(String::new()),
            translation: stored(None),
            notice: signal(notice),
            entries: signal(Vec::new()),
            update: updates::Updater::new(),
            editor_height: signal(px(277.)),
        }
    }

    fn show_settings(self) {
        if self.page.get() != Page::Settings {
            self.cancel_preview();
            self.entries.set(Vec::new());
            self.notice.set(None);
            self.page.set(Page::Settings);
        }
    }

    fn back(self) {
        self.page.set(Page::Translator);
        self.editor.focus();
        self.notice.set(None);
        self.entries.set(Vec::new());
        self.preview_direction();
    }

    fn load_history(self) {
        match history::load() {
            Ok(entries) => self.entries.set(entries),
            Err(e) => {
                self.entries.set(Vec::new());
                self.notice.set(Some(e));
            }
        }
    }

    fn show_history(self) {
        self.cancel_preview();
        self.editor.blur();
        self.notice.set(None);
        self.load_history();
        self.page.set(Page::History);
    }

    fn restore(self, entry: &Entry) {
        self.reset();
        let enabled = self.preferences.get().enabled_sources;
        let source = allowed_source(&enabled, &entry.source);
        let target = language(&entry.target).map_or(CHINESE, |l| l.0);
        self.source.set(source);
        self.target
            .set(preferred_target(&enabled, target, source).unwrap_or(""));
        self.manual_target.replace(true);
        let detected = if source == AUTO.0 {
            self.detector.get().detect(entry.original.chars())
        } else {
            Some(source)
        };
        self.apply_direction(detected);
        self.input.set(entry.original.clone());
        self.request.set(Some(Request {
            source,
            target,
            detected,
            text: entry.original.clone().into(),
        }));
        self.output.set(entry.translated.clone());
        self.status.set(Status::Done);
        self.back();
    }

    fn notice(self) -> impl IntoElement {
        dynamic(move || {
            self.notice.get().map(|message| {
                view()
                    .mx(px(18.))
                    .my(px(6.))
                    .child(error_banner("notice", message))
            })
        })
    }

    fn footer(self) -> View {
        row()
            .w_full()
            .h(px(42.))
            .flex_shrink_0()
            .px(px(18.))
            .gap(px(9.))
            .border_t_1()
            .border_color(border)
            .child(
                action("back", "返回", move || self.back())
                    .px(px(4.))
                    .tooltip(hint("返回翻译 (Esc)"))
                    .child(icon(IconName::ArrowLeft))
                    .child(control_text("返回")),
            )
    }

    fn history_page(self) -> impl IntoElement {
        fn snippet(s: &str) -> String {
            s.chars()
                .take(130)
                .collect::<String>()
                .replace(['\n', '\r'], " ")
        }

        let confirming = signal(false);
        let list = dynamic(move || {
            self.entries.with(|entries| {
                let mut list = view().w_full().px(px(18.));
                if entries.is_empty() {
                    return list
                        .items_center()
                        .pt(px(64.))
                        .gap(px(12.))
                        .text_color(muted)
                        .child(icon(IconName::RotateCcwClock).size(px(28.)))
                        .child(text("暂无翻译记录"));
                }
                for (ix, entry) in entries.iter().enumerate() {
                    let name = |s: &str| language(s).map_or(AUTO.1, |l| l.1);
                    let translated = if engine::possible_word(&entry.original) {
                        dictionary::preview(&entry.translated)
                    } else {
                        snippet(&entry.translated)
                    };
                    list = list.child(
                        view()
                            .py(px(10.))
                            .gap(px(4.))
                            .border_b_1()
                            .border_color(border)
                            .child(
                                row()
                                    .child(
                                        text(format!(
                                            "{} → {}",
                                            name(&entry.source),
                                            name(&entry.target)
                                        ))
                                        .text_size(px(12.))
                                        .text_color(muted)
                                        .flex_1(),
                                    )
                                    .child(
                                        action(
                                            &format!("restore-{ix}"),
                                            &format!("恢复第 {} 条翻译", ix + 1),
                                            move || {
                                                if let Some(entry) = self
                                                    .entries
                                                    .with(|entries| entries.get(ix).cloned())
                                                {
                                                    self.restore(&entry);
                                                }
                                            },
                                        )
                                        .child(control_text("恢复")),
                                    ),
                            )
                            .child(text(snippet(&entry.original)).truncate())
                            .child(text(translated).truncate().text_color(muted)),
                    );
                }
                list
            })
        });
        view()
            .size_full()
            .child(page_header("翻译历史").child(when(
                move || self.entries.with(|e| !e.is_empty()),
                move || {
                    dynamic(move || {
                        if confirming.get() {
                            row()
                                .gap(px(8.))
                                .child(
                                    action("cancel-clear", "取消", move || confirming.set(false))
                                        .child(control_text("取消")),
                                )
                                .child(
                                    action("confirm-clear", "确认清空", move || {
                                        match history::clear() {
                                            Ok(()) => {
                                                self.entries.set(Vec::new());
                                                self.notice.set(None);
                                            }
                                            Err(e) => self.notice.set(Some(e)),
                                        }
                                        confirming.set(false);
                                    })
                                    .bg(|| danger().opacity(0.1))
                                    .text_color(danger)
                                    .hover(|s| s.bg(|| danger().opacity(0.16)))
                                    .focus_visible(|s| s.bg(|| danger().opacity(0.16)))
                                    .child(control_text("确认清空")),
                                )
                                .into_element()
                        } else {
                            icon_button(
                                "clear-history",
                                IconName::Trash,
                                "清空历史记录",
                                move || confirming.set(true),
                            )
                            .into_element()
                        }
                    })
                },
            )))
            .child(
                scroll()
                    .test_id("history-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .child(list),
            )
            .child(self.notice())
            .child(self.footer())
    }
}

#[cfg(test)]
mod gpui_tests;
#[cfg(test)]
mod interaction_tests;

#[cfg(test)]
mod tests {
    use super::{CHINESE, Detector, ENGLISH, automatic_target, language, languages};
    #[test]
    fn languages_match_their_reverse_and_auto_directions() {
        let enabled = languages().map(|l| l.2.into()).collect();
        let detector = Detector::new(&enabled);
        let detect = |s: &str| detector.detect(s.chars());
        assert_eq!(languages().count(), 22);
        assert!(language("English (US)").is_none());
        for lang in languages() {
            assert_eq!(language(lang.0).unwrap().1, lang.1);
            assert_eq!(languages().filter(|other| other.0 == lang.0).count(), 1);
        }
        assert_eq!(
            automatic_target(detect("这是用于检测语言的中文句子。"), CHINESE, ENGLISH),
            ENGLISH
        );
        if language("Japanese").is_some() {
            assert_eq!(
                automatic_target(detect("これは日本語です。"), CHINESE, ENGLISH),
                CHINESE
            );
        }
        if language("Korean").is_some() {
            assert_eq!(detect("안녕하세요"), Some("Korean"));
        }
        assert_eq!(
            detect("這是用於檢測語言的繁體中文句子。"),
            Some("Traditional Chinese")
        );
        let mixed = "## 我是谁？\n我叫 James，是一名电气工程专业的学生。我喜欢开源项目。\n{{< gh-repo-card repo=\"JamesFlare1212/FlareBlog\" >}}";
        assert_eq!(automatic_target(detect(mixed), CHINESE, "French"), "French");
        assert_eq!(automatic_target(Some(ENGLISH), ENGLISH, CHINESE), CHINESE);
        assert_eq!(detect(""), None);
        assert_eq!(detect("The cat is sleeping on the chair."), Some(ENGLISH));
        assert_eq!(
            automatic_target(Some("Spanish"), "German", ENGLISH),
            "German"
        );
    }
}
