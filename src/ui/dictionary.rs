use super::*;
use nsh_base::text_view::{
    Block, Document, Inline, ListItem, Parser, TextViewPart as Part, TextViewParts,
    TextViewSelectionEvent, text_view,
};
use unicode_segmentation::UnicodeSegmentation;

mod header;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(super) const SAMPLE: &str = include_str!("dictionary/light.md");

fn options() -> comrak::Options<'static> {
    let mut options = comrak::Options::default();
    options.extension.cjk_friendly_emphasis = true;
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.render.hardbreaks = true;
    options.render.escape = true;
    options
}

fn html(markdown: &str) -> String {
    comrak::markdown_to_html(markdown, &options())
}

pub(super) fn entry(app: Translator) -> impl IntoElement {
    let size = computed(move || app.preferences.with(|p| p.font_size));
    let formatted = computed(move || {
        if app.status.get() != Status::Done || app.reading_stream.get() {
            return None;
        }
        app.output.with(|markdown| structured(markdown))
    });
    dynamic(move || {
        let size = f32::from(size.get());
        let content = text_view()
            .test_id("dictionary-entry")
            .context_menu(vec![])
            .render_image(|_| view())
            .selectable(true)
            .text_size(px(size));
        if let Some(doc) = formatted.get() {
            provide_context(styles(size));
            content.document(Some(doc)).line_height(px(size * 1.47))
        } else {
            content
                .html(move || Some(app.output.with(|s| html(s).into())))
                .line_height(px(size * 1.55))
                .on_selection_change(move |event: &TextViewSelectionEvent| {
                    if (event.dragging || !event.text.is_empty())
                        && app.status.with(Status::is_running)
                    {
                        app.reading_stream.replace(true);
                    }
                })
        }
    })
}

fn heading(level: u8, content: Vec<Inline>) -> Block {
    Block::Heading {
        level,
        content,
        anchor: None,
        align: Default::default(),
    }
}

fn valid_line(line: &[Inline]) -> bool {
    let mut visible = false;
    for node in line {
        match node {
            Inline::Break | Inline::Image(_) => return false,
            Inline::Strong { content }
            | Inline::Emphasis { content }
            | Inline::Strikethrough { content }
            | Inline::Link { content, .. } => {
                if !valid_line(content) {
                    return false;
                }
                visible = true;
            }
            Inline::Text { text } => visible |= !text.trim().is_empty(),
            _ => visible |= !node.plain_text().trim().is_empty(),
        }
    }
    visible
}

fn lines(blocks: &[Block]) -> Option<Vec<&[Inline]>> {
    let mut lines = Vec::new();
    for block in blocks {
        let (Block::Paragraph { content, .. } | Block::Heading { content, .. }) = block else {
            return None;
        };
        lines.extend(content.split(|node| matches!(node, Inline::Break)));
    }
    lines.iter().all(|line| valid_line(line)).then_some(lines)
}

fn bold_text(node: &Inline) -> Option<&str> {
    let Inline::Strong { content } = node else {
        return None;
    };
    let [Inline::Text { text }] = content.as_slice() else {
        return None;
    };
    Some(text.trim())
}

fn title(line: &[Inline]) -> Option<&str> {
    let (label, rest) = line.split_first()?;
    if !rest.is_empty()
        && !matches!(rest, [Inline::Text { text }] if matches!(text.trim(), ":" | "："))
    {
        return None;
    }
    let title = bold_text(label)?.trim_end_matches([':', '：']).trim();
    (!title.is_empty()).then_some(title)
}

fn field(line: &[Inline]) -> Option<(&str, Vec<Inline>)> {
    let (label, tail) = line.split_first()?;
    let label = bold_text(label)?;
    let mut value = tail.to_vec();
    let label = if let Some(name) = label.strip_suffix([':', '：']) {
        name.trim_end()
    } else {
        let Inline::Text { text } = value.first_mut()? else {
            return None;
        };
        let rest = text.trim_start().strip_prefix([':', '：'])?.trim_start();
        if rest.is_empty() {
            value.remove(0);
        } else {
            *text = rest.into();
        }
        label
    };
    (!label.is_empty() && valid_line(&value)).then_some((label, value))
}

