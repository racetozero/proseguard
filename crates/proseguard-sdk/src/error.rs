use std::io;
use std::path::{Path, PathBuf};

use proseguard_core::{BundleError, PhraseError};

use crate::CONFIG_FILE;
use crate::rule::UnknownRule;

/// A problem with the input. Each message says how to fix it and includes the
/// cause, so `Error::source` is empty.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Cannot read {}: {cause}. Check that the path exists and that you can read it.", path.display())]
    Read { path: PathBuf, cause: io::Error },
    #[error(
        "Cannot use {}: it is not UTF-8 text. Convert it to UTF-8, or add it to \"exclude\" in {CONFIG_FILE}.",
        path.display()
    )]
    NotText { path: PathBuf },
    #[error("Cannot use the configuration in {}: {cause}", path.display())]
    Config {
        path: PathBuf,
        cause: toml::de::Error,
    },
    #[error(transparent)]
    Rule(#[from] UnknownRule),
    #[error(transparent)]
    Phrase(#[from] PhraseError),
    #[error("{0} Then set \"passage-model-file\" in {CONFIG_FILE} to its path.")]
    Model(BundleError),
    #[error(
        "Cannot use \"exclude\" in {CONFIG_FILE}: {0}. Use .gitignore patterns, such as \"vendor/\" or \"*.txt\"."
    )]
    Exclude(ignore::Error),
    #[error("Cannot search {}: {cause}. Check that you can read the directory.", path.display())]
    Walk { path: PathBuf, cause: ignore::Error },
}

// `#[from]` would also set the source, and the message already has it.
impl From<BundleError> for Error {
    fn from(error: BundleError) -> Self {
        Self::Model(error)
    }
}

impl Error {
    /// For `map_err` on an operation that reads `path`.
    pub(crate) fn read(path: &Path) -> impl FnOnce(io::Error) -> Self {
        let path = path.to_owned();
        |cause| match cause.kind() {
            io::ErrorKind::InvalidData => Self::NotText { path },
            _ => Self::Read { path, cause },
        }
    }
}
