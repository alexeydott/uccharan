//! Explicit pronunciation previews for the documented Fish Audio Drama 3 formats.
//!
//! These render an author's selected reading at one exact range of plain source
//! text. They neither choose a reading nor run or verify a speech model. Russian
//! is a distinct, draft-only API: it cannot construct a tagged request.
//!
//! See the repository's docs/profiles.md for the syntax and scope.

mod russian;

use std::{error::Error, fmt, ops::Range};

pub use russian::{preview_russian, RussianDraft, RussianPreview, RussianUncertainty};

const MAX_SOURCE: usize = 64 * 1024;
const MAX_SELECTION: usize = 160;
const MAX_READING: usize = 256;

const PHONEME_START: &str = "<|phoneme_start|>";
const PHONEME_END: &str = "<|phoneme_end|>";

/// The caller's exact occurrence in the current source: a half-open UTF-8 byte
/// range and the unchanged text expected in that range. To use the result after
/// an editor change, check the source revision and prepare it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection<'a> {
    /// Exact half-open UTF-8 byte offsets in the original source.
    pub bytes: Range<usize>,
    /// Unchanged source expected in the range, including any combining marks.
    pub expected: &'a str,
}

/// Documented hosted notation, not a capability declaration for a local engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Notation {
    /// An English IPA word. Drama 3 only.
    EnglishIpa,
    /// An English word in CMU Arpabet, with optional vowel stress digits.
    EnglishArpabet,
    /// Mandarin: one tone-number string and tag per Han character.
    MandarinPinyin,
    /// Japanese: one short OpenJTalk-style romaji run with pitch digits.
    JapanesePitchRomaji,
}

/// Pronunciation as supplied by the author, rather than inferred from text.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum Reading<'a> {
    /// English IPA, without transcription brackets.
    EnglishIpa(&'a str),
    /// Uppercase Arpabet phones separated by one ASCII space.
    EnglishArpabet(&'a str),
    /// Lowercase numbered pinyin, in source order.
    MandarinPinyin(&'a [&'a str]),
    /// OpenJTalk-style pitch romaji, without spaces.
    JapanesePitchRomaji(&'a str),
}

/// A checked, author-reviewable rendering of the documented host syntax.
/// A correctly shaped preview can still produce an incorrect pronunciation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaggedPreview<'a> {
    source: &'a str,
    selection: Selection<'a>,
    notation: Notation,
    replacement: String,
}

impl TaggedPreview<'_> {
    /// The documented syntax used in this preview.
    pub fn notation(&self) -> Notation {
        self.notation
    }

    /// The checked range and verbatim source at that range.
    pub fn selection(&self) -> &Selection<'_> {
        &self.selection
    }

    /// Just the tags replacing the one checked range.
    pub fn tagged_replacement(&self) -> &str {
        &self.replacement
    }

    /// The preview text, copying every byte outside the selection unchanged.
    pub fn tagged_text(&self) -> String {
        let r = &self.selection.bytes;
        let mut out = String::with_capacity(self.source.len() - r.len() + self.replacement.len());
        out.push_str(&self.source[..r.start]);
        out.push_str(&self.replacement);
        out.push_str(&self.source[r.end..]);
        out
    }
}

/// Structured refusal. Errors do not echo input strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PreviewError {
    /// Source, range or reading exceeds the profile's bounded input.
    Limit,
    /// Range is empty, reversed, out of bounds or splits a UTF-8 code point.
    InvalidSelection,
    /// The source at the range does not match the supplied exact text.
    StaleSelection,
    /// The range cuts a word or combining sequence.
    IncompleteSelection,
    /// Input contains control/stage markup; this API accepts plain prose.
    ExistingMarkup,
    /// The selected source is outside the notation's supported script subset.
    UnsupportedSelection,
    /// The reading does not fit the notation's supported syntax subset.
    InvalidReading,
    /// Mandarin needs exactly one supplied syllable per selected character.
    WrongSyllableCount,
    /// Russian vowel index or source stress annotation is malformed.
    InvalidStress,
}

impl fmt::Display for PreviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Limit => "source, selection or reading is too large",
            Self::InvalidSelection => "selection is not a nonempty UTF-8 byte range",
            Self::StaleSelection => "selection no longer matches the source",
            Self::IncompleteSelection => "select the whole word or character sequence",
            Self::ExistingMarkup => "a plain-text source without markup is required",
            Self::UnsupportedSelection => "source selection is not supported for this notation",
            Self::InvalidReading => "reading is not in the supported notation",
            Self::WrongSyllableCount => "supply one pinyin syllable per selected Han character",
            Self::InvalidStress => "invalid Russian stress annotation or vowel index",
        })
    }
}

impl Error for PreviewError {}

