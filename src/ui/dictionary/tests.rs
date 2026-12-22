use super::*;

#[test]
#[ignore = "显式运行，使用真实 API 额度"]
fn live_dictionary_inflections() {
    let settings = crate::live_tests::settings();
    for (input, lemma, pos, inflection) in [
        ("rivers", "river", "名词", "复数"),
        ("children", "child", "名词", "复数"),
        ("went", "go", "动词", "过去"),
        ("walked", "walk", "动词", "过去"),
    ] {
        let mut response = String::new();
        engine::translate_with_recovery(
            &settings,
            ENGLISH,
            CHINESE,
            input,
            &tokio::sync::watch::channel(false).1,
            |update| match update {
                engine::StreamUpdate::Append(s) => response.push_str(s),
                engine::StreamUpdate::Replace(s) => response = s.to_owned(),
                engine::StreamUpdate::Retrying => {}
            },
        )
        .unwrap_or_else(|e| panic!("{input}: {e}"));
        let doc = structured(&response).unwrap_or_else(|| panic!("{input}: unrecognized entry"));
        let [
            header @ ..,
            Block::List { items, .. },
            _,
            Block::Blockquote { children, .. },
            _,
        ] = doc.blocks.as_slice()
        else {
            panic!("{input}: missing senses or examples")
        };
        let heading = header
            .iter()
            .map(Block::plain_text)
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(heading.split_whitespace().next(), Some(lemma), "{input}");
        let ipa = heading.split('/').nth(1).expect("missing IPA");
        assert!(
            match lemma {
                "river" => ipa.contains('ɪ') && !ipa.ends_with('z'),
                "child" => ipa.contains("aɪ") && ipa.ends_with('d'),
                "go" => ipa.starts_with(['ɡ', 'g']) && !ipa.ends_with('t'),
                "walk" => ipa.ends_with('k'),
                _ => unreachable!(),
            },
            "{input}: {ipa}"
        );
        for item in items {
            let [Block::Paragraph { content, .. }] = &item.children[..] else {
                panic!("{input}: missing sense")
            };
            let label = content[0].plain_text();
            assert!(
                label.trim().ends_with(pos) && !label.contains(['(', '（']),
                "{input}: {label}"
            );
        }
        let meaning = items[0].children[0].plain_text();
        assert!(meaning.contains(inflection), "{input}");
        if input == "went" {
            assert!(!meaning.contains("过去式和过去分词") && !response.contains("围棋"));
        }
        assert!(children.len() >= 3);
        assert!(!response.contains("拼写建议") && !response.contains("建议拼写"));
    }
}

#[test]
fn dictionary_prompt_templates_render_for_every_target_language() {
    for target in languages().map(|language| language.0) {
        for source in [target, "Auto"] {
            let prompt = engine::translation_prompt(source, target, "light");
            let mut example = prompt
                .splitn(3, "\n\n")
                .nth(2)
                .unwrap()
                .replace("{lemma}", "light")
                .replace("{source language}", "English")
                .replace("{IPA of lemma}", "/laɪt/")
                .replace("{part of speech only}", "noun")
                .replace("{meaning}", "illumination")
                .replace("{etymology}", "Old English");
            for n in 1..=3 {
                example = example
                    .replace(&format!("{{sentence {n}}}"), "Turn on the **light**.")
                    .replace(&format!("{{translation {n}}}"), "请开灯。");
            }
            assert!(!example.contains(['{', '}']), "{example}");
            let doc = structured(&example).unwrap_or_else(|| panic!("{target}\n{example}"));
            let [.., Block::Blockquote { children, .. }, _] = doc.blocks.as_slice() else {
                panic!("{doc:?}")
            };
            assert_eq!(children.len(), 3);
            assert!(
                children.iter().all(
                    |sentence| sentence.plain_text().contains("请开灯。") == (target != source)
                )
            );
        }
    }
}

#[test]
fn dictionary_groups_senses_and_pairs_without_losing_text() {
    let doc = structured(SAMPLE).unwrap();
    let [
        Block::Heading { level: 1, .. },
        Block::List { items, .. },
        Block::Heading { level: 2, .. },
        Block::Blockquote { children, .. },
        origin,
    ] = doc.blocks.as_slice()
    else {
        panic!("{doc:?}")
    };
    assert_eq!(items.len(), 4);
    for item in items {
        let [Block::Paragraph { content, .. }] = item.children.as_slice() else {
            panic!()
        };
        assert!(matches!(content[0], Inline::TextStyle { .. }));
    }
    assert_eq!(children.len(), 3);
    assert_eq!(
        children[1].plain_text(),
        "Take a light jacket.\n带一件薄外套。"
    );
    let Block::Paragraph { content, .. } = &children[1] else {
        panic!()
    };
    assert!(matches!(content.last(), Some(Inline::Small { .. })));
    assert!(origin.plain_text().contains("两个不同的词根"));
}

