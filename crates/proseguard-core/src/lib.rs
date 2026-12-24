//! The detection rules of the [Slop Sans](https://github.com/context-dot-dev/slopsans)
//! font, without the font.
//!
//! [`Engine::find`] returns the phrases that Slop Sans would underline, and
//! [`Scorer::score`] returns the score of one of its five passage scorers. This
//! crate does not read files, so it also works on targets without a file system.
//!
//! ```
//! use proseguard_core::{Engine, Kind};
//!
//! let engine = Engine::new();
//! let text = "We shipped. Let that sink in.";
//! let found = engine.find(text);
//! assert_eq!(&text[found[0].range.clone()], "Let that sink in");
//! assert_eq!(found[0].kind, Kind::DramaticCue);
//! assert!(engine.find("Let that sink into the sand.").is_empty());
//! ```
//!
//! The passage scorers were distilled from
//! [DualDet-v3-9B](https://huggingface.co/ecogpt/dualdet-v3-9b) by
//! [EcoGPT](https://ecogpt.com).

mod contrast;
mod dictionary;
mod engine;
mod minilm;
mod normal;
mod passage;

pub use dictionary::{PhraseError, expand_phrase};
pub use engine::{Engine, Match};
pub use minilm::BundleError;
pub use passage::{MAX_PASSAGE_WORDS, MIN_PASSAGE_WORDS, PassageModel, Scorer};

/// Why a phrase was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A phrase from the dictionary, such as "a rich tapestry of".
    StockPhrase,
    /// A learned pair of words, such as "seamlessly integrate".
    HypePair,
    /// A line that tells the reader how to feel, such as "let that sink in".
    DramaticCue,
    /// A denial and then a claim, such as "it's not just a tool, it's".
    ContrastFrame,
}

impl Kind {
    pub const ALL: [Self; 4] = [
        Self::StockPhrase,
        Self::HypePair,
        Self::DramaticCue,
        Self::ContrastFrame,
    ];
}