/// Format one selected reading without touching its surroundings.
///
/// This is deliberately a syntax check, not a dictionary or a claim that the
/// selected phones are correct for the source. Nothing reaches an engine.
pub fn preview_tagged<'a>(
    source: &'a str,
    selection: Selection<'a>,
    reading: Reading<'_>,
) -> Result<TaggedPreview<'a>, PreviewError> {
    let selected = checked_selection(source, &selection)?;
    let mut replacement = String::new();
    let notation = match reading {
        Reading::EnglishIpa(ipa) => {
            english_selection(source, &selection)?;
            bounded_reading(ipa)?;
            if !english_ipa(ipa) {
                return Err(PreviewError::InvalidReading);
            }
            tag(ipa, &mut replacement);
            Notation::EnglishIpa
        }
        Reading::EnglishArpabet(phones) => {
            english_selection(source, &selection)?;
            bounded_reading(phones)?;
            if !phones.split(' ').all(cmu_phone) {
                return Err(PreviewError::InvalidReading);
            }
            tag(phones, &mut replacement);
            Notation::EnglishArpabet
        }
        Reading::MandarinPinyin(syllables) => {
            if !selected.chars().all(is_han) {
                return Err(PreviewError::UnsupportedSelection);
            }
            safe_boundaries(source, &selection.bytes, is_han)?;
            if selected.chars().count() != syllables.len() {
                return Err(PreviewError::WrongSyllableCount);
            }
            for syllable in syllables {
                if !pinyin_syllable(syllable) {
                    return Err(PreviewError::InvalidReading);
                }
                tag(syllable, &mut replacement);
            }
            Notation::MandarinPinyin
        }
        Reading::JapanesePitchRomaji(romaji) => {
            if selected.chars().count() > 16 || !selected.chars().all(is_japanese) {
                return Err(PreviewError::UnsupportedSelection);
            }
            japanese_boundaries(source, &selection)?;
            bounded_reading(romaji)?;
            if !japanese_romaji(romaji) {
                return Err(PreviewError::InvalidReading);
            }
            tag(romaji, &mut replacement);
            Notation::JapanesePitchRomaji
        }
    };
    Ok(TaggedPreview {
        source,
        selection,
        notation,
        replacement,
    })
}

fn checked_selection<'a>(
    source: &'a str,
    selection: &Selection<'_>,
) -> Result<&'a str, PreviewError> {
    if source.len() > MAX_SOURCE {
        return Err(PreviewError::Limit);
    }
    let selected = source
        .get(selection.bytes.clone())
        .filter(|s| !s.is_empty())
        .ok_or(PreviewError::InvalidSelection)?;
    if selected.len() > MAX_SELECTION {
        return Err(PreviewError::Limit);
    }
    if selected != selection.expected {
        return Err(PreviewError::StaleSelection);
    }
    // No raw/nested phoneme tags or stage directions, including a selection
    // inside one whose delimiters fall outside the range.
    if source.chars().any(|c| {
        matches!(c, '<' | '>' | '[' | ']') || (c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
    }) {
        return Err(PreviewError::ExistingMarkup);
    }
    Ok(selected)
}

fn adjacent_chars<'a>(source: &'a str, r: &Range<usize>) -> impl Iterator<Item = char> + 'a {
    source[..r.start]
        .chars()
        .next_back()
        .into_iter()
        .chain(source[r.end..].chars().next())
}

fn safe_boundaries(
    source: &str,
    r: &Range<usize>,
    unjoined_script_character: impl Fn(char) -> bool,
) -> Result<(), PreviewError> {
    // Positive boundary recognition, not a partial list of Unicode marks.
    // In particular, unknown grapheme extenders, spacing marks, joiners and
    // halfwidth voicing marks cannot be left attached outside a replacement.
    if adjacent_chars(source, r).any(|c| !separator(c) && !unjoined_script_character(c)) {
        return Err(PreviewError::IncompleteSelection);
    }
    Ok(())
}

fn separator(c: char) -> bool {
    c.is_whitespace() || ".,:;!?/()\"«»“”„‟‹›…–—。、，：；？！「」『』（）".contains(c)
}

fn complete_word(source: &str, r: &Range<usize>) -> Result<(), PreviewError> {
    safe_boundaries(source, r, |_| false)
}

fn bounded_reading(s: &str) -> Result<(), PreviewError> {
    if s.is_empty() {
        return Err(PreviewError::InvalidReading);
    }
    if s.len() > MAX_READING {
        return Err(PreviewError::Limit);
    }
    Ok(())
}

fn tag(s: &str, out: &mut String) {
    out.push_str(PHONEME_START);
    out.push_str(s);
    out.push_str(PHONEME_END);
}

fn english_selection(source: &str, selection: &Selection<'_>) -> Result<(), PreviewError> {
    complete_word(source, &selection.bytes)?;
    if selection
        .expected
        .split(['\'', '’'])
        .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphabetic()))
    {
        Ok(())
    } else {
        Err(PreviewError::UnsupportedSelection)
    }
}

