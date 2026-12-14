use super::{ApiMode, Models, Preferences, Settings, configured_view, validate_draft_origin};
use crate::provider::Backend;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions, px, size};

#[test]
fn only_the_original_origin_can_reuse_the_saved_credential() {
    let saved = Settings {
        endpoint: "https://example.test/v1".into(),
        api_key: "test-original".into(),
        ..Default::default()
    };
    let mut draft = saved.clone();
    draft.endpoint = "https://EXAMPLE.test:443/api/responses".into();
    assert!(validate_draft_origin(&saved, &draft).is_ok());
    for origin in [
        "https://other.test",
        "https://example.test:8443",
        "http://example.test",
        "invalid",
    ] {
        draft.endpoint = origin.into();
        draft.api_key = format!(" {} ", saved.api_key);
        let error = validate_draft_origin(&saved, &draft).unwrap_err();
        assert!(!error.contains(&saved.api_key));
        draft.api_key = "test-replacement".into();
        assert!(validate_draft_origin(&saved, &draft).is_ok());
        draft.api_key.clear();
        assert!(validate_draft_origin(&saved, &draft).is_ok());
    }
}

fn open_settings_window(
    saved: Settings,
    profiles: crate::config::Profiles,
    cx: &mut TestAppContext,
) -> (
    gpui_kit::AnyWindowHandle,
    gpui_kit::Entity<crate::ui::Translator>,
) {
    let window = cx.update(|cx| {
        gpui_kit::init(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(540.), px(600.)),
                })),
                ..Default::default()
            },
            cx,
            move |window, cx| {
                configured_view(window, cx, Ok((saved, Preferences::default(), profiles)))
            },
        )
    });
    cx.foreground_executor().block_test(window).unwrap()
}

