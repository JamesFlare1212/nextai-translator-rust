use super::{Settings, config, host};
use gpui_kit::{
    self as gpui, AppContext, HeadlessAppContext, InputEvent, MouseButton, ScrollDelta,
    ScrollEvent, Styled, point, px, size,
    test::{TestEventExt, TestWindowExt},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

fn render_until(
    cx: &mut HeadlessAppContext,
    handle: gpui::AnyWindowHandle,
    mut ready: impl FnMut(&mut HeadlessAppContext) -> bool,
) {
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        cx.advance_clock(Duration::from_millis(16));
        cx.update_window(handle, |_, w, cx| w.render_frame(cx))
            .unwrap();
        if ready(cx) {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "GPUI did not render the expected state"
        );
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn editor_bounds(w: &gpui::Window) -> Option<gpui::Bounds<gpui::ScaledPixels>> {
    let scale = w.scale_factor();
    let width = (f32::from(w.viewport_size().width) - 36.) * scale;
    w.painted_quads()
        .into_iter()
        .find(|q| {
            (q.bounds.size.width.0 - width).abs() < 2.
                && q.bounds.size.height.0 > 180. * scale
                && q.corner_radii.top_left.0 > 0.
        })
        .map(|q| q.bounds)
}

fn check_toolbar_alignment(cx: &mut HeadlessAppContext, handle: gpui::AnyWindowHandle) {
    let mut controls = cx
        .update_window(handle, |_, w, _| {
            let top = editor_bounds(w).unwrap().top();
            let scale = w.scale_factor();
            w.painted_quads()
                .into_iter()
                .filter(|q| {
                    q.bounds.bottom() < top
                        && q.bounds.size.width.0 > 60. * scale
                        && q.bounds.size.height.0 > 24. * scale
                        && q.corner_radii.top_left.0 > 0.
                })
                .map(|q| q.bounds)
                .collect::<Vec<_>>()
        })
        .unwrap();
    controls.sort_by_key(|r| r.left().0 as u32);
    controls.dedup();
    assert_eq!(controls.len(), 3, "{controls:?}");
    assert_eq!(controls[0].size, controls[1].size);
    let translate = controls[2];
    render_until(cx, handle, |cx| {
        let image = cx.capture_screenshot(handle).unwrap();
        let x = translate.left().0 as u32 + 8;
        let y = translate.center().y.0 as u32;
        image.get_pixel(x, y).0[0] < 100
    });
    let image = cx.capture_screenshot(handle).unwrap();
    for rect in controls {
        let x0 = rect.left().0 as u32 + 8;
        let y0 = rect.top().0 as u32 + 8;
        let bg = image.get_pixel(x0, y0).0[0];
        let mut ink = (u32::MAX, 0, u32::MAX, 0);
        for y in y0..rect.bottom().0 as u32 - 8 {
            for x in x0..rect.right().0 as u32 - 8 {
                if image.get_pixel(x, y).0[0].abs_diff(bg) > 180 {
                    ink = (ink.0.min(x), ink.1.max(x), ink.2.min(y), ink.3.max(y));
                }
            }
        }
        assert!(ink.0 < ink.1, "missing label in {rect:?}");
        let dx = (ink.0 + ink.1 + 1) as f32 / 2. - rect.center().x.0;
        let dy = (ink.2 + ink.3 + 1) as f32 / 2. - rect.center().y.0;
        assert!(
            dx.abs() <= 2. && dy.abs() <= 1.5,
            "{rect:?} {ink:?} offset ({dx}, {dy})"
        );
    }
}

#[test]
#[ignore = "需要在 Windows 桌面上单独运行"]
fn native_editor_appears_without_input_or_manual_redraw() {
    use std::{cell::Cell, rc::Rc};

    let painted = Rc::new(Cell::new(false));
    let result = painted.clone();
    gpui::application()
        .with_assets(gpui::assets::AllAssets)
        .run(move |cx| {
            gpui::init(cx);
            let window = cx.open_window(
                gpui::WindowOptions {
                    focus: false,
                    ..crate::window_options(cx)
                },
                |w, cx| {
                    let acrylic = crate::backdrop::enable_acrylic(w);
                    let shell =
                        host::configured_view(w, cx, Ok(Default::default()), acrylic, false);
                    cx.new(|cx| gpui::base::Root::new(shell, w, cx).bg(gpui::transparent_black()))
                },
            );
            cx.spawn(async move |cx| {
                let handle = window.await.expect("open Windows test window");
                let start = Instant::now();
                while start.elapsed() < Duration::from_secs(10) {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    if handle
                        .update(cx, |_, w, _| editor_bounds(w).is_some())
                        .unwrap()
                    {
                        result.set(true);
                        break;
                    }
                }
                handle.update(cx, |_, w, _| w.remove_window()).unwrap();
            })
            .detach();
        });
    assert!(painted.get(), "the native window never painted its editor");
}

fn open_window(endpoint: String) -> (HeadlessAppContext, gpui::AnyWindowHandle) {
    let mut cx = HeadlessAppContext::with_platform(
        gpui::platform::current_text_system(),
        Arc::new(gpui::assets::AllAssets),
        gpui::platform::current_headless_renderer,
    );
    cx.update(gpui::init);
    let handle = cx
        .open_window(size(px(540.), px(600.)), move |w, cx| {
            let prefs = config::Preferences {
                appearance: config::Appearance::Light,
                ..Default::default()
            };
            let settings = Settings {
                endpoint,
                ..Default::default()
            };
            let inner = host::configured_view(
                w,
                cx,
                Ok((settings, prefs, Default::default())),
                false,
                false,
            );
            cx.new(|cx| gpui::base::Root::new(inner, w, cx).bg(gpui::transparent_black()))
        })
        .unwrap()
        .into();
    cx.simulate_window_scale_factor_change(handle, 1.5);
    wait_for_editor(&mut cx, handle, true);
    (cx, handle)
}

fn wait_for_editor(cx: &mut HeadlessAppContext, handle: gpui::AnyWindowHandle, visible: bool) {
    render_until(cx, handle, |cx| {
        cx.update_window(handle, |_, w, _| editor_bounds(w).is_some() == visible)
            .unwrap()
    });
}

fn click(cx: &mut HeadlessAppContext, handle: gpui::AnyWindowHandle, x: f32, y: f32) {
    cx.update_window(handle, |_, w, cx| {
        let p = point(px(x), px(y));
        w.pointer_move(p, None, cx);
        w.pointer_down(p, MouseButton::Left, cx);
        w.pointer_up(p, MouseButton::Left, cx);
    })
    .unwrap();
}

fn isolated_profile(test: impl FnOnce()) {
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if std::env::var("NEXTAI_PROFILE_TEST").as_deref() == Ok(name) {
        return test();
    }
    let dir = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env("NEXTAI_PROFILE_TEST", name)
        .env("APPDATA", dir.path())
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && log.contains("1 passed"),
        "{log}{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn editor_keeps_selection_and_undo_across_settings_and_history() {
    isolated_profile(|| {
        let (mut cx, handle) = open_window("http://127.0.0.1:1".into());
        cx.update_window(handle, |_, w, cx| w.input("12345", cx))
            .unwrap();
        for settings in [true, false] {
            let round_trip = |cx: &mut HeadlessAppContext| {
                if settings {
                    cx.update_window(handle, |_, w, cx| w.press("ctrl-,", cx))
                        .unwrap();
                } else {
                    click(cx, handle, 513., 579.);
                }
                wait_for_editor(cx, handle, false);
                cx.update_window(handle, |_, w, cx| w.press("escape", cx))
                    .unwrap();
                wait_for_editor(cx, handle, true);
            };
            cx.update_window(handle, |_, w, cx| {
                for key in ["ctrl-a", "right", "left", "left", "shift-left", "ctrl-c"] {
                    w.press(key, cx);
                }
            })
            .unwrap();
            let clipboard = |cx: &mut HeadlessAppContext| {
                cx.update(|cx| cx.read_from_clipboard().and_then(|s| s.text()))
            };
            render_until(&mut cx, handle, |cx| clipboard(cx).as_deref() == Some("3"));
            round_trip(&mut cx);
            cx.update_window(handle, |_, w, cx| {
                w.input("9", cx);
                w.press("ctrl-a", cx);
                w.press("ctrl-c", cx);
            })
            .unwrap();
            render_until(&mut cx, handle, |cx| clipboard(cx).as_deref() != Some("3"));
            assert_eq!(clipboard(&mut cx).as_deref(), Some("12945"));
            round_trip(&mut cx);
            cx.update_window(handle, |_, w, cx| {
                w.press("ctrl-z", cx);
                w.press("ctrl-a", cx);
                w.press("ctrl-c", cx);
            })
            .unwrap();
            render_until(&mut cx, handle, |cx| {
                clipboard(cx).as_deref() == Some("12345")
            });
        }
        cx.update_window(handle, |_, w, _| w.remove_window())
            .unwrap();
        cx.run_until_parked();
    });
}

#[test]
fn source_viewport_keeps_the_last_line_visible() {
    let (mut cx, handle) = open_window("http://127.0.0.1:1".into());
    let scale = 1.5;
    let frame = cx
        .update_window(handle, |_, w, _| editor_bounds(w))
        .unwrap()
        .unwrap();
    cx.update_window(handle, |_, w, cx| {
        for _ in 0..40 {
            w.press("shift-enter", cx);
        }
        w.input("END", cx);
        w.press("ctrl-a", cx);
        w.press("ctrl-c", cx);
        w.press("right", cx);
    })
    .unwrap();
    let expected = "\n".repeat(40) + "END";
    render_until(&mut cx, handle, |cx| {
        cx.update(|cx| cx.read_from_clipboard().and_then(|s| s.text()).as_ref() == Some(&expected))
    });
    let image = cx.capture_screenshot(handle).unwrap();
    assert_eq!(image.dimensions(), (810, 900));
    let bottom = frame.bottom().0 as u32;
    let left = frame.left().0 as u32;
    let ink = (bottom - 55..bottom - 10)
        .flat_map(|y| (left + 14..left + 100).map(move |x| (x, y)))
        .filter(|&(x, y)| image.get_pixel(x, y).0[0] < 100)
        .count();
    assert!(ink > 40, "missing last line in {frame:?}");
    check_toolbar_alignment(&mut cx, handle);
    cx.update_window(handle, |_, w, cx| {
        let position = point(px(200.), px(215.));
        w.pointer_move(position, None, cx);
        w.dispatch_event(
            ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.), px(360.))),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
    })
    .unwrap();
    let thumb = point(
        px(frame.right().0 / scale - 5.),
        px(frame.center().y.0 / scale),
    );
    let thumb_in_middle = |cx: &mut HeadlessAppContext| {
        let image = cx.capture_screenshot(handle).unwrap();
        let p = thumb.scale(scale);
        image.get_pixel(p.x.0 as u32, p.y.0 as u32).0[0] < 180
    };
    render_until(&mut cx, handle, thumb_in_middle);
    render_until(&mut cx, handle, |cx| !thumb_in_middle(cx));
    cx.update_window(handle, |_, w, cx| w.pointer_move(thumb, None, cx))
        .unwrap();
    render_until(&mut cx, handle, thumb_in_middle);
    cx.update_window(handle, |_, w, cx| {
        w.drag(
            thumb,
            point(thumb.x, px(frame.bottom().0 / scale - 10.)),
            cx,
        );
    })
    .unwrap();
    render_until(&mut cx, handle, |cx| !thumb_in_middle(cx));
    cx.update_window(handle, |_, w, cx| {
        w.press("ctrl-a", cx);
        w.input("short", cx);
        w.press("ctrl-a", cx);
        w.press("ctrl-c", cx);
    })
    .unwrap();
    render_until(&mut cx, handle, |cx| {
        cx.update(|cx| cx.read_from_clipboard().and_then(|s| s.text()).as_deref() == Some("short"))
    });
    cx.update_window(handle, |_, w, _| w.remove_window())
        .unwrap();
    cx.run_until_parked();
}

