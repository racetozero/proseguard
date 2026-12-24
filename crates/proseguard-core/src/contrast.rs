//! The rules that upstream keeps in `build.py` and not in its data files. An
//! underscore stands for an em dash, as in the normalized text.

use std::ops::RangeInclusive;

use crate::Kind;

/// Upstream `CUES`. Each one is ignored if a letter, or a space and a letter,
/// comes next: "let that sink in slowly" is a normal sentence.
pub(crate) const CUES: [&str; 17] = [
    "here's the thing",
    "the best part?",
    "the best part",
    "read that again",
    "buckle up",
    "let's dive in",
    "the good news",
    "the bad news",
    "let that sink in",
    "here's the catch",
    "the bottom line",
    "the key takeaway",
    "the takeaway",
    "think again",
    "picture this",
    "imagine this",
    "full stop",
];

/// A prefix, the length of the gap in characters, and the possible endings.
type Frame = (&'static str, RangeInclusive<usize>, &'static [&'static str]);

const THEN_ITS: &[&str] = &[", it's", ". it's", " _ it's"];
const THEN_IT_IS: &[&str] = &[", it is", ". it is", " _ it is"];

/// Upstream `features()`, in the same order. The first match wins.
const FRAMES: [Frame; 14] = [
    ("it's not just ", 1..=32, THEN_ITS),
    ("it is not just ", 1..=32, THEN_IT_IS),
    ("is not just ", 1..=32, THEN_IT_IS),
    ("it's not just ", 1..=32, THEN_IT_IS),
    ("it is not just ", 1..=32, THEN_ITS),
    ("is not just ", 1..=32, THEN_ITS),
    ("you don't need more ", 2..=28, &[", you need"]),
    ("that's where ", 2..=28, &[" comes into play"]),
    ("this is where ", 2..=28, &[" comes into play"]),
    ("where ", 2..=28, &[" comes into play"]),
    ("stop ", 2..=28, &[", start", " and start"]),
    ("it's not about ", 2..=28, &[", it's about", ". it's about"]),
    ("this isn't ", 2..=28, &[", it's"]),
    ("it's not ", 2..=28, &[", it's", ". it's"]),
];

/// The length of the cue or frame at the start of `text`.
pub(crate) fn contrast(text: &[u8]) -> Option<(usize, Kind)> {
    if let Some(cue) = CUES.iter().find(|cue| text.starts_with(cue.as_bytes())) {
        let continues = cue.ends_with(|c: char| c.is_ascii_lowercase())
            && matches!(&text[cue.len()..], [b' ', next, ..] if next.is_ascii_lowercase());
        return (!continues).then_some((cue.len(), Kind::DramaticCue));
    }

    FRAMES.iter().find_map(|(prefix, gap, endings)| {
        let rest = text.strip_prefix(prefix.as_bytes())?;
        let longest = rest
            .iter()
            .take(*gap.end())
            .take_while(|b| matches!(b, b'a'..=b'z' | b' ' | b'-' | b'\''))
            .count();
        endings.iter().find_map(|ending| {
            let length = (*gap.start()..=longest)
                .find(|&length| rest[length..].starts_with(ending.as_bytes()))?;
            Some((prefix.len() + length + ending.len(), Kind::ContrastFrame))
        })
    })
}