fn small(text: impl Into<String>) -> Inline {
    Inline::Small {
        content: vec![Inline::text(text)],
    }
}

fn senses(items: &[ListItem], start: u32) -> Option<Block> {
    let mut rows = Vec::with_capacity(items.len());
    for item in items {
        let fields = lines(&item.children)?;
        let [sense] = fields.as_slice() else {
            return None;
        };
        let (pos, meaning) = field(sense)?;
        let pad = if pos.chars().count() == 2 { " " } else { "" };
        let label = Inline::TextStyle {
            content: vec![Inline::text(format!(" {pad}{pos}{pad} "))],
            color: None,
        };
        let mut row = vec![label, Inline::text(" ")];
        row.extend(meaning);
        rows.push(ListItem::new(vec![Block::paragraph(row)]));
    }
    Some(Block::List {
        items: rows,
        loose: false,
        ordered: true,
        start,
    })
}

fn word_offsets(text: &str) -> Vec<usize> {
    let mut offsets = Vec::new();
    for (start, segment) in text.split_word_bound_indices() {
        offsets.push(start);
        if let Some((prefix, rest)) = segment.split_once(['\'', '’'])
            && !rest.is_empty()
            && matches!(
                prefix.to_ascii_lowercase().as_str(),
                "c" | "d"
                    | "j"
                    | "l"
                    | "m"
                    | "n"
                    | "s"
                    | "t"
                    | "qu"
                    | "jusqu"
                    | "lorsqu"
                    | "puisqu"
            )
        {
            offsets.push(start + segment.len() - rest.len());
        }
    }
    offsets.push(text.len());
    offsets
}

fn same_spelling(candidate: &str, word: &str) -> bool {
    use caseless::Caseless;
    use unicode_normalization::UnicodeNormalization;

    let turkic = [candidate, word]
        .into_iter()
        .any(|s| s.nfc().any(|c| matches!(c, 'ı' | 'İ')));
    let normalize = |c| match c {
        '’' => '\'',
        'I' if turkic => 'ı',
        'İ' if turkic => 'i',
        _ => c,
    };
    candidate
        .nfc()
        .map(normalize)
        .canonical_caseless_match(word.nfc().map(normalize))
}

fn example_text(source: &[Inline], word: &str) -> Vec<Inline> {
    let text: String = source.iter().map(Inline::plain_text).collect();
    let offsets = word_offsets(&text);
    let width = word_offsets(word).len() - 1;
    let matches = offsets
        .windows(width + 1)
        .map(|span| span[0]..span[width])
        .filter(|range| same_spelling(&text[range.clone()], word));
    highlight(source, &mut 0, &mut matches.peekable())
}

fn highlight(
    source: &[Inline],
    offset: &mut usize,
    matches: &mut std::iter::Peekable<impl Iterator<Item = std::ops::Range<usize>>>,
) -> Vec<Inline> {
    let mut parts = Vec::new();
    for node in source {
        let Inline::Text { text } = node else {
            if let Inline::Emphasis { content } = node {
                parts.push(Inline::Emphasis {
                    content: highlight(content, offset, matches),
                });
            } else {
                *offset += node.plain_text().len();
                parts.push(node.clone());
            }
            continue;
        };
        let mut from = 0;
        while let Some(span) = matches.next_if(|s| s.end <= *offset + text.len()) {
            if span.start < *offset + from {
                continue;
            }
            let (start, end) = (span.start - *offset, span.end - *offset);
            if from < start {
                parts.push(Inline::text(&text[from..start]));
            }
            parts.push(Inline::Strong {
                content: vec![Inline::text(&text[start..end])],
            });
            from = end;
        }
        if from < text.len() {
            parts.push(Inline::text(&text[from..]));
        }
        *offset += text.len();
    }
    parts
}

