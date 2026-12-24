use std::ops::Range;

use proseguard_core::{MAX_PASSAGE_WORDS, MIN_PASSAGE_WORDS, Scorer};
use serde::Serialize;

use crate::Format;
use crate::extract::Prose;

/// A scored part of a document.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Passage {
    /// The bytes of the passage in the source.
    pub range: Range<usize>,
    /// The first line, from 1.
    pub line: usize,
    /// A higher score means a stronger AI style. The range depends on the model.
    pub score: f64,
}

impl Passage {
    /// The score with at most three decimals, for people.
    pub fn rounded_score(&self) -> f64 {
        (self.score * 1000.0).round() / 1000.0
    }
}

/// Score all passages of a document that have enough words.
pub fn score_passages(source: &str, format: Format, scorer: &Scorer) -> Vec<Passage> {
    passages(&Prose::extract(source, format), scorer)
}

/// Join blocks until a passage is as long as the scorer reads. A block with
/// more words than that is one passage, and the scorer reads its start.
pub(crate) fn passages(prose: &Prose, scorer: &Scorer) -> Vec<Passage> {
    let mut groups: Vec<(Range<usize>, usize)> = Vec::new();
    let mut start = 0;
    for block in prose.text.split_inclusive("\n\n") {
        let words = block.split_whitespace().count();
        let end = start + block.len();
        match groups.last_mut() {
            Some((group, total))
                if *total < MIN_PASSAGE_WORDS || *total + words <= MAX_PASSAGE_WORDS =>
            {
                group.end = end;
                *total += words;
            }
            _ => groups.push((start..end, words)),
        }
        start = end;
    }
    groups
        .into_iter()
        .filter_map(|(group, _)| {
            let text = &prose.text[group.clone()];
            let score = scorer.score(text)?;
            let start = group.start + (text.len() - text.trim_start().len());
            let end = group.start + text.trim_end().len();
            let range = prose.source_range(start..end);
            Some(Passage {
                line: prose.position(range.start).0,
                range,
                score,
            })
        })
        .collect()
}
