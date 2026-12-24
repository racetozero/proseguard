//! The phrase dictionary: upstream data files, expanded and sorted.

use std::collections::HashMap;
use std::ops::Range;

use crate::Kind;
use crate::contrast::CUES;
use crate::normal::{OTHER, display, normalize};

/// The naive Bayes sum at which upstream accepts a word pair.
const PAIR_CUTOFF: f64 = 1.1;

/// A phrase that cannot be used as a rule.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error(
    "The phrase {phrase:?} {problem}. A phrase contains English letters, digits, spaces and \
     , . - ? ! : ' characters, and can contain choices such as \"{{circle|loop}} back\". {fix}"
)]
pub struct PhraseError {
    phrase: String,
    problem: String,
    fix: &'static str,
}

/// Expand the choices in a phrase, and write the results like
/// [`Match::phrase`](crate::Match::phrase). The template `{circle|loop} back`
/// gives "circle back" and "loop back".
pub fn expand_phrase(template: &str) -> Result<Vec<String>, PhraseError> {
    let phrases = normal_phrases(template)?;
    Ok(phrases.iter().map(|phrase| display(phrase)).collect())
}

/// Expand the choices in a phrase and normalize the results.
pub(crate) fn normal_phrases(template: &str) -> Result<Vec<Vec<u8>>, PhraseError> {
    let error = |problem: String, fix| PhraseError {
        phrase: template.to_owned(),
        problem,
        fix,
    };
    let inside = template.chars().try_fold(false, |inside, c| match c {
        '{' if !inside => Some(true),
        '}' if inside => Some(false),
        '{' | '}' => None,
        '|' if !inside => None,
        _ => Some(inside),
    });
    if inside != Some(false) {
        return Err(error(
            "has a brace or \"|\" without its partner".to_owned(),
            "Put choices in one pair of braces, and do not put choices inside choices.",
        ));
    }
    let is_other = |c: &char| normalize(c.encode_utf8(&mut [0; 4])).bytes == [OTHER];
    if let Some(bad) = template
        .chars()
        .find(|c| !"{|}".contains(*c) && is_other(c))
    {
        return Err(error(
            format!("contains the unsupported character {bad:?}"),
            "Remove or replace that character.",
        ));
    }

    expand(template)
        .into_iter()
        .map(|phrase| {
            let normal = normalize(phrase.trim()).bytes;
            if !normal.first().is_some_and(u8::is_ascii_alphanumeric) || normal.contains(&OTHER) {
                return Err(error(
                    "does not start with a letter or digit, or contains a blank line".to_owned(),
                    "Write at least one word, and start with it.",
                ));
            }
            Ok(normal)
        })
        .collect()
}

/// Upstream's expansion: split at braces, then combine all choices.
fn expand(template: &str) -> Vec<String> {
    let mut phrases = vec![String::new()];
    for part in template.split(['{', '}']) {
        phrases = phrases
            .iter()
            .flat_map(|start| {
                part.split('|')
                    .map(move |choice| format!("{start}{choice}"))
            })
            .collect();
    }
    phrases
}

/// Fit upstream's naive Bayes model and return the word pairs it accepts.
fn hype_pairs(training: &str) -> Vec<String> {
    let mut pairs = Vec::new();
    for block in training.trim().split("\n\n") {
        let rows: Vec<(bool, [&str; 2])> = block
            .lines()
            .map(|line| {
                let mut fields = line.split_whitespace();
                let mut next = || fields.next().expect("training rows have three fields");
                (next() == "+", [next(), next()])
            })
            .collect();
        let slop_rows = rows.iter().filter(|(slop, _)| *slop).count();

        // For the left and the right word: log P(word | slop) / P(word | normal),
        // with add-one smoothing.
        let weights = [0, 1].map(|side| {
            let mut counts: HashMap<&str, [usize; 2]> = HashMap::new();
            for (slop, words) in &rows {
                counts.entry(words[side]).or_default()[usize::from(*slop)] += 1;
            }
            let size = counts.len();
            let probability = |count: usize, rows: usize| (count + 1) as f64 / (rows + size) as f64;
            counts
                .into_iter()
                .map(|(word, [normal, slop])| {
                    let ratio =
                        probability(slop, slop_rows) / probability(normal, rows.len() - slop_rows);
                    (word, ratio.ln())
                })
                .collect::<Vec<_>>()
        });
        for (left, x) in &weights[0] {
            for (right, y) in &weights[1] {
                if x + y >= PAIR_CUTOFF {
                    pairs.push(format!("{left} {right}"));
                }
            }
        }
    }
    pairs
}

