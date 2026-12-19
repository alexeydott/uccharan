# Drama 3 pronunciation preview

This opt-in profile checks and formats an **author-supplied reading** at one exact occurrence in plain
text. It does not find or choose pronunciations, run Drama 3, change the source, or guarantee that a
take sounds as requested. The Fish Audio documentation describes hosted syntax, not the capabilities
of a local DLL, voice, seed or model build. An integrating app must separately decide whether its
engine may receive a preview and require an explicit trial/listening decision.

| Selection | Explicit notation | Preview |
| --- | --- | --- |
| One English word | Drama 3 English IPA; or CMU Arpabet with optional vowel stress digits | One tag pair around the supplied reading |
| One or more selected Han characters | Lowercase tone-number pinyin, 1–5 | One tag pair per character, in source order |
| A short Japanese span | OpenJTalk-style romaji, with 0/1 pitch digits | One tag pair for the supplied run |
| One Russian word | Explicit source acute or author-selected vowel | **Untagged linguistic draft**, or a reason to abstain |

Primary references: [Fish Audio English](https://docs.fish.audio/developer-guide/core-features/fine-grained-control/english)
and the [CMUdict symbol inventory](https://github.com/cmusphinx/cmudict/blob/master/cmudict.symbols);
[Mandarin](https://docs.fish.audio/developer-guide/core-features/fine-grained-control/chinese);
[Japanese](https://docs.fish.audio/developer-guide/core-features/fine-grained-control/japanese).
Fish Audio does not document Russian use of these tags. No hosted or local Russian tag support is
claimed here.

## Rust and CLI

Use the same uccharan 1.2.2 API plus the dedicated Rust module
`uccharan::profile::drama3`. This module is not a new variant of the existing `Profile` enum;
`Phonemizer::render`, `-p espeak-ipa`, the other profiles, Python/WASM and the C ABI are unchanged.
Integrations that use the fork should pin a reviewed commit with `default-features = false` rather
than copying an .rlib into a different Rust toolchain.

```rust
use uccharan::profile::drama3::{preview_tagged, Reading, Selection};

let source = "The bass swam; the bass line was loud.";
let start = source.rfind("bass").unwrap();
let preview = preview_tagged(
    source,
    Selection { bytes: start..start + 4, expected: "bass" },
    Reading::EnglishArpabet("B EY1 S"),
).unwrap();
assert_eq!(
    preview.tagged_text(),
    "The bass swam; the <|phoneme_start|>B EY1 S<|phoneme_end|> line was loud."
);
```

The source range uses half-open **UTF-8 byte** offsets, not Unicode scalar or UTF-16 indices. Supply
the same exact original spelling as `expected`, including any combining marks. The API compares the
range and copies the bytes outside it unmodified. In an editor this does not replace the caller's
revision check: re-run preparation if the block changes. This subset refuses existing bracket/angle
markup, partial words or combining sequences, and oversized input. Only known punctuation,
whitespace, or appropriate CJK base characters are accepted at selection edges; if the boundary is
not known to be safe, the preview refuses it rather than splitting a grapheme or a Japanese
combination such as キャ.
The reading check is
conservative (syntax only); it does not certify agreement with the selected word, a dialect, a full
phone inventory, character disambiguation, or Chinese tone sandhi. No external lexicon, service,
model, or pronunciation dictionary is loaded by this profile.

For Mandarin, the preview uses only the distinct observed syllables (no words or character
mappings) from the existing licensed `data/sources/cmn/` tables. The tone number and the
author's spelling are preserved; `v` and `ü` have the same inventory lookup only. Unknown
syllables are rejected rather than assembled from arbitrary initials and finals. Regenerate or
check the inventory with `tools/drama3_pinyin_inventory.py` (Python is not needed at runtime).
The source credits are in `DATA_LICENSES.md` and `NOTICE`.

```text
uccharan --drama3-preview en-arpabet 0 4 bass "B EY1 S" "bass."
uccharan --drama3-preview en-ipa 0 4 bass "ˈbeɪs" "bass."
uccharan --drama3-preview zh-tone3 0 6 重庆 "chong2 qing4" "重庆。"
uccharan --drama3-preview ja-pitch 0 6 橋が "ha0shi1ga0" "橋が見えます。"
uccharan --drama3-preview ru-draft 0 8 муку 0 "муку."
```

For Russian, the CLI's second-to-last argument is a zero-based **vowel index**, or `source` to
use an acute in the exact source (or the only vowel of a monosyllable). For example, `муку`
with 0 proposes `ˈmukʊ`; with 1 it proposes `mʊˈku`. The preview uses the built-in Russian
rules without an optional pack. It retains an exact compatible lexical respelling when the choice
agrees, including `что́` and `что́бы` with initial /ʂt/. It places the stress sign before the syllable,
not between its initial consonant and vowel. In ambiguous internal consonant clusters, conflicting
marks, or unresolved multisyllabic words (including bare ё), it may abstain. It does not interpret
`+` as a stress mark. The draft is for review only and has no conversion to tagged output or
implication for connected speech.

The CLI prints the distinct first line `documented_hosted_syntax`, `linguistic_draft_only`, or
`uncertain`. An invalid request exits with status 2. Nothing calls a TTS engine.

## Windows verification and artifacts

The fork's [Windows workflow](../.github/workflows/windows-drama3.yml) uses a pinned Rust toolchain
and read-only checkout. Cargo obtains locked build dependencies, then format, lint, focused tests
and release build run offline with `--no-default-features`. The staged CLI is checked with an empty
runtime pack/cache directory. This workflow uploads an Actions artifact only: it does not publish a
package, create a GitHub Release/tag, run a speech model, or add a Windows DLL.
The lint gate reports all diagnostics and rejects any change from the recorded upstream Clippy
findings on the pinned toolchain; it does not silence those lints in new files.

On the `alexeydott/uccharan` fork, each push to `main` is eligible for the preview workflow.
Branch creation does not trigger a second run. The profile is available when building from the
fork's `main`; it is not enabled by default or switched on for other phonemiser profiles. No tag
or registry publication is needed. The fork does not deploy an inherited Pages site. Its main CI
keeps the usual test matrix and, for both regular and model-enabled builds, rejects any Clippy
finding absent from the original fork `main` on the same compiler.

The artifact includes the preview-enabled `uccharan.exe`, the same-toolchain-only Rust
`libuccharan.rlib`, the three upstream license/notice files, logs, source and toolchain provenance,
and a `SHA256SUMS.txt` file. The release CLI uses the static MSVC C runtime; the Windows build
rejects dynamic CRT and delay-load imports before testing the EXE. Windows system DLLs are
still required. The rlib is for the same target, compiler and CRT setting; it is not a C ABI.
Hashes identify the exact artifact of one run; byte-identical binaries
across runner images are not promised. A shipping integration should use the tested source revision.

After populating Cargo's cache, reproduce the artifact locally from a clean checkout with:
```powershell
pwsh -NoProfile -File .github/scripts/windows-drama3.ps1 -OutputRoot <new-directory>
```
