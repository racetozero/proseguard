mod render;
mod update;

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{Args, Parser, Subcommand, ValueEnum};
use proseguard_sdk::{
    Config, FileReport, Format, Linter, MIN_PASSAGE_WORDS, PassageModel, Rule, score_passages,
};

/// Lint prose for AI clichés with the Slop Sans rules.
#[derive(Parser)]
#[command(version, after_help = CREDITS)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// The EcoGPT license requires a visible credit.
const CREDITS: &str = "\
Exit codes: 0 no findings, 1 findings, 2 an error.

Rules from Slop Sans by Context.dev: https://github.com/context-dot-dev/slopsans
Passage scorers distilled from DualDet-v3-9B by EcoGPT: https://ecogpt.com
A finding is a note about style. It does not prove who wrote a text.";

#[derive(Subcommand)]
enum Command {
    /// Report AI clichés in files and directories
    Check(Check),
    /// Print the AI style score of each passage of 45 words or more
    Score {
        /// The file to score, or - for standard input
        file: PathBuf,
        #[arg(long)]
        json: bool,
        /// The Slop Sans scorer. The default is "passage-model" in the configuration, or rank
        #[arg(long, value_parser = passage_model())]
        model: Option<PassageModel>,
        /// The Slop Sans file neural.js, which only the model minilm needs
        #[arg(long, value_name = "FILE")]
        model_file: Option<PathBuf>,
    },
    /// List the rules
    Rules,
    /// Replace this program with the newest release
    #[command(visible_alias = "upgrade")]
    Update {
        /// Only report if there is a newer release
        #[arg(long)]
        check: bool,
    },
}

#[derive(Args)]
struct Check {
    /// Files and directories, or - for standard input
    #[arg(default_value = ".")]
    paths: Vec<PathBuf>,
    /// How to print the findings
    #[arg(long, value_enum, default_value_t = Output::Full)]
    format: Output,
    /// Use only these rules (codes, names, or all). Replaces "select" in the configuration
    #[arg(long, value_name = "RULES", value_delimiter = ',')]
    select: Vec<String>,
    /// Do not use these rules. Adds to "ignore" in the configuration
    #[arg(long, value_name = "RULES", value_delimiter = ',')]
    ignore: Vec<String>,
    /// The configuration file. The default is the nearest proseguard.toml
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
    /// The file name to report for standard input. It also sets the file type
    #[arg(long, value_name = "FILE", default_value = "stdin.md")]
    stdin_filename: PathBuf,
    /// Exit with 0 when there are findings
    #[arg(long)]
    exit_zero: bool,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Output {
    /// The source line with a squiggle
    Full,
    /// One line for each finding
    Concise,
    /// One JSON array
    Json,
    /// GitHub Actions annotations
    Github,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        // The reader closed the pipe, for example `proseguard check | head`.
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|error| error.kind() == io::ErrorKind::BrokenPipe) =>
        {
            ExitCode::SUCCESS
        }
        Err(error) => {
            anstream::eprintln!("error: {error:#}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    let mut out = anstream::AutoStream::auto(io::stdout().lock());
    match cli.command {
        Command::Check(options) => check(options, &mut out),
        Command::Score {
            file,
            json,
            model,
            model_file,
        } => {
            let mut config = Config::discover(Path::new("."))?;
            if let Some(model) = model {
                config.set_passage_model(model);
            }
            if let Some(file) = model_file {
                if config.passage_model != PassageModel::Minilm {
                    bail!(
                        "Got --model-file, but the model \"{}\" does not use a file. Add --model minilm, or remove --model-file.",
                        config.passage_model.name()
                    );
                }
                config.passage_model_file = Some(std::path::absolute(file)?);
            }
            score(&file, json, &config, &mut out)
        }
        Command::Update { check } => {
            update::run(check, &mut out)?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Rules => {
            for rule in Rule::ALL {
                let state = if rule.is_default() {
                    ""
                } else {
                    " (off by default)"
                };
                writeln!(
                    out,
                    "{} {:<15} {}{state}",
                    rule.code(),
                    rule.name(),
                    rule.summary()
                )?;
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn check(options: Check, out: &mut impl Write) -> Result<ExitCode> {
    let mut config = match &options.config {
        Some(path) => Config::load(path)?,
        None => Config::discover(Path::new("."))?,
    };
    if !options.select.is_empty() {
        config.select = Rule::parse(&options.select)?;
    }
    config.ignore.extend(Rule::parse(&options.ignore)?);
    let linter = Linter::new(config)?;

    let reports = if options.paths == [Path::new("-")] {
        let source = read_stdin()?;
        let path = options.stdin_filename;
        let findings = linter.check_text(&source, Format::from_path(&path));
        vec![FileReport {
            path,
            source,
            findings,
        }]
    } else if options.paths.contains(&PathBuf::from("-")) {
        bail!(
            "Got \"-\" together with other paths. Use \"-\" alone to lint standard input, or remove it to lint files."
        );
    } else {
        linter.check_paths(&options.paths)?
    };

    match options.format {
        Output::Full => render::full(&reports, out)?,
        Output::Concise => render::concise(&reports, out)?,
        Output::Json => render::json(&reports, out)?,
        Output::Github => render::github(&reports, out)?,
    }
    let clean = reports.iter().all(|report| report.findings.is_empty());
    Ok(ExitCode::from(u8::from(!clean && !options.exit_zero)))
}

fn passage_model() -> impl TypedValueParser<Value = PassageModel> {
    PossibleValuesParser::new(PassageModel::ALL.map(PassageModel::name)).map(|name| {
        let mut models = PassageModel::ALL.into_iter();
        models
            .find(|model| model.name() == name)
            .expect("clap accepts only the names of models")
    })
}

fn read_stdin() -> Result<String> {
    let mut source = String::new();
    io::stdin()
        .read_to_string(&mut source)
        .context("Cannot read standard input. Send UTF-8 text")?;
    Ok(source)
}

fn score(file: &Path, json: bool, config: &Config, out: &mut impl Write) -> Result<ExitCode> {
    let (source, format) = if file == Path::new("-") {
        (read_stdin()?, Format::Markdown)
    } else {
        let source = std::fs::read_to_string(file).with_context(|| {
            format!(
                "Cannot read {}. Give the path of a UTF-8 text file",
                file.display()
            )
        })?;
        (source, Format::from_path(file))
    };
    let scorer = config.scorer()?;
    let passages = score_passages(&source, format, &scorer);
    let (model, cutoff) = (scorer.model(), scorer.cutoff);
    if json {
        serde_json::to_writer_pretty(
            &mut *out,
            &serde_json::json!({ "model": model.name(), "cutoff": cutoff, "passages": passages }),
        )
        .map_err(io::Error::from)?;
        writeln!(out)?;
    } else if passages.is_empty() {
        writeln!(
            out,
            "No passage has {} words or more, so there is no score.",
            MIN_PASSAGE_WORDS
        )?;
    } else {
        for passage in passages {
            let verdict = if scorer.is_strong(passage.score) {
                "strong AI style"
            } else {
                "no strong AI style"
            };
            writeln!(
                out,
                "{}:{}: {} ({}, cutoff {cutoff}): {verdict}",
                file.display(),
                passage.line,
                passage.rounded_score(),
                model.name()
            )?;
        }
    }
    Ok(ExitCode::SUCCESS)
}
