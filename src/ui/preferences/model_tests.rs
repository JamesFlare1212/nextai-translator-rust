use super::*;
use crate::ui::interaction_tests::{Window, open};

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

fn settings(saved: Settings, profiles: Profiles) -> Window {
    let mut w = Window::new(saved, profiles);
    w.press("settings").unwrap();
    w.wait_for("model-picker").unwrap();
    w
}

fn edit(w: &mut Window, field: &str, value: &str) {
    w.clear(field).unwrap();
    w.type_text(field, value).unwrap();
}

fn wait_for_models(w: &mut Window) {
    w.wait_until("模型刷新完成", Duration::from_secs(5), |s| {
        s.enabled("refresh-models") == Ok(true)
    })
    .unwrap();
}

fn choose_model(w: &mut Window, query: &str, expected: &str) {
    wait_for_models(w);
    w.type_text("model-picker-search", query).unwrap();
    let option = if matches!(expected, "private-model" | "offline-custom") {
        format!("使用「{expected}」")
    } else {
        expected.to_owned()
    };
    w.wait_for(&format!("role:option[{option}]")).unwrap();
    w.press_key("enter").unwrap();
    w.wait_for_gone("model-picker-search", Duration::from_secs(5))
        .unwrap();
    w.wait_for(&format!("text:{expected}")).unwrap();
}

#[test]
fn native_protocols_are_fixed_and_provider_keys_stay_separate() {
    let legacy = "Gemini（兼容配置）";
    let saved = Settings {
        api_key: "saved-compatible-key".into(),
        ..Default::default()
    };
    let profiles = crate::config::Profiles {
        active: legacy.into(),
        ..Default::default()
    };

    let mut w = settings(saved, profiles);
    w.wait_for(legacy).unwrap();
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
        w.choose("provider", provider.name());
        w.wait_for(label).unwrap();
        assert!(!w.screen().enabled("protocol").unwrap());
        assert_eq!(w.screen().input_text("endpoint").unwrap(), Some(url));
        assert_eq!(w.screen().input_text("api-key").unwrap(), Some(""));
        edit(&mut w, "api-key", provider.name());
    }
    w.choose("provider", "Gemini");
    assert_eq!(w.screen().input_text("api-key").unwrap(), Some("Gemini"));
    w.choose("provider", CUSTOM);
    assert_eq!(w.screen().input_text("api-key").unwrap(), Some(""));
    w.choose("protocol", PROTOCOLS[2]);
    w.wait_for(PROTOCOLS[2]).unwrap();
    w.choose("provider", legacy);
    assert_eq!(
        w.screen().input_text("api-key").unwrap(),
        Some("saved-compatible-key")
    );
    assert!(w.screen().enabled("protocol").unwrap());
    w.choose("provider", CUSTOM);
    w.wait_for(PROTOCOLS[2]).unwrap();
}

#[test]
fn exact_model_name_wins_over_an_earlier_partial_match() {
    check_model_pastes(&["gpt-6-luna-variant"]);
}

#[test]
fn pasted_model_names_ignore_surrounding_whitespace() {
    check_model_pastes(&[" custom-model", "another-model ", " gpt-6-luna-variant "]);
}

