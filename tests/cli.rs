//! Run the real command.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run(directory: &Path, arguments: &[&str], stdin: &str) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_proseguard"))
        .args(arguments)
        .current_dir(directory)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    Run {
        code: output.status.code().unwrap(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

#[test]
fn full_output_has_a_squiggle_below_the_phrase() {
    let directory = tempfile::tempdir().unwrap();
    let result = run(
        directory.path(),
        &["check", "-"],
        "Café 日本. Let that sink in.\n",
    );
    assert_eq!(result.code, 1);
    assert_eq!(
        result.stdout,
        "stdin.md:1:10: SLOP002 \"let that sink in\" is a dramatic cue. Cut it and let the fact stand.\n\
         1 | Café 日本. Let that sink in.\n\
         \x20 |            ~~~~~~~~~~~~~~~~\n\n\
         Found 1 finding in 1 of 1 file.\n"
    );
}

#[test]
fn long_lines_are_cut_around_the_finding() {
    let directory = tempfile::tempdir().unwrap();
    let source = format!(
        "First line.\n\n{}Buckle up.{}\n\nEnd.",
        "é".repeat(200) + " ",
        " ü".repeat(200)
    );
    let result = run(directory.path(), &["check", "-"], &source);
    let expected = format!(
        "3 | …{} Buckle up.{}…\n  | {}~~~~~~~~~\n",
        "é".repeat(39),
        " ü".repeat(19) + " ",
        " ".repeat(41)
    );
    assert!(
        result.stdout.contains(&expected),
        "{}\n{expected}",
        result.stdout
    );

    let passage = "The ferry left at six and the dog slept. ".repeat(20);
    fs::write(
        directory.path().join("proseguard.toml"),
        "select = ['passage-style']\npassage-cutoff = -100000",
    )
    .unwrap();
    let result = run(directory.path(), &["check", "-"], &passage);
    let squiggle = result.stdout.lines().nth(2).unwrap();
    assert_eq!(squiggle, format!("  | {}", "~".repeat(81)));
}

#[test]
fn concise_json_and_github_output() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("a,b.md"),
        "It’s 100% fine.\nIt's not just a\ntool—it's a movement.\n",
    )
    .unwrap();
    let check = |format: &str| {
        run(
            directory.path(),
            &["check", "a,b.md", "--format", format],
            "",
        )
    };

    let concise = check("concise").stdout;
    assert!(
        concise.starts_with("a,b.md:2:1: SLOP003 \"it's not just a tool — it's\" denies"),
        "{concise}"
    );

    let json: serde_json::Value = serde_json::from_str(&check("json").stdout).unwrap();
    assert_eq!(json[0]["rule"], "contrast-frame");
    assert_eq!(
        (&json[0]["line"], &json[0]["end_line"]),
        (&2.into(), &3.into())
    );
    assert_eq!(json[0]["phrase"], "it's not just a tool — it's");

    let github = check("github").stdout;
    assert!(
        github.starts_with("::error file=a%2Cb.md,line=2,endLine=3,title=SLOP003::"),
        "{github}"
    );
    let text = "Buckle up.";
    let short = run(
        directory.path(),
        &["check", "-", "--format", "github"],
        text,
    );
    assert!(
        short
            .stdout
            .starts_with("::error file=stdin.md,line=1,endLine=1,col=1,endColumn=10,"),
        "{}",
        short.stdout
    );
}

