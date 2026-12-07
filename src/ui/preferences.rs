mod models;
use self::models::{ModelLookup, ModelPicker};
pub(super) use self::models::{observe_model_inputs, validate_draft_origin};
use super::*;
use crate::{
    config::{Appearance, Preferences},
    engine::ApiMode,
    provider::{Backend, CUSTOM, PROVIDERS},
};
use gpui_kit::component::{
    FocusableExt, Theme, ThemeMode, scroll::ScrollbarMode, select::SelectItem, switch::Switch,
};
use rig::{catalog::ReasoningChoice, completion::Reasoning};

type Menu = Entity<SelectState<Vec<&'static str>>>;
const MODES: [&str; 3] = ["跟随系统", "浅色", "深色"];
const PROTOCOLS: [&str; 3] = [
    "Chat Completions（SSE）",
    "Responses（SSE）",
    "Responses（WebSocket）",
];

fn menu(items: Vec<&'static str>, value: &str, window: &mut Window, cx: &mut App) -> Menu {
    let index = items.iter().position(|&it| it == value).unwrap_or_default();
    cx.new(|cx| SelectState::new(items, Some(IndexPath::default().row(index)), window, cx))
}

fn mode_name(mode: Appearance) -> &'static str {
    MODES[match mode {
        Appearance::System => 0,
        Appearance::Light => 1,
        Appearance::Dark => 2,
    }]
}

fn protocols(backend: Backend) -> &'static [&'static str] {
    match backend {
        Backend::Ollama => &["Ollama 原生（NDJSON）"],
        Backend::Gemini => &["Gemini 原生（SSE）"],
        _ => &PROTOCOLS,
    }
}

fn protocol_name(backend: Backend, mode: ApiMode) -> &'static str {
    if backend.native_only() {
        return protocols(backend)[0];
    }
    match mode {
        ApiMode::ChatCompletions => PROTOCOLS[0],
        ApiMode::Responses => PROTOCOLS[1],
        ApiMode::ResponsesWs => PROTOCOLS[2],
    }
}

pub(super) fn apply(mode: Appearance, window: &mut Window, cx: &mut App) {
    let theme = match mode {
        Appearance::System => ThemeMode::from(window.appearance()),
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    };
    crate::backdrop::set_dark_mode(window, theme.is_dark());
    Theme::change(theme, Some(window), cx);
    Theme::update(cx, |theme| {
        theme.scrollbar_mode = ScrollbarMode::Scrolling;
        theme.focus_ring = false;
        let dark = theme.is_dark();
        theme.muted_foreground = theme.muted_foreground.blend(theme.foreground.alpha(0.18));
        theme.border = theme
            .border
            .blend(theme.foreground.alpha(if dark { 0.13 } else { 0.05 }));
        theme.input = theme
            .input
            .blend(theme.foreground.alpha(if dark { 0.14 } else { 0.09 }));
        theme.ring = theme.input.blend(theme.foreground.alpha(0.16));
        if dark {
            theme.popover = theme.background.blend(theme.secondary.alpha(0.62));
        }
    });
}

#[derive(Clone)]
struct EffortItem(ReasoningChoice);

impl SelectItem for EffortItem {
    type Value = Option<Reasoning>;

    fn title(&self) -> SharedString {
        self.0.label().into()
    }

    fn value(&self) -> &Self::Value {
        &self.0.reasoning
    }
}

struct EffortPicker {
    model: String,
    mode: ApiMode,
    supported: bool,
    menu: Entity<SelectState<Vec<EffortItem>>>,
}

impl EffortPicker {
    fn new(
        backend: Backend,
        model: &str,
        mode: ApiMode,
        selected: Option<Reasoning>,
        w: &mut Window,
        cx: &mut App,
    ) -> Self {
        let choices = engine::reasoning_choices(backend, model, mode);
        let supported = !choices.is_empty();
        let index = engine::selected_effort(backend, model, &choices, selected);
        let items: Vec<_> = choices.into_iter().map(EffortItem).collect();
        let menu = cx.new(|cx| SelectState::new(items, index.map(IndexPath::new), w, cx));
        Self {
            model: model.into(),
            mode,
            supported,
            menu,
        }
    }

