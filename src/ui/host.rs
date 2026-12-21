use super::{Launch, PageRoot};
use crate::config::{self, Appearance};
use gpui_kit::{
    component::{ActiveTheme, Theme, ThemeMode, TitleBar, h_flex, label::Label, v_flex},
    prelude::*,
    *,
};
use nsh_platform_gpui::{App as NshApp, AppOptions, AppView, Root};
use std::sync::{Arc, Mutex};

pub(super) enum Command {
    Appearance(Appearance),
    Quit,
}

pub struct Shell {
    surface: Entity<AppView>,
    icon: Arc<Image>,
    appearance: Appearance,
    acrylic: bool,
}

fn apply(mode: Appearance, window: &mut Window, cx: &mut App) {
    let theme = match mode {
        Appearance::System => ThemeMode::from(window.appearance()),
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    };
    crate::backdrop::set_dark_mode(window, theme.is_dark());
    Theme::change(theme, Some(window), cx);
}

pub fn view(window: &mut Window, cx: &mut App) -> Entity<Shell> {
    let acrylic = crate::backdrop::enable_acrylic(window);
    configured_view(window, cx, config::load(), acrylic, true)
}

pub(super) fn configured_view(
    window: &mut Window,
    cx: &mut App,
    loaded: super::Loaded,
    acrylic: bool,
    check_updates: bool,
) -> Entity<Shell> {
    gpui_kit::component::set_locale("zh-CN");
    let appearance = loaded
        .as_ref()
        .map(|(_, prefs, _)| prefs.appearance)
        .unwrap_or_default();
    apply(appearance, window, cx);
    let mut fonts = cx.text_system().all_font_names();
    fonts.retain(|name| !name.is_empty() && !name.starts_with(['@', '.']));
    fonts.sort_unstable_by_key(|name| name.to_lowercase());
    fonts.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    let (commands, receiver) = async_channel::unbounded();
    let launch = Launch {
        loaded: Mutex::new(Some(loaded)),
        fonts,
        commands,
        acrylic,
        check_updates,
    };
    let options = AppOptions {
        app_id: "com.jamesflare.nextai-translator".into(),
        title: "NextAI Translator".into(),
        transparent: true,
        appearance: appearance.into(),
        context: nsh_core::element::EngineContext::default().with(launch),
        ..Default::default()
    };
    let surface = cx.new(|cx| AppView::new(options, window, cx));
    surface.read(cx).load(NshApp::Rust(Root::of::<PageRoot>()));
    window.focus(&surface.focus_handle(cx), cx);
    cx.new(|cx| {
        cx.observe_window_appearance(window, |this: &mut Shell, window, cx| {
            if this.appearance == Appearance::System {
                apply(this.appearance, window, cx);
                cx.notify();
            } else {
                crate::backdrop::set_dark_mode(window, cx.theme().is_dark());
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(command) = receiver.recv().await {
                if this
                    .update_in(cx, |this, window, cx| match command {
                        Command::Appearance(mode) => {
                            this.appearance = mode;
                            apply(mode, window, cx);
                            cx.notify();
                        }
                        Command::Quit => cx.quit(),
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Shell {
            surface,
            appearance,
            acrylic,
            icon: Arc::new(Image::from_bytes(
                ImageFormat::Ico,
                include_bytes!("../../assets/nextai.ico").to_vec(),
            )),
        }
    })
}

impl From<Appearance> for nsh_core::platform::Appearance {
    fn from(value: Appearance) -> Self {
        match value {
            Appearance::System => Self::System,
            Appearance::Light => Self::Light,
            Appearance::Dark => Self::Dark,
        }
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (tint, opacity) = if theme.is_dark() {
            (0.45, 0.80)
        } else {
            (0.12, 0.85)
        };
        let surface = theme.background.blend(theme.secondary.alpha(tint));
        v_flex()
            .size_full()
            .text_color(theme.foreground)
            .bg(surface.opacity(if self.acrylic { opacity } else { 1.0 }))
            .child(
                TitleBar::new()
                    .bg(transparent_black())
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(img(self.icon.clone()).size(px(16.)))
                            .child(Label::new("NextAI Translator").text_sm()),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(self.surface.clone()),
            )
    }
}
