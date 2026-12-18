use std::process::{Command, Output};
use uccharan::profile::{
    drama3::{
        preview_russian, preview_tagged, Notation, PreviewError, Reading, RussianDraft,
        RussianPreview, RussianUncertainty, Selection,
    },
    Profile,
};

fn occurrence<'a>(source: &str, word: &'a str, n: usize) -> Selection<'a> {
    let start = source.match_indices(word).nth(n).unwrap().0;
    Selection {
        bytes: start..start + word.len(),
        expected: word,
    }
}

fn ru(source: &str, n: usize, word: &str, selected: Option<usize>) -> RussianPreview {
    preview_russian(source, occurrence(source, word, n), selected).unwrap()
}

fn draft(result: RussianPreview) -> RussianDraft {
    match result {
        RussianPreview::Draft(value) => value,
        _ => panic!("wanted a linguistic draft, got {result:?}"),
    }
}

#[test]
fn english_profile_preserves_one_exact_occurrence_including_line_separator() {
    let line = "The bass swam; the bass line was loud.\r\n";
    let selection = occurrence(line, "bass", 1);
    let cmu = preview_tagged(line, selection.clone(), Reading::EnglishArpabet("B EY1 S")).unwrap();
    assert_eq!(cmu.selection(), &selection);
    assert_eq!(cmu.notation(), Notation::EnglishArpabet);
    assert_eq!(
        cmu.tagged_replacement(),
        "<|phoneme_start|>B EY1 S<|phoneme_end|>"
    );
    assert_eq!(
        cmu.tagged_text(),
        "The bass swam; the <|phoneme_start|>B EY1 S<|phoneme_end|> line was loud.\r\n"
    );

    let ipa = preview_tagged(line, selection, Reading::EnglishIpa("ˈbeɪs")).unwrap();
    assert_eq!(ipa.notation(), Notation::EnglishIpa);
    assert_eq!(
        ipa.tagged_text(),
        "The bass swam; the <|phoneme_start|>ˈbeɪs<|phoneme_end|> line was loud.\r\n"
    );
}

#[test]
fn all_phoneme_and_notation_controls_are_passed_without_silent_conversion() {
    for pronunciation in ["R EH1 D", "R IY1 D", "R EH D", "R IH2 K AO1 R D"] {
        let preview = preview_tagged(
            "Read.",
            occurrence("Read.", "Read", 0),
            Reading::EnglishArpabet(pronunciation),
        )
        .unwrap();
        assert_eq!(
            preview.tagged_replacement(),
            format!("<|phoneme_start|>{pronunciation}<|phoneme_end|>")
        );
    }
    for bad in [
        "B1 EY1 S", "B AE4 S", "B  EY1 S", "B EY1\nS", "b ey1 s", "B ZQ S",
    ] {
        assert_eq!(
            preview_tagged(
                "bass",
                occurrence("bass", "bass", 0),
                Reading::EnglishArpabet(bad)
            ),
            Err(PreviewError::InvalidReading),
            "{bad:?}"
        );
    }
    for bad in [
        "<|phoneme_end|>",
        "ˈˌbeɪs",
        "ˈbeɪsˌ",
        "/beɪs/",
        "beɪs.",
        "beɪs ‎",
        "ːbeɪs",
        "ɪ bʌɡ",
    ] {
        assert_eq!(
            preview_tagged(
                "bass",
                occurrence("bass", "bass", 0),
                Reading::EnglishIpa(bad)
            ),
            Err(PreviewError::InvalidReading),
            "{bad:?}"
        );
    }
}