    fn render(&self, enabled: bool) -> Div {
        h_flex()
            .items_center()
            .gap(px(8.))
            .child(
                Label::new("思考强度")
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                Select::new(&self.menu)
                    .w(px(186.))
                    .placeholder("—")
                    .focus_ring(false)
                    .disabled(!enabled || !self.supported)
                    .accessibility_label("思考强度"),
            )
    }
}

pub(super) struct OptionsForm {
    pub(super) backend: Backend,
    provider: Entity<SelectState<Vec<String>>>,
    pub(super) drafts: config::Profiles,
    protocol: Menu,
    reasoning: bool,
    effort: EffortPicker,
    model: ModelPicker,
    models: Option<ModelLookup>,
    theme: Menu,
    target: Picker,
    source: Picker,
    enabled_sources: EnabledSources,
    fonts: super::typography::FontControls,
}

impl OptionsForm {
    pub(super) fn new(
        settings: &Settings,
        prefs: &Preferences,
        window: &mut Window,
        cx: &mut Context<Translator>,
    ) -> Self {
        let provider = cx.new(|cx| SelectState::new(Vec::<String>::new(), None, window, cx));
        let protocol = menu(
            protocols(settings.provider).to_vec(),
            protocol_name(settings.provider, settings.api_mode),
            window,
            cx,
        );
        let model = ModelPicker::new(&settings.model, window, cx);
        let theme = menu(MODES.to_vec(), mode_name(prefs.appearance), window, cx);
        let target = picker(&prefs.enabled_sources, false, window, cx);
        let fonts = super::typography::FontControls::new(prefs, window, cx);
        cx.subscribe_in(
            &provider,
            window,
            |this, _, event: &SelectEvent<Vec<String>>, w, cx| {
                let SelectEvent::Confirm(Some(name)) = event else {
                    return;
                };
                this.switch_provider(name, w, cx);
            },
        )
        .detach();
        cx.observe_in(&protocol, window, |this, _, w, cx| {
            this.discard_stale_models(w, cx);
            this.form.sync_effort(w, cx);
            cx.notify();
        })
        .detach();
        Self {
            drafts: Default::default(),
            backend: settings.provider,
            provider,
            protocol,
            reasoning: settings.reasoning,
            effort: EffortPicker::new(
                settings.provider,
                &settings.model,
                settings.api_mode,
                settings.effort,
                window,
                cx,
            ),
            model,
            models: None,
            theme,
            target,
            source: picker(&prefs.enabled_sources, true, window, cx),
            enabled_sources: prefs.enabled_sources.clone(),
            fonts,
        }
    }

    pub(super) fn model_name(&self, cx: &App) -> String {
        self.model.value(cx)
    }

    pub(super) fn cancel_models(&mut self) {
        self.models = None;
    }

    pub(super) fn api_mode(&self, cx: &App) -> ApiMode {
        if self.protocol.read(cx).selected_value() == Some(&PROTOCOLS[2]) {
            ApiMode::ResponsesWs
        } else if self.protocol.read(cx).selected_value() == Some(&PROTOCOLS[1]) {
            ApiMode::Responses
        } else {
            ApiMode::ChatCompletions
        }
    }

    pub(super) fn reasoning(&self) -> bool {
        self.reasoning
    }

    pub(super) fn effort(&self, cx: &App) -> Option<Reasoning> {
        if self.effort.model != self.model_name(cx) {
            return None;
        }
        self.effort
            .menu
            .read(cx)
            .selected_value()
            .copied()
            .flatten()
    }

    fn sync_effort(&mut self, w: &mut Window, cx: &mut App) -> bool {
        let model = self.model_name(cx);
        let mode = self.api_mode(cx);
        if model == self.effort.model && mode == self.effort.mode {
            return false;
        }
        self.effort = EffortPicker::new(self.backend, &model, mode, self.effort(cx), w, cx);
        true
    }

    fn set_connection(&mut self, settings: &Settings, window: &mut Window, cx: &mut App) {
        self.cancel_models();
        self.backend = settings.provider;
        self.model.reset(&settings.model, window, cx);
        self.reasoning = settings.reasoning;
        self.effort = EffortPicker::new(
            settings.provider,
            &settings.model,
            settings.api_mode,
            settings.effort,
            window,
            cx,
        );
        self.protocol.update(cx, |s, cx| {
            s.set_items(protocols(settings.provider).to_vec(), window, cx);
            s.set_selected_value(
                &protocol_name(settings.provider, settings.api_mode),
                window,
                cx,
            );
        });
    }