#[test]
fn dictionary_accepts_localized_fields_and_multiple_pronunciations() {
    let source = "**Word:** record\n\n**Language**: English\n\n**IPA**: noun /ˈrekɔːd/ verb /rɪˈkɔːd/\n\n## Senses\n\n- **Verb:** to store *sound*\n\n## Examples\n\n- Record the recording.\n\n**Origin**: Latin";
    let doc = structured(source).unwrap();
    assert!(doc.blocks[0].plain_text().contains("record"));
    assert_eq!(doc.blocks[1].plain_text(), "noun /ˈrekɔːd/ verb /rɪˈkɔːd/");
    assert!(doc.blocks[2].plain_text().contains("to store sound"));
    let Block::Blockquote { children, .. } = &doc.blocks[4] else {
        panic!()
    };
    let Block::Paragraph { content, .. } = &children[0] else {
        panic!()
    };
    assert!(
        matches!(content.as_slice(),[Inline::Strong{..},Inline::Text{text}] if text==" the recording.")
    );
}

#[test]
fn dictionary_separates_short_alternate_readings_and_keeps_the_lemma() {
    let source = SAMPLE.replace(
        "**原形**：light\n**语言**：英语\n**音标**：/laɪt/",
        "**read**\n**发音：** /riːd/ /red/\n**语言**：英语",
    );
    let doc = structured(&source).unwrap();
    assert_eq!(doc.blocks[0].plain_text(), "read 英语");
    assert_eq!(doc.blocks[1].plain_text(), "/riːd/ /red/");
}

#[test]
fn empty_labeled_forms_are_not_standalone_headwords() {
    for empty in [
        "**原形**：",
        "**原形：**",
        "**Word**:",
        "**Word:**",
        "**原形**：　",
    ] {
        let source = SAMPLE.replace("**原形**：light", empty);
        assert!(structured(&source).is_none(), "{empty}");
    }
    let source = SAMPLE.replace("**原形**：light", "**light**");
    assert!(structured(&source).is_some());
}

#[test]
fn dictionary_metadata_follows_labels_instead_of_field_position() {
    let source = SAMPLE.replace(
        "**原形**：light\n**语言**：英语\n**音标**：/laɪt/",
        "**语言**：英语\n**音标**：/laɪt/\n**原形**：light",
    );
    assert_eq!(structured(&source), structured(SAMPLE));
    for source in [
        SAMPLE.replace("**原形**：light", "**建议拼写**：light"),
        SAMPLE.replace("**音标**：/laɪt/", "**反义词**：heavy"),
        SAMPLE.replace("**音标**：/laɪt/", "**语言**：英语"),
        SAMPLE.replace("**音标**：/laɪt/", "**音标**：/laɪt/ **语言**：西班牙语"),
        SAMPLE.replace("**音标**：/laɪt/", "**音标**：**拼写建议**：light"),
        SAMPLE.replace("**音标**：/laɪt/", "**音标**：**拼写建议：** light"),
    ] {
        assert!(structured(&source).is_none(), "{source}");
    }
}

#[test]
fn sense_qualifiers_survive_markdown_headings_and_bold_titles() {
    for title in [
        "## 释义（仅作名词时）",
        "**释义（仅作名词时）**",
        "**释义 (建议拼写为 light)**",
        "**释义（建议拼写：light）**",
    ] {
        let source = SAMPLE.replace("**释义**", title);
        let doc = structured(&source).unwrap();
        assert!(
            doc.plain_text()
                .contains(title.trim_start_matches("## ").trim_matches('*')),
            "{title}"
        );
    }
}

#[test]
fn dictionary_keeps_the_sense_numbers_used_by_examples() {
    let source = SAMPLE
        .replace("1. **名词**", "4. **名词**")
        .replace("2. **形容词**", "5. **形容词**")
        .replace("3. **动词**", "6. **动词**")
        .replace("4. **副词**", "7. **副词**")
        .replace("Soft **light**", "(义项 4) Soft **light**");
    let doc = structured(&source).unwrap();
    assert!(matches!(doc.blocks[1], Block::List { start: 4, .. }));
    assert!(doc.plain_text().contains("(义项 4) Soft light"));
}