#[test]
fn mandarin_uses_one_tag_per_han_character_with_tone_digit() {
    let line = "我是一个工程师。";
    let sel = occurrence(line, "工程师", 0);
    let zh = preview_tagged(
        line,
        sel.clone(),
        Reading::MandarinPinyin(&["gong1", "cheng2", "shi1"]),
    )
    .unwrap();
    assert_eq!(zh.notation(), Notation::MandarinPinyin);
    assert_eq!(
        zh.tagged_text(),
        "我是一个<|phoneme_start|>gong1<|phoneme_end|><|phoneme_start|>cheng2<|phoneme_end|><|phoneme_start|>shi1<|phoneme_end|>。"
    );
    for bad in [
        ["gong0", "cheng2", "shi1"],
        ["gong1", "biong1", "shi1"],
        ["gong1", "jei1", "shi1"],
        ["gong1", "chaqi1", "shi1"],
        ["gong1", "cheng2shi1", "shi1"],
        ["gong1", "c3", "shi1"],
        ["Gong1", "cheng2", "shi1"],
    ] {
        assert_eq!(
            preview_tagged(line, sel.clone(), Reading::MandarinPinyin(&bad)),
            Err(PreviewError::InvalidReading)
        );
    }
    assert_eq!(
        preview_tagged(line, sel, Reading::MandarinPinyin(&["gong1", "cheng2"])),
        Err(PreviewError::WrongSyllableCount)
    );
    let astral = "𠮷。";
    let preview = preview_tagged(
        astral,
        occurrence(astral, "𠮷", 0),
        Reading::MandarinPinyin(&["ji2"]),
    )
    .unwrap();
    assert_eq!(
        preview.tagged_text(),
        "<|phoneme_start|>ji2<|phoneme_end|>。"
    );
    for (word, reading) in [
        ("率", "lü4"),
        ("率", "lv4"),
        ("绿", "lü5"),
        ("得", "dei3"),
        ("吗", "ma5"),
        ("嗯", "n5"),
        ("哟", "yo1"),
    ] {
        assert_eq!(
            preview_tagged(
                word,
                occurrence(word, word, 0),
                Reading::MandarinPinyin(&[reading])
            )
            .unwrap()
            .tagged_replacement(),
            format!("<|phoneme_start|>{reading}<|phoneme_end|>")
        );
    }
    assert_eq!(
        preview_tagged(
            "瓲",
            occurrence("瓲", "瓲", 0),
            Reading::MandarinPinyin(&["tunwa3"])
        ),
        Err(PreviewError::InvalidReading)
    );
}

#[test]
fn japanese_digits_go_after_morae_and_not_arbitrary_letters() {
    let line = "橋が見えます。";
    let sel = occurrence(line, "橋が", 0);
    let ja = preview_tagged(
        line,
        sel.clone(),
        Reading::JapanesePitchRomaji("ha0shi1ga0"),
    )
    .unwrap();
    assert_eq!(ja.notation(), Notation::JapanesePitchRomaji);
    assert_eq!(
        ja.tagged_text(),
        "<|phoneme_start|>ha0shi1ga0<|phoneme_end|>見えます。"
    );
    for reading in [
        "hashiga",
        "ha0sh1iga0",
        "ha0shi2ga0",
        "ha0shi1ga0cl",
        "[ha0shi1ga0]",
        "hN0",
    ] {
        assert_eq!(
            preview_tagged(line, sel.clone(), Reading::JapanesePitchRomaji(reading)),
            Err(PreviewError::InvalidReading),
            "{reading}"
        );
    }
    for reading in ["ga0Qka1", "ga0clka1"] {
        let source = "学科";
        let result = preview_tagged(
            source,
            occurrence(source, source, 0),
            Reading::JapanesePitchRomaji(reading),
        );
        assert_eq!(result.is_ok(), reading.contains("cl"));
    }
    let nasal = "安全";
    assert!(preview_tagged(
        nasal,
        occurrence(nasal, nasal, 0),
        Reading::JapanesePitchRomaji("a0N1ze1N1"),
    )
    .is_ok());
}

#[test]
fn ranges_fail_closed_for_stale_mid_utf8_partial_words_and_existing_markup() {
    let cmu = Reading::EnglishArpabet("B EY1 S");
    for line in [
        "bass_wood",
        "bassʼwood",
        "bass’wood",
        "bass\u{ad}wood",
        "wo-bass",
        "bass2",
    ] {
        assert_eq!(
            preview_tagged(line, occurrence(line, "bass", 0), cmu),
            Err(PreviewError::IncompleteSelection),
            "{line}"
        );
    }
    assert_eq!(
        preview_tagged(
            "base",
            Selection {
                bytes: 0..4,
                expected: "bass"
            },
            cmu,
        ),
        Err(PreviewError::StaleSelection)
    );
    let line = "啊";
    for bytes in [1..3, 0..2, 0..7, 0..0, std::ops::Range { start: 2, end: 1 }] {
        assert_eq!(
            preview_tagged(
                line,
                Selection {
                    bytes,
                    expected: line
                },
                Reading::MandarinPinyin(&["a1"])
            ),
            Err(PreviewError::InvalidSelection)
        );
    }
    for line in [
        "[bass]",
        "<bass>",
        "<|phoneme_start|>bass<|phoneme_end|>",
        "\u{0}bass",
    ] {
        assert_eq!(
            preview_tagged(line, occurrence(line, "bass", 0), cmu),
            Err(PreviewError::ExistingMarkup)
        );
    }
    for ja in ["カ\u{3099}", "カ\u{ff9e}", "カー"] {
        assert_eq!(
            preview_tagged(
                ja,
                occurrence(ja, "カ", 0),
                Reading::JapanesePitchRomaji("ga0")
            ),
            Err(PreviewError::IncompleteSelection)
        );
    }
    let line = "x".repeat(70_000);
    assert_eq!(
        preview_tagged(&line, occurrence(&line, "x", 0), cmu),
        Err(PreviewError::Limit)
    );
}

