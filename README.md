# Proseguard

[![CI](https://github.com/racetozero/proseguard/actions/workflows/ci.yml/badge.svg)](https://github.com/racetozero/proseguard/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/racetozero/proseguard?sort=semver)](https://github.com/racetozero/proseguard/releases)
[![Downloads](https://img.shields.io/github/downloads/racetozero/proseguard/total)](https://github.com/racetozero/proseguard/releases)
[![Homebrew](<https://img.shields.io/badge/dynamic/regex?url=https%3A%2F%2Fraw.githubusercontent.com%2Fracetozero%2Fhomebrew-tap%2Fmain%2FFormula%2Fproseguard.rb&search=version%20%22(%5B%5E%22%5D%2B)%22&replace=v%241&label=Homebrew&logo=homebrew>)](https://github.com/racetozero/homebrew-tap/blob/main/Formula/proseguard.rb)
[![Rust](https://img.shields.io/badge/Rust-stable-orange?logo=rust)](https://github.com/racetozero/proseguard/blob/main/rust-toolchain.toml)
[![Platforms](https://img.shields.io/badge/platforms-Linux%20%7C%20macOS%20%7C%20Windows-informational)](#install)
[![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-success)](https://github.com/rust-secure-code/safety-dance)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue)](LICENSE)

Proseguard is a [fast](#performance) linter for AI clichés (AI slop). Run it on your README
in the terminal, let a Git hook run it for you, or call it from Rust.

```console
$ proseguard check launch.md
launch.md:3:13: SLOP002 "let that sink in" is a dramatic cue. Cut it and let the fact stand.
3 | We shipped. Let that sink in.
  |             ~~~~~~~~~~~~~~~~

Found 1 finding in 1 of 1 file.
```

The rules come from [Slop Sans](https://github.com/context-dot-dev/slopsans), a
font by Context.dev that underlines clichés as you type. Proseguard is a Rust port
of them.

## Why Proseguard

- **Same rules as the font.** We ran the real font on 14,094 sentences and 305
  passages, and the tests compare our results with it.
- **About 5 ms for one file.** You will not notice it in a commit hook.
- **Commit messages too.** There is a hook for files and a hook for messages. Both
  run in prek and pre-commit.
- **It skips code.** It also skips URLs, comments, and front matter in Markdown,
  MDX, and HTML.
- **It sees through markup.** `let that **sink in**` is found, and so is a phrase
  that wraps to the next line.
- **Your phrases.** Permit one, add one, or turn a rule off in `proseguard.toml`.
- **Local.** No API key and no telemetry. Only `proseguard update` uses the network.

A finding is a note about style. It does not prove who wrote a text.

## Install

macOS and Linux:

```bash
curl -LsSf https://github.com/racetozero/proseguard/releases/latest/download/proseguard-installer.sh | sh
```

Windows, including ARM64:

```powershell
powershell -ExecutionPolicy ByPass -c "irm https://github.com/racetozero/proseguard/releases/latest/download/proseguard-installer.ps1 | iex"
```

Update later with:

```bash
proseguard update
```

`proseguard update --check` only tells you if there is a newer release.

Homebrew on macOS and Linux:

```bash
brew install racetozero/tap/proseguard
```

Homebrew owns this binary, so update it with
`brew upgrade racetozero/tap/proseguard` instead of `proseguard update`.

From source:

```bash
cargo install --git https://github.com/racetozero/proseguard proseguard
```

## Start in two commands

Check the current directory, or one file:

```bash
proseguard check
proseguard check README.md
```

Use files, directories, or standard input:

```bash
proseguard check README.md docs
pbpaste | proseguard check -
proseguard check --format github
```

- `check` obeys `.gitignore` and reads Markdown, text, reStructuredText, and
  AsciiDoc files in directories. It reads any text file that you name.
- `--format` is `full`, `concise`, `json`, or `github`.
- The exit code is 0 for no findings, 1 for findings, and 2 for an error.

## Use with prek or pre-commit

[prek](https://prek.j178.dev) and [pre-commit](https://pre-commit.com) use the
same file. They build Proseguard on the first run, so you do not have to install
it.

Add this to `.pre-commit-config.yaml`:

```yaml
default_install_hook_types: [pre-commit, commit-msg]
repos:
  - repo: https://github.com/racetozero/proseguard
    rev: v0.0.1
    hooks:
      - id: proseguard
      - id: proseguard-commit-msg
```

Then install the hooks:

```bash
prek install
```

| Hook                    | Checks                                                    |
| ----------------------- | --------------------------------------------------------- |
| `proseguard`            | Markdown, MDX, text, reStructuredText, and AsciiDoc files |
| `proseguard-commit-msg` | The commit message                                        |
| `proseguard-system`     | The same files, with a `proseguard` that you installed    |

## Rules

| Code      | Name             | Finds                                                    |
| --------- | ---------------- | -------------------------------------------------------- |
| `SLOP001` | `stock-phrase`   | `a rich tapestry of`, `I hope this email finds you well` |
| `SLOP002` | `dramatic-cue`   | `let that sink in`, `here's the thing`                   |
| `SLOP003` | `contrast-frame` | `it's not just a tool, it's`                             |
| `SLOP004` | `hype-pair`      | `seamlessly integrate`                                   |
| `SLOP005` | `passage-style`  | A passage of 45 words or more with a high AI style score |

`passage-style` is off by default, because it also flags human text. Slop Sans
reports 47 of 1,850 human passages at the default cutoff.
[docs/rules.md](docs/rules.md) has the measured results.

### Score a passage

```bash
proseguard score essay.md
proseguard score --model combined essay.md
```

All five Slop Sans scorers are available: `rank`, `probability`, `conservative`,
`combined`, and `minilm`. Start with `rank`, which has the fewest false alarms.
`minilm` needs a file of 46 MB, and the command tells you how to download it.

## Configuration

Put a `proseguard.toml` in your repository. All keys are optional.

```toml
ignore = ["hype-pair"]                  # rules to turn off
allow = ["on the other hand"]           # phrases to permit
phrases = ["{boil|boiling} the ocean"]  # more phrases to report
exclude = ["CHANGELOG.md", "vendor/"]   # .gitignore patterns
select = ["all"]                        # rules to use; "all" adds passage-style
passage-model = "rank"                  # the scorer for passage-style
passage-cutoff = 2000                   # the default is the Slop Sans cutoff
extensions = ["md", "txt", "html"]      # file types to find in directories
```

### Permit slop in one place

```markdown
<!-- proseguard-disable-next-line -->

Buckle up.

<!-- proseguard-disable -->

Everything here is permitted.

<!-- proseguard-enable -->
```

In plain text, use `#`, `//`, or `..` before the same words.

## Build with Proseguard

The command has no rules of its own. It uses the Rust SDK, and so can you.

```toml
[dependencies]
proseguard-sdk = { git = "https://github.com/racetozero/proseguard" }
```

```rust
use proseguard_sdk::{Config, Format, Linter};

let linter = Linter::new(Config::default())?;
for finding in linter.check_text("Let that sink in.", Format::Markdown) {
    println!("{}:{} {}", finding.line, finding.column, finding.message);
}
```

The smaller `proseguard-core` crate has only the engine. It reads no files and
compiles for WebAssembly. [docs/sdk.md](docs/sdk.md) describes both.

## Performance

Apple M4, 24 GB, macOS 27.0.1, Rust 1.100.1, release build, 2026-12-24. Lower is
better. The computer also ran other work.

### Command

1,000 Markdown files, 386,723 words, 2.2 MiB. The files contain many clichés, so
this is more work than normal documents. Median of 20 runs, range in brackets.

| Command                                      |            Time, ms | Peak RSS, MiB |
| -------------------------------------------- | ------------------: | ------------: |
| `proseguard --version`                       |       2.2 [2.0–2.5] |           2.4 |
| `proseguard check`, one file                 |       4.7 [4.5–5.1] |           4.2 |
| `proseguard check`, 1,000 files              | 161.8 [158.7–241.3] |          15.4 |
| `proseguard check --select all`, 1,000 files | 428.5 [395.2–621.1] |          19.9 |

The binary is 3.9 MB, or 1.6 MB with gzip.

### Engine

| Operation         | Work                                     |  Median |
| ----------------- | ---------------------------------------- | ------: |
| Load the rules    | 8,936 phrases                            |  1.8 ms |
| Find phrases      | 664 kB of text with many clichés         | 17.6 ms |
| Score 160 words   | `rank`, `probability`, or `conservative` | 0.07 ms |
| Score 160 words   | `combined`                               | 0.14 ms |
| Score one passage | `minilm`, mean of 305 passages           |   96 ms |

### Comparison with other prose linters

The README files of 1,039 Rust crates: 436,354 words, 3.6 MiB. The tools ran in
turn. Median of 30 runs, or 5 for proselint, range in brackets.

| Tool                           |                  Time, ms | Peak RSS, MiB |
| ------------------------------ | ------------------------: | ------------: |
| ai-slop-lint 0.1.0 (`5c5bec8`) |      **38.2 [35.4–42.5]** |       **3.8** |
| **Proseguard 0.0.1**           |         85.1 [79.5–117.9] |          11.8 |
| Vale 3.31.0, `Vale` style      |       208.4 [186.3–431.1] |         124.1 |
| proselint 0.16.0               | 5,293.5 [5,245.8–5,994.0] |          41.2 |

The rules differ, so read this as speed only. ai-slop-lint wins it.

### Repeat

```bash
just bench
```

With your own documents:

```bash
cargo build --release
uv run scripts/benchmark.py target/release/proseguard path/to/documents
```

## Development

Use Rust stable, [just](https://just.systems), and cargo-nextest:

```bash
just test
just hook-test
just upstream-check
```

The last one tells you if Slop Sans has changed since we copied its rules.

## Release

1. Set `[workspace.package].version` in `Cargo.toml`.
2. Add release notes to `CHANGELOG.md`.
3. Run `cargo check --workspace` to update `Cargo.lock`.
4. Run `just release-check VERSION`.
5. Commit the version, lock file, and changelog.
6. Run `just release VERSION` from a clean `main` branch.

Step 6 runs every check again, then pushes the tag. GitHub Actions builds the
binaries from it.

## License

[MIT](LICENSE).

Rules and data: [Slop Sans](https://github.com/context-dot-dev/slopsans) by
[Context.dev](https://context.dev). Passage scorers: distilled from
[DualDet-v3-9B](https://huggingface.co/ecogpt/dualdet-v3-9b) by
[EcoGPT](https://ecogpt.com). Neither project endorses this one.