#[test]
fn dictionary_history_shows_four_sense_labels_in_the_minimum_window() {
    isolated_profile(|| {
        crate::history::record(crate::history::Entry {
            original: "light".into(),
            translated: super::dictionary::SAMPLE.into(),
            source: super::ENGLISH.into(),
            target: super::CHINESE.into(),
        })
        .unwrap();
        let (mut cx, handle) = open_window("http://127.0.0.1:1".into());
        click(&mut cx, handle, 513., 579.);
        wait_for_editor(&mut cx, handle, false);
        click(&mut cx, handle, 498., 118.);
        wait_for_editor(&mut cx, handle, true);
        render_until(&mut cx, handle, |cx| {
            let image = cx.capture_screenshot(handle).unwrap();
            let mut labels = 0;
            let mut height = 0;
            for y in 585..837 {
                let tinted = (55..130)
                    .filter(|&x| {
                        let [_, g, b, _] = image.get_pixel(x, y).0;
                        b.saturating_sub(g) > 12
                    })
                    .count();
                if tinted >= 45 {
                    height += 1;
                } else {
                    if height >= 22 {
                        labels += 1;
                    }
                    height = 0;
                }
            }
            labels == 4
        });
        cx.update_window(handle, |_, w, _| w.remove_window())
            .unwrap();
        cx.run_until_parked();
    });
}