#[test]
fn dictionary_preserves_combining_marks_in_inputs_and_corrected_headwords() {
    for (word, sentence) in [("नमस्ते", "नमस्ते।"), ("か\u{3099}っこう", "がっこう。")]
    {
        assert!(engine::possible_word(word), "{word}");
        let source = SAMPLE.replace("**原形**：light", &format!("**原形**：{word}"));
        let doc = structured(&source).unwrap();
        assert!(doc.blocks[0].plain_text().starts_with(word));
        let formatted = example_text(&[Inline::text(sentence)], word);
        assert!(matches!(formatted.first(), Some(Inline::Strong { .. })));
    }
    for invalid in ["\u{093e}", "123", "two words", "word:", "猫。"] {
        assert!(!engine::possible_word(invalid), "{invalid}");
    }
}

#[test]
fn automatic_highlighting_preserves_original_unicode_and_word_boundaries() {
    for (word, sentence, expected) in [
        ("猫", "我喜欢猫。猫在睡觉。", vec!["猫", "猫"]),
        ("学校", "我去学校上课。", vec!["学校"]),
        (
            "école",
            "L’École et l'école, les écoles.",
            vec!["École", "école"],
        ),
        ("don't", "Don't forget.", vec!["Don't"]),
        ("don", "Don't forget Don.", vec!["Don"]),
        ("won't", "I won’t, he won't.", vec!["won’t", "won't"]),
        ("ışık", "Işık ve ışık.", vec!["Işık", "ışık"]),
        (
            "istanbul",
            "İstanbul, I\u{307}stanbul.",
            vec!["İstanbul", "I\u{307}stanbul"],
        ),
        (
            "école",
            "École, E\u{301}cole et écoles.",
            vec!["École", "E\u{301}cole"],
        ),
        (
            "straße",
            "STRASSE, Straße, Seitenstraße.",
            vec!["STRASSE", "Straße"],
        ),
        ("record", "İ Record the recording.", vec!["Record"]),
        ("e-mail", "Send an E-MAIL.", vec!["E-MAIL"]),
    ] {
        let formatted = example_text(&[Inline::text(sentence)], word);
        assert_eq!(Block::paragraph(formatted.clone()).plain_text(), sentence);
        assert_eq!(
            formatted.iter().filter_map(bold_text).collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn example_formatting_does_not_hide_unmarked_occurrences_or_split_a_word() {
    let sentence = [
        Inline::Emphasis {
            content: vec![Inline::text("Une")],
        },
        Inline::text(" école, une pré"),
        Inline::Strong {
            content: vec![Inline::text("école")],
        },
        Inline::text(" et École."),
    ];
    let formatted = example_text(&sentence, "école");
    assert_eq!(
        formatted.iter().filter_map(bold_text).collect::<Vec<_>>(),
        ["école", "école", "École"]
    );
    assert_eq!(formatted[0], sentence[0]);
    let split = [
        Inline::Emphasis {
            content: vec![Inline::text("pre")],
        },
        Inline::text("school"),
    ];
    assert_eq!(example_text(&split, "school"), split);
}

#[test]
fn italic_sentences_keep_their_style_and_share_word_boundaries() {
    let source = SAMPLE
        .replace("**原形**：light", "**原形**：猫")
        .replace("Soft **light** filled the room.", "*我喜欢猫。*");
    let doc = structured(&source).unwrap();
    let Block::Blockquote { children, .. } = &doc.blocks[3] else {
        panic!()
    };
    let Block::Paragraph { content, .. } = &children[0] else {
        panic!()
    };
    let Inline::Emphasis { content } = &content[0] else {
        panic!()
    };
    assert_eq!(
        content.iter().filter_map(bold_text).collect::<Vec<_>>(),
        ["猫"]
    );
    let split = [
        Inline::text("pre"),
        Inline::Emphasis {
            content: vec![Inline::text("school")],
        },
    ];
    assert_eq!(example_text(&split, "school"), split);
}

#[test]
fn structured_headers_do_not_flatten_nested_markup() {
    for field in [
        "**原形**：**~~wrong~~**",
        "**原形**：*[light](https://example.test)*",
        "**原形**：**![light](pic.png)**",
    ] {
        let source = SAMPLE.replace("**原形**：light", field);
        assert!(structured(&source).is_none(), "{field}");
    }
    let source = SAMPLE.replace("**原形**：light", "**原形**：**light**");
    assert_eq!(structured(&source), structured(SAMPLE));
}

#[test]
fn setext_caption_does_not_repeat_metadata() {
    let source = SAMPLE.replace("\n\n**释义**", "\n释义（仅作名词）\n---");
    let text = structured(&source).unwrap().plain_text();
    assert_eq!(text.matches("/laɪt/").count(), 1, "{text}");
    assert!(text.contains("释义（仅作名词）"));
}

#[test]
fn blank_values_never_make_a_complete_entry() {
    for source in [
        SAMPLE.replace("**名词**：光，光线；灯，照明设备", "**名词：**　"),
        SAMPLE.replace(
            "**词源**：表示“光”和“轻的”时，light 来自两个不同的词根。",
            "**词源：**　",
        ),
        SAMPLE.replace("**语言**：英语", "**语言：**　"),
    ] {
        assert!(structured(&source).is_none(), "{source}");
    }
}

#[test]
fn incomplete_sections_and_multiline_fields_keep_their_original_markdown() {
    let (entry, _) = SAMPLE.split_once("**词源**").unwrap();
    let (header, _) = SAMPLE.split_once("1. Soft").unwrap();
    for source in [
        format!("{header}1.\n   柔和的光洒满了房间。\n\n**词源**：古英语"),
        format!("{entry}**词源**：\n**词源**：古英语"),
        format!("{entry}**词源：**　\n**拼写建议**：light"),
        SAMPLE.replace("1. Soft **light** filled the room.", "1. 　"),
        SAMPLE.replace("1. Soft **light** filled the room.", "1. "),
        SAMPLE.replace("1. Soft **light** filled the room.", "1."),
        SAMPLE.replace("   带一件薄外套。\n", ""),
        SAMPLE.replace(
            "1. Soft **light** filled the room.",
            "1. *![light](pic.png)*",
        ),
        SAMPLE.replace("1. Soft", "4. Soft"),
        SAMPLE.replace(
            "Soft **light** filled the room.\n   柔和的光洒满了房间。",
            "*Soft light filled the room.\n   柔和的光洒满了房间。*\n   第三行",
        ),
        SAMPLE.replace("**释义**", "##"),
        SAMPLE.replace("**例句**", "##"),
    ] {
        assert!(structured(&source).is_none(), "{source}");
    }
}

#[test]
fn incomplete_or_unrecognized_dictionaries_keep_the_original_layout() {
    for source in [
        SAMPLE.split("**词源**").next().unwrap().to_owned(),
        SAMPLE.replace("**名词**：", "n. "),
        SAMPLE.replace("**例句**", "**例句**\n\n**备注**：保留这段内容"),
        SAMPLE.replace("**语言**：英语", "**语言**：`英语`"),
        SAMPLE.replace("**音标**：/laɪt/", "<img src='local'>"),
        SAMPLE.replace("1. Soft", "1. 插入说明\n   第三行\n   Soft"),
        "| form | meaning |\n| --- | --- |\n| light | 光 |".to_owned(),
    ] {
        assert!(structured(&source).is_none(), "{source}");
    }
}

#[test]
fn renders_cjk_emphasis_and_keeps_distinct_field_lines() {
    assert_eq!(
        html("**语言：**英语\n**发音**：英 /ˈtəʊkən/"),
        "<p><strong>语言：</strong>英语<br />\n<strong>发音</strong>：英 /ˈtəʊkən/</p>\n"
    );
}

#[test]
fn keeps_dictionary_meanings_in_the_right_table_column() {
    let markdown = r"| 词形 | 词义 |
| --- | --- |
| token\\| 标志 |";
    assert!(html(markdown).contains("<td>token\\</td>\n<td>标志</td>"));
}

#[test]
fn keeps_literal_markers_and_escapes_raw_html() {
    for (source, expected) in [
        ("`**语言：**英语`", "<code>**语言：**英语</code>"),
        (r"\*\*语言：\*\*英语", "**语言：**英语"),
        ("**发音： **英语", "**发音： **英语"),
        ("<img src=\"pic\">", "&lt;img"),
    ] {
        assert!(html(source).contains(expected));
    }
}
