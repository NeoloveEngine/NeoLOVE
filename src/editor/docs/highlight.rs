//! Lightweight highlighting for the offline manual's fenced examples.
use crate::editor::ui::{Rgba, Theme, readable_text_color};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Token {
    Plain,
    Keyword,
    String,
    Number,
    Comment,
}

impl Token {
    pub(super) fn color(self, theme: &Theme) -> Rgba {
        let dark = theme.panel_alt[..3].iter().map(|&v| v as u32).sum::<u32>() < 384;
        let preferred = match (self, dark) {
            (Self::Plain, _) => theme.text,
            (Self::Keyword, false) => [110, 45, 158, 255],
            (Self::Keyword, true) => [211, 162, 255, 255],
            (Self::String, false) => [22, 112, 67, 255],
            (Self::String, true) => [145, 224, 167, 255],
            (Self::Number, false) => [160, 74, 17, 255],
            (Self::Number, true) => [255, 190, 120, 255],
            (Self::Comment, _) => theme.text_dim,
        };
        readable_text_color(theme.panel_alt, preferred)
    }
}

pub(super) struct Highlighter<'a> {
    language: &'a str,
    block_end: Option<(&'static str, Token)>,
}

impl<'a> Highlighter<'a> {
    pub(super) fn new(language: &'a str) -> Self {
        Self {
            language: language.split_whitespace().next().unwrap_or(""),
            block_end: None,
        }
    }

    pub(super) fn line<'b>(&mut self, mut line: &'b str) -> Vec<(&'b str, Token)> {
        let mut tokens = Vec::new();
        let luau = matches!(self.language, "luau" | "lua");
        let python = matches!(self.language, "python" | "py");
        let rust = matches!(self.language, "rust" | "rs");
        let hash = matches!(
            self.language,
            "python" | "py" | "sh" | "bash" | "shell" | "toml" | "yaml" | "powershell"
        );
        let slash = matches!(
            self.language,
            "javascript"
                | "js"
                | "typescript"
                | "ts"
                | "rust"
                | "rs"
                | "c"
                | "cpp"
                | "csharp"
                | "cs"
                | "glsl"
                | "hlsl"
        );
        if self.language.is_empty() || matches!(self.language, "text" | "plain") {
            return vec![(line, Token::Plain)];
        }
        while !line.is_empty() {
            let first = line.chars().next().unwrap();
            let (len, kind) = if let Some((end, kind)) = self.block_end {
                self.delimited(line, 0, end, kind)
            } else if (luau && line.starts_with("--[[")) || (slash && line.starts_with("/*")) {
                let (start, end) = if luau { (4, "]]") } else { (2, "*/") };
                self.delimited(line, start, end, Token::Comment)
            } else if luau && line.starts_with("[[") {
                self.delimited(line, 2, "]]", Token::String)
            } else if python && line.starts_with("\"\"\"") {
                self.delimited(line, 3, "\"\"\"", Token::String)
            } else if python && line.starts_with("'''") {
                self.delimited(line, 3, "'''", Token::String)
            } else if (luau && line.starts_with("--"))
                || (hash && first == '#')
                || (slash && line.starts_with("//"))
            {
                (line.len(), Token::Comment)
            } else if rust
                && first == '\''
                && line[1..]
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_alphabetic() || ch == '_')
                && line[1..].chars().nth(1) != Some('\'')
            {
                // Rust lifetime labels are distinct from character literals.
                (
                    1 + prefix(&line[1..], |ch| ch.is_alphanumeric() || ch == '_'),
                    Token::Plain,
                )
            } else if matches!(first, '"' | '\'' | '`') {
                let mut escaped = false;
                let mut end = line.len();
                for (index, ch) in line.char_indices().skip(1) {
                    if ch == first && !escaped {
                        end = index + ch.len_utf8();
                        break;
                    }
                    escaped = ch == '\\' && !escaped;
                }
                (end, Token::String)
            } else if first.is_ascii_digit() {
                (
                    prefix(line, |ch| {
                        ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_')
                    }),
                    Token::Number,
                )
            } else if first.is_alphabetic() || first == '_' {
                let len = prefix(line, |ch| ch.is_alphanumeric() || ch == '_');
                let kind = if keyword(self.language, &line[..len]) {
                    Token::Keyword
                } else {
                    Token::Plain
                };
                (len, kind)
            } else {
                (first.len_utf8(), Token::Plain)
            };
            let (token, rest) = line.split_at(len);
            tokens.push((token, kind));
            line = rest;
        }
        tokens
    }

    fn delimited(
        &mut self,
        line: &str,
        start: usize,
        end: &'static str,
        kind: Token,
    ) -> (usize, Token) {
        if let Some(index) = line[start..].find(end) {
            self.block_end = None;
            (start + index + end.len(), kind)
        } else {
            self.block_end = Some((end, kind));
            (line.len(), kind)
        }
    }
}

fn prefix(line: &str, predicate: impl Fn(char) -> bool) -> usize {
    line.find(|ch| !predicate(ch)).unwrap_or(line.len())
}

fn keyword(language: &str, word: &str) -> bool {
    let words = match language {
        "lua" | "luau" => {
            "and break continue do else elseif end export false for function if in local nil not or repeat return then true type until while"
        }
        "python" | "py" => {
            "and as assert async await break class continue def del elif else except False finally for from global if import in is lambda None nonlocal not or pass raise return True try while with yield"
        }
        "javascript" | "js" | "typescript" | "ts" => {
            "as async await break case catch class const continue default delete do else export extends false finally for function if import in instanceof interface let new null private public return static super switch this throw true try type typeof undefined var void while yield"
        }
        "rust" | "rs" => {
            "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while"
        }
        "c" | "cpp" | "csharp" | "cs" | "glsl" | "hlsl" => {
            "auto bool break case char class const continue default do double else enum extern false float for if int long namespace new null nullptr private protected public return short signed static struct switch template this true typedef uint unsigned using var void while"
        }
        "json" | "toml" | "yaml" => "true false null",
        "sh" | "bash" | "shell" => {
            "case do done elif else esac export fi for function if in then until while"
        }
        _ => "",
    };
    words.split_whitespace().any(|keyword| keyword == word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_unicode_strings_and_multiline_comments() {
        let mut lexer = Highlighter::new("rust");
        let tokens = lexer.line("let x = \"é\"; /* comment");
        assert_eq!(tokens[0], ("let", Token::Keyword));
        assert!(tokens.contains(&("\"é\"", Token::String)));
        assert_eq!(
            lexer.line("continued */ 42").last(),
            Some(&("42", Token::Number))
        );
    }

    #[test]
    fn keeps_multiline_strings_and_rust_lifetimes_distinct() {
        let mut python = Highlighter::new("python");
        assert_eq!(python.line("\"\"\"first"), [("\"\"\"first", Token::String)]);
        assert_eq!(
            python.line("second\"\"\""),
            [("second\"\"\"", Token::String)]
        );
        let mut rust = Highlighter::new("rust");
        assert!(
            rust.line("let x: &'static str = \"a\";")
                .contains(&("'static", Token::Plain))
        );
        assert!(rust.line("let c = 'a';").contains(&("'a'", Token::String)));
    }
}
