//! Russian linguistic preview. Not an engine format.

use std::sync::OnceLock;

use crate::{
    cyr::{self, Kind, StressList, Style},
    langdef::LangFile,
};

use super::{checked_selection, complete_word, PreviewError, Selection};

const ACUTE: char = '\u{0301}';
const RU_VOWELS: &str = "аеёиоуыэюя";
const IPA_VOWELS: &str = "aeiouyɛəɐɨɪʊ";

// Multigraphs first. An ambiguous internal cluster is not automatically
// assigned to the previous or the stressed syllable.
const RU_CONSONANTS: &[&str] = &[
    "tɕ", "dʑ", "dʒ", "ts", "dz", "p", "b", "t", "d", "k", "ɡ", "f", "v", "s", "z", "ʂ", "ʐ", "ɕ",
    "ʑ", "x", "ɦ", "ɣ", "m", "n", "l", "ɫ", "r", "j",
];

/// A Russian result is always linguistic-only, even with an explicit choice.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RussianPreview {
    /// Rule-based candidate for reading/editing by the author, not for rendering.
    Draft(RussianDraft),
    /// No candidate was offered. The source has not been changed.
    Uncertain(RussianUncertainty),
}

/// A reviewable isolated-word draft in IPA, independent of any model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RussianDraft {
    /// Linguistic draft with the stress mark before the syllable.
    pub ipa: String,
    /// Zero-based original vowel ordinal, not a byte or IPA index.
    pub vowel_index: usize,
    /// Whether the exact built-in lexical respelling was used, for example
    /// the consonant change in что́. The original spelling is never replaced.
    pub lexical_respelling: bool,
}

/// Why the Russian subset did not offer a draft for this selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RussianUncertainty {
    /// No unambiguous author choice; the profile never guesses a homograph.
    NeedsStress,
    /// The chosen vowel conflicts with current source marking.
    ConflictingStress,
    /// Lexical alternative would change vowels or disagree with the choice.
    LexicalVariant,
    /// The stress placement in a consonant cluster needs human syllabification.
    ComplexSyllable,
    /// Rules did not preserve a one-to-one alignment of vowels.
    UnalignedVowels,
}

impl std::fmt::Display for RussianUncertainty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NeedsStress => "choose a vowel or use one explicit source accent",
            Self::ConflictingStress => "the choice disagrees with the source accent",
            Self::LexicalVariant => "the known lexical spelling needs a separate reading choice",
            Self::ComplexSyllable => "the syllable boundary needs manual review",
            Self::UnalignedVowels => "the isolated-word rule output did not align with the input",
        })
    }
}

/// Preview one exact Russian word. If supplied, the index counts Russian
/// vowels from zero after composing decomposed ё and й. With no index, only
/// one source acute or a single vowel resolves stress. Bare multisyllabic ё
/// and '+' markup are not silently interpreted. The original stays intact.
///
/// This is an isolated-word draft; it does not resolve phrase stress, timing,
/// homograph context or engine behavior. It cannot emit a Drama 3 tag.
pub fn preview_russian(
    source: &str,
    selection: Selection<'_>,
    vowel_index: Option<usize>,
) -> Result<RussianPreview, PreviewError> {
    let selected = checked_selection(source, &selection)?;
    complete_word(source, &selection.bytes)?;

    let (lower, annotated) = russian_word(selected)?;
    let vowels: Vec<char> = lower.chars().filter(|&c| is_vowel(c)).collect();
    let index = match (vowel_index, annotated) {
        (Some(chosen), _) if chosen >= vowels.len() => return Err(PreviewError::InvalidStress),
        (Some(chosen), Some(marked)) if chosen != marked => {
            return Ok(RussianPreview::Uncertain(
                RussianUncertainty::ConflictingStress,
            ));
        }
        (Some(chosen), _) | (None, Some(chosen)) => chosen,
        (None, None) if vowels.len() == 1 => 0,
        (None, None) => return Ok(RussianPreview::Uncertain(RussianUncertainty::NeedsStress)),
    };

    // The normal espeak-style reader returns early on an acute. For this
    // explicitly separate profile look up the plain exact word first, then
    // retain only respellings bound to the same vowel sequence and author
    // stress. This preserves the existing што/штобы rules for что́/что́бы.
    let mut respelling = None;
    if let Some(lexical) = stress_list().words.get(&lower) {
        let (word, lexical_stress) = russian_word(lexical).unwrap_or_default();
        if word != lower {
            if lexical_stress != Some(index)
                || !word
                    .chars()
                    .filter(|&c| is_vowel(c))
                    .eq(vowels.iter().copied())
            {
                return Ok(RussianPreview::Uncertain(
                    RussianUncertainty::LexicalVariant,
                ));
            }
            respelling = Some(word);
        }
    }

    let pronunciation_spelling = respelling.as_deref().unwrap_or(&lower);
    let mut marked = String::with_capacity(pronunciation_spelling.len() + ACUTE.len_utf8());
    let mut next_vowel = 0;
    for c in pronunciation_spelling.chars() {
        marked.push(c);
        if is_vowel(c) {
            if next_vowel == index {
                marked.push(ACUTE);
            }
            next_vowel += 1;
        }
    }
    let raw = cyr::read(Kind::Ru, &marked, Style::Improved);
    let ipa = match syllable_stress(&raw, vowels.len(), index) {
        Ok(ipa) => ipa,
        Err(reason) => return Ok(RussianPreview::Uncertain(reason)),
    };
    Ok(RussianPreview::Draft(RussianDraft {
        ipa,
        vowel_index: index,
        lexical_respelling: respelling.is_some(),
    }))
}

