use super::{CHINESE, detect, language};
use flate2::read::ZlibDecoder;
use std::{io::Read, sync::LazyLock};
use unicode_script::{Script, UnicodeScript};

const DATA: &[u8] = include_bytes!("../../../assets/wordfreq/blocks.bin");
static INDEX: LazyLock<Vec<(&str, usize)>> = LazyLock::new(|| {
    include_str!("../../../assets/wordfreq/index.tsv")
        .lines()
        .map(|line| {
            let (word, offset) = line.split_once('\t').unwrap();
            (word, offset.parse().unwrap())
        })
        .collect()
});

#[derive(Debug, PartialEq)]
pub(crate) enum Decision {
    Detected(&'static str),
    PreferTarget,
    Unknown,
}

impl Decision {
    pub(crate) fn source(&self) -> Option<&'static str> {
        match self {
            Self::Detected(name) => Some(name),
            _ => None,
        }
    }
}

fn base(name: &str) -> &str {
    match name {
        "Traditional Chinese" | "Classical Chinese" => CHINESE,
        _ => language(name).and_then(|l| l.2).unwrap_or(name),
    }
}

fn rank(scores: &str, source: &str, target: &str) -> Decision {
    let (source, target) = (base(source), base(target));
    let mut ranked: Vec<_> = scores
        .split('\t')
        .filter_map(|entry| {
            let (name, score) = entry.rsplit_once(':')?;
            let name = language(name)?.0;
            Some((
                score.parse::<u16>().ok()?
                    + if name == source || name == target {
                        100
                    } else {
                        0
                    },
                name,
            ))
        })
        .collect();
    ranked.sort_unstable_by(|a, b| b.cmp(a));
    match ranked.as_slice() {
        [(a, first), (b, second), ..] if a - b <= 50 => {
            if (*first == source && *second == target) || (*first == target && *second == source) {
                Decision::PreferTarget
            } else {
                Decision::Unknown
            }
        }
        [(_, name), ..] => Decision::Detected(name),
        [] => Decision::Unknown,
    }
}

pub(crate) fn classify(text: &str, source: &str, target: &str) -> Decision {
    let word = text.trim();
    if !word.is_empty()
        && word.len() <= 256
        && word
            .chars()
            .all(|c| c.is_alphabetic() && c.script() == Script::Latin)
    {
        let word = word.to_lowercase();
        let end = INDEX.partition_point(|(first, _)| *first <= word.as_str());
        if end > 0 {
            let start = INDEX[end - 1].1;
            let stop = INDEX.get(end).map_or(DATA.len(), |entry| entry.1);
            let mut block = String::new();
            ZlibDecoder::new(&DATA[start..stop])
                .read_to_string(&mut block)
                .expect("invalid wordfreq block");
            if let Some((_, scores)) = block
                .lines()
                .filter_map(|line| line.split_once('\t'))
                .find(|(key, _)| *key == word)
            {
                return rank(scores, source, target);
            }
        }
    }
    detect(text).map_or(Decision::Unknown, Decision::Detected)
}

#[cfg(test)]
mod tests {
    use super::super::ENGLISH;
    use super::*;

    #[test]
    fn prefer_target_only_for_close_default_pair_in_either_order() {
        for scores in [
            "English:401\tSimplified Chinese:351",
            "English:351\tSimplified Chinese:401",
        ] {
            assert_eq!(rank(scores, ENGLISH, CHINESE), Decision::PreferTarget);
        }
        assert_eq!(
            rank("English:350\tSimplified Chinese:401", ENGLISH, CHINESE),
            Decision::Detected(CHINESE)
        );
        assert_eq!(
            rank(
                "English:401\tFrench:510\tSimplified Chinese:351",
                ENGLISH,
                CHINESE
            ),
            Decision::Unknown
        );
        assert_eq!(
            rank("English:401\tFrench:510", "English (UK)", "French"),
            Decision::Detected("French")
        );
        assert_eq!(
            rank(
                "English:401\tSimplified Chinese:401",
                "English (UK)",
                "Traditional Chinese"
            ),
            Decision::PreferTarget
        );
    }

    #[test]
    fn uses_bundled_scores_and_preserves_script_detection() {
        assert_eq!(
            classify("Refactoring", ENGLISH, CHINESE),
            Decision::Detected(ENGLISH)
        );
        assert_eq!(classify("pain", ENGLISH, "French"), Decision::PreferTarget);
        assert_eq!(
            classify("简体中文", ENGLISH, CHINESE),
            Decision::Detected(CHINESE)
        );
    }
}
