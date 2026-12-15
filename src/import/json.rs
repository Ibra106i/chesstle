//! Minimal streaming JSON: walk one array without holding the document.
//!
//! A Chess.com month can hold a thousand games of PGN, and a player can have a
//! decade of months. `serde_json` wants the whole reply in memory, so the
//! monthly archive is read as a token stream: the reader finds the `games`
//! array by name, then hands back one element at a time. Each element is
//! parsed on its own and inserted immediately.
//!
//! Only what is needed is implemented — locating an array by key and slicing
//! its top-level elements — and the scanner is string-aware, so a brace inside
//! a PGN cannot end an element early.

use std::io::Read;

const CHUNK: usize = 8 * 1024;

/// Reads the elements of one JSON array out of a larger document.
pub struct ArrayReader<R: Read> {
    reader: R,
    buf: Vec<u8>,
    pos: usize,
    filled: usize,
    eof: bool,
    done: bool,
}

impl<R: Read> std::fmt::Debug for ArrayReader<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArrayReader")
            .field("at_end", &self.done)
            .finish_non_exhaustive()
    }
}

impl<R: Read> ArrayReader<R> {
    /// Read the top-level object, find `key`, and stop just inside its array.
    pub fn open(reader: R, key: &str) -> Result<Self, String> {
        let mut this = Self {
            reader,
            buf: Vec::new(),
            pos: 0,
            filled: 0,
            eof: false,
            done: false,
        };
        // Scan tokens until the named key is followed by `[`.
        loop {
            skip_whitespace(&mut this)?;
            match this.peek()? {
                None => return Err(format!("the reply has no `{key}` array")),
                Some(b'"') => {
                    let name = this.read_string()?;
                    skip_whitespace(&mut this)?;
                    if name == key {
                        if this.peek()? != Some(b':') {
                            return Err(format!("`{key}` is not followed by a value"));
                        }
                        this.bump();
                        skip_whitespace(&mut this)?;
                        if this.peek()? != Some(b'[') {
                            return Err(format!("`{key}` is not an array"));
                        }
                        this.bump();
                        return Ok(this);
                    }
                }
                Some(b':') | Some(b',') | Some(b'{') | Some(b'[') | Some(b'}') | Some(b']') => {
                    this.bump();
                }
                Some(_) => {
                    // A number, `true`, `false` or `null`: consume the scalar.
                    this.read_scalar()?;
                }
            }
        }
    }

