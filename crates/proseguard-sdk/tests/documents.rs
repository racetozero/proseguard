//! Lint complete documents through the public API.

use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use proseguard_sdk::{Config, Error, Format, Linter, PassageModel, Rule, Scorer, score_passages};

fn linter(config: &str) -> Linter {
    Linter::new(toml::from_str(config).unwrap()).unwrap()
}

/// The source text of each finding.
fn found(source: &str, format: Format) -> Vec<&str> {
    linter("")
        .check_text(source, format)
        .into_iter()
        .map(|finding| &source[finding.range])
        .collect()
}

fn markdown(source: &str) -> Vec<&str> {
    found(source, Format::Markdown)
}

#[test]
fn markdown_joins_text_across_markup_and_lines() {
    assert_eq!(
        markdown("It is a **testament** to the\npower of tea."),
        ["is a **testament** to the\npower of"]
    );
    assert_eq!(
        markdown("> Let that\n> sink in.\n\n- Let that\n  sink in."),
        ["Let that\n> sink in", "Let that\n  sink in"]
    );
    assert_eq!(
        markdown("[Here&rsquo;s the thing](https://example.com): it leaks."),
        ["Here&rsquo;s the thing"]
    );
    assert_eq!(
        markdown("| a | b |\n|---|---|\n| buckle | up |\n| Buckle up. | x |"),
        ["Buckle up"]
    );
    for source in [
        "Let <font color=\"red\">that</font> sink in.",
        "Let that <Highlight>sink</Highlight> in.",
        "- Add a <script> tag.\n- Add <code>.\n- Let that sink in.",
        "Use <code>game changer</code>. Let that<br>sink in.",
    ] {
        assert_eq!(markdown(source).len(), 1, "{source}");
    }
    // The extensions of GitHub.
    for source in [
        "Let ~~that~~ sink in.",
        "- [x] Let that sink in.",
        "> [!NOTE]\n> Let that sink in.",
        "Text.[^1]\n\n[^1]: Let that sink in.",
    ] {
        assert_eq!(markdown(source).len(), 1, "{source}");
    }
    // Only the start of a file can have front matter.
    assert_eq!(
        markdown("---\na: b\n---\n\nText.\n\n---\n## Part\n\nBuckle up.\n\n---\n"),
        ["Buckle up"]
    );
    assert_eq!(
        markdown("See https://a.b/game-changer, a game changer."),
        ["game changer"]
    );
}

#[test]
fn markdown_skips_everything_that_is_not_prose() {
    for source in [
        "```\nlet that sink in\n```",
        "    let that sink in",
        "Use `let that sink in` here.",
        "Let `x` that sink in. Let that `x` sink in.",
        "---\ntitle: let that sink in\n---\n\nText.",
        "+++\ntitle = \"let that sink in\"\n+++\n\nText.",
        "[text](https://example.com/game-changer \"x\")",
        "<https://example.com/game-changer>",
        "Read https://example.com/my_game-changer now.",
        "[https://example.com/game-changer](https://example.com)",
        "Open game changer://x now.",
        "Use <code>game changer</code> now.",
        "Use <?x?> and `game changer` now.",
        "<!-- let that sink in -->",
        "<pre>\nlet that sink in\n</pre>",
        "Let that\n\nsink in.",
        "# Let that\nsink in.",
        "- Let that\n- sink in.",
    ] {
        assert_eq!(markdown(source), [""; 0], "{source}");
    }
}

#[test]
fn html_reads_text_between_tags() {
    let page = "<!DOCTYPE html><style>.game-changer{}</style>\n<p title=\"a > game changer\">Let \
                <b>that</b> sink&nbsp;in.</p><SCRIPT>'game changer'</Script><p>Buckle</p><p>up</p> \
                1 < 2 &amp; a <code>x</code> game changer";
    let expected = ["Let <b>that</b> sink&nbsp;in", "game changer"];
    assert_eq!(found(page, Format::Html), expected);
    assert_eq!(
        found("Let that<br>sink in. Here&#x27;s the thing.", Format::Html),
        ["Let that<br>sink in", "Here&#x27;s the thing"]
    );
    for (source, expected) in [
        (
            "Let that <!-- no -->sink in.",
            "Let that <!-- no -->sink in",
        ),
        ("</code>Buckle up.</code>", "Buckle up"),
        ("1 < 2. Buckle up. 3 > 2", "Buckle up"),
        ("Here&rsquo;s the thing.", "Here&rsquo;s the thing"),
        ("Here&apos;s the thing.", "Here&apos;s the thing"),
        (
            "It's not just a tool&mdash;it's more.",
            "It's not just a tool&mdash;it's",
        ),
    ] {
        assert_eq!(found(source, Format::Html), [expected]);
    }
    let readme = "<p align=\"center\">\n  <strong>A game changer</strong>\n</p>\n\nText.";
    assert_eq!(markdown(readme), ["game changer"]);
}

