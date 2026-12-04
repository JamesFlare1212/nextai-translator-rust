use super::EnabledSources;
use fasttext::FastText;
use gpui_kit::{SharedString, component::select::SelectItem};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, OnceLock},
};

#[derive(Clone, Copy)]
pub(super) struct Language(
    pub(super) &'static str,
    pub(super) &'static str,
    pub(super) &'static str,
    pub(super) &'static str,
);

#[derive(Clone)]
pub(super) struct LanguageChoice {
    pub(super) lang: Language,
    pub(super) title: SharedString,
}

impl SelectItem for LanguageChoice {
    type Value = &'static str;
    fn title(&self) -> SharedString {
        self.title.clone()
    }
    fn value(&self) -> &Self::Value {
        &self.lang.0
    }
    fn matches(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        self.lang.0.to_lowercase().contains(&query)
            || self.title.to_lowercase().contains(&query)
            || self.lang.2.to_lowercase().contains(&query)
    }
}

const CATALOG: &[(&str, &[Language])] = &[
    (
        "东亚",
        &[
            Language("Simplified Chinese", "简体中文", "zh", "__label__cmn_Hani"),
            Language(
                "Traditional Chinese",
                "繁体中文",
                "zh-Hant",
                "__label__cmn_Hani",
            ),
            Language("Japanese", "日语", "ja", "__label__jpn_Jpan"),
            Language("Korean", "韩语", "ko", "__label__kor_Hang"),
        ],
    ),
    (
        "东南亚、南亚",
        &[
            Language("Vietnamese", "越南语", "vi", "__label__vie_Latn"),
            Language("Thai", "泰语", "th", "__label__tha_Thai"),
            Language("Indonesian", "印尼语", "id", "__label__ind_Latn"),
            Language("Malay", "马来语", "ms", "__label__zsm_Latn"),
            Language("Hindi", "印地语", "hi", "__label__hin_Deva"),
        ],
    ),
    (
        "欧洲",
        &[
            Language("English", "英语", "en", "__label__eng_Latn"),
            Language("French", "法语", "fr", "__label__fra_Latn"),
            Language("German", "德语", "de", "__label__deu_Latn"),
            Language("Spanish", "西班牙语", "es", "__label__spa_Latn"),
            Language("Portuguese", "葡萄牙语", "pt", "__label__por_Latn"),
            Language("Italian", "意大利语", "it", "__label__ita_Latn"),
            Language("Dutch", "荷兰语", "nl", "__label__nld_Latn"),
            Language("Swedish", "瑞典语", "sv", "__label__swe_Latn"),
            Language("Polish", "波兰语", "pl", "__label__pol_Latn"),
            Language("Russian", "俄语", "ru", "__label__rus_Cyrl"),
            Language("Ukrainian", "乌克兰语", "uk", "__label__ukr_Cyrl"),
        ],
    ),
    (
        "其他",
        &[
            Language("Arabic", "阿拉伯语", "ar", "__label__arb_Arab"),
            Language("Turkish", "土耳其语", "tr", "__label__tur_Latn"),
        ],
    ),
];

pub(super) const AUTO: Language = Language("Auto", "自动检测", "", "");
pub(super) const CHINESE: &str = "Simplified Chinese";
pub(super) const ENGLISH: &str = "English";
pub(super) fn groups() -> impl Iterator<Item = (&'static str, &'static [Language])> {
    CATALOG.iter().copied()
}

pub(super) fn languages() -> impl Iterator<Item = Language> {
    groups().flat_map(|(_, items)| items.iter().copied())
}
pub(super) fn language(name: &str) -> Option<Language> {
    languages().find(|l| l.0 == name)
}

fn load_model() -> FastText {
    use std::ptr::null_mut;
    use windows_sys::Win32::System::LibraryLoader::{
        FindResourceW, LoadResource, LockResource, SizeofResource,
    };
    let mut bytes = unsafe {
        let resource = FindResourceW(null_mut(), 101u16 as _, 10u16 as _);
        assert!(!resource.is_null(), "missing GlotLID RCDATA resource");
        let len = SizeofResource(null_mut(), resource) as usize;
        let handle = LoadResource(null_mut(), resource);
        assert!(!handle.is_null(), "could not load GlotLID resource");
        let data = LockResource(handle).cast::<u8>();
        assert!(!data.is_null() && len != 0, "empty GlotLID resource");
        std::slice::from_raw_parts(data, len)
    };
    FastText::load(&mut bytes).expect("verified GlotLID model must load")
}

type SharedModel = Arc<OnceLock<FastText>>;

pub(super) struct Detector {
    candidates: Vec<Language>,
    split_chinese: bool,
    model: Option<SharedModel>,
    rows: OnceLock<Vec<(Language, i64)>>,
}