    pub(super) fn reset(
        &mut self,
        settings: &Settings,
        prefs: &Preferences,
        profiles: &config::Profiles,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.drafts = profiles.clone();
        if self.drafts.active.is_empty() {
            self.drafts.active = settings.provider.name().into();
        }
        let mut names: Vec<String> = PROVIDERS
            .iter()
            .map(|p| p.name)
            .chain([CUSTOM])
            .map(str::to_owned)
            .collect();
        for saved in std::iter::once(&self.drafts.active).chain(self.drafts.others.keys()) {
            if !names.contains(saved) {
                names.push(saved.clone());
            }
        }
        self.provider.update(cx, |s, cx| {
            s.set_items(names, window, cx);
            s.set_selected_value(&self.drafts.active, window, cx);
        });
        self.set_connection(settings, window, cx);
        self.theme.update(cx, |s, cx| {
            s.set_selected_value(&mode_name(prefs.appearance), window, cx)
        });
        self.enabled_sources = prefs.enabled_sources.clone();
        self.refresh_languages(&prefs.source, &prefs.target, window, cx);
        self.fonts.reset(prefs, window, cx);
    }

    fn refresh_languages(&self, source: &str, target: &str, w: &mut Window, cx: &mut App) {
        let mut source = allowed_source(&self.enabled_sources, source);
        let next = preferred_target(&self.enabled_sources, target, source).unwrap_or("");
        if next != target && source == next {
            source = AUTO.0;
        }
        refresh_picker(&self.source, &self.enabled_sources, true, source, w, cx);
        refresh_picker(&self.target, &self.enabled_sources, false, next, w, cx);
    }
    pub(super) fn preferences(&self, cx: &App) -> Preferences {
        let appearance = match self.theme.read(cx).selected_value().copied() {
            Some("深色") => Appearance::Dark,
            Some("浅色") => Appearance::Light,
            _ => Appearance::System,
        };
        let mut prefs = Preferences {
            appearance,
            enabled_sources: self.enabled_sources.clone(),
            source: self
                .source
                .read(cx)
                .selected_value()
                .copied()
                .unwrap_or(AUTO.0)
                .into(),
            target: self
                .target
                .read(cx)
                .selected_value()
                .copied()
                .unwrap_or("")
                .into(),
            ..Default::default()
        };
        self.fonts.write(&mut prefs, cx);
        prefs
    }
}

fn field(name: &'static str, control: impl IntoElement) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(6.))
        .child(Label::new(name).text_sm().font_weight(FontWeight::SEMIBOLD))
        .child(div().w_full().h(px(32.)).child(control))
}

fn menu_field<T: gpui_kit::component::select::SelectItem + 'static>(
    name: &'static str,
    state: &Entity<SelectState<Vec<T>>>,
) -> Div {
    field(
        name,
        Select::new(state)
            .w_full()
            .focus_ring(false)
            .accessibility_label(name),
    )
}

impl Translator {
    fn switch_provider(&mut self, name: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.form.drafts.active == name {
            return;
        }
        let current = self.draft(cx);
        let drafts = &mut self.form.drafts;
        drafts.others.insert(
            std::mem::replace(&mut drafts.active, name.to_string()),
            current,
        );
        let next = drafts.others.remove(name).unwrap_or_else(|| {
            let preset = PROVIDERS.iter().find(|p| p.name == name);
            Settings {
                provider: preset.map_or(Backend::Custom, |p| p.backend),
                endpoint: preset.map_or("", |p| p.endpoint).into(),
                model: preset.map_or("", |p| p.model).into(),
                ..Default::default()
            }
        });
        self.form.set_connection(&next, w, cx);
        self.endpoint
            .update(cx, |s, cx| s.set_value(next.endpoint, w, cx));
        self.api_key
            .update(cx, |s, cx| s.set_value(next.api_key, w, cx));
        self.notice = None;
        cx.notify();
    }

