//! Finds the strings in a script and what each is an argument of, in any of
//! the project languages. That is all the server needs to know that the text in
//! `ecs.loadScene("...")`, `game.Ecs.LoadScene("...")` or
//! `neo_api_ecs_module_load_scene(ecs, "...")` names a scene.
//!
//! This reads tokens, not a syntax tree, so it keeps working in a line that is
//! only half written.
use std::ops::Range;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Syntax {
    Luau,
    Python,
    JavaScript,
    CSharp,
    Rust,
    C,
    Toml,
}

impl Syntax {
    pub(super) fn of(path: &str) -> Option<Self> {
        if path == "neolove.toml" || path.ends_with("/neolove.toml") {
            return Some(Self::Toml);
        }
        Some(match path.rsplit_once('.')?.1 {
            "luau" | "lua" => Self::Luau,
            "py" => Self::Python,
            "js" | "ts" | "mjs" | "mts" | "cjs" | "cts" => Self::JavaScript,
            "cs" => Self::CSharp,
            "rs" => Self::Rust,
            "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" => Self::C,
            _ => return None,
        })
    }
}

#[derive(Debug)]
pub(super) struct Literal {
    /// Where the text between the quotes is.
    pub(super) range: Range<usize>,
    pub(super) closed: bool,
    /// Only a part of the final text: it is joined to something or has values
    /// put into it.
    pub(super) partial: bool,
    /// The call it is in, such as `["ecs", "loadscene"]`: in lower case and
    /// without underscores, so that it is the same in every language.
    pub(super) call: Vec<String>,
    pub(super) argument: usize,
    /// The name in `name = "..."` or `name: "..."`.
    pub(super) key: Option<String>,
}

#[derive(Default)]
struct Bracket {
    call: Vec<String>,
    argument: usize,
    /// Lists and tables in a call belong to its argument.
    counts: bool,
}

pub(super) fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

/// The index behind the last byte before `end` that isn't a space.
fn skip_spaces_back(bytes: &[u8], mut end: usize) -> usize {
    while end > 0 && matches!(bytes[end - 1], b' ' | b'\t') {
        end -= 1;
    }
    end
}

pub(super) fn normalized(name: &str) -> String {
    name.chars().filter(|c| *c != '_').flat_map(char::to_lowercase).collect()
}

/// From behind a closing bracket to in front of its opening one.
fn skip_brackets_back(bytes: &[u8], mut end: usize, open: u8, close: u8) -> usize {
    let start = end;
    let mut depth = 0;
    while end > 0 {
        end -= 1;
        if bytes[end] == close {
            depth += 1;
        } else if bytes[end] == open {
            depth -= 1;
            if depth == 0 {
                return end;
            }
        }
    }
    start
}

/// The names of what is called in front of `end`: `a`, `b` and `c` in
/// `a.b()?.c::<T>`.
fn call_before(text: &str, end: usize) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut end = skip_spaces_back(bytes, end);
    if end > 0 && bytes[end - 1] == b'>' {
        end = skip_brackets_back(bytes, end, b'<', b'>');
        if bytes[..end].ends_with(b"::") {
            end -= 2;
        }
    }
    let mut names = Vec::new();
    loop {
        let mut start = end;
        while start > 0 && is_word(bytes[start - 1]) {
            start -= 1;
        }
        if start == end {
            break;
        }
        names.push(normalized(&text[start..end]));
        end = start;
        if bytes[..end].ends_with(b"->") || bytes[..end].ends_with(b"::") {
            end -= 2;
        } else if end > 0 && matches!(bytes[end - 1], b'.' | b':') {
            end -= 1;
        } else {
            break;
        }
        // A call may go on in the next line.
        while end > 0 && (bytes[end - 1].is_ascii_whitespace() || matches!(bytes[end - 1], b'?' | b'!')) {
            end -= 1;
        }
        if end > 0 && bytes[end - 1] == b')' {
            end = skip_brackets_back(bytes, end, b'(', b')');
        }
    }
    names.reverse();
    names
}

/// The name in front of `end` in `name = ` or `"name": `.
fn key_before(text: &str, end: usize) -> Option<String> {
    let bytes = text.as_bytes();
    let end = skip_spaces_back(bytes, end);
    let separator = end.checked_sub(1)?;
    if !matches!(bytes[separator], b'=' | b':')
        || (separator > 0 && matches!(bytes[separator - 1], b'=' | b'!' | b'~' | b'<' | b'>' | b':'))
    {
        return None;
    }
    let end = skip_spaces_back(bytes, separator);
    let end = if end > 0 && matches!(bytes[end - 1], b'"' | b'\'' | b']') { end - 1 } else { end };
    let end = if end > 0 && matches!(bytes[end - 1], b'"' | b'\'') { end - 1 } else { end };
    let mut start = end;
    while start > 0 && is_word(bytes[start - 1]) {
        start -= 1;
    }
    (start < end).then(|| normalized(&text[start..end]))
}

