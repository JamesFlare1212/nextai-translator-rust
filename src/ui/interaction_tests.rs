use super::*;
use nsh_core::{
    element::EngineContext,
    platform::{Idiom, Os},
    time::Clock,
};
use nsh_engine::EngineConfig;
use nsh_testing::Headless;
use std::{
    ops::{Deref, DerefMut},
    sync::mpsc,
    time::SystemTime,
};

const PIXEL_RATIO: f32 = 1.5;

type Step = Box<dyn FnOnce(Translator) + Send>;

#[component]
fn TestRoot() -> impl IntoElement {
    let loaded = launch().loaded.lock().unwrap().take().unwrap();
    let app = Translator::new(loaded);
    let steps = engine_context::<async_channel::Receiver<Step>>().unwrap();
    spawn(async move {
        while let Ok(step) = steps.recv().await {
            step(app);
        }
    });
    content(app)
}

pub(super) struct Window {
    driver: Headless,
    steps: async_channel::Sender<Step>,
}

impl Deref for Window {
    type Target = Headless;
    fn deref(&self) -> &Headless {
        &self.driver
    }
}

impl DerefMut for Window {
    fn deref_mut(&mut self) -> &mut Headless {
        &mut self.driver
    }
}

impl Window {
    pub(super) fn new(saved: Settings, profiles: Profiles) -> Self {
        let (tx, rx) = async_channel::unbounded::<Step>();
        let host = Launch {
            loaded: Mutex::new(Some(Ok((saved, Preferences::default(), profiles)))),
            commands: async_channel::unbounded().0,
            fonts: vec!["Segoe UI".into(), "MiSans".into()],
            acrylic: false,
            check_updates: false,
        };
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<TestRoot>());
        config.context = EngineContext::default().with(host).with(rx);
        config.viewport = size(px(540.), px(566.));
        config.clock = Clock::manual(SystemTime::now());
        config.environment.os = Os::Windows;
        config.environment.idiom = Idiom::Desktop;
        config.environment.pixel_ratio = PIXEL_RATIO;
        let mut driver = Headless::start(config).unwrap();
        driver.first_render().unwrap();
        driver.wait_for("editor").unwrap();
        Self { driver, steps: tx }
    }

    pub(super) fn run<R: Send + 'static>(
        &mut self,
        step: impl FnOnce(Translator) -> R + Send + 'static,
    ) -> R {
        let (tx, rx) = mpsc::channel();
        self.steps
            .send_blocking(Box::new(move |app| {
                let _ = tx.send(step(app));
            }))
            .unwrap();
        let result = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        self.settle();
        result
    }

    pub(super) fn bounds(&self, id: &str) -> Bounds<Points> {
        let layout = self
            .screen()
            .layout(id)
            .unwrap()
            .unwrap_or_else(|| panic!("missing {id}"));
        assert!(!layout.hidden, "{id}: {layout:?}");
        if layout.clipped {
            let nodes = self.screen().layout_nodes();
            let mut child = self.screen().id(id).unwrap();
            while let Some(node) = nodes.iter().find(|n| n.id == child) {
                if node.parent == child {
                    break;
                }
                if node.scroll.is_some() || node.clips {
                    let visible = node.bounds.intersect(&layout.bounds);
                    assert!(
                        (visible.size.width.0 - layout.bounds.size.width.0).abs() < 0.01
                            && (visible.size.height.0 - layout.bounds.size.height.0).abs() < 0.01,
                        "{id}: {layout:?} clipped by {node:?}"
                    );
                }
                child = node.parent;
            }
        }
        layout.bounds
    }

    pub(super) fn choose(&mut self, field: &str, label: &str) {
        self.press(field).unwrap();
        self.wait_for(&format!("role:option[{label}]")).unwrap();
        self.press(&format!("role:option[{label}]")).unwrap();
    }
}

pub(super) fn open() -> Window {
    Window::new(
        Settings {
            endpoint: "not a URL".into(),
            ..Default::default()
        },
        Profiles::default(),
    )
}

