//! Print findings for people, scripts and GitHub.

use std::io::{self, Write};

use anstyle::{AnsiColor, Style};
use proseguard_sdk::FileReport;
use unicode_width::UnicodeWidthStr;

const RED: Style = AnsiColor::Red.on_default().bold();
const DIM: Style = Style::new().dimmed();
const BOLD: Style = Style::new().bold();

/// A Markdown paragraph can be one long line, so show only this many characters
/// before and after a finding, and twice as many of the finding.
const CONTEXT: usize = 40;

pub fn full(reports: &[FileReport], out: &mut impl Write) -> io::Result<()> {
    for report in reports {
        for finding in &report.findings {
            write_line(report, finding, out)?;
            let source = &report.source;
            let line_start = source[..finding.range.start]
                .rfind('\n')
                .map_or(0, |at| at + 1);
            let line_end = source[line_start..]
                .find('\n')
                .map_or(source.len(), |at| line_start + at);
            let end = finding.range.end.min(line_end);

            let before = &source[line_start..finding.range.start];
            let cut = before
                .char_indices()
                .rev()
                .nth(CONTEXT - 1)
                .map_or(0, |(at, _)| at);
            let before =
                format!("{}{}", if cut > 0 { "…" } else { "" }, &before[cut..]).replace('\t', " ");
            let found = shorten(source[finding.range.start..end].trim_end(), 2 * CONTEXT);
            let after = shorten(source[end..line_end].trim_end(), CONTEXT);

            let number = finding.line.to_string();
            let margin = " ".repeat(number.len());
            let indent = " ".repeat(before.width());
            let squiggle = "~".repeat(found.width().max(1));
            writeln!(out, "{DIM}{number} |{DIM:#} {before}{found}{after}")?;
            writeln!(
                out,
                "{DIM}{margin} |{DIM:#} {indent}{RED}{squiggle}{RED:#}\n"
            )?;
        }
    }
    summary(reports, out)
}

fn shorten(text: &str, length: usize) -> String {
    let (cut, mark) = match text.char_indices().nth(length) {
        Some((at, _)) => (at, "…"),
        None => (text.len(), ""),
    };
    format!("{}{mark}", &text[..cut]).replace('\t', " ")
}

pub fn concise(reports: &[FileReport], out: &mut impl Write) -> io::Result<()> {
    for report in reports {
        for finding in &report.findings {
            write_line(report, finding, out)?;
        }
    }
    summary(reports, out)
}

fn write_line(
    report: &FileReport,
    finding: &proseguard_sdk::Finding,
    out: &mut impl Write,
) -> io::Result<()> {
    writeln!(
        out,
        "{BOLD}{}{BOLD:#}:{}:{}: {RED}{}{RED:#} {}",
        report.path.display(),
        finding.line,
        finding.column,
        finding.rule.code(),
        finding.message
    )
}

fn summary(reports: &[FileReport], out: &mut impl Write) -> io::Result<()> {
    let count = |number: usize, noun: &str| {
        format!("{number} {noun}{}", if number == 1 { "" } else { "s" })
    };
    let findings = reports.iter().map(|report| report.findings.len()).sum();
    let files = count(reports.len(), "file");
    if findings == 0 {
        return writeln!(out, "No slop found in {files}.");
    }
    let bad = reports
        .iter()
        .filter(|report| !report.findings.is_empty())
        .count();
    writeln!(
        out,
        "Found {} in {bad} of {files}.",
        count(findings, "finding")
    )
}

pub fn json(reports: &[FileReport], out: &mut impl Write) -> io::Result<()> {
    let mut rows = Vec::new();
    for report in reports {
        for finding in &report.findings {
            rows.push(serde_json::json!({
                "path": report.path.to_string_lossy(),
                "code": finding.rule.code(),
                "rule": finding.rule.name(),
                "line": finding.line,
                "column": finding.column,
                "end_line": finding.end_line,
                "end_column": finding.end_column,
                "start": finding.range.start,
                "end": finding.range.end,
                "phrase": finding.phrase,
                "message": finding.message,
            }));
        }
    }
    serde_json::to_writer_pretty(&mut *out, &rows)?;
    writeln!(out)
}

pub fn github(reports: &[FileReport], out: &mut impl Write) -> io::Result<()> {
    // The escapes that GitHub requires in workflow commands.
    let escape = |text: &str| {
        text.replace('%', "%25")
            .replace('\r', "%0D")
            .replace('\n', "%0A")
    };
    for report in reports {
        let file = escape(&report.path.to_string_lossy())
            .replace(':', "%3A")
            .replace(',', "%2C");
        for finding in &report.findings {
            write!(
                out,
                "::error file={file},line={},endLine={}",
                finding.line, finding.end_line
            )?;
            // GitHub accepts columns only when the finding is on one line.
            if finding.line == finding.end_line {
                write!(
                    out,
                    ",col={},endColumn={}",
                    finding.column, finding.end_column
                )?;
            }
            writeln!(
                out,
                ",title={}::{}",
                finding.rule.code(),
                escape(&finding.message)
            )?;
        }
    }
    Ok(())
}
