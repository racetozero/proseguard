//! Get the prose out of a document, and remember where it came from.

use std::ops::Range;
use std::path::Path;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// Stands for inline code. No phrase contains it, so no phrase crosses it.
const CODE: &str = "\u{FFFC}";
/// Git ignores this line and all text after it in a commit message.
const SCISSORS: &str = "# ------------------------ >8 ------------------------";

/// How to read a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Markdown or MDX. Code, URLs and front matter are not prose.
    Markdown,
    /// HTML. Tags, comments, scripts, styles and code are not prose.
    Html,
    /// All text is prose.
    Plain,
    /// Plain text without the comment lines that Git adds.
    CommitMessage,
}

impl Format {
    /// Choose a format from a file name. Unknown files are plain text.
    pub fn from_path(path: &Path) -> Self {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if matches!(&*name, "COMMIT_EDITMSG" | "MERGE_MSG" | "TAG_EDITMSG") {
            return Self::CommitMessage;
        }
        let extension = path.extension().unwrap_or_default().to_string_lossy();
        match extension.to_ascii_lowercase().as_str() {
            "md" | "markdown" | "mdx" => Self::Markdown,
            "html" | "htm" => Self::Html,
            _ => Self::Plain,
        }
    }
}

struct Segment {
    prose: usize,
    source: Range<usize>,
    /// The prose is a copy of the source. This is false for an entity such as
    /// "&rsquo;" and for the mark that replaces inline code.
    copied: bool,
}

/// The prose of a document. Blank lines separate blocks.
pub(crate) struct Prose<'a> {
    pub(crate) source: &'a str,
    pub(crate) text: String,
    segments: Vec<Segment>,
    /// The parts of the source that are code.
    code: Vec<Range<usize>>,
    /// The start of each line of the source.
    lines: Vec<usize>,
}

impl<'a> Prose<'a> {
    pub(crate) fn extract(source: &'a str, format: Format) -> Self {
        let breaks = source.match_indices('\n').map(|(at, _)| at + 1);
        let mut prose = Self {
            source,
            text: String::with_capacity(source.len()),
            segments: Vec::new(),
            code: Vec::new(),
            lines: std::iter::once(0).chain(breaks).collect(),
        };
        match format {
            Format::Plain => prose.push(source, 0..source.len()),
            Format::CommitMessage => prose.push_commit_message(),
            Format::Html => prose.push_html(0..source.len()),
            Format::Markdown => prose.push_markdown(),
        }
        prose
    }

    /// The source bytes for a range of the prose.
    pub(crate) fn source_range(&self, range: Range<usize>) -> Range<usize> {
        let segment = |at: usize| {
            let next = self.segments.partition_point(|s| s.prose <= at);
            &self.segments[next - 1]
        };
        let (first, last) = (segment(range.start), segment(range.end - 1));
        let start = if first.copied {
            first.source.start + (range.start - first.prose)
        } else {
            first.source.start
        };
        let end = if last.copied {
            last.source.start + (range.end - last.prose)
        } else {
            last.source.end
        };
        start..end
    }

    /// The line and column of a byte in the source, from 1.
    pub(crate) fn position(&self, at: usize) -> (usize, usize) {
        let line = self.lines.partition_point(|&start| start <= at);
        let column = self.source[self.lines[line - 1]..at].chars().count() + 1;
        (line, column)
    }

    pub(crate) fn is_code(&self, at: usize) -> bool {
        self.code.iter().any(|range| range.contains(&at))
    }

    /// Add text that comes from a range of the source.
    fn push(&mut self, text: &str, range: Range<usize>) {
        if !text.is_empty() {
            self.segments.push(Segment {
                prose: self.text.len(),
                copied: self.source[range.clone()] == *text,
                source: range,
            });
            self.text.push_str(text);
        }
    }

    fn end_block(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with("\n\n") {
            self.text.push_str("\n\n");
        }
    }

    fn push_commit_message(&mut self) {
        let mut start = 0;
        for line in self.source.split_inclusive('\n') {
            if line.starts_with(SCISSORS) {
                break;
            }
            if !line.starts_with('#') {
                self.push(line, start..start + line.len());
            }
            start += line.len();
        }
    }