#[test]
fn exit_codes_and_options() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    fs::write(path.join("bad.md"), "Buckle up.").unwrap();
    fs::write(path.join("good.md"), "The valve is open.").unwrap();
    let code = |arguments: &[&str]| run(path, arguments, "").code;
    assert_eq!(code(&["check"]), 1);
    assert!(run(path, &["check"], "").stdout.starts_with("bad.md:1:1: "));
    let twice = run(path, &["check", ".", "./bad.md"], "").stdout;
    assert!(
        twice.contains("Found 1 finding in 1 of 2 files."),
        "{twice}"
    );
    assert_eq!(code(&["check", "good.md"]), 0);
    assert_eq!(code(&["check", "--exit-zero"]), 0);
    assert_eq!(code(&["check", "--ignore", "SLOP002,hype-pair"]), 0);
    assert_eq!(code(&["check", "--select", "hype-pair"]), 0);
    assert_eq!(code(&["check", "--select", "all"]), 1);

    let wrong = run(path, &["check", "--select", "nope"], "");
    assert_eq!(wrong.code, 2);
    assert!(
        wrong.stderr.contains("Unknown rule \"nope\""),
        "{}",
        wrong.stderr
    );
    assert_eq!(code(&["check", "missing.md"]), 2);
    assert_eq!(code(&["check", "-", "good.md"]), 2);

    fs::write(path.join("proseguard.toml"), "exclude = ['bad.md']").unwrap();
    assert_eq!(code(&["check", "bad.md"]), 0);
    fs::write(path.join("other.toml"), "ignore = ['dramatic-cue']").unwrap();
    assert_eq!(code(&["check", "bad.md", "--config", "other.toml"]), 0);
}

#[test]
fn a_closed_pipe_is_not_an_error() {
    let directory = tempfile::tempdir().unwrap();
    let slop = "Buckle up. ".repeat(500);
    let paragraph = "The ferry left at six and the dog slept under it. ".repeat(20);
    let passages = format!("{paragraph}\n\n").repeat(50);
    for (arguments, text) in [
        (
            &["check", "-", "--exit-zero", "--format", "json"][..],
            &slop,
        ),
        (&["check", "-", "--exit-zero", "--format", "concise"], &slop),
        (&["score", "-", "--json"], &passages),
        (&["score", "-"], &passages),
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_proseguard"))
            .args(arguments)
            .current_dir(directory.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        drop(child.stdout.take());
        let _ = child.stdin.take().unwrap().write_all(text.as_bytes());
        let output = child.wait_with_output().unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(0), "{arguments:?}: {stderr}");
    }
}

#[cfg(debug_assertions)]
#[test]
fn a_development_build_does_not_update() {
    let directory = tempfile::tempdir().unwrap();
    for name in ["update", "upgrade"] {
        let result = run(directory.path(), &[name], "");
        assert_eq!(result.code, 2);
        assert!(
            result.stderr.contains("development build"),
            "{}",
            result.stderr
        );
    }
}

#[test]
fn score_and_rules() {
    let directory = tempfile::tempdir().unwrap();
    let text = "The ferry left at six and the dog slept under the bench. ".repeat(6);
    let result = run(directory.path(), &["score", "-", "--json"], &text);
    let json: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert!(json["cutoff"].is_number());
    assert_eq!(json["model"], "rank");
    assert_eq!(json["passages"].as_array().unwrap().len(), 1);
    let short = run(directory.path(), &["score", "-"], "Hello.");
    assert!(short.stdout.contains("45 words"), "{}", short.stdout);

    fs::write(directory.path().join("a.md"), &text).unwrap();
    let file = run(directory.path(), &["score", "a.md"], "");
    assert!(file.stdout.starts_with("a.md:1: "), "{}", file.stdout);
    let missing = run(directory.path(), &["score", "b.md"], "");
    assert_eq!(missing.code, 2);
    assert!(missing.stderr.contains("b.md"), "{}", missing.stderr);

    for model in ["rank", "probability", "conservative", "combined"] {
        let result = run(directory.path(), &["score", "-", "--model", model], &text);
        assert!(result.stdout.contains(model), "{}", result.stdout);
    }
    let result = run(
        directory.path(),
        &["score", "-", "--model", "minilm"],
        &text,
    );
    assert_eq!(result.code, 2);
    let unused = ["score", "-", "--model-file", "neural.js"];
    assert_eq!(run(directory.path(), &unused, &text).code, 2);
    // The message appears once.
    assert_eq!(result.stderr.matches("curl -LO").count(), 1);

    let rules = run(directory.path(), &["rules"], "").stdout;
    assert_eq!(rules.lines().count(), 5);
    assert!(rules.contains("seamlessly integrate"), "{rules}");
    assert!(rules.lines().last().unwrap().ends_with("(off by default)"));
    // The EcoGPT license requires this credit.
    assert!(
        run(directory.path(), &["--help"], "")
            .stdout
            .contains("https://ecogpt.com")
    );
}