    fn source_list(&self, cx: &mut Context<Self>) -> Div {
        use gpui_kit::component::checkbox::Checkbox;
        let mut panel = v_flex()
            .gap(px(10.))
            .child(Label::new("源语言列表").font_weight(FontWeight::SEMIBOLD));
        for (group, items) in language::groups() {
            let n = items
                .iter()
                .filter(|l| self.form.enabled_sources.contains(l.2))
                .count();
            let all = n == items.len();
            let heading = Checkbox::new(group)
                .label(format!("{group}   {n} / {}", items.len()))
                .checked(all)
                .indeterminate(n > 0 && !all)
                .on_click(
                    cx.listener(move |this, _, w, cx| this.toggle_sources(items, !all, w, cx)),
                );
            let mut row = h_flex().flex_wrap().pl(px(20.)).gap_y(px(6.));
            for item in items {
                let Language(_, label, code, _) = *item;
                row = row.child(
                    div().w(px(154.)).child(
                        Checkbox::new(code)
                            .label(format!("{label}  {code}"))
                            .checked(self.form.enabled_sources.contains(code))
                            .on_click(cx.listener(move |this, on, w, cx| {
                                this.toggle_sources(std::slice::from_ref(item), *on, w, cx)
                            })),
                    ),
                );
            }
            panel = panel.child(v_flex().gap(px(6.)).child(heading).child(row));
        }
        panel.child(
            Label::new(if self.form.enabled_sources.is_empty() {
                "请启用至少一种语言以进行翻译"
            } else {
                "自动检测始终可用"
            })
            .text_sm()
            .text_color(cx.theme().muted_foreground),
        )
    }
    pub(super) fn toggle_sources(
        &mut self,
        items: &[Language],
        on: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for &Language(_, _, code, _) in items {
            if on {
                self.form.enabled_sources.insert(code.into());
            } else {
                self.form.enabled_sources.remove(code);
            }
        }
        let selected = self
            .form
            .source
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or(AUTO.0);
        let target = self
            .form
            .target
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or("");
        self.form.refresh_languages(selected, target, w, cx);
        cx.notify();
    }
    pub(super) fn render_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let row = || h_flex().w_full().items_start().gap(px(14.));
        v_flex()
            .flex_1()
            .min_h_0()
            .child(page_header("NextAI Translator · 设置", cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .id("settings-scroll")
                    .child(
                        v_flex()
                            .p(px(24.))
                            .gap(px(16.))
                            .child(self.update_panel(cx))
                            .child(
                                row()
                                    .child(menu_field("默认服务提供商", &self.form.provider))
                                    .child(field(
                                        "API 协议",
                                        Select::new(&self.form.protocol)
                                            .w_full()
                                            .focus_ring(false)
                                            .disabled(self.form.backend.native_only())
                                            .accessibility_label("API 协议"),
                                    )),
                            )
                            .child(field(
                                "API 地址",
                                Input::new(&self.endpoint)
                                    .focus_bordered(false)
                                    .aria_label("API 地址"),
                            ))
                            .child(field(
                                "API 密钥",
                                Input::new(&self.api_key)
                                    .focus_bordered(false)
                                    .aria_label("API 密钥")
                                    .mask_toggle(),
                            ))
                            .child(self.render_models(cx))
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap(px(14.))
                                    .child(
                                        div().flex_1().child(
                                            Switch::new("reasoning")
                                                .label("思考模型")
                                                .checked(self.form.reasoning)
                                                .on_change(cx.listener(|this, enabled, _, cx| {
                                                    this.form.reasoning = *enabled;
                                                    cx.notify();
                                                })),
                                        ),
                                    )
                                    .child(self.form.effort.render(self.form.reasoning)),
                            )
                            .child(div().w_full().h(px(1.)).bg(cx.theme().border.opacity(0.65)))
                            .child(
                                row()
                                    .child(field(
                                        "默认来源语言",
                                        Select::new(&self.form.source)
                                            .w_full()
                                            .focus_ring(false)
                                            .menu_max_h(px(230.))
                                            .search_placeholder("搜索语言")
                                            .accessibility_label("默认来源语言"),
                                    ))
                                    .child(field(
                                        "默认目标语言",
                                        Select::new(&self.form.target)
                                            .w_full()
                                            .focus_ring(false)
                                            .menu_max_h(px(230.))
                                            .search_placeholder("搜索语言")
                                            .accessibility_label("默认目标语言"),
                                    )),
                            )
                            .child(self.source_list(cx))
                            .child(menu_field("外观", &self.form.theme))
                            .child(self.form.fonts.render()),
                    ),
            )
    }
}