#[gpui_kit::test]
fn native_protocols_are_fixed_and_provider_keys_stay_separate(cx: &mut TestAppContext) {
    let legacy = "Gemini（兼容配置）";
    let saved = Settings {
        api_key: "saved-compatible-key".into(),
        ..Default::default()
    };
    let profiles = crate::config::Profiles {
        active: legacy.into(),
        ..Default::default()
    };
    let (handle, view) = open_settings_window(saved, profiles, cx);
    cx.update_window(handle, |_, w, cx| {
        w.click("settings", cx);
        assert_eq!(
            view.read(cx)
                .form
                .provider
                .read(cx)
                .selected_value()
                .map(String::as_str),
            Some(legacy)
        );
    })
    .unwrap();
    for (provider, url, label) in [
        (
            Backend::Gemini,
            "https://generativelanguage.googleapis.com/v1beta",
            "Gemini 原生（SSE）",
        ),
        (
            Backend::Ollama,
            "http://127.0.0.1:11434",
            "Ollama 原生（NDJSON）",
        ),
    ] {
        cx.update_window(handle, |_, w, cx| {
            let picker = view.read(cx).form.provider.entity_id();
            w.within(("select", picker)).click("input", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.press("up", cx);
            w.press("up", cx);
            w.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(
                w.find(("select", view.read(cx).form.provider.entity_id()))
                    .value(),
                Some(provider.name())
            );
            let protocol = view.read(cx).form.protocol.clone();
            assert_eq!(protocol.read(cx).selected_value(), Some(&label));
            let field = w.find(("select", protocol.entity_id()));
            assert!(field.visible());
            assert_eq!(field.value(), Some(label));
            assert_eq!(field.disabled(), Some(true));
            w.within(("select", protocol.entity_id()))
                .click("input", cx);
            w.press("down", cx);
            w.press("enter", cx);
            let draft = view.read(cx).draft(cx);
            assert_eq!(draft.provider, provider);
            assert_eq!(draft.api_mode, ApiMode::ChatCompletions);
            assert_eq!(protocol.read(cx).selected_value(), Some(&label));
            assert_eq!(draft.endpoint, url);
            assert!(draft.api_key.is_empty());
            view.read(cx)
                .api_key
                .clone()
                .update(cx, |s, cx| s.set_value(provider.name(), w, cx));
        })
        .unwrap();
    }
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.switch_provider("Gemini", w, cx);
            assert!(v.draft(cx).api_key == "Gemini");
            v.switch_provider(Backend::Custom.name(), w, cx);
            assert!(v.draft(cx).api_key.is_empty());
            v.form.protocol.update(cx, |s, cx| {
                s.set_selected_value(&"Responses（WebSocket）", w, cx)
            });
            assert_eq!(v.draft(cx).api_mode, ApiMode::ResponsesWs);
            v.switch_provider(legacy, w, cx);
            assert!(v.draft(cx).api_key == "saved-compatible-key");
            assert_eq!(v.draft(cx).provider, Backend::Custom);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn thinking_effort_tracks_model_changes_and_profile_restore(cx: &mut TestAppContext) {
    use rig::completion::{Effort, Reasoning};

    let mut server = mockito::Server::new();
    let catalog = server
        .mock("GET", "/v1/models")
        .expect(2)
        .with_header("content-type", "application/json")
        .with_body(r#"{"data":[{"id":"gpt-6-luna"}]}"#)
        .create();
    let saved = Settings {
        provider: Backend::OpenAI,
        endpoint: format!("{}/v1", server.url()),
        api_key: "test-key".into(),
        model: "gpt-6-luna".into(),
        ..Default::default()
    };
    let (handle, view) = open_settings_window(saved, Default::default(), cx);
    cx.update_window(handle, |_, w, cx| {
        w.click("settings", cx);
        let menu = view.read(cx).form.effort.menu.entity_id();
        assert_eq!(w.find(("select", menu)).disabled(), Some(true));
        w.scroll(
            "model-picker",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-140.))),
            cx,
        );
        w.render_frame(cx);
        let before = w.find(("select", menu)).bounds();
        w.click("reasoning", cx);
        w.render_frame(cx);
        assert_eq!(w.find(("select", menu)).bounds(), before);
        let field = w.find(("select", menu));
        assert_eq!(field.label(), Some("思考强度"));
        assert_eq!(field.value(), Some("medium"));
        assert!(
            field.visible(),
            "effort: {:?}, switch: {:?}",
            field.bounds(),
            w.find("reasoning").bounds()
        );
        assert!(field.bounds().bottom() < w.find("save").bounds().top());
        assert_ne!(field.disabled(), Some(true));
        w.within(("select", menu)).click("input", cx);
        assert_eq!(w.find(("select", menu)).expanded(), Some(true));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.press("down", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            assert_eq!(v.draft(cx).effort, Some(Effort::High.into()));
            v.switch_provider("Gemini", w, cx);
            assert!(!v.draft(cx).reasoning);
        });
        w.render_frame(cx);
        w.click("reasoning", cx);
        let menu = view.read(cx).form.effort.menu.entity_id();
        w.within(("select", menu)).click("input", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.press("down", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let menu = view.read(cx).form.effort.menu.entity_id();
        assert_eq!(
            w.find(("select", menu)).value(),
            Some("medium (8192 tokens)")
        );
        view.update(cx, |v, cx| {
            assert_eq!(v.draft(cx).effort, Some(Reasoning::Budget { tokens: 8192 }));
            v.switch_provider("OpenAI", w, cx);
            assert!(v.draft(cx).reasoning);
            assert_eq!(v.draft(cx).effort, Some(Effort::High.into()));
        });
        w.click("model-picker", cx);
    })
    .unwrap();
    cx.run_until_parked();
    for model in ["private-model", "gpt-6-luna"] {
        cx.update_window(handle, |_, w, cx| w.input(model, cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| w.press("enter", cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert_eq!(v.draft(cx).model, model);
            assert_eq!(
                v.draft(cx).effort,
                (model != "private-model").then_some(Effort::Medium.into())
            );
            let field = w.find(("select", v.form.effort.menu.entity_id()));
            if model != "private-model" {
                assert_eq!(field.value(), Some("medium"));
            }
            assert_eq!(field.disabled() == Some(true), model == "private-model");
            if model == "private-model" {
                w.click("model-picker", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
    }
    catalog.assert();
}

#[gpui_kit::test]
fn model_choices_track_the_current_settings_draft(cx: &mut TestAppContext) {
    let mut server = mockito::Server::new();
    let endpoint = format!("{}/v1", server.url());
    let leaked_key = server
        .mock("GET", "/v1/models")
        .match_header("authorization", "Bearer test-original")
        .expect(0)
        .create();
    let catalog = server
        .mock("GET", "/v1/models")
        .match_header("authorization", "Bearer test-replacement")
        .expect(3)
        .with_header("content-type", "application/json")
        .with_body(r#"{"data":[{"id":"from-server-illustrator","type":"image"},{"id":"gpt-image-2"},{"id":"from-server"},{"id":"other-choice"}]}"#)
        .create();
    let saved = Settings {
        provider: Backend::Custom,
        endpoint: "http://127.0.0.1:1/v1".into(),
        api_key: "test-original".into(),
        model: "custom".into(),
        api_mode: ApiMode::Responses,
        reasoning: true,
        effort: None,
    };
    let (handle, view) = open_settings_window(saved, Default::default(), cx);
    cx.update_window(handle, |_, w, cx| {
        w.click("settings", cx);
        assert!(view.read(cx).form.models.is_none());
        view.update(cx, |v, cx| {
            v.switch_provider("OpenRouter", w, cx);
            let router = v.draft(cx);
            assert_eq!(router.endpoint, "https://openrouter.ai/api/v1");
            assert_eq!(router.provider, Backend::OpenRouter);
            assert_eq!(router.api_mode, ApiMode::ChatCompletions);
            assert_eq!(router.model, "openai/gpt-6-luna");
            assert!(router.api_key.is_empty());
            assert!(!router.reasoning);
            v.form.model.reset("openrouter/auto", w, cx);
            v.switch_provider(crate::provider::CUSTOM, w, cx);
            let restored = v.draft(cx);
            assert_eq!(restored.provider, Backend::Custom);
            assert_eq!(restored.endpoint, "http://127.0.0.1:1/v1");
            assert!(restored.api_key == "test-original");
            assert_eq!(restored.model, "custom");
            assert_eq!(restored.api_mode, ApiMode::Responses);
            assert!(restored.reasoning);
            v.switch_provider("OpenRouter", w, cx);
            assert_eq!(v.draft(cx).model, "openrouter/auto");
            v.switch_provider(crate::provider::CUSTOM, w, cx);
        });
        assert!(w.find("model-picker").bounds().size.width > px(450.));
        assert!(
            w.find("refresh-models").bounds().left() >= w.find("model-picker").bounds().right()
        );
        view.read(cx)
            .endpoint
            .clone()
            .update(cx, |s, cx| s.set_value(endpoint, w, cx));
        w.click("model-picker", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        assert!(matches!(
            view.read(cx).current_models(cx),
            Some(Models::Error(_))
        ));
        w.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.read(cx)
            .api_key
            .clone()
            .update(cx, |s, cx| s.set_value("test-replacement", w, cx));
        assert!(view.read(cx).current_models(cx).is_none());
        w.click("refresh-models", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        match view.read(cx).current_models(cx) {
            Some(Models::Ready) => (),
            Some(Models::Error(e)) => panic!("catalog failed: {e}"),
            Some(Models::Loading { .. }) => panic!("catalog not finished"),
            None => panic!("no lookup on re-open"),
        };
        assert_eq!(view.read(cx).form.model_name(cx), "custom");
        w.click("model-picker", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.input("from-ser", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        assert_eq!(view.read(cx).form.model_name(cx), "from-server");
        w.click("model-picker", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.input("offline-custom", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        assert_eq!(view.read(cx).form.model_name(cx), "offline-custom");
        view.update(cx, |v, cx| {
            v.refresh_models(|_| Ok(vec!["stale".into()]), w, cx);
            v.back(w, cx);
            v.show_settings(w, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, _, cx| {
        assert!(view.read(cx).form.models.is_none());
        assert_eq!(view.read(cx).form.model_name(cx), "custom");
    })
    .unwrap();
    leaked_key.assert();
    catalog.assert();
}