fn examples(items: &[ListItem], word: &str) -> Option<Block> {
    let mut children = Vec::with_capacity(items.len());
    let mut line_count = None;
    for item in items {
        let lines = lines(&item.children)?;
        if *line_count.get_or_insert(lines.len()) != lines.len() {
            return None;
        }
        let mut sentence = example_text(lines.first()?, word);
        match &lines[1..] {
            [] => {}
            [translation] => {
                sentence.push(Inline::Break);
                sentence.push(Inline::Small {
                    content: translation.to_vec(),
                });
            }
            _ => return None,
        }
        children.push(Block::paragraph(sentence));
    }
    Some(Block::Blockquote {
        children,
        alert: None,
    })
}

fn structured(markdown: &str) -> Option<Document> {
    let arena = comrak::Arena::new();
    let options = options();
    let root = comrak::parse_document(&arena, markdown, &options);
    for item in root
        .descendants()
        .filter(|node| matches!(node.data().value, comrak::nodes::NodeValue::Item(_)))
    {
        if item.data().sourcepos.start.line != item.first_child()?.data().sourcepos.start.line {
            return None;
        }
    }
    let mut rendered = String::new();
    comrak::format_html(root, &options, &mut rendered).ok()?;
    let doc = Parser::new().html(&rendered);
    let [
        head @ ..,
        Block::List {
            items: definitions,
            start,
            ..
        },
        caption,
        Block::List {
            items: pairs,
            start: 1,
            ..
        },
        Block::Paragraph { content, .. },
    ] = doc.blocks.as_slice()
    else {
        return None;
    };
    if !doc.footnotes.is_empty() || definitions.iter().chain(pairs).any(|i| i.checked.is_some()) {
        return None;
    }
    let (word, mut blocks) = header::parse(head)?;
    blocks.push(senses(definitions, *start)?);
    let caption = match caption {
        Block::Heading { content, .. } if valid_line(content) => content.clone(),
        Block::Paragraph { content, .. } => vec![Inline::text(title(content)?)],
        _ => return None,
    };
    blocks.push(heading(2, caption));
    blocks.push(examples(pairs, &word)?);
    let (label, history) = field(content)?;
    let mut content = vec![Inline::text(format!("{label}　"))];
    content.extend(history);
    blocks.push(Block::paragraph(vec![Inline::Small { content }]));
    Some(Document::new(blocks))
}

fn styles(size: f32) -> TextViewParts {
    let ink = AdaptiveColor::new(rgb(0x5444ad), rgb(0xc0b4ff));
    let surface = AdaptiveColor::new(rgb(0xf0edff), rgb(0x352f51));
    let secondary = muted();
    let head = (size * 1.54).min(size + 8.);
    TextViewParts::new()
        .part(Part::Root, |s| s.gap(px(6.)))
        .part(Part::Heading1, move |s| {
            s.text_size(px(head))
                .line_height(px(head * 1.26))
                .font_weight(FontWeight::SEMIBOLD)
                .mt(px(0.))
        })
        .part(Part::Heading2, move |s| {
            s.text_size(px(size * 0.91))
                .line_height(px(size * 1.36))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(secondary)
                .mt(px(6.))
                .letter_spacing(px(0.75))
        })
        .part(Part::Small, move |s| {
            s.text_size(px(size * 0.91))
                .font_weight(FontWeight::NORMAL)
                .text_color(secondary)
                .letter_spacing(px(0.))
        })
        .part(Part::Strong, move |s| {
            s.text_color(ink).font_weight(FontWeight::SEMIBOLD)
        })
        .part(Part::TextStyle, move |s| {
            s.text_color(ink)
                .bg(surface)
                .text_size(px(size * 0.88))
                .font_weight(FontWeight::SEMIBOLD)
                .rounded(px(4.))
        })
        .part(Part::ListItem, move |s| s.ps(px((size * 1.38).max(21.))))
        .part(Part::ListMarker, move |s| {
            s.text_size(px(size * 0.86))
                .text_color(move || secondary)
                .font_weight(FontWeight::NORMAL)
        })
        .part(Part::List, |s| s.gap(px(4.)))
        .part(Part::Blockquote, move |s| {
            s.ps(px(12.))
                .gap(px(9.))
                .border_color(move || ink.opacity(0.51))
                .text_color(move || theme().foreground)
        })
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
