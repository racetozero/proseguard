use std::fs::read_to_string;
use std::path::{Path, PathBuf};

use proseguard_core::{PassageModel, Scorer};
use serde::{Deserialize, Deserializer};

use crate::{CONFIG_FILE, Error, Rule};

/// What to lint and what to report. The fields are the keys of `proseguard.toml`,
/// with hyphens in place of underscores.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, rename_all = "kebab-case", deny_unknown_fields)]
pub struct Config {
    /// The rules to use.
    #[serde(deserialize_with = "rules")]
    pub select: Vec<Rule>,
    /// Rules to remove from `select`.
    #[serde(deserialize_with = "rules")]
    pub ignore: Vec<Rule>,
    /// Phrases that are never reported.
    pub allow: Vec<String>,
    /// More stock phrases to report.
    pub phrases: Vec<String>,
    /// Paths to skip, as `.gitignore` patterns relative to `root`.
    pub exclude: Vec<String>,
    /// The file extensions to lint in a directory. This has no effect on files
    /// that are named directly.
    pub extensions: Vec<String>,
    /// The Slop Sans scorer that `passage-style` uses.
    pub passage_model: PassageModel,
    /// The Slop Sans file `neural.js`, relative to `root`. Only the model
    /// `minilm` needs it.
    pub passage_model_file: Option<PathBuf>,
    /// The score at which `passage-style` reports a passage. The default is the
    /// Slop Sans cutoff of the model.
    pub passage_cutoff: Option<f64>,
    /// The directory that contains the configuration file.
    #[serde(skip)]
    pub root: PathBuf,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            select: Rule::ALL.into_iter().filter(|r| r.is_default()).collect(),
            ignore: Vec::new(),
            allow: Vec::new(),
            phrases: Vec::new(),
            exclude: Vec::new(),
            extensions: ["md", "markdown", "mdx", "txt", "rst", "adoc"]
                .map(str::to_owned)
                .to_vec(),
            passage_model: PassageModel::default(),
            passage_model_file: None,
            passage_cutoff: None,
            root: PathBuf::from("."),
        }
    }
}

impl Config {
    /// Read one configuration file.
    pub fn load(path: &Path) -> Result<Self, Error> {
        let text = read_to_string(path).map_err(Error::read(path))?;
        let mut config: Self = toml::from_str(&text).map_err(|cause| Error::Config {
            path: path.to_owned(),
            cause,
        })?;
        config.root = std::path::absolute(path).map_err(Error::read(path))?;
        config.root.pop();
        Ok(config)
    }

    /// Read the nearest `proseguard.toml` in a directory or its parents. Without
    /// one, use the defaults with `start` as the root.
    pub fn discover(start: &Path) -> Result<Self, Error> {
        let root = std::path::absolute(start).map_err(Error::read(start))?;
        for directory in root.ancestors() {
            let path = directory.join(CONFIG_FILE);
            if path.is_file() {
                return Self::load(&path);
            }
        }
        Ok(Self {
            root,
            ..Self::default()
        })
    }

    /// Use another passage model. A configured cutoff is for the configured
    /// model, so this removes it.
    pub fn set_passage_model(&mut self, model: PassageModel) {
        if model != self.passage_model {
            self.passage_model = model;
            self.passage_cutoff = None;
        }
    }

    /// Load the passage model with its cutoff, and its file if it needs one.
    pub fn scorer(&self) -> Result<Scorer, Error> {
        let bundle = match &self.passage_model_file {
            Some(file) if self.passage_model == PassageModel::Minilm => {
                let path = self.root.join(file);
                Some(read_to_string(&path).map_err(Error::read(&path))?)
            }
            _ => None,
        };
        let mut scorer = Scorer::new(self.passage_model, bundle.as_deref())?;
        if let Some(cutoff) = self.passage_cutoff {
            scorer.cutoff = cutoff;
        }
        Ok(scorer)
    }
}

fn rules<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Rule>, D::Error> {
    Rule::parse(&Vec::<String>::deserialize(deserializer)?).map_err(serde::de::Error::custom)
}
