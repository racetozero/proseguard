//! The five passage scorers of the Slop Sans offline editor.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

use crate::minilm::{BundleError, MiniLm};

/// Slop Sans does not score shorter passages.
pub const MIN_PASSAGE_WORDS: usize = 45;
/// Slop Sans reads only this many words of a passage.
pub const MAX_PASSAGE_WORDS: usize = 160;
/// The limits on the text that remains after cleaning.
const MIN_CLEAN_WORDS: usize = 40;
const MAX_CLEAN_BYTES: usize = 8000;

/// A way to score a passage. A higher score means a stronger AI style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PassageModel {
    /// "Font", the default of Slop Sans. A sum of weights of character
    /// sequences, with the fewest false alarms.
    #[default]
    Rank,
    /// "Font · probability". A second set of weights.
    Probability,
    /// "Font · conservative". A third set of weights.
    Conservative,
    /// "Font + local classifier". Decision trees that read the scores of
    /// `Probability` and `Conservative`. The score is from 0 to 1.
    Combined,
    /// "MiniLM · separate model". A small language model, which needs the Slop
    /// Sans file `dist/neural.js`. The score is from 0 to 1.
    Minilm,
}

impl PassageModel {
    pub const ALL: [Self; 5] = [
        Self::Rank,
        Self::Probability,
        Self::Conservative,
        Self::Combined,
        Self::Minilm,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Rank => "rank",
            Self::Probability => "probability",
            Self::Conservative => "conservative",
            Self::Combined => "combined",
            Self::Minilm => "minilm",
        }
    }
}

/// Weights of character sequences.
struct Sequences {
    cutoff: f64,
    weights: HashMap<&'static str, i32>,
    /// The length of the longest sequence.
    longest: usize,
}

impl Sequences {
    /// Read one upstream weight file.
    fn new(json: &'static str) -> Self {
        #[derive(Deserialize)]
        struct File {
            threshold: i32,
            #[serde(borrow)]
            weights: HashMap<&'static str, i32>,
        }
        let file: File =
            serde_json::from_str(json).expect("a weight file has a threshold and integer weights");
        Self {
            cutoff: file.threshold.into(),
            longest: file.weights.keys().map(|k| k.len()).max().unwrap_or(0),
            weights: file.weights,
        }
    }

    fn score(&self, clean: &str) -> f64 {
        let sum: i32 = (0..clean.len())
            .flat_map(|start| {
                let ends = start + 1..=(start + self.longest).min(clean.len());
                ends.map(move |end| (start, end))
            })
            .filter_map(|(start, end)| self.weights.get(&clean[start..end]))
            .sum();
        sum.into()
    }
}

static RANK: LazyLock<Sequences> =
    LazyLock::new(|| Sequences::new(include_str!("../data/rank.json")));
static PROBABILITY: LazyLock<Sequences> =
    LazyLock::new(|| Sequences::new(include_str!("../data/model.json")));
static CONSERVATIVE: LazyLock<Sequences> =
    LazyLock::new(|| Sequences::new(include_str!("../data/v2.json")));

#[derive(Deserialize)]
#[serde(untagged)]
enum Tree {
    Leaf(f64),
    /// The feature, its limit, and the branches at or below it and above it.
    Split(usize, f64, Box<Tree>, Box<Tree>),
}

struct Forest {
    bias: f64,
    trees: Vec<Tree>,
}

static COMBINED: LazyLock<Forest> = LazyLock::new(|| {
    let source = include_str!("../data/combined.js");
    let (bias, trees) = source
        .strip_prefix("const bias = ")
        .and_then(|rest| rest.split_once("\nconst trees = "))
        .expect("combined.js has a bias and trees");
    Forest {
        bias: bias.parse().expect("the bias is a number"),
        trees: serde_json::from_str(trees).expect("the trees are nested arrays"),
    }
});

impl Forest {
    fn score(&self, clean: &str) -> f64 {
        let trimmed = clean.trim();
        let features = [
            CONSERVATIVE.score(clean),
            PROBABILITY.score(clean),
            trimmed.len() as f64,
            trimmed.split(' ').count() as f64,
        ];
        let mut score = self.bias;
        for mut tree in &self.trees {
            score += loop {
                match tree {
                    Tree::Leaf(value) => break value,
                    Tree::Split(feature, limit, low, high) => {
                        tree = if features[*feature] <= *limit {
                            low
                        } else {
                            high
                        };
                    }
                }
            };
        }
        score.clamp(0.0, 1.0)
    }
}