fn stress_list() -> &'static StressList {
    static RULES: OnceLock<StressList> = OnceLock::new();
    RULES.get_or_init(|| {
        let language = LangFile::parse(include_str!("../../../lang/ru.lang"));
        StressList::parse(&language.lines("stress"), &[], &[])
    })
}

fn is_vowel(c: char) -> bool {
    RU_VOWELS.contains(c)
}

fn russian_word(s: &str) -> Result<(String, Option<usize>), PreviewError> {
    let mut letters = Vec::new();
    let mut accent = None;
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'а'..='я' | 'ё' => letters.push(c),
            ACUTE if letters.last().is_some_and(|&c| is_vowel(c)) && accent.is_none() => {
                accent = letters.len().checked_sub(1);
            }
            '\u{0308}'
                if letters.last() == Some(&'е') && accent != letters.len().checked_sub(1) =>
            {
                *letters.last_mut().expect("preceding Cyrillic е") = 'ё';
            }
            '\u{0306}'
                if letters.last() == Some(&'и') && accent != letters.len().checked_sub(1) =>
            {
                *letters.last_mut().expect("preceding Cyrillic и") = 'й';
            }
            ACUTE | '\u{0306}' | '\u{0308}' => return Err(PreviewError::InvalidStress),
            _ => return Err(PreviewError::UnsupportedSelection),
        }
    }
    if letters.is_empty() || !letters.iter().copied().any(is_vowel) {
        return Err(PreviewError::UnsupportedSelection);
    }
    let index = accent.map(|a| letters[..a].iter().filter(|&&c| is_vowel(c)).count());
    Ok((letters.into_iter().collect(), index))
}

fn syllable_stress(raw: &str, vowels: usize, index: usize) -> Result<String, RussianUncertainty> {
    let (left, right) = raw
        .split_once('ˈ')
        .ok_or(RussianUncertainty::UnalignedVowels)?;
    let (left_count, prior) = left
        .char_indices()
        .filter(|&(_, c)| IPA_VOWELS.contains(c))
        .fold((0, None), |(n, _), (i, c)| (n + 1, Some(i + c.len_utf8())));
    if !right.starts_with(|c| IPA_VOWELS.contains(c))
        || right.contains(['ˈ', 'ˌ'])
        || left.contains('ˌ')
        || left_count != index
        || left_count + right.chars().filter(|&c| IPA_VOWELS.contains(c)).count() != vowels
    {
        return Err(RussianUncertainty::UnalignedVowels);
    }

    let onset_start = if let Some(prior) = prior {
        let run = &left[prior..];
        if !run.is_empty()
            && !RU_CONSONANTS.iter().any(|phone| {
                run.strip_prefix(phone)
                    .is_some_and(|suffix| matches!(suffix, "" | "ʲ"))
            })
        {
            return Err(RussianUncertainty::ComplexSyllable);
        }
        prior
    } else {
        // Word-initial syllable. Retain the entire original initial cluster
        // and every post-stress phone; do not change output length or phones.
        0
    };
    Ok(format!(
        "{}ˈ{}{right}",
        &left[..onset_start],
        &left[onset_start..]
    ))
}
