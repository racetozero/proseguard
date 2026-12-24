use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use proseguard_core::{Engine, Kind, Scorer, expand_phrase};

use crate::extract::Prose;
use crate::passage::passages;
use crate::{Config, Error, Format, Rule};

/// One problem in a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub rule: Rule,
    /// The bytes of the finding in the source.
    pub range: Range<usize>,
    /// The first line, from 1.
    pub line: usize,
    /// The first character in the line, from 1.
    pub column: usize,
    /// The line of the last character.
    pub end_line: usize,
    /// The column after the last character.
    pub end_column: usize,
    /// The phrase in lower case with single spaces. Copy it to `allow` to
    /// permit it. It is `None` for a passage.
    pub phrase: Option<String>,
    pub message: String,
}

/// The findings in one file.
#[derive(Clone, Debug)]
pub struct FileReport {
    pub path: PathBuf,
    pub source: String,
    pub findings: Vec<Finding>,
}

/// Checks documents against one configuration.
pub struct Linter {
    engine: Engine,
    allow: BTreeSet<String>,
    exclude: Exclude,
    extensions: Vec<String>,
    /// This is `None` when the passage rule is off, because a model can be large.
    scorer: Option<Scorer>,
}

impl Linter {
    pub fn new(config: Config) -> Result<Self, Error> {
        let is_on = |rule| config.select.contains(&rule) && !config.ignore.contains(&rule);
        let mut engine = Engine::with_phrases(&config.phrases)?;
        engine.ignored = Kind::ALL.to_vec();
        engine.ignored.retain(|kind| !is_on(Rule::from(*kind)));
        let scorer = if is_on(Rule::PassageStyle) {
            Some(config.scorer()?)
        } else {
            None
        };
        let mut allow = BTreeSet::new();
        for phrase in &config.allow {
            allow.extend(expand_phrase(phrase)?);
        }
        Ok(Self {
            engine,
            allow,
            exclude: Exclude::new(&config)?,
            extensions: config.extensions,
            scorer,
        })
    }

    /// Check a document in memory.
    pub fn check_text(&self, source: &str, format: Format) -> Vec<Finding> {
        let prose = Prose::extract(source, format);
        let disabled = disabled_ranges(&prose, format);
        let mut findings = Vec::new();
        let mut report = |rule: Rule, range: Range<usize>, phrase: Option<String>, message| {
            let off = |d: &Range<usize>| d.start < range.end && range.start < d.end;
            if disabled.iter().any(off) {
                return;
            }
            let (line, column) = prose.position(range.start);
            let (end_line, end_column) = prose.position(range.end);
            findings.push(Finding {
                rule,
                range,
                line,
                column,
                end_line,
                end_column,
                phrase,
                message,
            });
        };

        for found in self.engine.find(&hide_urls(&prose.text)) {
            if self.allow.contains(&found.phrase) {
                continue;
            }
            let rule = Rule::from(found.kind);
            let message = rule.message(&format!("\"{}\"", found.phrase), "");
            let range = prose.source_range(found.range);
            report(rule, range, Some(found.phrase), message);
        }
        if let Some(scorer) = &self.scorer {
            for passage in passages(&prose, scorer) {
                if scorer.is_strong(passage.score) {
                    let details = format!(
                        " ({} score {}, cutoff {})",
                        scorer.model().name(),
                        passage.rounded_score(),
                        scorer.cutoff
                    );
                    let message = Rule::PassageStyle.message("This passage", &details);
                    report(Rule::PassageStyle, passage.range, None, message);
                }
            }
        }
        findings.sort_by_key(|finding| (finding.range.start, finding.rule));
        findings
    }