fn english_ipa(ipa: &str) -> bool {
    // Conservative manual-entry subset: one word, no tags, punctuation or spaces.
    const SEGMENT: &str = "abdefghijklmnoprstuvwxzæçðŋɐɑɒɔəɛɜɝɚɡɨɪɫɬɲɹɻɾʃʉʊʌʍʒʔθ";
    const POSTFIX: &str = "ːˑʰʲʷ\u{0303}\u{0325}\u{0329}\u{032a}\u{032c}";
    let mut after_segment = false;
    for (i, c) in ipa.chars().enumerate() {
        if SEGMENT.contains(c) {
            after_segment = true;
        } else if ((i == 0 || after_segment) && matches!(c, 'ˈ' | 'ˌ'))
            || (after_segment && matches!(c, '\u{0361}' | '\u{035c}'))
        {
            // A stress mark or tie must have a following segment.
            after_segment = false;
        } else if !after_segment || !POSTFIX.contains(c) {
            return false;
        }
    }
    after_segment
}

fn cmu_phone(phone: &str) -> bool {
    const VOWELS: &[&str] = &[
        "AA", "AE", "AH", "AO", "AW", "AY", "EH", "ER", "EY", "IH", "IY", "OW", "OY", "UH", "UW",
    ];
    const CONSONANTS: &[&str] = &[
        "B", "CH", "D", "DH", "F", "G", "HH", "JH", "K", "L", "M", "N", "NG", "P", "R", "S", "SH",
        "T", "TH", "V", "W", "Y", "Z", "ZH",
    ];
    match phone.strip_suffix(['0', '1', '2']) {
        Some(stem) => VOWELS.contains(&stem),
        None => VOWELS.contains(&phone) || CONSONANTS.contains(&phone),
    }
}

fn is_han(c: char) -> bool {
    matches!(
        c, '〇' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{20000}'..='\u{2a6df}'
    )
}

fn pinyin_syllable(s: &str) -> bool {
    // Reject overlong input before scanning it; six ü scalars plus one digit at most.
    if s.len() > 13 {
        return false;
    }
    let Some(unit) = s.strip_suffix(['1', '2', '3', '4', '5']) else {
        return false;
    };
    // The tracked inventory contains observed whole syllables rather than the
    // Cartesian product of initials and finals. No characters or readings
    // from a Mandarin lexicon are linked into the binary.
    const SYLLABLES: &str = include_str!("drama3/mandarin_syllables.txt");
    let canonical = unit.replace('v', "ü");
    SYLLABLES
        .lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(str::split_ascii_whitespace)
        .any(|s| s == canonical)
}

fn is_japanese(c: char) -> bool {
    is_han(c)
        || matches!(
            c, '々' | '〆' | '\u{3041}'..='\u{3096}' | '\u{309d}'..='\u{309f}'
                | '\u{30a1}'..='\u{30fa}' | '\u{30fc}'..='\u{30ff}'
        )
}

fn japanese_boundaries(source: &str, selection: &Selection<'_>) -> Result<(), PreviewError> {
    safe_boundaries(source, &selection.bytes, is_japanese)?;
    // A yōon combines two code points: キャ, for example. Grapheme/codepoint
    // safety by itself does not prevent splitting the selected Japanese run.
    const ATTACHED: &str = "ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶー々ゝゞヽヾ";
    let after = source[selection.bytes.end..].chars().next();
    let before = source[..selection.bytes.start].chars().next_back();
    if selection.expected.starts_with(|c| ATTACHED.contains(c))
        || after.is_some_and(|c| ATTACHED.contains(c))
        || selection.expected.ends_with(['っ', 'ッ'])
        || before.is_some_and(|c| matches!(c, 'っ' | 'ッ'))
    {
        return Err(PreviewError::IncompleteSelection);
    }
    Ok(())
}

fn japanese_romaji(mut s: &str) -> bool {
    const VOWELS: [char; 11] = ['a', 'i', 'u', 'e', 'o', 'A', 'I', 'U', 'E', 'O', 'N'];
    const ONSETS: &[&str] = &[
        "", "b", "by", "ch", "d", "dy", "f", "g", "gw", "gy", "h", "hy", "j", "k", "kw", "ky", "m",
        "my", "n", "ny", "p", "py", "r", "ry", "s", "sh", "t", "ts", "v", "w", "y", "z",
    ];
    while !s.is_empty() {
        let geminate = s.strip_prefix("cl");
        let mora = geminate.unwrap_or(s);
        let Some(i) = mora.find(VOWELS) else {
            return false;
        };
        let onset = &mora[..i];
        if !ONSETS.contains(&onset)
            || (mora.as_bytes()[i] == b'N' && !onset.is_empty())
            || (geminate.is_some() && onset.is_empty())
        {
            return false;
        }
        if !matches!(mora.as_bytes().get(i + 1), Some(b'0' | b'1')) {
            return false;
        }
        s = &mora[i + 2..];
    }
    true
}