enum Method {
    Sequences(&'static Sequences),
    Forest(&'static Forest),
    Network(Box<MiniLm>),
}

/// Scores passages with one model.
pub struct Scorer {
    model: PassageModel,
    method: Method,
    /// The score at which a passage has a strong AI style. The start value is
    /// the Slop Sans cutoff of the model.
    pub cutoff: f64,
}

impl Scorer {
    /// Only [`PassageModel::Minilm`] needs a bundle: the text of the Slop Sans
    /// file `dist/neural.js`. The other models ignore it.
    pub fn new(model: PassageModel, bundle: Option<&str>) -> Result<Self, BundleError> {
        let (method, cutoff) = match model {
            PassageModel::Rank => (Method::Sequences(&RANK), RANK.cutoff),
            PassageModel::Probability => (Method::Sequences(&PROBABILITY), PROBABILITY.cutoff),
            PassageModel::Conservative => (Method::Sequences(&CONSERVATIVE), CONSERVATIVE.cutoff),
            PassageModel::Combined => (Method::Forest(&COMBINED), 0.5),
            PassageModel::Minilm => {
                let bundle = bundle.ok_or(BundleError("needs a model file, and none was given"))?;
                (Method::Network(Box::new(MiniLm::new(bundle)?)), 0.5)
            }
        };
        Ok(Self {
            model,
            method,
            cutoff,
        })
    }

    pub fn model(&self) -> PassageModel {
        self.model
    }

    /// Whether Slop Sans reports a strong AI style for this score.
    pub fn is_strong(&self, score: f64) -> bool {
        score >= self.cutoff
    }

    /// Score the first 160 words of a passage. The result is `None` if the
    /// passage has fewer than 45 words, or if it has too little English text for
    /// a model that reads characters. A score does not prove who wrote a text.
    pub fn score(&self, text: &str) -> Option<f64> {
        let words: Vec<&str> = text.split_whitespace().take(MAX_PASSAGE_WORDS).collect();
        if words.len() < MIN_PASSAGE_WORDS {
            return None;
        }
        let passage = words.join(" ");
        Some(match &self.method {
            Method::Sequences(sequences) => sequences.score(&clean(&passage)?),
            Method::Forest(forest) => forest.score(&clean(&passage)?),
            Method::Network(network) => network.score(&passage).into(),
        })
    }
}

/// Keep ASCII letters and common punctuation, and write each number as 0. The
/// result has one space at each end. It is `None` if Slop Sans does not score
/// the remaining text.
fn clean(passage: &str) -> Option<String> {
    let mut clean = String::from(" ");
    let mut previous = ' ';
    for c in passage.replace("\\n", " ").chars() {
        let kept = match c {
            '0'..='9' if previous.is_ascii_digit() => None,
            '0'..='9' => Some('0'),
            '’' => Some('\''),
            c if c.is_ascii_alphabetic() || ",.'?!:;-".contains(c) => Some(c),
            _ => Some(' '),
        };
        previous = c;
        if let Some(kept) = kept
            && !(kept == ' ' && clean.ends_with(' '))
        {
            clean.push(kept);
        }
    }
    if !clean.ends_with(' ') {
        clean.push(' ');
    }
    let scored = clean.trim().len() <= MAX_CLEAN_BYTES
        && clean.split_whitespace().count() >= MIN_CLEAN_WORDS;
    scored.then_some(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_and_non_english_passages_have_no_score() {
        let scorer = Scorer::new(PassageModel::Rank, None).unwrap();
        assert_eq!(scorer.score("Let that sink in."), None);
        assert_eq!(scorer.score(&"слово ".repeat(60)), None);
        assert_eq!(scorer.score(""), None);
        assert_eq!(scorer.score(&"word ".repeat(MIN_PASSAGE_WORDS - 1)), None);
        assert!(scorer.score(&"word ".repeat(MIN_PASSAGE_WORDS)).is_some());
    }

    #[test]
    fn a_configuration_uses_the_names_of_the_models() {
        for model in PassageModel::ALL {
            let name = format!("{:?}", model.name());
            assert_eq!(serde_json::from_str::<PassageModel>(&name).unwrap(), model);
        }
    }

    #[test]
    fn minilm_needs_its_file() {
        for bundle in [None, Some(""), Some("const vocabulary=[];\n")] {
            let error = Scorer::new(PassageModel::Minilm, bundle).err().unwrap();
            assert!(error.to_string().contains("curl -LO https://"), "{error}");
        }
    }
}
