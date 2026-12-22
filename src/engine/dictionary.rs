fn labels(target: &str) -> [&'static str; 6] {
    match target {
        "Chinese" | "Simplified Chinese" => ["原形", "语言", "音标", "释义", "例句", "词源"],
        "Traditional Chinese" => ["原形", "語言", "音標", "釋義", "例句", "詞源"],
        "Japanese" => ["見出し語", "言語", "発音", "意味", "例文", "語源"],
        "Korean" => ["원형", "언어", "발음", "뜻", "예문", "어원"],
        "Vietnamese" => [
            "Từ gốc",
            "Ngôn ngữ",
            "Phiên âm",
            "Nghĩa",
            "Ví dụ",
            "Từ nguyên",
        ],
        "Thai" => [
            "คำศัพท์",
            "ภาษา",
            "การออกเสียง",
            "ความหมาย",
            "ตัวอย่าง",
            "นิรุกติศาสตร์",
        ],
        "Indonesian" => [
            "Kata dasar",
            "Bahasa",
            "Pelafalan",
            "Makna",
            "Contoh",
            "Etimologi",
        ],
        "Malay" => [
            "Kata dasar",
            "Bahasa",
            "Sebutan",
            "Makna",
            "Contoh",
            "Etimologi",
        ],
        "Hindi" => ["मूल रूप", "भाषा", "उच्चारण", "अर्थ", "उदाहरण", "व्युत्पत्ति"],
        "French" => [
            "Mot",
            "Langue",
            "Prononciation",
            "Sens",
            "Exemples",
            "Étymologie",
        ],
        "German" => [
            "Grundform",
            "Sprache",
            "Aussprache",
            "Bedeutungen",
            "Beispiele",
            "Herkunft",
        ],
        "Spanish" => [
            "Palabra",
            "Idioma",
            "Pronunciación",
            "Acepciones",
            "Ejemplos",
            "Etimología",
        ],
        "Portuguese" => [
            "Palavra",
            "Idioma",
            "Pronúncia",
            "Significados",
            "Exemplos",
            "Etimologia",
        ],
        "Italian" => [
            "Parola",
            "Lingua",
            "Pronuncia",
            "Significati",
            "Esempi",
            "Etimologia",
        ],
        "Dutch" => [
            "Grondvorm",
            "Taal",
            "Uitspraak",
            "Betekenissen",
            "Voorbeelden",
            "Etymologie",
        ],
        "Swedish" => [
            "Ord",
            "Språk",
            "Uttal",
            "Betydelser",
            "Exempel",
            "Etymologi",
        ],
        "Polish" => [
            "Słowo",
            "Język",
            "Wymowa",
            "Znaczenia",
            "Przykłady",
            "Etymologia",
        ],
        "Russian" => [
            "Слово",
            "Язык",
            "Произношение",
            "Значения",
            "Примеры",
            "Этимология",
        ],
        "Ukrainian" => [
            "Слово",
            "Мова",
            "Вимова",
            "Значення",
            "Приклади",
            "Етимологія",
        ],
        "Arabic" => ["الكلمة", "اللغة", "النطق", "المعاني", "أمثلة", "أصل الكلمة"],
        "Turkish" => ["Sözcük", "Dil", "Telaffuz", "Anlamlar", "Örnekler", "Köken"],
        _ => ["Word", "Language", "IPA", "Senses", "Examples", "Etymology"],
    }
}

pub(super) fn instructions(source: &str, target: &str) -> String {
    let [word, language, phonetics, senses, examples, origin] = labels(target);
    let colon = match target {
        "Chinese" | "Simplified Chinese" | "Traditional Chinese" | "Japanese" => "：",
        "French" => " : ",
        _ => ": ",
    };
    let correction = match target {
        "Chinese" | "Simplified Chinese" => "（建议拼写：{correct spelling}）",
        "Traditional Chinese" => "（建議拼寫：{correct spelling}）",
        "Japanese" => "（{typo} → {correct spelling}）",
        _ => " ({typo} → {correct spelling})",
    };
    let tones = if source.contains("Chinese") || source.eq_ignore_ascii_case("Auto") {
        " For Mandarin, first identify each syllable's tone mark in standard pinyin silently. Convert the mark to IPA pitch: ā → ˥ (level), á → ˧˥, ǎ → ˨˩˦, à → ˥˩ (falling). A macron always gives a level tone."
    } else {
        ""
    };
    let (example_rule, sample) = if source.eq_ignore_ascii_case(target) {
        (
            "three example sentences in the source language, one per item without a translation",
            "1. {sentence 1}\n2. {sentence 2}\n3. {sentence 3}",
        )
    } else {
        (
            "three bilingual example sentences in the source language, each followed by its translation on the next line indented by exactly three spaces",
            "1. {sentence 1}\n   {translation 1}\n2. {sentence 2}\n   {translation 2}\n3. {sentence 3}\n   {translation 3}",
        )
    };
    format!(
        "\n\nFor a single word, always return a Markdown dictionary entry in {target}. A single inflected form (including a plural or conjugated verb), one-word greeting, interjection or likely misspelling also requires a full entry. \
         Only for a phrase or sentence containing multiple words, even without spaces, give just its translation preserving meaning and formatting.\n\
         Follow the template below exactly. Replace every braced placeholder including the braces. Keep the labels, punctuation, line breaks and indentation. No code fences, tables, preface or extra sections.\n\
         First identify the dictionary headword (lemma) in the source language. Use its conventional citation form, including irregular forms. \
         For English use the singular noun or base verb (mice → mouse /maʊs/, wrote → write /raɪt/, jumped → jump /dʒʌmp/).\n\
         Write just the lemma in its original script. Name the source language in {target}. Give the IPA of the headword between slashes. \
         Exclude inflection endings absent from the lemma. Include distinct readings of the lemma when relevant. Never substitute romanization for IPA.{tones}\n\
         Use a numbered list with one item per sense. Each bold label contains only a short part of speech in {target}. \
         For inflected input, list only senses and parts of speech that the submitted form can express. Omit unrelated meanings of the lemma, such as noun senses for a past-tense verb. \
         Put a brief inflection note in the first meaning after the colon, only once. Distinguish the simple past from the past participle (e.g. wrote vs written). Keep all notes and parentheses out of the label. \
         Give at least {example_rule}. Bold the word as it occurs in each source sentence using **double asterisks**. Natural inflections are welcome in examples. \
         Keep the etymology on one line. If a fact is unknown, say so in {target}.\n\
         Never silently correct a misspelling. If the input is a typo, use the corrected lemma and replace the entire **{senses}** title below with **{senses}{correction}**. Fill in the actual corrected word. A valid inflection is never a spelling error.\n\n\
         **{word}**{colon}{{lemma}}\n\
         **{language}**{colon}{{source language}}\n\
         **{phonetics}**{colon}{{IPA of lemma}}\n\n\
         **{senses}**\n\n\
         1. **{{part of speech only}}**{colon}{{meaning}}\n\n\
         **{examples}**\n\n\
         {sample}\n\n\
         **{origin}**{colon}{{etymology}}"
    )
}
