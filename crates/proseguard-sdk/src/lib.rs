//! Find AI clichés in documents.
//!
//! ```
//! use proseguard_sdk::{Config, Format, Linter};
//!
//! let linter = Linter::new(Config::default())?;
//! let findings = linter.check_text("We shipped. Let that **sink in**.", Format::Markdown);
//!
//! assert_eq!(findings[0].rule.code(), "SLOP002");
//! assert_eq!((findings[0].line, findings[0].column), (1, 13));
//! # Ok::<(), proseguard_sdk::Error>(())
//! ```
//!
//! The rules come from [Slop Sans](https://github.com/context-dot-dev/slopsans)
//! by Context.dev. The passage scorers were distilled from
//! [DualDet-v3-9B](https://huggingface.co/ecogpt/dualdet-v3-9b) by
//! [EcoGPT](https://ecogpt.com). A finding is a note about style. It does not
//! prove who wrote a text.

mod config;
mod error;
mod extract;
mod lint;
mod passage;
mod rule;

/// The configuration file that [`Config::discover`] looks for.
const CONFIG_FILE: &str = "proseguard.toml";

pub use config::Config;
pub use error::Error;
pub use extract::Format;
pub use lint::{FileReport, Finding, Linter};
pub use passage::{Passage, score_passages};
pub use proseguard_core::{BundleError, MIN_PASSAGE_WORDS, PassageModel, PhraseError, Scorer};
pub use rule::{Rule, UnknownRule};
