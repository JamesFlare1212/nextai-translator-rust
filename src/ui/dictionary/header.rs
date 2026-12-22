use super::{Block, Inline, bold_text, engine, field, heading, lines, small, title};

#[derive(Default)]
struct Header {
    word: Option<String>,
    language: Option<String>,
    pronunciation: Option<String>,
}

impl Header {
    fn insert(&mut self, line: &[Inline]) -> Option<()> {
        let (label, content) = field(line)?;
        let slot = match label.to_lowercase().as_str() {
            "原形"
            | "原型"
            | "原词"
            | "原詞"
            | "单词"
            | "單詞"
            | "词条"
            | "詞條"
            | "基本形"
            | "原形词"
            | "原形詞"
            | "词头"
            | "詞頭"
            | "見出し語"
            | "単語"
            | "원형"
            | "기본형"
            | "word"
            | "headword"
            | "lemma"
            | "original form"
            | "base form"
            | "dictionary form"
            | "mot"
            | "forme originale"
            | "lemme"
            | "wort"
            | "grundform"
            | "palabra"
            | "forma original"
            | "palavra"
            | "parola"
            | "forma originale"
            | "woord"
            | "grondvorm"
            | "ord"
            | "grundform av ordet"
            | "słowo"
            | "forma podstawowa"
            | "слово"
            | "начальная форма"
            | "початкова форма"
            | "kelime"
            | "sözcük"
            | "kata"
            | "kata dasar"
            | "từ"
            | "từ gốc"
            | "คำ"
            | "คำศัพท์"
            | "शब्द"
            | "मूल रूप"
            | "الكلمة" => &mut self.word,
            "语言" | "語言" | "语种" | "語種" | "言語" | "언어" | "language"
            | "source language" | "langue" | "sprache" | "idioma" | "lengua" | "língua"
            | "lingua" | "taal" | "språk" | "język" | "язык" | "мова" | "dil" | "bahasa"
            | "ngôn ngữ" | "ภาษา" | "भाषा" | "اللغة" => &mut self.language,
            "音标"
            | "音標"
            | "发音"
            | "發音"
            | "读音"
            | "讀音"
            | "拼音"
            | "发音（ipa）"
            | "音标（ipa）"
            | "発音"
            | "発音記号"
            | "読み方"
            | "발음"
            | "ipa"
            | "pronunciation"
            | "pronunciation (ipa)"
            | "phonetics"
            | "phonetic notation"
            | "phonetic transcription"
            | "transcription"
            | "prononciation"
            | "aussprache"
            | "pronunciación"
            | "pronúncia"
            | "pronuncia"
            | "uitspraak"
            | "uttal"
            | "wymowa"
            | "произношение"
            | "транскрипция"
            | "вимова"
            | "транскрипція"
            | "telaffuz"
            | "pelafalan"
            | "pengucapan"
            | "sebutan"
            | "phát âm"
            | "phiên âm"
            | "การออกเสียง"
            | "उच्चारण"
            | "النطق" => &mut self.pronunciation,
            _ => return None,
        };
        if slot.is_some() {
            return None;
        }
        *slot = Some(plain_value(&content)?.to_owned());
        Some(())
    }
}

fn plain_value(content: &[Inline]) -> Option<&str> {
    let mut nodes = content
        .iter()
        .filter(|node| !matches!(node, Inline::Text { text } if text.trim().is_empty()));
    match (nodes.next()?, nodes.next()) {
        (Inline::Text { text }, None) => Some(text.trim()),
        (Inline::Strong { content } | Inline::Emphasis { content }, None) => {
            plain_value(content).filter(|value| !value.ends_with([':', '：']))
        }
        _ => None,
    }
}

fn readings(value: &str) -> usize {
    value.matches('/').count() / 2 + value.matches('[').count().min(value.matches(']').count())
}

pub(super) fn parse(head: &[Block]) -> Option<(String, Vec<Block>)> {
    let fields = lines(head)?;
    let [first, second, third, section] = fields.as_slice() else {
        return None;
    };
    let mut header = Header::default();
    if let [bare] = *first {
        header.word = Some(bold_text(bare)?.to_owned());
    } else {
        header.insert(first)?;
    }
    header.insert(second)?;
    header.insert(third)?;
    let word = header.word?;
    if !engine::possible_word(&word) {
        return None;
    }
    let language = header.language?;
    let pronunciation = header.pronunciation?;
    let mut blocks = if readings(&pronunciation) > 1 || pronunciation.chars().count() > 20 {
        vec![
            heading(
                1,
                vec![Inline::text(&word), Inline::text(" "), small(language)],
            ),
            Block::paragraph(vec![small(pronunciation)]),
        ]
    } else {
        vec![heading(
            1,
            vec![
                Inline::text(&word),
                Inline::text(" "),
                small(format!("{pronunciation}　{language}")),
            ],
        )]
    };
    let caption = match head.last()? {
        Block::Heading { .. } => section.to_vec(),
        _ => vec![Inline::text(title(section)?)],
    };
    if !matches!(caption.as_slice(), [Inline::Text {text}] if matches!(
        text.trim().to_lowercase().as_str(), "释义" | "釋義" | "词义" | "詞義" | "senses" | "meanings" | "definitions"
    )) {
        blocks.push(heading(2, caption));
    }
    Some((word, blocks))
}