#[test]
fn commit_messages_skip_git_comments() {
    let message = "Fix the parser\n\nLet that sink in.\n# buckle up\n\
                   # ------------------------ >8 ------------------------\n+full stop.\n";
    assert_eq!(found(message, Format::CommitMessage), ["Let that sink in"]);
    for (name, format) in [
        (".git/worktrees/x/COMMIT_EDITMSG", Format::CommitMessage),
        ("a.MD", Format::Markdown),
        ("a.mdx", Format::Markdown),
        ("a.htm", Format::Html),
        ("a.rst", Format::Plain),
        ("LICENSE", Format::Plain),
    ] {
        assert_eq!(Format::from_path(Path::new(name)), format, "{name}");
    }
}

#[test]
fn positions_count_characters_from_one() {
    let source = "Intro.\n\nCafé: let that\nsink in.";
    let finding = &linter("").check_text(source, Format::Markdown)[0];
    assert_eq!((finding.line, finding.column), (3, 7));
    assert_eq!((finding.end_line, finding.end_column), (4, 8));
    assert_eq!(finding.phrase.as_deref(), Some("let that sink in"));
}

#[test]
fn windows_line_endings_change_only_the_offsets() {
    let source = "---\ntitle: x\n---\n\nLet that\nsink in.\n\n<!-- proseguard-disable-next-line \
                  -->\n\nBuckle up.\n\nUse <code>game changer</code>, a **game\nchanger**.\n";
    let places = |source: &str| -> Vec<_> {
        let findings = linter("").check_text(source, Format::Markdown);
        findings
            .into_iter()
            .map(|f| (f.line, f.column, f.end_line, f.end_column, f.phrase))
            .collect()
    };
    assert_eq!(places(source).len(), 2);
    assert_eq!(places(source), places(&source.replace('\n', "\r\n")));
}

#[test]
fn comments_turn_findings_off() {
    let source = "<!-- proseguard-disable-next-line -->\n\nBuckle up.\n\nFull stop.\n\n\
                  <!-- proseguard-disable -->\n\nBuckle up.\n\n<!-- proseguard-enable -->\n\nThink again.";
    assert_eq!(markdown(source), ["Full stop", "Think again"]);
    // A document can show the comment in code without using it.
    let shown = "`<!-- proseguard-disable -->` and\n\n```\n<!-- proseguard-disable -->\n```\n\n\
                 Buckle up.";
    assert_eq!(markdown(shown), ["Buckle up"]);
    assert_eq!(markdown("<!--proseguard-disable-->\n\nBuckle up."), [""; 0]);
    let text = "# proseguard-disable-next-line\nBuckle up.\nFull stop.";
    assert_eq!(found(text, Format::Plain), ["Full stop"]);
    assert_eq!(
        found("# proseguard-disable-next-line", Format::Plain),
        [""; 0]
    );
    // These are not directives.
    for source in [
        "Explain proseguard-disable comments\n\nBuckle up.",
        "<!-- proseguard-disable-line -->\n\nBuckle up.",
        "## proseguard-disable\n\nBuckle up.",
    ] {
        assert_eq!(markdown(source), ["Buckle up"], "{source}");
    }
}

#[test]
fn configuration_changes_the_rules() {
    let source = "Buckle up. We seamlessly integrate. Let's circle back. Think again.";
    let codes = |config: &str| -> Vec<_> {
        let findings = linter(config).check_text(source, Format::Plain);
        findings.iter().map(|f| f.rule.code()).collect()
    };
    assert_eq!(codes(""), ["SLOP002", "SLOP004", "SLOP001", "SLOP002"]);
    assert_eq!(codes("select = ['hype-pair']"), ["SLOP004"]);
    assert_eq!(
        codes("ignore = ['slop002', 'hype-pair']\nallow = ['{circle|touch} back']"),
        [""; 0]
    );
    assert_eq!(
        codes("select = ['stock-phrase']\nphrases = ['think again']"),
        ["SLOP001", "SLOP001"]
    );
    // A rule that is off does not hide the finding of another rule.
    let linter = linter("ignore = ['contrast-frame']");
    let findings = linter.check_text("It is not just a game changer, it is.", Format::Plain);
    assert_eq!(findings[0].phrase.as_deref(), Some("game changer"));
}