    /// Check files and directories. In a directory, this obeys `.gitignore` and
    /// checks only the configured extensions. `exclude` applies to all paths.
    pub fn check_paths(&self, paths: &[PathBuf]) -> Result<Vec<FileReport>, Error> {
        let mut files = BTreeSet::new();
        let mut add =
            |path: &Path| files.insert(path.strip_prefix("./").unwrap_or(path).to_owned());
        for path in paths {
            if !path.is_dir() {
                if !self.exclude.contains(path, false)? {
                    add(path);
                }
                continue;
            }
            let exclude = self.exclude.clone();
            let walk = WalkBuilder::new(path)
                .hidden(false)
                .require_git(false)
                .filter_entry(move |entry| {
                    let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
                    // An entry that cannot be read gives an error later.
                    entry.file_name() != ".git"
                        && !exclude.contains(entry.path(), is_dir).unwrap_or(false)
                })
                .build();
            for entry in walk {
                let entry = entry.map_err(|cause| Error::Walk {
                    path: path.clone(),
                    cause,
                })?;
                let extension = entry.path().extension().unwrap_or_default();
                let is_known = |known: &String| extension.eq_ignore_ascii_case(known);
                if entry.file_type().is_some_and(|kind| kind.is_file())
                    && self.extensions.iter().any(is_known)
                {
                    add(entry.path());
                }
            }
        }

        let mut reports = Vec::new();
        for path in files {
            let source = std::fs::read_to_string(&path).map_err(Error::read(&path))?;
            reports.push(FileReport {
                findings: self.check_text(&source, Format::from_path(&path)),
                path,
                source,
            });
        }
        Ok(reports)
    }
}

/// The paths that the configuration excludes.
#[derive(Clone)]
struct Exclude {
    patterns: Gitignore,
    root: PathBuf,
}

impl Exclude {
    fn new(config: &Config) -> Result<Self, Error> {
        let root = config
            .root
            .canonicalize()
            .map_err(Error::read(&config.root))?;
        let mut patterns = GitignoreBuilder::new(&root);
        for pattern in &config.exclude {
            patterns.add_line(None, pattern).map_err(Error::Exclude)?;
        }
        let patterns = patterns.build().map_err(Error::Exclude)?;
        Ok(Self { patterns, root })
    }

    fn contains(&self, path: &Path, is_dir: bool) -> Result<bool, Error> {
        if self.patterns.is_empty() {
            return Ok(false);
        }
        // Do not follow a link in the last part: the pattern is for its name.
        let mut parent = std::path::absolute(path).map_err(Error::read(path))?;
        parent.pop();
        let parent = parent.canonicalize().map_err(Error::read(path))?;
        let path = parent.join(path.file_name().unwrap_or_default());
        Ok(path.strip_prefix(&self.root).is_ok_and(|relative| {
            self.patterns
                .matched_path_or_any_parents(relative, is_dir)
                .is_ignore()
        }))
    }
}

/// Replace each URL with as many characters that no phrase contains. The passage
/// scorers read the URLs, because Slop Sans does.
fn hide_urls(text: &str) -> String {
    let mut hidden = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let scheme = rest[..at].bytes().rev();
        let start = at - scheme.take_while(u8::is_ascii_alphanumeric).count();
        let end = rest[at..]
            .find(|c: char| !c.is_ascii_graphic() || "<>\"".contains(c))
            .map_or(rest.len(), |length| at + length);
        hidden.push_str(&rest[..start]);
        hidden.extend(std::iter::repeat_n('\0', end - start));
        rest = &rest[end..];
    }
    hidden + rest
}

/// The parts of the source that comments such as `<!-- proseguard-disable -->`
/// turn off.
fn disabled_ranges(prose: &Prose, format: Format) -> Vec<Range<usize>> {
    let source = prose.source;
    let comment_marks: &[&str] = match format {
        // MDX has comments such as `{/* ... */}`. In Markdown, "#" is a heading.
        Format::Markdown | Format::Html => &["<!--", "/*"],
        Format::Plain | Format::CommitMessage => &["<!--", "/*", "//", "#", ".."],
    };
    let mut ranges = Vec::new();
    let mut open = None;
    for (at, marker) in source.match_indices("proseguard-") {
        let before = source[..at].trim_end();
        let is_comment = comment_marks.iter().any(|mark| before.ends_with(mark));
        if prose.is_code(at) || !is_comment {
            continue;
        }
        let rest = &source[at + marker.len()..];
        let mut words = rest.split(|c: char| !c.is_ascii_alphanumeric() && c != '-');
        // The word can touch the end of the comment: "disable-->".
        match words.next().map(|word| word.trim_end_matches('-')) {
            Some("disable-next-line") => {
                let mut end = source.len() - rest.len();
                let mut lines = rest.split_inclusive('\n');
                end += lines.next().map_or(0, str::len);
                for line in lines {
                    let start = end;
                    end += line.len();
                    if !line.trim().is_empty() {
                        ranges.push(start..end);
                        break;
                    }
                }
            }
            Some("disable") => {
                open.get_or_insert(at);
            }
            Some("enable") => ranges.extend(open.take().map(|start| start..at)),
            _ => {}
        }
    }
    ranges.extend(open.map(|start| start..source.len()));
    ranges
}