/// Whether the text around a string is joined to it.
fn is_joined(bytes: &[u8], open: usize, close: usize) -> bool {
    let before = bytes[..open].trim_ascii_end();
    let after = bytes[close.min(bytes.len())..].trim_ascii_start();
    before.ends_with(b"..")
        || before.ends_with(b"+")
        || [b"..".as_slice(), b"+", b"% ", b".format("].iter().any(|with| after.starts_with(with))
}

struct Scanner<'a> {
    text: &'a str,
    bytes: &'a [u8],
    syntax: Syntax,
    at: usize,
    brackets: Vec<Bracket>,
    literals: Vec<Literal>,
    comments: Vec<Range<usize>>,
}

pub(super) fn scan(text: &str, syntax: Syntax) -> Vec<Literal> {
    scan_all(text, syntax).0
}

/// The strings, and where the comments are.
pub(super) fn scan_all(text: &str, syntax: Syntax) -> (Vec<Literal>, Vec<Range<usize>>) {
    let mut scanner = Scanner {
        text,
        bytes: text.as_bytes(),
        syntax,
        at: 0,
        brackets: Vec::new(),
        literals: Vec::new(),
        comments: Vec::new(),
    };
    scanner.run();
    (scanner.literals, scanner.comments)
}

impl Scanner<'_> {
    fn sees(&self, what: &str) -> bool {
        self.bytes[self.at..].starts_with(what.as_bytes())
    }

    /// The index of `what` at or behind `from`, or the end of the text.
    fn find(&self, from: usize, what: &str) -> Option<usize> {
        let rest = self.bytes.get(from..)?;
        rest.windows(what.len())
            .position(|window| window == what.as_bytes())
            .map(|index| from + index)
    }

    fn skip_past(&mut self, from: usize, what: &str) {
        self.at = self.find(from, what).map_or(self.bytes.len(), |index| index + what.len());
    }

    fn run(&mut self) {
        while let Some(&byte) = self.bytes.get(self.at) {
            let start = self.at;
            if self.comment() {
                self.comments.push(start..self.at);
                continue;
            }
            match byte {
                b'"' | b'\'' | b'`' => self.quoted(byte),
                b'[' if self.syntax == Syntax::Luau && self.long_bracket(self.at).is_some() => {
                    let (level, content) = self.long_bracket(self.at).unwrap_or_default();
                    let end = format!("]{}]", "=".repeat(level));
                    let close = self.find(content, &end);
                    let open = self.at;
                    let range = content..close.unwrap_or(self.bytes.len());
                    self.at = range.end + close.map_or(0, |_| end.len());
                    self.add(open, range, close.is_some(), false);
                }
                b'(' => {
                    self.brackets.push(Bracket {
                        call: call_before(self.text, self.at),
                        argument: 0,
                        counts: true,
                    });
                    self.at += 1;
                }
                b'[' | b'{' => {
                    let (call, argument) = self
                        .brackets
                        .last()
                        .map(|outer| (outer.call.clone(), outer.argument))
                        .unwrap_or_default();
                    self.brackets.push(Bracket { call, argument, counts: false });
                    self.at += 1;
                }
                b')' | b']' | b'}' => {
                    self.brackets.pop();
                    self.at += 1;
                }
                b',' => {
                    if let Some(bracket) = self.brackets.last_mut().filter(|bracket| bracket.counts) {
                        bracket.argument += 1;
                    }
                    self.at += 1;
                }
                _ => self.at += 1,
            }
        }
    }

    fn long_bracket(&self, at: usize) -> Option<(usize, usize)> {
        let rest = self.bytes.get(at + 1..)?;
        let level = rest.iter().take_while(|byte| **byte == b'=').count();
        (rest.get(level) == Some(&b'[')).then_some((level, at + level + 2))
    }

    fn comment(&mut self) -> bool {
        let (line, block) = match self.syntax {
            Syntax::Luau => ("--", None),
            Syntax::Python | Syntax::Toml => ("#", None),
            _ => ("//", Some(("/*", "*/"))),
        };
        if self.sees(line) {
            if self.syntax == Syntax::Luau && self.bytes.get(self.at + 2) == Some(&b'[')
                && let Some((level, content)) = self.long_bracket(self.at + 2)
            {
                self.skip_past(content, &format!("]{}]", "=".repeat(level)));
            } else {
                self.at = self.find(self.at, "\n").unwrap_or(self.bytes.len());
            }
            return true;
        }
        if let Some((open, close)) = block
            && self.sees(open)
        {
            self.skip_past(self.at + 2, close);
            return true;
        }
        false
    }

    fn quoted(&mut self, quote: u8) {
        let open = self.at;
        let single_is_letter = matches!(self.syntax, Syntax::Rust | Syntax::C | Syntax::CSharp);
        if quote == b'\'' && single_is_letter {
            // A letter, or in Rust a lifetime, which has no second quote.
            let letter = if self.bytes.get(open + 1) == Some(&b'\\') {
                self.find(open + 3, "'")
            } else {
                let length = self.text[open + 1..].chars().next().map_or(0, char::len_utf8);
                Some(open + 1 + length).filter(|end| self.bytes.get(*end) == Some(&b'\''))
            };
            self.at = letter.unwrap_or(open) + 1;
            return;
        }
        if quote == b'`' && !matches!(self.syntax, Syntax::Luau | Syntax::JavaScript) {
            self.at += 1;
            return;
        }
        // What stands directly in front of the quote, such as `f` or `$@`.
        let prefix = &self.bytes[..open];
        let hashes = prefix.iter().rev().take_while(|byte| **byte == b'#').count();
        let raw_rust = self.syntax == Syntax::Rust && prefix[..open - hashes].ends_with(b"r");
        let letters = prefix.iter().rev().take_while(|byte| is_word(**byte)).count();
        let python = if self.syntax == Syntax::Python && letters <= 2 {
            self.text[open - letters..open].to_ascii_lowercase()
        } else {
            String::new()
        };
        let marks: &[u8] = &prefix[prefix.len().saturating_sub(2)..];
        let sharp = self.syntax == Syntax::CSharp;
        let (inserts, verbatim) = (
            sharp && (marks.ends_with(b"$") || marks == b"$@"),
            sharp && (marks.ends_with(b"@") || marks == b"@$"),
        );

        let triple = matches!(self.syntax, Syntax::Python | Syntax::CSharp | Syntax::Toml)
            && self.bytes[open..].starts_with(&[quote; 3]);
        let content = open + if triple { 3 } else { 1 };
        let raw_end = if raw_rust {
            Some(format!("\"{}", "#".repeat(hashes)))
        } else if triple {
            Some((quote as char).to_string().repeat(3))
        } else {
            None
        };
        let (end, closed) = if let Some(raw_end) = &raw_end {
            let close = self.find(content, raw_end);
            self.at = close.map_or(self.bytes.len(), |close| close + raw_end.len());
            (close.unwrap_or(self.bytes.len()), close.is_some())
        } else {
            let mut end = content;
            loop {
                match self.bytes.get(end) {
                    Some(b'\\') if !verbatim => end += 2,
                    Some(byte) if *byte == quote => {
                        if verbatim && self.bytes.get(end + 1) == Some(&quote) {
                            end += 2;
                            continue;
                        }
                        break;
                    }
                    Some(b'\n') if quote != b'`' && !verbatim => break,
                    Some(_) => end += 1,
                    None => break,
                }
            }
            let end = end.min(self.bytes.len());
            let closed = self.bytes.get(end) == Some(&quote);
            self.at = end + usize::from(closed);
            (end, closed)
        };
        let content = &self.bytes[content..end];
        let has_values = match self.syntax {
            Syntax::Luau => quote == b'`' && content.contains(&b'{'),
            Syntax::JavaScript => quote == b'`' && content.windows(2).any(|two| two == b"${"),
            Syntax::Python => python.contains('f') && content.contains(&b'{'),
            Syntax::CSharp => inserts && content.contains(&b'{'),
            _ => false,
        };
        self.add(open, end - content.len()..end, closed, has_values);
    }

    fn add(&mut self, open: usize, range: Range<usize>, closed: bool, has_values: bool) {
        let (mut call, mut argument) = self
            .brackets
            .last()
            .map(|bracket| (bracket.call.clone(), bracket.argument))
            .unwrap_or_default();
        // Luau can leave out the brackets around a single string.
        if self.syntax == Syntax::Luau {
            let word = skip_spaces_back(self.bytes, open);
            let names = call_before(self.text, word);
            let keyword = names.last().is_none_or(|name| {
                ["and", "or", "not", "return", "in", "then", "else", "elseif", "if", "while", "until", "do", "end"]
                    .contains(&name.as_str())
            });
            if !keyword {
                (call, argument) = (names, 0);
            }
        }
        self.literals.push(Literal {
            partial: has_values || is_joined(self.bytes, open, self.at),
            range,
            closed,
            call,
            argument,
            key: key_before(self.text, open),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text|call.names|argument|key|partial` of every string.
    fn found(source: &str, syntax: Syntax) -> Vec<String> {
        scan(source, syntax)
            .iter()
            .map(|literal| {
                format!(
                    "{}|{}|{}|{}{}",
                    &source[literal.range.clone()],
                    literal.call.join("."),
                    literal.argument,
                    literal.key.as_deref().unwrap_or(""),
                    if literal.partial { "|partial" } else { "" }
                )
            })
            .collect()
    }

    #[test]
    fn strings_are_found_with_their_call_in_every_language() {
        for (syntax, source, expected) in [
            (Syntax::Luau, "ecs.loadScene(\"a\")", "a|ecs.loadscene|0|"),
            (Syntax::Luau, "require './x'", "./x|require|0|"),
            (Syntax::Luau, "return 'x'", "x||0|"),
            (Syntax::Luau, "f(1, [==[ ]] ]==])", " ]] |f|1|"),
            (Syntax::Luau, "e:HasTag(`a{b}`)", "a{b}|e.hastag|0||partial"),
            (Syntax::Luau, "load(\"a\" .. b)", "a|load|0||partial"),
            (Syntax::Luau, "load(b .. \"a\")", "a|load|0||partial"),
            (Syntax::Luau, "f({ image = \"a\" })", "a|f|0|image"),
            (Syntax::Luau, "if x == \"a\" then end", "a||0|"),
            (Syntax::Python, "prefabs.register('n', r\"a\")", "n|prefabs.register|0|;a|prefabs.register|1|"),
            (Syntax::Python, "f(f'{x}.png')", "{x}.png|f|0||partial"),
            (Syntax::Python, "f(\"\"\"a \"b\" c\"\"\")", "a \"b\" c|f|0|"),
            (Syntax::Python, "f(\"{}\".format(x))", "{}|f|0||partial"),
            (Syntax::JavaScript, "assets\n  .loadImage(`a`)", "a|assets.loadimage|0|"),
            (Syntax::JavaScript, "f({ \"image\": 'a' })", "image|f|0|;a|f|0|image"),
            (Syntax::JavaScript, "f(`${x}`)", "${x}|f|0||partial"),
            (Syntax::CSharp, "game.Assets.LoadImage(@\"a\\\")", "a\\|game.assets.loadimage|0|"),
            (Syntax::CSharp, "var c = '\"'; F<int>($\"{c}\")", "{c}|f|0||partial"),
            (Syntax::Rust, "fn f<'a>(x: &'a str) { ecs()?.load_scene(r#\"a\"b\"#) }", "a\"b|ecs.loadscene|0|"),
            (Syntax::Rust, "x.get::<Vec<u8>>(\"a\")", "a|x.get|0|"),
            (Syntax::Rust, "f(\"a\".to_string())", "a|f|0|"),
            (Syntax::C, "neo_x(neo_y(), \"a\")", "a|neox|1|"),
            (Syntax::C, "neo::api::ecs().load_scene(\"a\")", "a|neo.api.ecs.loadscene|0|"),
            (Syntax::Toml, "start_scene = \"a\" # \"b\"", "a||0|startscene"),
            (Syntax::Luau, "bind(\"a\", { \"b\", \"c\" })", "a|bind|0|;b|bind|1|;c|bind|1|"),
        ] {
            assert_eq!(found(source, syntax).join(";"), expected, "{source}");
        }
    }

    #[test]
    fn comments_and_unfinished_text_do_no_harm() {
        assert!(found("-- it's \"a\"\n--[[ \"b\"\n\"c\" ]]", Syntax::Luau).is_empty());
        assert!(found("/* \" */ // \"", Syntax::C).is_empty());
        assert_eq!(found("f(\"a\ng(\"b\")", Syntax::JavaScript).len(), 2);
        // Every beginning of a script is something that the person has typed.
        for (syntax, source) in [
            (Syntax::Luau, "f(`ü{x}`, [==[ä]==], \"\\\"\") --[=[ ö ]=] 'x\\"),
            (Syntax::Rust, "r##\"ü\"## 'ä' '\\n' b\"\\\"\" &'a x::<ö>(\"y\\"),
            (Syntax::CSharp, "$@\"ü\"\"\" @\"\\\" '\\'' \"\"\"ä\"\"\" /* ö */ \"x\\"),
            (Syntax::Python, "f\"\"\"ü\"\"\" rb'ä\\'' # ö\n\"x\\"),
        ] {
            for (end, _) in source.char_indices().chain([(source.len(), ' ')]) {
                for literal in scan(&source[..end], syntax) {
                    assert!(source.get(literal.range).is_some());
                }
            }
        }
    }
}
