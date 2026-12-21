mod models;
use super::*;
use crate::{
    config::{Appearance, DEFAULT_FONT, FONT_SIZES},
    engine::ApiMode,
    provider::{Backend, CUSTOM, PROVIDERS},
};
use models::Models;
use nsh_base::{SelectItem, checkbox, switch};
use rig::catalog::ReasoningChoice;

const MODES: [&str; 3] = ["跟随系统", "浅色", "深色"];
const PROTOCOLS: [&str; 3] = [
    "Chat Completions（SSE）",
    "Responses（SSE）",
    "Responses（WebSocket）",
];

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

fn options(items: &[&'static str]) -> Vec<SelectItem> {
    items.iter().map(|&s| SelectItem::new(s, s)).collect()
}

#[derive(Clone, Copy)]
struct OptionsForm {
    app: Translator,
    prefs: Signal<Preferences>,
    connection: Signal<Settings>,
    provider: Signal<String>,
    drafts: Stored<Profiles>,
    efforts: Signal<Vec<ReasoningChoice>>,
    reveal_key: Signal<bool>,
    models: Models,
}

impl OptionsForm {
    fn new(app: Translator) -> Self {
        let settings = app.settings.get();
        let mut drafts = app.profiles.get();
        if drafts.active.is_empty() {
            drafts.active = settings.provider.name().into();
        }
        let form = Self {
            app,
            prefs: signal(app.preferences.get()),
            connection: signal_with(settings, SignalEquals::Never),
            provider: signal(drafts.active.clone()),
            drafts: stored(drafts),
            efforts: signal_with(Vec::new(), SignalEquals::Never),
            reveal_key: signal(false),
            models: Models::new(),
        };
        form.sync_effort();
        form
    }

    fn sync_effort(self) {
        let choices = self
            .connection
            .with(|s| engine::reasoning_choices(s.provider, &s.model, s.api_mode));
        self.connection.update(|s| {
            s.effort = engine::selected_effort(s.provider, &s.model, &choices, s.effort)
                .and_then(|ix| choices[ix].reasoning);
        });
        self.efforts.set(choices);
    }

    fn draft(self) -> Settings {
        let mut settings = self.connection.get();
        settings.endpoint = settings.endpoint.trim().into();
        settings.api_key = settings.api_key.trim().into();
        settings
    }

    fn switch_provider(self, name: &str) {
        if self.provider.with(|current| current == name) {
            return;
        }
        let current = self.draft();
        let next = self.drafts.with(|drafts| {
            drafts.others.insert(
                std::mem::replace(&mut drafts.active, name.to_owned()),
                current,
            );
            drafts.others.remove(name).unwrap_or_else(|| {
                let preset = PROVIDERS.iter().find(|p| p.name == name);
                Settings {
                    provider: preset.map_or(Backend::Custom, |p| p.backend),
                    endpoint: preset.map_or("", |p| p.endpoint).into(),
                    model: preset.map_or("", |p| p.model).into(),
                    ..Default::default()
                }
            })
        });
        self.models.reset();
        self.reveal_key.set(false);
        self.provider.set(name.to_owned());
        self.connection.set(next);
        self.sync_effort();
        self.app.notice.set(None);
    }

    fn save(self) {
        let settings = self.draft();
        let prefs = self.prefs.get();
        let app = self.app;
        if prefs.source == prefs.target {
            app.notice
                .set(Some("默认来源语言和目标语言不能相同。".into()));
            return;
        }
        let profiles = self.drafts.get();
        let result = std::iter::once(&settings)
            .chain(profiles.others.values())
            .try_for_each(|s| app.check_origin(s))
            .and_then(|_| config::save(&settings, &prefs, &profiles));
        if let Err(error) = result {
            app.notice.set(Some(error));
            return;
        }
        let old = app.preferences.get();
        let changed = old.enabled_sources != prefs.enabled_sources;
        let defaults = old.target != prefs.target || old.source != prefs.source;
        if defaults
            || (changed && allowed_source(&prefs.enabled_sources, app.target.get()) == AUTO.0)
        {
            app.manual_target.replace(false);
        }
        if (changed || defaults) && !app.manual_target.get() {
            app.target.set(language(&prefs.target).map_or("", |l| l.0));
        }
        if changed {
            app.detected_source.set(None);
            app.detector.replace(Arc::new(
                app.detector.get().reconfigured(&prefs.enabled_sources),
            ));
            app.source
                .set(allowed_source(&prefs.enabled_sources, app.source.get()));
        }
        if prefs.appearance != old.appearance {
            set_color_scheme(prefs.appearance.into());
            let _ = launch()
                .commands
                .try_send(host::Command::Appearance(prefs.appearance));
        }
        app.preferences.set(prefs);
        app.profiles.replace(profiles);
        app.settings.set(settings);
        app.back();
    }

    fn provider_row(self) -> View {
        let names = self.drafts.with(|drafts| {
            let mut names: Vec<String> = PROVIDERS
                .iter()
                .map(|p| p.name)
                .chain([CUSTOM])
                .map(str::to_owned)
                .collect();
            for name in std::iter::once(&drafts.active).chain(drafts.others.keys()) {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
            names
                .into_iter()
                .map(|s| SelectItem::new(s.clone(), s))
                .collect::<Vec<_>>()
        });
        row()
            .gap(px(14.))
            .child(field(
                "默认服务提供商",
                picker(
                    "provider",
                    "默认服务提供商",
                    move || names.clone(),
                    move || self.provider.get(),
                    move |name| self.switch_provider(name),
                )
                .size_full(),
            ))
            .child(field(
                "API 协议",
                picker(
                    "protocol",
                    "API 协议",
                    move || self.connection.with(|s| options(protocols(s.provider))),
                    move || {
                        self.connection
                            .with(|s| protocol_name(s.provider, s.api_mode).into())
                    },
                    move |name| {
                        self.models.reset();
                        self.connection.update(|s| {
                            s.api_mode = if name == PROTOCOLS[2] {
                                ApiMode::ResponsesWs
                            } else if name == PROTOCOLS[1] {
                                ApiMode::Responses
                            } else {
                                ApiMode::ChatCompletions
                            }
                        });
                        self.sync_effort();
                    },
                )
                .disabled(move || self.connection.with(|s| s.provider.native_only()))
                .size_full(),
            ))
    }

    fn connection_field(self, secret: bool) -> View {
        let (label, id) = if secret {
            ("API 密钥", "api-key")
        } else {
            ("API 地址", "endpoint")
        };
        let focused = signal(false);
        let field_input = input()
            .test_id(id)
            .label(label)
            .value(move || {
                self.connection.with(|s| {
                    if secret {
                        s.api_key.clone()
                    } else {
                        s.endpoint.clone()
                    }
                })
            })
            .masked(move || secret && !self.reveal_key.get())
            .auto_focus(!secret)
            .on_focus(move || focused.set(true))
            .on_blur(move || focused.set(false))
            .on_change(move |value: &str| {
                self.models.reset();
                self.connection.update(|s| {
                    if secret {
                        s.api_key = value.into();
                    } else {
                        s.endpoint = value.into();
                    }
                });
            })
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .px(px(9.))
            .text_size(px(13.));
        let mut frame = row()
            .size_full()
            .bg(field_background)
            .rounded(px(6.))
            .border_1()
            .border_color(move || {
                if focused.get() {
                    focus_border()
                } else {
                    border()
                }
            })
            .child(field_input);
        if secret {
            frame = frame.child(dynamic(move || {
                let shown = self.reveal_key.get();
                icon_button(
                    "show-key",
                    if shown {
                        IconName::EyeOff
                    } else {
                        IconName::Eye
                    },
                    if shown {
                        "隐藏密钥"
                    } else {
                        "显示密钥"
                    },
                    move || self.reveal_key.set(!shown),
                )
                .mr(px(3.))
            }));
        }
        field(label, frame)
    }

    fn reasoning(self) -> View {
        let current = move || self.connection.with(|s| s.reasoning);
        row().w_full().gap(px(14.))
            .child(view().flex_1().child(switch().test_id("reasoning").accessibility_label("思考模型")
                .flex_row().items_center().gap(px(9.)).cursor_pointer()
                .checked(current).on_change(move |checked: &bool| self.connection.update(|s| s.reasoning = *checked))
                .track_class("flex-row w-[36px] h-[20px] rounded-[10px] p-[2px] bg-muted-foreground/50 checked:bg-primary checked:justify-end")
                .thumb_class("w-[16px] h-[16px] rounded-[8px] bg-background")
                .child(control_text("思考模型").font_weight(FontWeight::SEMIBOLD))))
            .child(control_text("思考强度").font_weight(FontWeight::SEMIBOLD))
            .child(picker("effort", "思考强度", move || self.efforts.with(|choices| choices.iter().enumerate()
                .map(|(i, choice)| SelectItem::new(i.to_string(), choice.label().to_string())).collect()),
                move || {
                    let effort = self.connection.with(|s| s.effort);
                    self.efforts.with(|choices| choices.iter().position(|c| c.reasoning == effort)
                        .map(|i| i.to_string()).unwrap_or_default())
                },
                move |key| {
                    if let Ok(index) = key.parse::<usize>() {
                        let effort = self.efforts.with(|choices| choices.get(index).and_then(|c| c.reasoning));
                        self.connection.update(|s| s.effort = effort);
                    }
                })
                .disabled(move || !current() || self.efforts.with(Vec::is_empty))
                .w(px(186.)).h(px(32.)))
    }

    fn language_row(self) -> View {
        row()
            .gap(px(14.))
            .child(field(
                "默认来源语言",
                language_picker(
                    "default-source",
                    "默认来源语言",
                    PickerLayout::Field,
                    self.prefs,
                    Some(|| AUTO.1.to_owned()),
                    move || self.prefs.with(|p| p.source.clone()),
                    move |v| self.prefs.update(|p| p.source = v.into()),
                )
                .size_full(),
            ))
            .child(field(
                "默认目标语言",
                language_picker(
                    "default-target",
                    "默认目标语言",
                    PickerLayout::Field,
                    self.prefs,
                    None::<fn() -> String>,
                    move || self.prefs.with(|p| p.target.clone()),
                    move |v| self.prefs.update(|p| p.target = v.into()),
                )
                .size_full(),
            ))
    }

    fn toggle_sources(self, items: &[Language], on: bool) {
        self.prefs.update(|prefs| {
            for &Language(_, _, code, _) in items {
                if on {
                    prefs.enabled_sources.insert(code.into());
                } else {
                    prefs.enabled_sources.remove(code);
                }
            }
            normalize(prefs);
        });
    }

    fn source_option(
        self,
        name: &'static str,
        items: &'static [Language],
        group: bool,
    ) -> impl IntoElement {
        let count = move || {
            self.prefs.with(|p| {
                items
                    .iter()
                    .filter(|l| p.enabled_sources.contains(l.2))
                    .count()
            })
        };
        let all = move || count() == items.len();
        let partial = move || count() > 0 && !all();
        checkbox().test_id(name).flex_row().items_center().gap(px(6.)).cursor_pointer()
            .checked(all).indeterminate(partial)
            .on_change(move |_: &bool| self.toggle_sources(items, !all()))
            .indicator_style(|s| s.size(px(16.)).rounded(px(4.)).border_1().items_center().justify_center())
            .indicator_class("border-input checked:bg-primary checked:border-primary indeterminate:bg-primary indeterminate:border-primary")
            .indicator(dynamic(move || {
                (count() > 0).then(|| icon(if all() { IconName::Check } else { IconName::Minus })
                    .size(px(12.)).text_color(|| theme().primary_foreground))
            }))
            .child(control_text(if group { name } else { items[0].1 }))
            .child(text(move || if group {
                SharedString::from(format!("{} / {}", count(), items.len()))
            } else {
                items[0].2.into()
            }).text_size(px(12.)).text_color(muted))
    }

    fn source_list(self) -> View {
        let mut panel = view()
            .gap(px(12.))
            .child(text("源语言列表").font_weight(FontWeight::SEMIBOLD));
        for (group, items) in language::groups() {
            let mut list = view().flex_row().flex_wrap().pl(px(21.)).gap_y(px(9.));
            for item in items {
                list = list.child(view().w(px(151.)).child(self.source_option(
                    item.2,
                    std::slice::from_ref(item),
                    false,
                )));
            }
            panel = panel.child(
                view()
                    .gap(px(9.))
                    .child(self.source_option(group, items, true))
                    .child(list),
            );
        }
        panel.child(
            text(move || {
                SharedString::from(if self.prefs.with(|p| p.enabled_sources.is_empty()) {
                    "请启用至少一种语言以进行翻译"
                } else {
                    "自动检测始终可用"
                })
            })
            .text_size(px(12.))
            .text_color(muted),
        )
    }

    fn appearance(self) -> View {
        let mut fonts = launch().fonts.clone();
        for name in [
            DEFAULT_FONT.to_owned(),
            self.prefs.with(|p| p.font_family.clone()),
        ] {
            if !fonts.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
                fonts.push(name);
            }
        }
        let names: Vec<_> = fonts
            .into_iter()
            .map(|s| SelectItem::new(s.clone(), s))
            .collect();
        view()
            .gap(px(16.))
            .child(field(
                "外观",
                picker(
                    "appearance",
                    "外观",
                    || options(&MODES),
                    move || self.prefs.with(|p| mode_name(p.appearance).into()),
                    move |name| {
                        self.prefs.update(|p| {
                            p.appearance = match name {
                                "深色" => Appearance::Dark,
                                "浅色" => Appearance::Light,
                                _ => Appearance::System,
                            }
                        })
                    },
                )
                .size_full(),
            ))
            .child(
                row()
                    .gap(px(14.))
                    .child(field(
                        "字体",
                        picker(
                            "font",
                            "字体",
                            move || names.clone(),
                            move || self.prefs.with(|p| p.font_family.clone()),
                            move |name| self.prefs.update(|p| p.font_family = name.into()),
                        )
                        .searchable(true)
                        .search_placeholder("搜索字体")
                        .size_full(),
                    ))
                    .child(
                        view().w(px(120.)).child(field(
                            "正文字号 (px)",
                            picker(
                                "font-size",
                                "正文字号",
                                || {
                                    FONT_SIZES
                                        .map(|n| SelectItem::new(n.to_string(), n.to_string()))
                                        .collect()
                                },
                                move || self.prefs.with(|p| p.font_size.to_string()),
                                move |value| {
                                    if let Ok(size) = value.parse()
                                        && FONT_SIZES.contains(&size)
                                    {
                                        self.prefs.update(|p| p.font_size = size);
                                    }
                                },
                            )
                            .size_full(),
                        )),
                    ),
            )
    }
}

impl Translator {
    fn check_origin(&self, draft: &Settings) -> Result<(), String> {
        let settings = self.settings.get();
        let profiles = self.profiles.get();
        let mut matching = std::iter::once(&settings)
            .chain(profiles.others.values())
            .filter(|s| {
                !draft.api_key.trim().is_empty() && s.api_key.trim() == draft.api_key.trim()
            });
        let Some(first) = matching.next() else {
            return Ok(());
        };
        if matching.any(|s| models::validate_draft_origin(s, draft).is_ok()) {
            return Ok(());
        }
        models::validate_draft_origin(first, draft)
    }

    pub(super) fn settings_page(self) -> impl IntoElement {
        let form = OptionsForm::new(self);
        view()
            .size_full()
            .child(page_header("NextAI Translator · 设置"))
            .child(
                scroll()
                    .test_id("settings-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .child(
                        view()
                            .w_full()
                            .px(px(18.))
                            .py(px(22.))
                            .gap(px(16.))
                            .child(self.update_panel())
                            .child(form.provider_row())
                            .child(form.connection_field(false))
                            .child(form.connection_field(true))
                            .child(form.model_field())
                            .child(form.reasoning())
                            .child(view().h(px(1.)).bg(border))
                            .child(form.language_row())
                            .child(form.source_list())
                            .child(form.appearance()),
                    ),
            )
            .child(self.notice())
            .child(
                self.footer().child(view().flex_1()).child(
                    primary("save", "保存", move || form.save()).child(control_text("保存")),
                ),
            )
    }
}
