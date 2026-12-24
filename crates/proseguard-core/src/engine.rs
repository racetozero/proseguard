//! Find phrases in the order in which the font applies its rules.

use std::ops::Range;

use crate::Kind;
use crate::contrast::contrast;
use crate::dictionary::{Dictionary, PhraseError, normal_phrases};
use crate::normal::{display, normalize};

/// Marks bytes that the contrast pass used. The dictionary cannot match them,
/// but they still count as letters.
const USED: u8 = 0x80;

/// One phrase in a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    /// The bytes of the phrase in the text.
    pub range: Range<usize>,
    pub kind: Kind,
    /// The phrase in lower case, with single spaces and straight apostrophes.
    pub phrase: String,
}

/// The phrase rules, ready to search.
pub struct Engine {
    dictionary: Dictionary,
    /// The kinds that are off. They do not hide a match of another kind.
    pub ignored: Vec<Kind>,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    /// Load the built-in Slop Sans rules.
    pub fn new() -> Self {
        Self {
            dictionary: Dictionary::new(Vec::new()),
            ignored: Vec::new(),
        }
    }

    /// Load the built-in rules and more stock phrases. A phrase can contain
    /// choices, such as `{circle|loop} back`.
    pub fn with_phrases<S: AsRef<str>>(templates: &[S]) -> Result<Self, PhraseError> {
        let mut extra = Vec::new();
        for template in templates {
            extra.extend(normal_phrases(template.as_ref())?);
        }
        Ok(Self {
            dictionary: Dictionary::new(extra),
            ignored: Vec::new(),
        })
    }

    /// Find all phrases in a text, in order. A blank line ends a phrase. A
    /// single line break does not.
    pub fn find(&self, text: &str) -> Vec<Match> {
        let normal = normalize(text);
        let is_on = |kind| !self.ignored.contains(&kind);
        let mut spans = scan(&normal.bytes, |text| {
            contrast(text).filter(|(_, kind)| is_on(*kind))
        });
        let mut unused = normal.bytes.clone();
        for (range, _) in &spans {
            unused[range.clone()].iter_mut().for_each(|b| *b |= USED);
        }
        spans.extend(scan(&unused, |text| self.dictionary.longest(text, is_on)));
        spans.sort_unstable_by_key(|(range, _)| range.start);

        spans
            .into_iter()
            .map(|(range, kind)| {
                let last = normal.offsets[range.end - 1];
                let width = text[last..].chars().next().map_or(0, char::len_utf8);
                Match {
                    range: normal.offsets[range.start]..last + width,
                    kind,
                    phrase: display(&normal.bytes[range]),
                }
            })
            .collect()
    }
}

/// Apply one rule group at each word start. The rule returns the length of its
/// first match. If a letter comes after the match, the font drops the match and
/// still continues after it, so this function does the same.
fn scan(bytes: &[u8], rule: impl Fn(&[u8]) -> Option<(usize, Kind)>) -> Vec<(Range<usize>, Kind)> {
    let is_letter = |byte: u8| (byte & !USED).is_ascii_lowercase();
    let mut spans = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let before = at.checked_sub(1).map_or(b' ', |before| bytes[before]);
        // Every built-in phrase starts with a letter. A user phrase can start
        // with a number.
        let starts_word = match bytes[at] {
            b'a'..=b'z' => !is_letter(before),
            b'0'..=b'9' => !(before & !USED).is_ascii_alphanumeric(),
            _ => false,
        };
        let found = if starts_word {
            rule(&bytes[at..])
        } else {
            None
        };
        let Some((length, kind)) = found else {
            at += 1;
            continue;
        };
        let end = at + length;
        if !bytes.get(end).is_some_and(|&byte| is_letter(byte)) {
            spans.push((at..end, kind));
        }
        at = end;
    }
    spans
}