fn check_model_pastes(queries: &[&str]) {
    let mut server = mockito::Server::new();
    let catalog = server
        .mock("GET", "/v1/models")
        .expect(queries.len())
        .with_header("content-type", "application/json")
        .with_body(r#"{"data":[{"id":"gpt-6-luna-variant-v2"},{"id":"gpt-6-luna-variant"}]}"#)
        .create();
    let mut w = settings(
        Settings {
            endpoint: server.url(),
            ..Default::default()
        },
        Default::default(),
    );
    for &query in queries {
        w.press("model-picker").unwrap();
        wait_for_models(&mut w);
        w.paste("model-picker-search", &nsh_core::PasteEvent::new(query))
            .unwrap();
        w.press_key("enter").unwrap();
        w.wait_for_gone("model-picker-search", Duration::from_secs(2))
            .unwrap();
        assert!(
            w.screen().texts().contains(&query.trim()),
            "{query:?} -> {:?}",
            w.screen().texts()
        );
    }
    catalog.assert();
}

#[test]
fn late_catalog_prefers_the_exact_name_over_the_previous_model() {
    search_before_catalog_arrives("gpt-6", &[], &[], "gpt-6");
}

#[test]
fn late_catalog_highlights_a_match_but_allows_explicit_custom_names() {
    search_before_catalog_arrives("other", &[], &[], "other-model");
    search_before_catalog_arrives("other", &[], &["down"], "other");
}

#[test]
fn late_catalog_keeps_the_custom_choice_highlighted_by_the_user() {
    search_before_catalog_arrives("gpt", &["down"], &[], "gpt");
}

#[test]
fn late_catalog_keeps_the_choice_after_navigating_back() {
    search_before_catalog_arrives("gpt-6", &["down", "up"], &[], "gpt-6-luna");
}

#[test]
fn confirming_before_catalog_arrives_uses_the_entered_id() {
    search_before_catalog_arrives("gpt-6", &["enter"], &[], "gpt-6");
}

fn search_before_catalog_arrives(query: &str, before: &[&str], after: &[&str], expected: &str) {
    let mut server = mockito::Server::new();
    let (send, release) = std::sync::mpsc::channel();
    let release = std::sync::Mutex::new(release);
    let catalog = server
        .mock("GET", "/v1/models")
        .with_header("content-type", "application/json")
        .with_body_from_request(move |_| {
            release
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
            let ids = (0..40)
                .map(|n| format!("gpt-6-luna-{n}"))
                .chain(["gpt-6-luna", "gpt-6", "other-model"].map(String::from))
                .map(|id| serde_json::json!({ "id": id }))
                .collect::<Vec<_>>();
            serde_json::json!({ "data": ids }).to_string().into_bytes()
        })
        .create();
    let mut w = settings(
        Settings {
            endpoint: server.url(),
            ..Default::default()
        },
        Default::default(),
    );
    w.press("model-picker").unwrap();
    w.type_text("model-picker-search", query).unwrap();
    w.wait_for(&format!("role:option[使用「{query}」]"))
        .unwrap();
    for key in before {
        w.press_key(key).unwrap();
        if *key == "down" {
            w.wait_for("role:option[gpt-6-luna]").unwrap();
        }
    }
    send.send(()).unwrap();
    wait_for_models(&mut w);
    if before.last() != Some(&"enter") {
        w.press_keys(after).unwrap();
        let title = if matches!(expected, "gpt" | "other") {
            format!("使用「{expected}」")
        } else {
            expected.to_owned()
        };
        w.bounds(&format!("role:option[{title}]"));
        w.press_key("enter").unwrap();
    }
    w.wait_for_gone("model-picker-search", Duration::from_secs(2))
        .unwrap();
    assert!(
        w.screen().texts().contains(&expected),
        "{query:?} -> {:?}",
        w.screen().texts()
    );
    catalog.assert();
}

#[test]
fn successful_refresh_removes_unlisted_models_from_the_open_menu() {
    let mut server = mockito::Server::new();
    let responses = [
        r#"{"data":[{"id":"retired-model"},{"id":"another-old-model"}]}"#,
        r#"{"data":[{"id":"fresh-model"}]}"#,
        r#"{"data":[]}"#,
    ]
    .map(|body| {
        server
            .mock("GET", "/v1/models")
            .expect(1)
            .with_header("content-type", "application/json")
            .with_body(body)
            .create()
    });
    let mut w = settings(
        Settings {
            endpoint: server.url(),
            ..Default::default()
        },
        Default::default(),
    );
    w.press("refresh-models").unwrap();
    wait_for_models(&mut w);
    for (removed, available) in [
        ("retired-model", "role:option[fresh-model]"),
        ("fresh-model", "text:/未找到适合翻译的模型/"),
    ] {
        w.press("model-picker").unwrap();
        wait_for_models(&mut w);
        w.wait_for(available).unwrap();
        assert!(
            !w.screen()
                .matches(&format!("role:option[{removed}]"))
                .unwrap()
        );
        w.bounds("role:option[gpt-6-luna]");
        w.press_key("escape").unwrap();
        w.wait_for_gone("model-picker-search", Duration::from_secs(2))
            .unwrap();
    }
    for response in responses {
        response.assert();
    }
}

#[test]
fn refreshing_the_open_catalog_keeps_a_cached_choice_in_view() {
    refresh_while_navigating("", 0, 0..0);
}

#[test]
fn refreshing_after_deletions_above_the_highlight_keeps_it_in_view() {
    refresh_while_navigating("", 20, 10..20);
}

#[test]
fn losing_the_highlighted_model_does_not_commit_a_search_prefix() {
    refresh_while_navigating("cached-", 20, 20..21);
    refresh_while_navigating("cached-", 20, 10..21);
    refresh_while_navigating("", 20, 20..21);
}

fn refresh_while_navigating(query: &str, index: usize, removed: std::ops::Range<usize>) {
    let lost_choice = removed.contains(&index);
    let mut server = mockito::Server::new();
    let (send, release) = std::sync::mpsc::channel();
    let release = std::sync::Mutex::new(release);
    let initial = std::sync::atomic::AtomicBool::new(true);
    let catalog = server
        .mock("GET", "/v1/models")
        .expect(3)
        .with_header("content-type", "application/json")
        .with_body_from_request(move |_| {
            let mut ids = (0..40)
                .map(|n| serde_json::json!({"id": format!("cached-{n}")}))
                .collect::<Vec<_>>();
            if !initial.swap(false, std::sync::atomic::Ordering::Relaxed) {
                if release
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(10))
                    .is_err()
                {
                    return Vec::new();
                }
                ids.drain(removed.clone());
                ids.reverse();
            }
            serde_json::json!({"data": ids}).to_string().into_bytes()
        })
        .create();
    let mut w = settings(
        Settings {
            endpoint: server.url(),
            ..Default::default()
        },
        Default::default(),
    );
    w.press("refresh-models").unwrap();
    wait_for_models(&mut w);
    w.press("model-picker").unwrap();
    w.wait_for("role:option[cached-0]").unwrap();
    if !query.is_empty() {
        w.type_text("model-picker-search", query).unwrap();
        w.press_key("down").unwrap();
    }
    for _ in 0..=index {
        w.press_key("down").unwrap();
    }
    let target = format!("role:option[cached-{index}]");
    let before = w.bounds(&target);
    send.send(()).unwrap();
    wait_for_models(&mut w);
    assert_eq!(
        w.screen()
            .texts()
            .iter()
            .filter(|s| s.starts_with("已移除，取消选择"))
            .count(),
        usize::from(lost_choice)
    );
    if lost_choice {
        assert_eq!(
            w.bounds(&format!("role:option[已移除，取消选择 · cached-{index}]")),
            before
        );
    } else {
        assert_eq!(w.bounds(&target), before);
        w.type_text("model-picker-search", " ").unwrap();
        assert_eq!(w.bounds(&target), before);
    }
    w.press_key("enter").unwrap();
    w.wait_for_gone("model-picker-search", Duration::from_secs(2))
        .unwrap();
    let expected = if lost_choice {
        "gpt-6-luna".to_owned()
    } else {
        format!("cached-{index}")
    };
    assert!(
        w.screen().texts().contains(&expected.as_str()),
        "{:?}",
        w.screen().texts()
    );
    send.send(()).unwrap();
    w.press("model-picker").unwrap();
    wait_for_models(&mut w);
    w.bounds("role:option[cached-39]");
    catalog.assert();
}