/// All phrases in normalized text, sorted.
pub(crate) struct Dictionary {
    entries: Vec<(Vec<u8>, Kind)>,
    /// The entries for each first word. Most words of a text start no phrase, so
    /// this avoids most searches.
    first_words: HashMap<Vec<u8>, Range<usize>>,
}

/// The letters at the start of a text. This is empty before a number.
fn first_word(text: &[u8]) -> &[u8] {
    let length = text.iter().take_while(|b| b.is_ascii_lowercase()).count();
    &text[..length]
}

impl Dictionary {
    pub(crate) fn new(extra: Vec<Vec<u8>>) -> Self {
        // Upstream writes its data in the normalized alphabet.
        let stock = include_str!("../data/mined.txt")
            .lines()
            .chain(include_str!("../data/cues.txt").lines())
            .map(str::to_owned)
            .chain(include_str!("../data/phrases.txt").lines().flat_map(expand))
            .map(|phrase| (phrase, Kind::StockPhrase));
        let pairs = hype_pairs(include_str!("../data/training.txt"))
            .into_iter()
            .map(|phrase| (phrase, Kind::HypePair));
        let mut entries: Vec<_> = stock
            .chain(pairs)
            // The contrast pass owns these. It has more conditions for them.
            .filter(|(phrase, _)| !CUES.contains(&phrase.as_str()))
            .map(|(phrase, kind)| (phrase.into_bytes(), kind))
            .chain(extra.into_iter().map(|phrase| (phrase, Kind::StockPhrase)))
            .collect();
        entries.sort_unstable();
        entries.dedup_by(|a, b| a.0 == b.0);
        let mut first_words = HashMap::new();
        for (at, (phrase, _)) in entries.iter().enumerate() {
            let word = first_word(phrase).to_vec();
            first_words.entry(word).or_insert(at..at).end = at + 1;
        }
        Self {
            entries,
            first_words,
        }
    }

    /// The longest phrase at the start of `text` with a kind that is on.
    pub(crate) fn longest(
        &self,
        text: &[u8],
        is_on: impl Fn(Kind) -> bool,
    ) -> Option<(usize, Kind)> {
        let word = first_word(text);
        let mut candidates = &self.entries[self.first_words.get(word)?.clone()];
        let mut best = None;
        for (depth, &byte) in text.iter().enumerate() {
            // All candidates share `depth` bytes with the text, and a shorter
            // phrase sorts first, so each comparison needs only one byte.
            let at = |entry: &(Vec<u8>, Kind)| entry.0.get(depth).copied();
            let low = candidates.partition_point(|entry| at(entry) < Some(byte));
            candidates = &candidates[low..];
            let high = candidates.partition_point(|entry| at(entry) == Some(byte));
            candidates = &candidates[..high];
            let Some((phrase, kind)) = candidates.first() else {
                break;
            };
            if phrase.len() == depth + 1 && is_on(*kind) {
                best = Some((depth + 1, *kind));
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_and_normalizes_user_phrases() {
        assert_eq!(
            expand_phrase("Let’s {circle|loop}  back").unwrap(),
            ["let's circle back", "let's loop back"]
        );
    }

    #[test]
    fn explains_bad_user_phrases() {
        for (phrase, problem) in [
            ("{circle|loop back", "without its partner"),
            ("circle|loop", "without its partner"),
            ("{a|{b|c}}", "without its partner"),
            ("a}", "without its partner"),
            ("déjà vu", "unsupported character 'é'"),
            ("snake_case", "unsupported character '_'"),
            ("{|circle}", "does not start with a letter"),
            ("...", "does not start with a letter"),
        ] {
            let message = expand_phrase(phrase).unwrap_err().to_string();
            assert!(message.contains(problem), "{phrase}: {message}");
            assert!(message.contains(phrase), "{phrase}: {message}");
        }
    }
}