#[test]
fn unrecognized_boundary_characters_cannot_be_stranded_outside_a_tag() {
    let cmu = Reading::EnglishArpabet("B EY1 S");
    for line in [
        "bass\u{1dc0}",
        "bass\u{1d165}",
        "bass\u{200d}",
        "x\u{1dc0}bass",
        "bass\u{034f}",
    ] {
        assert_eq!(
            preview_tagged(line, occurrence(line, "bass", 0), cmu),
            Err(PreviewError::IncompleteSelection),
            "{line:?}"
        );
    }
    assert!(preview_tagged("«bass»", occurrence("«bass»", "bass", 0), cmu).is_ok());
    let line = "先𠮷\u{e0100}後";
    assert_eq!(
        preview_tagged(
            line,
            occurrence(line, "𠮷", 0),
            Reading::MandarinPinyin(&["ji2"])
        ),
        Err(PreviewError::IncompleteSelection)
    );
    let line = "муку\u{1dc0}";
    assert_eq!(
        preview_russian(line, occurrence(line, "муку", 0), Some(0)),
        Err(PreviewError::IncompleteSelection)
    );
}

#[test]
fn japanese_small_kana_keeps_the_mora_and_allows_a_following_character() {
    let line = "前のキャ見えます。";
    let reading = Reading::JapanesePitchRomaji("kya1");
    for partial in ["キ", "ャ"] {
        assert_eq!(
            preview_tagged(line, occurrence(line, partial, 0), reading),
            Err(PreviewError::IncompleteSelection)
        );
    }
    assert_eq!(
        preview_tagged(line, occurrence(line, "キャ", 0), reading)
            .unwrap()
            .tagged_text(),
        "前の<|phoneme_start|>kya1<|phoneme_end|>見えます。"
    );
    assert!(preview_tagged(
        line,
        occurrence(line, "見", 0),
        Reading::JapanesePitchRomaji("mi0")
    )
    .is_ok());
    let sokuon = "切った";
    for partial in ["切っ", "っ", "た"] {
        assert_eq!(
            preview_tagged(
                sokuon,
                occurrence(sokuon, partial, 0),
                Reading::JapanesePitchRomaji("ta0")
            ),
            Err(PreviewError::IncompleteSelection)
        );
    }
    assert!(preview_tagged(
        sokuon,
        occurrence(sokuon, sokuon, 0),
        Reading::JapanesePitchRomaji("ki0clta1")
    )
    .is_ok());
}

#[test]
fn russian_acute_does_not_disable_lexical_what_or_that_respelling() {
    let line = "Что́ сказать, что́бы не исправлять исходник?";
    let a = draft(ru(line, 0, "Что́", None));
    let b = draft(ru(line, 0, "что́бы", Some(0)));
    assert_eq!(
        (a.ipa.as_str(), a.vowel_index, a.lexical_respelling),
        ("ˈʂto", 0, true)
    );
    assert_eq!(
        (b.ipa.as_str(), b.vowel_index, b.lexical_respelling),
        ("ˈʂtobɨ", 0, true)
    );
    assert_eq!(
        ru("чтобы", 0, "чтобы", Some(1)),
        RussianPreview::Uncertain(RussianUncertainty::LexicalVariant)
    );
    assert_eq!(line, "Что́ сказать, что́бы не исправлять исходник?");
}

