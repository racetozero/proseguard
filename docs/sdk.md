# SDK

`proseguard-sdk` is the linter as a Rust library. The `proseguard` command has no
rules of its own; it calls this crate.

```toml
[dependencies]
proseguard-sdk = { git = "https://github.com/racetozero/proseguard" }
```

## Lint text

```rust
use proseguard_sdk::{Config, Format, Linter};

fn main() -> Result<(), proseguard_sdk::Error> {
    let linter = Linter::new(Config::default())?;
    let source = "We shipped. Let that **sink in**.";
    for finding in linter.check_text(source, Format::Markdown) {
        println!("{} {}", finding.rule.code(), &source[finding.range]);
    }
    Ok(())
}
```

Make one `Linter` and use it for all documents. It loads 8,936 phrases, which
takes about 2 ms.

A `Finding` has the rule, the byte range in the source, the first and last line
and column, the normalized phrase, and a message. Lines and columns start at 1,
and columns count characters.

`Format::from_path` chooses the format from a file name.

## Lint files

```rust
let config = Config::discover(".".as_ref())?;
let reports = Linter::new(config)?.check_paths(&["docs".into()])?;
```

`Config::discover` reads the nearest `proseguard.toml`. You can also make a
`Config` in code; its fields are the keys of that file.

`check_paths` obeys `.gitignore` in directories. `exclude` also applies to files
that you name directly.

## Score passages

```rust
use proseguard_sdk::{Format, PassageModel, Scorer, score_passages};

let scorer = Scorer::new(PassageModel::Rank, None)?;
for passage in score_passages(source, Format::Markdown, &scorer) {
    let strong = scorer.is_strong(passage.score);
    println!("line {}: {} {strong}", passage.line, passage.score);
}
```

The second argument of `Scorer::new` is the text of the Slop Sans file
`neural.js`. Only `PassageModel::Minilm` needs it. [rules.md](rules.md) compares
the models.

## Use only the engine

`proseguard-core` has no file or Markdown support, and it compiles for
WebAssembly.

```rust
let engine = proseguard_core::Engine::with_phrases(&["{boil|boiling} the ocean"])?;
for found in engine.find("We are boiling the ocean.") {
    println!("{:?} {}", found.kind, found.phrase);
}
```