#[test]
fn thinking_effort_tracks_model_changes_and_profile_restore() {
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

    let mut w = settings(saved, Default::default());
    assert!(!w.screen().enabled("effort").unwrap());
    w.scroll("settings-scroll", px(140.)).unwrap();
    let before = w.bounds("effort");
    w.press("reasoning").unwrap();
    assert_eq!(w.bounds("effort"), before);
    assert!(before.bottom() < w.bounds("save").top());
    w.wait_for("medium").unwrap();
    assert!(w.screen().enabled("effort").unwrap());
    w.press("effort").unwrap();
    w.press_keys(&["down", "enter"]).unwrap();
    w.wait_for("high").unwrap();
    w.choose("provider", "Gemini");
    assert!(!w.screen().enabled("effort").unwrap());
    w.press("reasoning").unwrap();
    w.press("effort").unwrap();
    w.press_keys(&["down", "enter"]).unwrap();
    w.wait_for("medium (8192 tokens)").unwrap();
    w.choose("provider", "OpenAI");
    w.wait_for("high").unwrap();
    assert!(w.screen().enabled("effort").unwrap());
    for model in ["private-model", "gpt-6-luna"] {
        w.press("model-picker").unwrap();
        choose_model(&mut w, model, model);
        assert_eq!(w.screen().enabled("effort").unwrap(), model == "gpt-6-luna");
    }
    w.wait_for("medium").unwrap();
    catalog.assert();
}