#[test]
fn compose_clear_and_cancel_settings_at_minimum_size() {
    let mut w = open();
    w.type_text("editor", "She reads\na book.").unwrap();
    assert_eq!(
        w.screen().input_text("editor").unwrap(),
        Some("She reads\na book.")
    );
    assert!(w.run(|app| app.request.get().is_none()));
    w.press("source").unwrap();
    w.wait_for("source-search").unwrap();
    w.press_key("ctrl+,").unwrap();
    w.wait_for("save").unwrap();
    assert!(w.bounds("save").right() <= px(540.));
    w.bounds("back");
    w.clear("endpoint").unwrap();
    w.type_text("endpoint", "invalid url").unwrap();
    w.press("save").unwrap();
    w.wait_for("notice").unwrap();
    w.press("back").unwrap();
    w.wait_for("clear").unwrap();
    assert!(!w.screen().matches("source-search").unwrap());
    assert_eq!(w.run(|app| app.settings.get().endpoint), "not a URL");
    w.press("clear").unwrap();
    assert!(w.run(|app| app.input.get().is_empty() && app.output.get().is_empty()));
    assert!(w.bounds("settings").top() > w.bounds("translate").bottom());
}

#[test]
fn local_direction_preview_never_submits_or_overwrites_a_manual_selection() {
    let mut w = open();
    w.type_text("editor", "Refactoring").unwrap();
    assert!(w.run(|app| app.source.get() == AUTO.0 && app.request.get().is_none()));
    w.wait_for("自动检测 - 英文").unwrap();
    assert_eq!(
        w.run(|app| (
            app.source.get(),
            app.target.get(),
            app.request.get().is_none()
        )),
        (AUTO.0, CHINESE, true)
    );
    w.submit("editor").unwrap();
    assert_eq!(w.run(|app| app.request.get().unwrap().source), ENGLISH);
    w.press("clear").unwrap();
    w.wait_for("自动检测").unwrap();
    w.type_text("editor", "编译器").unwrap();
    w.choose("source", "英语");
    w.wait(Duration::from_millis(350)).unwrap();
    assert_eq!(
        w.run(|app| (app.source.get(), app.request.get().unwrap().source)),
        (ENGLISH, ENGLISH)
    );
}

#[test]
fn unknown_source_uses_configured_target_unless_manually_overridden() {
    let mut w = open();
    w.type_text("editor", "404").unwrap();
    w.press("translate").unwrap();
    assert_eq!(
        w.run(|app| {
            let r = app.request.get().unwrap();
            (r.source, r.target)
        }),
        (AUTO.0, CHINESE)
    );
    w.choose("target", "英语");
    assert_eq!(w.run(|app| app.request.get().unwrap().target), ENGLISH);
}

#[test]
fn update_status_stays_visible_at_minimum_size() {
    use super::updates::State;
    let mut w = open();
    w.press("settings").unwrap();
    for state in [
        State::Checking,
        State::Downloading,
        State::Failed("无法连接 GitHub，请检查网络".into()),
        State::Current,
    ] {
        w.run(move |app| app.update.state.set(state));
        assert!(w.bounds("software-update").right() <= px(540.));
    }
}

#[test]
fn detected_language_is_the_searchable_auto_option() {
    let mut w = open();
    w.type_text("editor", "Refactoring").unwrap();
    w.wait_for("自动检测 - 英文").unwrap();
    w.press("source").unwrap();
    w.wait_for("source-search").unwrap();
    w.type_text("source-search", "自动检测 - 英文").unwrap();
    w.press_key("down").unwrap();
    w.press_key("enter").unwrap();
    w.wait_for_gone("source-search", Duration::from_secs(2))
        .unwrap();
    assert_eq!(
        w.run(|app| (app.source.get(), app.request.get().unwrap().source)),
        (AUTO.0, ENGLISH)
    );
    w.press("clear").unwrap();
    w.wait_for("自动检测").unwrap();
    for query in ["English", "zh-Hant"] {
        w.press("source").unwrap();
        w.type_text("source-search", query).unwrap();
        w.press_key("enter").unwrap();
        w.wait_for_gone("source-search", Duration::from_secs(2))
            .unwrap();
        let expected = if query == "English" {
            ENGLISH
        } else {
            "Traditional Chinese"
        };
        assert_eq!(w.run(|app| app.source.get()), expected);
    }
}

