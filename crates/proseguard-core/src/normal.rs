//! The alphabet of the rules.

/// Stands for an em dash. A real underscore becomes [`OTHER`].
const EM_DASH: u8 = b'_';
/// Stands for a blank line and for characters that no rule contains.
pub(crate) const OTHER: u8 = 0;

/// Text in the alphabet of the rules, with the source offset of each byte.
pub(crate) struct Normal {
    pub(crate) bytes: Vec<u8>,
    pub(crate) offsets: Vec<usize>,
}

/// Convert text to lower case and one kind of apostrophe, hyphen and space.
pub(crate) fn normalize(text: &str) -> Normal {
    let mut normal = Normal {
        bytes: Vec::with_capacity(text.len()),
        offsets: Vec::with_capacity(text.len()),
    };
    let mut newlines = 0;
    // The start of the white space before the current character, if any.
    let mut space = None;
    for (offset, c) in text.char_indices() {
        let byte = match c {
            c if c.is_whitespace() => {
                newlines += usize::from(c == '\n');
                space.get_or_insert(offset);
                continue;
            }
            'a'..='z' | '0'..='9' | ',' | '.' | '-' | '?' | '!' | ':' | '\'' => c as u8,
            'A'..='Z' => c.to_ascii_lowercase() as u8,
            '’' | 'ʼ' => b'\'',
            '\u{2010}' | '\u{2011}' => b'-',
            '—' => EM_DASH,
            // Invisible: soft hyphen, zero-width characters, byte order mark.
            '\u{AD}' | '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}' => continue,
            _ => OTHER,
        };
        // Read "a—b" as "a — b".
        if byte == EM_DASH || normal.bytes.last() == Some(&EM_DASH) {
            space.get_or_insert(offset);
        }
        if let Some(start) = space.take() {
            normal.bytes.push(if newlines > 1 { OTHER } else { b' ' });
            normal.offsets.push(start);
            newlines = 0;
        }
        normal.bytes.push(byte);
        normal.offsets.push(offset);
    }
    normal
}

/// Normalized bytes as readable text.
pub(crate) fn display(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| if b == EM_DASH { '—' } else { char::from(b) })
        .collect()
}
