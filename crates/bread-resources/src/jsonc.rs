//! JSONC-tolerant document parsing — the format Bedrock vanilla packs use.
//!
//! Rules:
//! - `//` line comments and `/* ... */` block comments are removed.
//! - Comment delimiters inside string literals are preserved byte-for-byte.
//! - A leading UTF-8 BOM (U+FEFF) is stripped.
//! - Block comments do not nest (same as C); `/* /* */` ends at the first `*/`.
//! - Replaced comment bytes are emitted as spaces (newlines preserved) so line
//!   numbers in later parse errors stay meaningful.

use crate::error::ResourceError;

/// Remove comments from a JSONC document. `path_hint` names the source for errors.
pub fn strip_json_comments(src: &str, path_hint: &str) -> Result<String, ResourceError> {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    let mut in_string = false;

    while let Some(c) = chars.next() {
        match c {
            '"' if !in_string => {
                in_string = true;
                out.push(c);
            }
            '"' => {
                in_string = false;
                out.push(c);
            }
            '\\' if in_string => {
                out.push(c);
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            '/' if !in_string => match chars.peek() {
                Some('/') => {
                    chars.next();
                    for ch in chars.by_ref() {
                        if ch == '\n' {
                            out.push('\n');
                            break;
                        }
                        out.push(' ');
                    }
                }
                Some('*') => {
                    chars.next();
                    out.push(' ');
                    out.push(' ');
                    let mut closed = false;
                    let mut prev = '\0';
                    for ch in chars.by_ref() {
                        if prev == '*' && ch == '/' {
                            out.push(' ');
                            closed = true;
                            break;
                        }
                        if ch == '\n' {
                            out.push('\n');
                        } else {
                            out.push(' ');
                        }
                        prev = ch;
                    }
                    if !closed {
                        return Err(ResourceError::UnterminatedComment {
                            path: path_hint.into(),
                        });
                    }
                }
                _ => out.push(c),
            },
            _ if in_string => out.push(c),
            '\u{feff}' => {} // BOM anywhere: drop it
            _ => out.push(c),
        }
    }

    Ok(out)
}

/// Parse a JSONC document into a `serde_json::Value`.
/// `preserve_order` is enabled workspace-wide so object key order is stable.
pub fn parse_jsonc(src: &str, path_hint: &str) -> Result<serde_json::Value, ResourceError> {
    let stripped = strip_json_comments(src, path_hint)?;
    serde_json::from_str(&stripped)
        .map_err(|e| ResourceError::at(std::path::Path::new(path_hint), e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_comment_is_removed() {
        let v = parse_jsonc("{\n  // hello\n  \"a\": 1\n}", "t.json").unwrap();
        assert_eq!(v["a"], 1);
    }

    #[test]
    fn block_comment_is_removed() {
        let v = parse_jsonc("{ /* multi\nline */ \"a\": 2 }", "t.json").unwrap();
        assert_eq!(v["a"], 2);
    }

    #[test]
    fn url_inside_string_is_preserved() {
        let v = parse_jsonc(r#"{"url": "https://example.com/x"}"#, "t.json").unwrap();
        assert_eq!(v["url"], "https://example.com/x");
    }

    #[test]
    fn comment_marker_inside_string_is_preserved() {
        let v = parse_jsonc(r#"{"a": "x // y /* z"}"#, "t.json").unwrap();
        assert_eq!(v["a"], "x // y /* z");
    }

    #[test]
    fn escaped_quote_before_comment_marker() {
        let v = parse_jsonc(r#"{"a": "quote: \"", "b": 3} // trailing"#, "t.json").unwrap();
        assert_eq!(v["b"], 3);
    }

    #[test]
    fn block_comments_do_not_nest() {
        // Same rule as C: the first `*/` closes the comment.
        let v = parse_jsonc("{\"a\": /* outer /* inner */ 4}", "t.json").unwrap();
        assert_eq!(v["a"], 4);
    }

    #[test]
    fn unterminated_block_comment_is_an_error() {
        let err = parse_jsonc("{ \"a\": 1 /* never ends", "bad.json").unwrap_err();
        assert!(matches!(err, ResourceError::UnterminatedComment { .. }));
    }

    #[test]
    fn bom_is_stripped() {
        let v = parse_jsonc("\u{feff}{\"a\": 5}", "t.json").unwrap();
        assert_eq!(v["a"], 5);
    }

    #[test]
    fn vanilla_style_leading_comment_line() {
        // terrain_texture.json in the samples begins with exactly this shape.
        let src = "// Do not copy this file directly into your resource pack as a starter; instead, use this file as a reference or to copy specific JSON snippets.\n{\"resource_pack_name\": \"vanilla\", \"texture_name\": \"atlas.terrain\"}";
        let v = parse_jsonc(src, "terrain_texture.json").unwrap();
        assert_eq!(v["texture_name"], "atlas.terrain");
    }
}