#[test]
fn model_click_opens_list_and_pasting_a_longer_name_preserves_its_prefix() {
    isolated_profile(|| {
        let mut server = mockito::Server::new();
        let catalog = server
            .mock("GET", "/v1/models")
            .expect(1)
            .with_header("content-type", "application/json")
            .with_body(r#"{"data":[{"id":"gpt-6-luna"},{"id":"other-model"}]}"#)
            .create();
        let (mut cx, handle) = open_window(server.url());
        cx.update_window(handle, |_, w, cx| w.press("ctrl-,", cx))
            .unwrap();
        wait_for_editor(&mut cx, handle, false);
        let menu_height = |cx: &mut HeadlessAppContext| {
            cx.update_window(handle, |_, w, _| {
                let scale = w.scale_factor();
                let anchor = point(px(80.), px(450.)).scale(scale);
                w.painted_quads()
                    .into_iter()
                    .find(|q| {
                        q.bounds.contains(&anchor)
                            && q.corner_radii.top_left.0 > 0.
                            && q.bounds.size.height.0 > 50. * scale
                    })
                    .map(|q| q.bounds.size.height.0 / scale)
                    .unwrap_or_default()
            })
            .unwrap()
        };
        click(&mut cx, handle, 80., 478.);
        render_until(&mut cx, handle, |cx| {
            catalog.matched() && menu_height(cx) > 90.
        });
        let full_height = menu_height(&mut cx);
        let model = "gpt-6-luna-variant";
        cx.update_window(handle, |_, w, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(model.into()));
            w.press("ctrl-a", cx);
            w.press("ctrl-v", cx);
        })
        .unwrap();
        render_until(&mut cx, handle, |cx| {
            (1.0..full_height).contains(&menu_height(cx))
        });
        cx.update_window(handle, |_, w, cx| w.press("enter", cx))
            .unwrap();
        render_until(&mut cx, handle, |cx| menu_height(cx) == 0.);
        click(&mut cx, handle, 496., 579.);
        wait_for_editor(&mut cx, handle, true);
        assert_eq!(config::load().unwrap().0.model, model);
        catalog.assert();
        cx.update_window(handle, |_, w, _| w.remove_window())
            .unwrap();
        cx.run_until_parked();
    });
}