#[test]
fn theme_switch_keeps_the_focus_cue_on_the_existing_border() {
    use nsh_core::platform::ColorScheme;
    let mut w = open();
    let mut colors = Vec::new();
    for scheme in [ColorScheme::Light, ColorScheme::Dark, ColorScheme::Light] {
        w.set_environment("theme", move |e| e.color_scheme = scheme)
            .unwrap();
        let editor = w.screen().view_style("editor").unwrap().unwrap();
        assert_eq!(editor.border_widths, [px(1. / PIXEL_RATIO); 4]);
        assert_eq!(editor.corner_radii, [px(8.); 4]);
        colors.push(editor.border_colors[0]);
    }
    assert_ne!(colors[0], colors[1]);
    assert_eq!(colors[0], colors[2]);
}

fn restore(w: &mut Window, original: &'static str, translated: &'static str) {
    w.run(move |app| {
        app.restore(&Entry {
            source: ENGLISH.into(),
            target: CHINESE.into(),
            original: original.into(),
            translated: translated.into(),
        })
    });
    w.wait_for("copy-target").unwrap();
}

#[test]
fn dictionary_markup_is_rendered_but_full_copy_keeps_the_source() {
    let mut w = open();
    restore(&mut w, "The train is here.", "列车到了。");
    w.wait_for("translation").unwrap();
    let entry =
        "**token**  \n**语言：**英语  \n**发音**：英 /ˈtəʊkən/；美 /ˈtoʊkən/\n\n- **释义**：标志";
    w.run(move |app| {
        app.entries.set(vec![Entry {
            source: ENGLISH.into(),
            target: CHINESE.into(),
            original: "token".into(),
            translated: entry.into(),
        }]);
        app.page.set(Page::History);
    });
    w.wait_for("restore-0").unwrap();
    let preview = w.screen().texts().join("");
    assert!(preview.contains("token 语言：英语 发音：英"));
    assert!(!preview.contains("**"));
    w.press("restore-0").unwrap();
    w.wait_for("copy-target").unwrap();
    let runs = w.screen().texts().join("");
    for expected in ["语言：英语", "发音：英 /ˈtəʊkən/", "释义：标志"] {
        assert!(runs.contains(expected), "{runs}");
    }
    assert!(!runs.contains("**"));
    w.press("copy-target").unwrap();
    assert_eq!(w.screen().clipboard(), Some(entry));
    restore(
        &mut w,
        "Keep the stars.",
        "保留 ** 星号 ** 和 **粗体** 标记。",
    );
    assert!(w.screen().matches("translation").unwrap());
    assert!(!w.screen().matches("dictionary-entry").unwrap());
    assert!(w.screen().texts().join("").contains("**粗体**"));
}

fn streaming_dictionary() -> Window {
    let mut w = open();
    w.run(|app| {
        app.input.set("light".into());
        app.request.set(Some(Request {
            source: ENGLISH,
            target: CHINESE,
            detected: Some(ENGLISH),
            text: "light".into(),
        }));
        app.status.set(Status::Running);
        app.output.set(dictionary::SAMPLE.into());
    });
    w.wait_for("dictionary-entry").unwrap();
    w
}

#[test]
fn dictionary_entry_formats_after_streaming_and_copies_the_original_markdown() {
    let mut w = streaming_dictionary();
    assert!(w.screen().texts().join("").contains("原形：light"));
    w.run(|app| app.status.set(Status::Done));
    let text = w.screen().texts().join("");
    assert!(!text.contains("原形：light"), "{text}");
    for label in [
        "light",
        "/laɪt/",
        "英语",
        "名词",
        "点燃；照亮",
        "带一件薄外套。",
        "词源",
    ] {
        assert!(text.contains(label), "{text}");
    }
    w.scroll("result-scroll", px(600.)).unwrap();
    w.press("copy-target").unwrap();
    assert_eq!(w.screen().clipboard(), Some(dictionary::SAMPLE));
    restore(&mut w, "Keep the stars.", "保留 **星号**。");
    w.wait_for("translation").unwrap();
    restore(&mut w, "light", dictionary::SAMPLE);
    assert!(!w.screen().texts().join("").contains("原形：light"));
    w.wait_for("dictionary-entry").unwrap();
}