    /// The next element as raw JSON text, or `None` at the end of the array.
    pub fn next_element(&mut self) -> Result<Option<String>, String> {
        if self.done {
            return Ok(None);
        }
        loop {
            skip_whitespace(self)?;
            match self.peek()? {
                None => return Err("the array ended without its closing bracket".into()),
                Some(b']') => {
                    self.bump();
                    self.done = true;
                    return Ok(None);
                }
                Some(b',') => {
                    self.bump();
                }
                _ => break,
            }
        }
        let first = self.peek()?.ok_or("the array ended mid-element")?;
        let mut out = Vec::new();
        match first {
            b'{' | b'[' => {
                let mut depth = 0usize;
                let mut in_string = false;
                let mut escaped = false;
                loop {
                    let Some(byte) = self.bump() else {
                        return Err("the reply ended mid-element".into());
                    };
                    out.push(byte);
                    if in_string {
                        if escaped {
                            escaped = false;
                        } else if byte == b'\\' {
                            escaped = true;
                        } else if byte == b'"' {
                            in_string = false;
                        }
                        continue;
                    }
                    match byte {
                        b'"' => in_string = true,
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' => {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {
                // A bare scalar element: read up to the separator.
                loop {
                    match self.peek()? {
                        None | Some(b',') | Some(b']') => break,
                        Some(byte) => {
                            self.bump();
                            out.push(byte);
                        }
                    }
                }
            }
        }
        String::from_utf8(out)
            .map(Some)
            .map_err(|e| format!("the reply is not UTF-8: {e}"))
    }

    // ---- byte plumbing --------------------------------------------------

    fn ensure(&mut self) -> Result<bool, String> {
        while self.pos >= self.filled {
            if self.eof {
                return Ok(false);
            }
            self.buf.resize(CHUNK, 0);
            let n = self
                .reader
                .read(&mut self.buf)
                .map_err(|e| format!("read failed: {e}"))?;
            if n == 0 {
                self.eof = true;
                return Ok(false);
            }
            self.filled = n;
            self.pos = 0;
        }
        Ok(true)
    }

    fn peek(&mut self) -> Result<Option<u8>, String> {
        if self.ensure()? {
            Ok(Some(self.buf[self.pos]))
        } else {
            Ok(None)
        }
    }

    fn bump(&mut self) -> Option<u8> {
        if self.ensure().ok()? {
            let byte = self.buf[self.pos];
            self.pos += 1;
            Some(byte)
        } else {
            None
        }
    }

    fn read_string(&mut self) -> Result<String, String> {
        // The opening quote is already in front of us.
        self.bump();
        let mut out = Vec::new();
        let mut escaped = false;
        loop {
            let Some(byte) = self.bump() else {
                return Err("a string was never closed".into());
            };
            if escaped {
                out.push(match byte {
                    b'n' => b'\n',
                    b't' => b'\t',
                    b'r' => b'\r',
                    b'b' => 8,
                    b'f' => 12,
                    other => other,
                });
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                break;
            } else {
                out.push(byte);
            }
        }
        String::from_utf8(out).map_err(|e| format!("a string is not UTF-8: {e}"))
    }

    fn read_scalar(&mut self) -> Result<(), String> {
        loop {
            match self.peek()? {
                None | Some(b',') | Some(b']') | Some(b'}') => return Ok(()),
                Some(_) => {
                    self.bump();
                }
            }
        }
    }
}

fn skip_whitespace<R: Read>(reader: &mut ArrayReader<R>) -> Result<(), String> {
    while let Some(byte) = reader.peek()? {
        if byte.is_ascii_whitespace() {
            reader.bump();
        } else {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::ArrayReader;

    fn elements(input: &str, key: &str) -> Vec<String> {
        let mut reader = ArrayReader::open(input.as_bytes(), key).unwrap();
        let mut out = Vec::new();
        while let Some(element) = reader.next_element().unwrap() {
            out.push(element);
        }
        out
    }

    #[test]
    fn elements_come_back_one_at_a_time() {
        let json = r#"{"games":[{"url":"a"},{"url":"b"},{"url":"c"}]}"#;
        assert_eq!(
            elements(json, "games"),
            vec![
                r#"{"url":"a"}"#,
                r#"{"url":"b"}"#,
                r#"{"url":"c"}"#
            ]
        );
    }

    #[test]
    fn an_empty_array_ends_immediately() {
        assert!(elements(r#"{"games":[]}"#, "games").is_empty());
        // And whitespace between the brackets is not an element.
        assert!(elements("{\"games\": [\n\n ]}", "games").is_empty());
    }

    #[test]
    fn nested_objects_and_arrays_stay_inside_their_element() {
        let json = r#"{"games":[{"a":{"b":[1,2,{"c":3}]},"d":true},{"e":[]}]}"#;
        let out = elements(json, "games");
        assert_eq!(out.len(), 2);
        assert!(out[0].contains(r#""c":3"#));
        assert!(out[1].starts_with("{\"e\":[]}"));
    }

    #[test]
    fn pgn_text_cannot_end_an_element_early() {
        // Braces, brackets and escaped quotes are all inside the PGN string.
        let pgn = "1. e4 {a comment with } and ] and \\\" quote}";
        let json = format!(
            r#"{{"games":[{{"pgn":"{}"}},{{"pgn":"next"}}]}}"#,
            pgn.replace('\\', "\\\\").replace('"', "\\\"")
        );
        let out = elements(&json, "games");
        assert_eq!(out.len(), 2, "the first game's PGN did not close it");
        assert!(out[0].contains("a comment"));
        assert!(out[1].contains("next"));
    }

    #[test]
    fn a_key_mentioned_inside_a_string_is_not_the_key() {
        // A header value says "games" before the real key appears.
        let json = r#"{"note":"see the games field","games":[{"url":"real"}]}"#;
        assert_eq!(elements(json, "games"), vec![r#"{"url":"real"}"#]);
    }

    #[test]
    fn a_missing_key_is_an_error() {
        let err = ArrayReader::open(r#"{"other":[]}"#.as_bytes(), "games").unwrap_err();
        assert!(err.contains("games"), "{err}");
        // A key whose value is not an array is also an error.
        assert!(ArrayReader::open(r#"{"games":{}}"#.as_bytes(), "games").is_err());
    }

    #[test]
    fn a_bare_scalar_element_is_read() {
        let json = r#"{"ids":[1,2,3]}"#;
        assert_eq!(elements(json, "ids"), vec!["1", "2", "3"]);
    }

    #[test]
    fn a_truncated_reply_is_reported_rather_than_silently_short() {
        // The one complete element is handed back, and the missing closing
        // bracket is then an error — never a silently short list.
        let mut reader = ArrayReader::open(r#"{"games":[{"url":"a"}"#.as_bytes(), "games").unwrap();
        assert_eq!(
            reader.next_element().unwrap().as_deref(),
            Some(r#"{"url":"a"}"#)
        );
        let err = reader.next_element().unwrap_err();
        assert!(err.contains("ended"), "{err}");

        // A reply cut off inside an element reports that too.
        let mut reader = ArrayReader::open(r#"{"games":[{"url":"a"#.as_bytes(), "games").unwrap();
        let err = reader.next_element().unwrap_err();
        assert!(err.contains("mid-element") || err.contains("ended"), "{err}");
    }
}