#[test]
fn russian_marks_syllable_not_vowel_and_keeps_word_intact_for_both_choices() {
    let line = "Свежая мука, в настоящую муку, снова муку.";
    let first = draft(ru(line, 1, "муку", Some(0)));
    let second = draft(ru(line, 1, "муку", Some(1)));
    assert_eq!((first.ipa.as_str(), first.vowel_index), ("ˈmukʊ", 0));
    assert_eq!((second.ipa.as_str(), second.vowel_index), ("mʊˈku", 1));
    assert!(!first.ipa.contains("mm"));
    assert_eq!(
        ru(line, 1, "муку", None),
        RussianPreview::Uncertain(RussianUncertainty::NeedsStress)
    );
    assert_eq!(line, "Свежая мука, в настоящую муку, снова муку.");
    let later = draft(ru("замок вечер", 0, "вечер", Some(1)));
    assert!(later.ipa.contains("ˈtɕe"), "{later:?}");
}

#[test]
fn russian_compose_yo_and_short_i_preserve_vowel_index_without_rewriting_source() {
    for (a, b) in [("Ё́лка", "Е\u{0308}\u{0301}лка"), ("ма́йка", "ма́и\u{0306}ка")]
    {
        assert_eq!(ru(a, 0, a, None), ru(b, 0, b, None));
        assert!(matches!(ru(a, 0, a, None), RussianPreview::Draft(_)));
    }
    assert_eq!(
        ru("ёлка", 0, "ёлка", None),
        RussianPreview::Uncertain(RussianUncertainty::NeedsStress)
    );
    assert_eq!(
        ru("му́ку", 0, "му́ку", Some(1)),
        RussianPreview::Uncertain(RussianUncertainty::ConflictingStress)
    );
    assert_eq!(
        preview_russian("муку", occurrence("муку", "муку", 0), Some(2)),
        Err(PreviewError::InvalidStress)
    );
    for word in ["м+уку", "му́ку́", "муку́\u{0308}", "мук\u{0301}у"] {
        assert!(
            preview_russian(word, occurrence(word, word, 0), None).is_err(),
            "{word}"
        );
    }
    assert_eq!(
        ru("расту́", 0, "расту́", None),
        RussianPreview::Uncertain(RussianUncertainty::ComplexSyllable)
    );
}

#[test]
fn ordinary_profile_enum_and_name_resolution_are_unchanged() {
    let names = [
        "espeak-ipa",
        "piper",
        "kokoro",
        "kitten",
        "matcha",
        "sherpa-onnx",
    ];
    assert_eq!(Profile::ALL.map(Profile::name), names);
    for name in names {
        assert_eq!(Profile::parse(name).map(Profile::name), Some(name));
    }
    assert_eq!(Profile::parse("IPA"), Some(Profile::EspeakIpa));
    assert!(Profile::parse("drama3").is_none());
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_uccharan"))
        .args(args)
        .output()
        .expect("the uccharan binary runs")
}

#[test]
fn exact_cli_separates_tagged_previews_from_drafts_and_refusals() {
    let en = run(&[
        "--drama3-preview",
        "en-arpabet",
        "0",
        "4",
        "bass",
        "B EY1 S",
        "bass/bass.",
    ]);
    assert!(
        en.status.success(),
        "{}",
        String::from_utf8_lossy(&en.stderr)
    );
    assert_eq!(
        String::from_utf8(en.stdout)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        vec![
            "documented_hosted_syntax",
            "<|phoneme_start|>B EY1 S<|phoneme_end|>/bass."
        ]
    );
    let rus = run(&[
        "--drama3-preview",
        "ru-draft",
        "0",
        "8",
        "муку",
        "0",
        "муку.",
    ]);
    assert!(
        rus.status.success(),
        "{}",
        String::from_utf8_lossy(&rus.stderr)
    );
    assert_eq!(
        String::from_utf8(rus.stdout)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        vec!["linguistic_draft_only", "ˈmukʊ"]
    );
    let unknown = run(&[
        "--drama3-preview",
        "ru-draft",
        "0",
        "8",
        "муку",
        "source",
        "муку.",
    ]);
    assert!(unknown.status.success());
    assert_eq!(
        String::from_utf8(unknown.stdout).unwrap().lines().next(),
        Some("uncertain")
    );
    let refusal = run(&[
        "--drama3-preview",
        "en-ipa",
        "0",
        "4",
        "bass",
        "ˈbeɪs",
        "base.",
    ]);
    assert_eq!(refusal.status.code(), Some(2));
    assert!(refusal.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&refusal.stderr).contains("base"));
}
