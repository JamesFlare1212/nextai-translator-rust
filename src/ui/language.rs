use gpui_kit::{SharedString, component::select::SelectItem};
use std::{collections::HashMap, sync::LazyLock};
use unicode_script::{Script, UnicodeScript};

#[derive(Clone, Copy)]
pub(super) struct Language(
    pub(super) &'static str,
    pub(super) &'static str,
    pub(super) &'static str,
);

impl SelectItem for Language {
    type Value = &'static str;
    fn title(&self) -> SharedString {
        self.1.into()
    }
    fn value(&self) -> &Self::Value {
        &self.0
    }
    fn matches(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        self.0.to_lowercase().contains(&query)
            || self.1.to_lowercase().contains(&query)
            || self.2.to_lowercase().contains(&query)
    }
}

pub(super) const GROUPS: &[(&str, &[Language])] = &[
    (
        "东亚",
        &[
            Language("Simplified Chinese", "简体中文", "zh"),
            Language("Traditional Chinese", "繁体中文", "zh-Hant"),
            Language("Japanese", "日语", "ja"),
            Language("Korean", "韩语", "ko"),
        ],
    ),
    (
        "东南亚、南亚",
        &[
            Language("Vietnamese", "越南语", "vi"),
            Language("Thai", "泰语", "th"),
            Language("Indonesian", "印尼语", "id"),
            Language("Malay", "马来语", "ms"),
            Language("Hindi", "印地语", "hi"),
        ],
    ),
    (
        "欧洲",
        &[
            Language("English", "英语", "en"),
            Language("French", "法语", "fr"),
            Language("German", "德语", "de"),
            Language("Spanish", "西班牙语", "es"),
            Language("Portuguese", "葡萄牙语", "pt"),
            Language("Italian", "意大利语", "it"),
            Language("Dutch", "荷兰语", "nl"),
            Language("Swedish", "瑞典语", "sv"),
            Language("Polish", "波兰语", "pl"),
            Language("Russian", "俄语", "ru"),
            Language("Ukrainian", "乌克兰语", "uk"),
        ],
    ),
    (
        "其他",
        &[
            Language("Arabic", "阿拉伯语", "ar"),
            Language("Turkish", "土耳其语", "tr"),
        ],
    ),
];

pub(super) const AUTO: Language = Language("Auto", "自动检测", "");
pub(super) const CHINESE: &str = "Simplified Chinese";
pub(super) const ENGLISH: &str = "English";
pub(super) fn languages() -> impl Iterator<Item = Language> {
    GROUPS.iter().flat_map(|(_, items)| items.iter().copied())
}
pub(super) fn language(name: &str) -> Option<Language> {
    languages().find(|l| l.0 == name)
}

pub(super) fn detect(text: &str) -> Option<&'static str> {
    let bounded: String = text.chars().take(4096).collect();
    let sample = bounded
        .lines()
        .filter(|line| !line.trim_start().starts_with("{{<"))
        .collect::<Vec<_>>()
        .join(" ");
    let scripts = || sample.chars().map(|c| c.script());
    if scripts().any(|s| matches!(s, Script::Hiragana | Script::Katakana)) {
        return Some("Japanese");
    }
    if scripts().any(|s| s == Script::Hangul) {
        return Some("Korean");
    }
    let han = scripts().filter(|&s| s == Script::Han).count();
    let info = whatlang::detect(&sample);
    if han > 0
        && (han * 2 >= sample.chars().filter(|c| c.is_alphabetic()).count()
            || info.as_ref().is_some_and(|i| i.lang().code() == "cmn"))
    {
        return Some(if han_score(&sample) > 0 {
            "Traditional Chinese"
        } else {
            CHINESE
        });
    }
    let info = info?;
    if !info.is_reliable() {
        let common_english = sample.split(|c: char| !c.is_ascii_alphabetic()).any(|w| {
            matches!(
                w.to_ascii_lowercase().as_str(),
                "the" | "hello" | "thanks" | "this" | "that" | "please" | "you" | "with"
            )
        });
        return (sample.is_ascii() && (info.lang() == whatlang::Lang::Eng || common_english))
            .then_some(ENGLISH);
    }
    language(info.lang().eng_name()).map(|l| l.0)
}

fn han_score(s: &str) -> i32 {
    static VARIANTS: LazyLock<HashMap<char, i32>> = LazyLock::new(|| {
        let mut lines = include_str!("../../assets/han-variants.txt").lines();
        let simple = lines.next().unwrap();
        let traditional = lines.next().unwrap();
        traditional
            .chars()
            .map(|c| (c, 1))
            .chain(simple.chars().map(|c| (c, -1)))
            .collect()
    });
    s.chars().filter_map(|c| VARIANTS.get(&c)).sum()
}

pub(super) fn automatic_target(
    source: Option<&str>,
    preferred: &'static str,
    reverse: &'static str,
) -> &'static str {
    let chinese = |s: &str| matches!(s, "Simplified Chinese" | "Traditional Chinese");
    if source.is_some_and(|s| s == preferred || (chinese(s) && chinese(preferred))) {
        reverse
    } else {
        preferred
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_extended_and_halfwidth_scripts_without_treating_punctuation_as_kana() {
        assert_eq!(detect("𠮷"), Some(CHINESE));
        assert_eq!(detect("ｺﾝﾆﾁﾊ"), Some("Japanese"));
        assert_eq!(detect("ㄱㅏ"), Some("Korean"));
        assert_eq!(detect("简体中文・翻译"), Some(CHINESE));
    }
}