#[test]
fn model_choices_track_the_current_settings_draft() {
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

    let mut w = settings(saved, Default::default());
    w.choose("provider", "OpenRouter");
    assert_eq!(
        w.screen().input_text("endpoint").unwrap(),
        Some("https://openrouter.ai/api/v1")
    );
    w.wait_for("text:openai/gpt-6-luna").unwrap();
    assert_eq!(w.screen().input_text("api-key").unwrap(), Some(""));
    w.wait_for(PROTOCOLS[0]).unwrap();
    w.choose("provider", CUSTOM);
    assert_eq!(
        w.screen().input_text("endpoint").unwrap(),
        Some("http://127.0.0.1:1/v1")
    );
    assert_eq!(
        w.screen().input_text("api-key").unwrap(),
        Some("test-original")
    );
    w.wait_for("text:custom").unwrap();
    w.wait_for(PROTOCOLS[1]).unwrap();
    assert!(w.bounds("model-picker").size.width > px(450.));
    assert!(w.bounds("refresh-models").left() >= w.bounds("model-picker").right());
    edit(&mut w, "endpoint", &endpoint);
    w.press("model-picker").unwrap();
    w.wait_for("text:/更换服务地址/").unwrap();
    w.press_key("escape").unwrap();
    w.wait_for("save").unwrap();
    edit(&mut w, "api-key", "test-replacement");
    w.press("refresh-models").unwrap();
    wait_for_models(&mut w);
    w.wait_for("text:custom").unwrap();
    w.press("model-picker").unwrap();
    w.wait_for("role:option[from-server]").unwrap();
    assert!(!w.screen().matches("role:option[gpt-image-2]").unwrap());
    choose_model(&mut w, "from-ser", "from-server");
    w.press("model-picker").unwrap();
    choose_model(&mut w, "offline-custom", "offline-custom");
    w.choose("provider", "OpenRouter");
    w.choose("provider", CUSTOM);
    w.wait_for("text:offline-custom").unwrap();
    w.press("back").unwrap();
    w.press("settings").unwrap();
    w.wait_for("model-picker").unwrap();
    w.wait_for("text:custom").unwrap();
    leaked_key.assert();
    catalog.assert();
}

#[test]
fn disabling_default_source_falls_back_without_mutating_saved_preferences() {
    let mut w = open();
    let (disabled, enabled, saved) = w.run(|app| {
        let form = OptionsForm::new(app);
        for (_, items) in language::groups() {
            form.toggle_sources(items, false);
        }
        let disabled = form.prefs.get();
        let (_, east_asia) = language::groups().next().unwrap();
        form.toggle_sources(east_asia, true);
        form.toggle_sources(&east_asia[..1], false);
        (disabled, form.prefs.get(), app.preferences.get())
    });
    assert!(disabled.enabled_sources.is_empty());
    assert_eq!(disabled.source, AUTO.0);
    assert!(disabled.target.is_empty());
    assert_eq!(enabled.enabled_sources.len(), 3);
    assert_eq!(enabled.target, "Traditional Chinese");
    assert!(enabled.enabled_sources.contains("zh-Hant"));
    assert!(!enabled.enabled_sources.contains("zh"));
    assert_eq!(saved, Preferences::default());
}