#[test]
fn selecting_streamed_dictionary_text_prevents_reflow_on_completion() {
    let mut w = streaming_dictionary();
    w.drag("text:/原形/", point(px(-230.), px(32.)), Default::default())
        .unwrap();
    assert!(w.run(|app| app.reading_stream.get()));
    w.run(|app| app.status.set(Status::Done));
    assert!(w.screen().texts().join("").contains("原形：light"));
}

#[test]
fn finishing_does_not_reformat_a_dictionary_being_read() {
    let mut w = streaming_dictionary();
    let top = |w: &Window| {
        w.screen()
            .layout("dictionary-entry")
            .unwrap()
            .unwrap()
            .bounds
            .top()
    };
    let initial = top(&w);
    w.scroll("result-scroll", px(80.)).unwrap();
    let scrolled = top(&w);
    assert!(scrolled < initial);
    w.run(|app| app.status.set(Status::Done));
    assert_eq!(top(&w), scrolled);
    assert!(w.screen().texts().join("").contains("原形：light"));
    restore(&mut w, "light", dictionary::SAMPLE);
    assert!(!w.screen().texts().join("").contains("原形：light"));
}

#[test]
fn restoring_another_translation_resets_scroll_but_returning_preserves_it() {
    let mut w = open();
    let entry = |name: &str| Entry {
        source: ENGLISH.into(),
        target: CHINESE.into(),
        original: format!("The {name} train."),
        translated: format!("第 {name} 段译文\n").repeat(120),
    };
    let first = entry("first");
    w.run(move |app| app.restore(&first));
    w.wait_for("translation").unwrap();
    let top = |w: &Window| {
        w.screen()
            .layout("translation")
            .unwrap()
            .unwrap()
            .bounds
            .top()
    };
    let start = top(&w);
    w.scroll("result-scroll", px(250.)).unwrap();
    let scrolled = top(&w);
    assert!(scrolled < start);
    w.press("settings").unwrap();
    w.press("back").unwrap();
    assert_eq!(top(&w), scrolled);
    let second = entry("second");
    w.run(move |app| {
        app.entries.set(vec![second]);
        app.page.set(Page::History);
    });
    w.press("restore-0").unwrap();
    w.wait_for("translation").unwrap();
    assert_eq!(top(&w), start);
}

#[test]
fn restored_pair_can_be_copied_without_a_network_request() {
    let mut w = open();
    restore(&mut w, "The train is here.", "列车到了。");
    assert!(w.run(|app| app.status.get() == Status::Done && app.translation.with(|t| t.is_none())));
    for (button, expected) in [
        ("copy-source", "The train is here."),
        ("copy-target", "列车到了。"),
    ] {
        w.press(button).unwrap();
        assert_eq!(w.screen().clipboard(), Some(expected));
    }
}

#[test]
fn a_large_editor_leaves_room_for_the_result_after_restoring_a_small_window() {
    let mut w = open();
    w.set_viewport(size(px(960.), px(936.))).unwrap();
    w.run(|app| {
        app.editor_height.set(px(680.));
        app.show_settings();
    });
    w.press("back").unwrap();
    restore(&mut w, "The train is here.", "列车到了。");
    let expanded = w.bounds("editor").size.height;
    assert!(expanded > px(600.));
    w.set_viewport(size(px(540.), px(566.))).unwrap();
    let result = w.bounds("result-scroll");
    assert!(result.size.height >= px(68.));
    assert!(result.bottom() <= w.bounds("history").top());
    w.set_viewport(size(px(960.), px(936.))).unwrap();
    assert_eq!(w.bounds("editor").size.height, expanded);
}