    fn push_markdown(&mut self) {
        let source = self.source;
        // The parser accepts this block anywhere, but only the first one in a
        // file is front matter.
        let metadata = Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
            | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS;
        let front = if source.starts_with("---") || source.starts_with("+++") {
            let first = Parser::new_ext(source, metadata).into_offset_iter().next();
            match first {
                Some((Event::Start(Tag::MetadataBlock(_)), range)) => range.end,
                _ => 0,
            }
        } else {
            0
        };

        let options = Options::ENABLE_TABLES
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_GFM;
        // Everything before this position is done.
        let mut done = 0;
        // The end of the block that contains the inline events.
        let mut block_end = 0;
        for (event, range) in Parser::new_ext(&source[front..], options).into_offset_iter() {
            let range = front + range.start..front + range.end;
            if range.start < done {
                continue;
            }
            match event {
                Event::Start(Tag::CodeBlock(_)) => {
                    self.end_block();
                    done = range.end;
                    self.code.push(range);
                }
                Event::Start(Tag::HtmlBlock) => {
                    self.end_block();
                    done = range.end;
                    self.push_html(range);
                    self.end_block();
                }
                Event::InlineHtml(tag) => {
                    let tag = tag.to_ascii_lowercase();
                    let rest = source.get(range.end..block_end).unwrap_or_default();
                    if tag.starts_with("<br") {
                        self.push("\n", range);
                    } else if tag.starts_with("<code")
                        && let Some(length) = rest.to_ascii_lowercase().find("</code")
                    {
                        done = range.end + length;
                        self.push(CODE, range.start..done);
                        self.code.push(range.start..done);
                    }
                }
                Event::Text(text) => self.push(&text, range),
                Event::Code(_) => {
                    self.push(CODE, range.clone());
                    self.code.push(range);
                }
                Event::SoftBreak | Event::HardBreak => self.push("\n", range),
                Event::Start(
                    Tag::Emphasis
                    | Tag::Strong
                    | Tag::Strikethrough
                    | Tag::Link { .. }
                    | Tag::Image { .. },
                )
                | Event::End(
                    TagEnd::Emphasis
                    | TagEnd::Strong
                    | TagEnd::Strikethrough
                    | TagEnd::Link
                    | TagEnd::Image,
                ) => {}
                Event::Start(_) => {
                    self.end_block();
                    block_end = range.end;
                }
                Event::End(_) | Event::Rule => self.end_block(),
                _ => {}
            }
        }
    }

    fn push_html(&mut self, range: Range<usize>) {
        let mut at = range.start;
        while at < range.end {
            at = self.push_html_token(at..range.end);
        }
    }

    /// Read one tag, element without prose, entity or run of text. Return the
    /// position after it.
    fn push_html_token(&mut self, range: Range<usize>) -> usize {
        let Range { start, end } = range;
        let rest = &self.source[start..end];
        if rest.starts_with("<!--") {
            return rest.find("-->").map_or(end, |offset| start + offset + 3);
        }
        let name = rest.strip_prefix('<').map(|tag| {
            let tag = tag.strip_prefix('/').unwrap_or(tag);
            let length = tag.bytes().take_while(u8::is_ascii_alphanumeric).count();
            tag[..length].to_ascii_lowercase()
        });
        match name.as_deref() {
            Some(name @ ("script" | "style" | "pre" | "code" | "svg"))
                if !rest.starts_with("</") =>
            {
                let is_close = |tag: &str| {
                    let tag = tag.as_bytes();
                    tag.len() > name.len()
                        && tag[..name.len()].eq_ignore_ascii_case(name.as_bytes())
                };
                let next = rest
                    .match_indices("</")
                    .find(|(offset, _)| is_close(&rest[offset + 2..]))
                    .and_then(|(offset, _)| Some(start + offset + rest[offset..].find('>')? + 1))
                    .unwrap_or(end);
                if name == "code" {
                    self.push(CODE, start..next);
                } else {
                    self.end_block();
                }
                self.code.push(start..next);
                next
            }
            Some(name) if !name.is_empty() || rest.starts_with("<!") => {
                let mut quote = None;
                let close = rest.bytes().position(|byte| {
                    match quote {
                        Some(open) if open == byte => quote = None,
                        None if matches!(byte, b'"' | b'\'') => quote = Some(byte),
                        _ => {}
                    }
                    quote.is_none() && byte == b'>'
                });
                let next = close.map_or(end, |offset| start + offset + 1);
                match name {
                    "br" => self.push("\n", start..next),
                    "a" | "abbr" | "b" | "code" | "del" | "em" | "i" | "img" | "ins" | "kbd"
                    | "mark" | "s" | "small" | "span" | "strong" | "sub" | "sup" | "u" => {}
                    _ => self.end_block(),
                }
                next
            }
            _ => {
                if let Some((length, c)) = entity(rest) {
                    self.push(c.encode_utf8(&mut [0; 4]), start..start + length);
                    return start + length;
                }
                let first = rest.chars().next().map_or(1, char::len_utf8);
                let length = rest[first..]
                    .find(['<', '&'])
                    .map_or(rest.len(), |n| n + first);
                self.push(&rest[..length], start..start + length);
                start + length
            }
        }
    }
}

/// The length and the character of an HTML entity at the start of `text`. This
/// knows the names of the characters that phrases contain, and all numbers.
fn entity(text: &str) -> Option<(usize, char)> {
    let name = text.strip_prefix('&')?;
    let name = &name[..name.bytes().take(9).position(|byte| byte == b';')?];
    let c = match name {
        "rsquo" => '’',
        "apos" => '\'',
        "mdash" => '—',
        "nbsp" => '\u{A0}',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            char::from_u32(code.ok()?)?
        }
    };
    Some((name.len() + 2, c))
}