impl Detector {
    pub(super) fn new(enabled: &EnabledSources) -> Self {
        Self::configured(enabled, None)
    }

    pub(super) fn reconfigured(&self, enabled: &EnabledSources) -> Self {
        Self::configured(enabled, self.model.clone())
    }

    fn configured(enabled: &EnabledSources, model: Option<SharedModel>) -> Self {
        let mut seen = HashSet::new();
        let candidates: Vec<_> = super::enabled_languages(enabled)
            .filter(|l| seen.insert(l.3))
            .collect();
        let model = (!candidates.is_empty()).then(|| model.unwrap_or_default());
        Self {
            candidates,
            split_chinese: enabled.contains("zh") && enabled.contains("zh-Hant"),
            model,
            rows: OnceLock::new(),
        }
    }

    pub(super) fn detect(&self, chars: impl Iterator<Item = char>) -> Option<&'static str> {
        let shared = self.model.as_ref()?;
        let bounded: String = chars.take(4096).collect();
        let sample = bounded
            .lines()
            .filter(|line| !line.trim_start().starts_with("{{<"))
            .collect::<Vec<_>>()
            .join(" ");
        if !sample.chars().any(char::is_alphabetic) {
            return None;
        }
        let model = shared.get_or_init(load_model);
        let rows = self.rows.get_or_init(|| {
            self.candidates
                .iter()
                .map(|&l| {
                    let id = model
                        .dict()
                        .get_id(l.3)
                        .expect("verified GlotLID model must contain menu label")
                        - model.dict().nwords();
                    (l, i64::from(id))
                })
                .collect()
        });
        let vector = model.get_sentence_vector(&sample);
        if vector.iter().all(|&x| x == 0.0) {
            return None;
        }
        let (best, _) = rows
            .iter()
            .map(|&(l, row)| {
                let score: f32 = model
                    .output_matrix()
                    .row(row)
                    .iter()
                    .zip(&vector)
                    .map(|(w, x)| w * x)
                    .sum();
                (l, score)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        Some(
            if best.0 == CHINESE && self.split_chinese && han_score(&sample) > 0 {
                "Traditional Chinese"
            } else {
                best.0
            },
        )
    }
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
    fn detects_east_asian_text_with_the_pinned_model() {
        let enabled = languages().map(|l| l.2.into()).collect();
        let detector = Detector::new(&enabled);
        let detect = |s: &str| detector.detect(s.chars());
        assert_eq!(detect("这是一个汉字的例子"), Some(CHINESE));
        assert_eq!(detect("ｺﾝﾆﾁﾊ"), Some("Japanese"));
        assert_eq!(detect("ㄱㅏ"), Some("Korean"));
        assert_eq!(detect("简体中文・翻译"), Some(CHINESE));
    }

    #[test]
    fn changing_candidates_reuses_weights_and_disabling_all_releases_them() {
        let mut detector = Detector::new(&languages().map(|l| l.2.into()).collect());
        assert!(detector.model.as_ref().unwrap().get().is_none());
        assert_eq!(detector.detect("Refactoring".chars()), Some("Dutch"));
        let loaded = Arc::downgrade(detector.model.as_ref().unwrap());
        detector = detector.reconfigured(&["en".into(), "zh".into()].into());
        assert!(Arc::ptr_eq(
            &loaded.upgrade().unwrap(),
            detector.model.as_ref().unwrap()
        ));
        assert_eq!(detector.detect("Refactoring".chars()), Some(ENGLISH));
        detector = detector.reconfigured(&EnabledSources::new());
        assert!(loaded.upgrade().is_none());
        assert_eq!(detector.detect("Refactoring".chars()), None);
    }

    #[test]
    fn detection_uses_only_enabled_models_and_chinese_variants() {
        let detector = |codes: &[&str]| Detector::new(&codes.iter().map(|s| (*s).into()).collect());
        let bilingual = detector(&["zh-Hant", "en"]);
        assert_eq!(bilingual.detect("Refactoring".chars()), Some(ENGLISH));
        assert_eq!(
            bilingual.detect("编译器".chars()),
            Some("Traditional Chinese")
        );
        assert_eq!(detector(&["zh"]).detect("資料庫".chars()), Some(CHINESE));
        assert_eq!(detector(&[]).detect("Refactoring".chars()), None);
        assert_eq!(detector(&["xx"]).detect("你好".chars()), None);
        for text in [
            "123 🙂",
            "{{< hello >}}",
            &format!("{}hello", " ".repeat(4096)),
        ] {
            assert_eq!(bilingual.detect(text.chars()), None);
        }
    }
}
