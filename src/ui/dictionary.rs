fn options() -> comrak::Options<'static> {
    let mut options = comrak::Options::default();
    options.extension.cjk_friendly_emphasis = true;
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.render.hardbreaks = true;
    options.render.escape = true;
    options
}

pub(super) fn html(markdown: &str) -> String {
    comrak::markdown_to_html(markdown, &options())
}

pub(super) fn preview(markdown: &str) -> String {
    use comrak::nodes::NodeValue;

    let arena = comrak::Arena::new();
    let excerpt: String = markdown.chars().take(256).collect();
    let document = comrak::parse_document(&arena, &excerpt, &options());
    let mut preview = String::new();
    for block in document.descendants().filter(|node| {
        matches!(
            node.data().value,
            NodeValue::Paragraph | NodeValue::Heading(_) | NodeValue::TableCell
        )
    }) {
        if !preview.is_empty() {
            preview.push_str(" · ");
        }
        block.collect_text_append(&mut preview);
    }
    if preview.is_empty() { excerpt } else { preview }
}

#[cfg(test)]
mod tests {
    use super::html;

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
}