const AI: &str = "Artificial intelligence is a rapidly evolving field that has the potential to \
    transform the way we live and work. Additionally, it is important to note that these systems, \
    which are designed to assist users, can provide a wide range of benefits. For example, they can \
    help individuals to improve their productivity, which allows them to focus on more important \
    tasks. Overall, it is essential to consider both the advantages and the potential challenges.";

#[test]
fn passages_are_optional_and_cover_the_document() {
    let source = format!("# Title\n\nShort intro.\n\n{AI}\n\n{AI}\n\n{AI} `é`");
    let findings = linter("").check_text(&source, Format::Markdown);
    assert!(findings.iter().all(|f| f.rule != Rule::PassageStyle));

    let scorer = Scorer::new(PassageModel::Rank, None).unwrap();
    let passages = score_passages(&source, Format::Markdown, &scorer);
    assert_eq!(passages.len(), 2, "{passages:?}");
    assert_eq!(passages[0].line, 1);
    assert_eq!(passages[1].range.end, source.len());

    let strict = linter("select = ['all']\nignore = ['stock-phrase']\npassage-cutoff = -100000");
    let findings = strict.check_text(&source, Format::Markdown);
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0].rule, Rule::PassageStyle);
    assert!(findings[0].message.contains(&passages[0].score.to_string()));
    let lenient = linter("select = ['all']\nignore = ['stock-phrase']\npassage-cutoff = 100000");
    assert!(lenient.check_text(&source, Format::Markdown).is_empty());
}

#[test]
fn passages_join_blocks_up_to_160_words() {
    let scorer = Scorer::new(PassageModel::Rank, None).unwrap();
    let words = |count: usize| "word ".repeat(count) + "\n\n";
    let ranges = |blocks: &[usize]| -> Vec<usize> {
        let source = String::from("\n\n  ") + &blocks.iter().map(|n| words(*n)).collect::<String>();
        let passages = score_passages(&source, Format::Plain, &scorer);
        assert!(
            passages
                .iter()
                .all(|p| source[p.range.clone()].starts_with("word"))
        );
        assert_eq!(passages.first().map_or(3, |p| p.line), 3);
        let count = |range: Range<usize>| source[range].split_whitespace().count();
        passages.into_iter().map(|p| count(p.range)).collect()
    };
    assert_eq!(ranges(&[44]), [0; 0]);
    assert_eq!(ranges(&[60, 60, 60, 60]), [120, 120]);
    assert_eq!(ranges(&[80, 80, 1]), [160]);
    // A block is too long to join, except when the passage is still too short.
    assert_eq!(ranges(&[44, 200, 50]), [244, 50]);
    assert_eq!(ranges(&[45, 200]), [45, 200]);
}

#[test]
fn the_configuration_chooses_the_passage_model() {
    let combined = linter("select = ['passage-style']\npassage-model = 'combined'");
    let findings = combined.check_text(AI, Format::Plain);
    assert!(findings[0].message.contains("combined score 0."));
    assert!(findings[0].message.contains("cutoff 0.5"));

    let directory = tempfile::tempdir().unwrap();
    let config = |toml: &str| {
        fs::write(directory.path().join("proseguard.toml"), toml).unwrap();
        Config::discover(directory.path()).unwrap()
    };
    let minilm = "select = ['all']\npassage-model = 'minilm'\n";
    let error = Linter::new(config(minilm)).err().unwrap();
    assert!(error.to_string().contains("passage-model-file"), "{error}");
    // Another model does not read the file.
    let unused = "select = ['all']\npassage-model-file = 'missing.js'";
    assert!(Linter::new(config(unused)).is_ok());
    // The rule is off, so the model is not necessary.
    assert!(Linter::new(config("passage-model = 'minilm'")).is_ok());
}

