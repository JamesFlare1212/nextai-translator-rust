#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("NextAI Translator is a Windows desktop application.");

mod backdrop;
mod config;
mod engine;
mod history;
#[cfg(test)]
mod live_tests;
mod native_window;
mod provider;
mod ui;
mod updater;

use gpui_kit::{base::Root, component::TitleBar, *};

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let min_size = size(px(540.), px(600.));
            let bounds = Bounds::centered(None, size(min_size.width, px(700.)), cx);
            let window = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(min_size),
                    window_background: backdrop::GPUI_COMPOSITED_BACKGROUND,
                    titlebar: Some(TitlebarOptions {
                        title: Some("NextAI Translator".into()),
                        ..TitleBar::title_bar_options()
                    }),
                    ..TitleBar::window_options()
                },
                |window, cx| {
                    native_window::install_restore_fix(window);
                    let view = ui::view(window, cx);
                    cx.new(|cx| Root::new(view, window, cx).bg(transparent_black()))
                },
            );
            cx.spawn(async move |cx| {
                window.await.expect("Could not open the translation window");
                cx.update(|cx| cx.activate(true));
            })
            .detach();
        });
}