#[test]
fn odd_documents_do_not_panic() {
    let pieces = [
        "let that sink in",
        "é",
        "&nGg;",
        "&rsquo;",
        "`é`",
        "**",
        "\n",
        "\n\n",
        "<b",
        "<!--",
        "</",
        "<pre>",
        "| a |\n|---|\n",
        "```",
        "\r\n",
        "\u{0}",
        "—",
        " ",
        "[x](",
        "proseguard-disable",
        "\\é",
        "日本",
        "# ",
    ];
    let linter = linter("select = ['all']");
    let scorer = Scorer::new(PassageModel::Combined, None).unwrap();
    // A small linear generator gives the same documents on each run.
    let mut state = 7_u64;
    for _ in 0..2_000 {
        let mut source = String::new();
        for _ in 0..12 {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            source.push_str(pieces[(state >> 33) as usize % pieces.len()]);
        }
        for format in [
            Format::Markdown,
            Format::Html,
            Format::Plain,
            Format::CommitMessage,
        ] {
            for finding in linter.check_text(&source, format) {
                assert!(source.get(finding.range).is_some(), "{source:?}");
            }
        }
        let long = format!("{source} {AI} {source}");
        score_passages(&long, Format::Markdown, &scorer);
        score_passages(&long, Format::Html, &scorer);
    }
}

#[test]
fn directories_obey_gitignore_extensions_and_exclude() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    for file in [
        "a.md",
        "b.txt",
        "c.rs",
        "ignored/d.md",
        "vendor/e.md",
        ".github/f.md",
        ".git/g.md",
    ] {
        fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        fs::write(root.join(file), "Buckle up.").unwrap();
    }
    fs::write(root.join(".gitignore"), "ignored/\n").unwrap();
    fs::write(root.join("proseguard.toml"), "exclude = ['vendor/']").unwrap();

    let config = Config::discover(&root.join("vendor")).unwrap();
    let linter = Linter::new(config).unwrap();
    let names = |paths: &[PathBuf]| -> Vec<String> {
        let reports = linter.check_paths(paths).unwrap();
        assert!(reports.iter().all(|report| report.findings.len() == 1));
        let name = |path: &Path| {
            path.strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        };
        reports.iter().map(|report| name(&report.path)).collect()
    };
    assert_eq!(names(&[root.to_owned()]), [".github/f.md", "a.md", "b.txt"]);
    // Files that are named directly: any extension, but not excluded ones.
    let named = ["c.rs", "vendor/e.md", "ignored/d.md"].map(|file| root.join(file));
    assert_eq!(names(&named), ["c.rs", "ignored/d.md"]);
    assert_eq!(names(&[root.join("vendor")]), [""; 0]);
}

#[cfg(unix)]
#[test]
fn an_unreadable_directory_is_an_error_unless_it_is_excluded() {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let locked = root.join("locked");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let check = |toml: &str| {
        fs::write(root.join("proseguard.toml"), toml).unwrap();
        let linter = Linter::new(Config::discover(root).unwrap()).unwrap();
        linter.check_paths(&[root.to_owned()])
    };
    let error = check("").err();
    let excluded = check("exclude = ['locked/']");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(error, Some(Error::Walk { .. })), "{error:?}");
    assert!(excluded.unwrap().is_empty());
}

#[test]
fn without_a_file_the_start_directory_is_the_root() {
    let directory = tempfile::tempdir().unwrap();
    let config = Config::discover(directory.path()).unwrap();
    assert_eq!(config.root, directory.path());
}

#[test]
fn errors_say_what_to_do() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("proseguard.toml");
    let load = |text: &str| {
        fs::write(&path, text).unwrap();
        Config::load(&path)
            .and_then(Linter::new)
            .err()
            .unwrap()
            .to_string()
    };
    assert!(load("exclud = []").contains("expected one of `select`, `ignore`"));
    assert!(load("select = ['SLOP9']").contains("SLOP001 to SLOP005"));
    assert!(load("allow = ['{a']").contains("one pair of braces"));
    assert!(load("exclude = ['a{b']").contains(".gitignore patterns"));
    let model = "select = ['all']\npassage-model = 'minilm'\npassage-model-file = 'no.js'";
    assert!(load(model).contains("no.js: "), "{}", load(model));

    let linter = linter("");
    let binary = directory.path().join("x.txt");
    fs::write(&binary, [0xFF, 0xFE, 0x00]).unwrap();
    assert!(matches!(
        linter.check_paths(&[binary]),
        Err(Error::NotText { .. })
    ));
    let missing = directory.path().join("missing.md");
    assert!(matches!(
        linter.check_paths(&[missing]),
        Err(Error::Read { .. })
    ));
}
