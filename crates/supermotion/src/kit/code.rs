use std::sync::OnceLock;

use serde_json::{Value, json};
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

use super::Kit;

const NAME: &str = "code-tokenize";
const MAX_LINES: usize = 500;
const TAB_WIDTH: usize = 4;
const PLAIN: &str = "plain";

const KINDS: &[(&str, &str)] = &[
    ("comment", "comment"),
    ("string", "string"),
    ("constant.numeric", "number"),
    ("constant", "constant"),
    ("support.constant", "constant"),
    ("keyword.operator", "punctuation"),
    ("keyword", "keyword"),
    ("storage", "keyword"),
    ("entity.name.type", "type"),
    ("support.type", "type"),
    ("entity.name.class", "type"),
    ("support.class", "type"),
    ("entity.name.function", "function"),
    ("support.function", "function"),
    ("punctuation", "punctuation"),
];

const WIDE_RANGES: &[(u32, u32)] = &[
    (0x1100, 0x115f),
    (0x231a, 0x231b),
    (0x23e9, 0x23ec),
    (0x23f0, 0x23f0),
    (0x23f3, 0x23f3),
    (0x25fd, 0x25fe),
    (0x2614, 0x2615),
    (0x2648, 0x2653),
    (0x267f, 0x267f),
    (0x2693, 0x2693),
    (0x26a1, 0x26a1),
    (0x26aa, 0x26ab),
    (0x26bd, 0x26be),
    (0x26c4, 0x26c5),
    (0x26ce, 0x26ce),
    (0x26d4, 0x26d4),
    (0x26ea, 0x26ea),
    (0x26f2, 0x26f3),
    (0x26f5, 0x26f5),
    (0x26fa, 0x26fa),
    (0x26fd, 0x26fd),
    (0x2705, 0x2705),
    (0x270a, 0x270b),
    (0x2728, 0x2728),
    (0x274c, 0x274c),
    (0x274e, 0x274e),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2795, 0x2797),
    (0x27b0, 0x27b0),
    (0x27bf, 0x27bf),
    (0x2b1b, 0x2b1c),
    (0x2b50, 0x2b50),
    (0x2b55, 0x2b55),
    (0x2e80, 0x303e),
    (0x3041, 0x33ff),
    (0x3400, 0x4dbf),
    (0x4e00, 0x9fff),
    (0xa000, 0xa4cf),
    (0xac00, 0xd7a3),
    (0xf900, 0xfaff),
    (0xfe10, 0xfe19),
    (0xfe30, 0xfe6f),
    (0xff00, 0xff60),
    (0xffe0, 0xffe6),
    (0x1f300, 0x1f64f),
    (0x1f680, 0x1f6ff),
    (0x1f7e0, 0x1f7eb),
    (0x1f90c, 0x1f9ff),
    (0x1fa70, 0x1faff),
    (0x20000, 0x3fffd),
];

pub(super) fn run(name: &str, args: &Value, _kit: &Kit) -> Option<Result<Value, String>> {
    (name == NAME).then(|| tokenize(args))
}

fn syntaxes() -> &'static SyntaxSet {
    static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();
    SYNTAXES.get_or_init(two_face::syntax::extra_newlines)
}

fn extension(lang: &str) -> Option<&'static str> {
    Some(match lang {
        "ts" => "ts",
        "tsx" => "tsx",
        "js" => "js",
        "rust" => "rs",
        "python" => "py",
        "go" => "go",
        "json" => "json",
        "css" => "css",
        "html" => "html",
        "sql" => "sql",
        "bash" => "sh",
        "java" => "java",
        "c" => "c",
        "swift" => "swift",
        "kotlin" => "kt",
        "yaml" => "yaml",
        "toml" => "toml",
        "diff" => "diff",
        _ => return None,
    })
}

fn tokenize(args: &Value) -> Result<Value, String> {
    let source = args["source"].as_str().ok_or("code-tokenize needs a `source`")?;
    let lang = args["lang"].as_str().ok_or("code-tokenize needs a `lang`")?;
    let count = source.lines().count();
    if count > MAX_LINES {
        return Err(format!("code-tokenize: the listing has {count} lines, more than the {MAX_LINES}-line limit"));
    }
    let set = syntaxes();
    let syntax = match extension(lang) {
        Some(extension) => set
            .find_syntax_by_extension(extension)
            .ok_or_else(|| format!("code-tokenize: the syntax set has no grammar for {lang}"))?,
        None => set.find_syntax_plain_text(),
    };
    let lines = tokenize_lines(source, syntax, set)?;
    Ok(json!({ "lines": lines }))
}

fn tokenize_lines(
    source: &str,
    syntax: &SyntaxReference,
    set: &SyntaxSet,
) -> Result<Vec<Vec<(String, &'static str)>>, String> {
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut lines = Vec::new();
    for raw in source.lines() {
        let line = format!("{}\n", expand_tabs(raw));
        let ops = state.parse_line(&line, set).map_err(|error| error.to_string())?;
        let mut tokens = Vec::new();
        let mut start = 0;
        for (position, op) in ops {
            push_token(&mut tokens, &line[start..position], &stack);
            stack.apply(&op).map_err(|error| error.to_string())?;
            start = position;
        }
        push_token(&mut tokens, &line[start..], &stack);
        lines.push(tokens);
    }
    Ok(lines)
}

fn push_token(tokens: &mut Vec<(String, &'static str)>, text: &str, stack: &ScopeStack) {
    let text = text.strip_suffix('\n').unwrap_or(text);
    if text.is_empty() {
        return;
    }
    let kind = kind_of(stack);
    match tokens.last_mut() {
        Some((previous, last)) if *last == kind => previous.push_str(text),
        _ => tokens.push((text.to_owned(), kind)),
    }
}

fn kind_scopes() -> &'static [(Scope, &'static str)] {
    static SCOPES: OnceLock<Vec<(Scope, &'static str)>> = OnceLock::new();
    SCOPES.get_or_init(|| {
        KINDS
            .iter()
            .map(|(prefix, kind)| (Scope::new(prefix).expect("a kind prefix is a valid scope"), *kind))
            .collect()
    })
}

fn kind_of(stack: &ScopeStack) -> &'static str {
    let scopes = kind_scopes();
    stack
        .as_slice()
        .iter()
        .find_map(|scope| scopes.iter().find(|(prefix, _)| prefix.is_prefix_of(*scope)).map(|(_, kind)| *kind))
        .unwrap_or(PLAIN)
}

fn column_of(character: char) -> usize {
    let code = u32::from(character);
    if code < WIDE_RANGES[0].0 {
        return 1;
    }
    if WIDE_RANGES.iter().any(|&(first, last)| (first..=last).contains(&code)) { 2 } else { 1 }
}

fn expand_tabs(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut column = 0;
    for character in line.chars() {
        if character == '\t' {
            let width = TAB_WIDTH - column % TAB_WIDTH;
            out.extend(std::iter::repeat_n(' ', width));
            column += width;
        } else {
            out.push(character);
            column += column_of(character);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{expand_tabs, tokenize};

    type Line = Vec<(String, String)>;

    fn lines(source: &str, lang: &str) -> Vec<Line> {
        let value = tokenize(&json!({ "source": source, "lang": lang })).expect("tokens");
        value["lines"]
            .as_array()
            .expect("lines")
            .iter()
            .map(|line| {
                line.as_array()
                    .expect("line")
                    .iter()
                    .map(|token| {
                        (token[0].as_str().expect("text").to_owned(), token[1].as_str().expect("kind").to_owned())
                    })
                    .collect()
            })
            .collect()
    }

    fn pair(text: &str, kind: &str) -> (String, String) {
        (text.to_owned(), kind.to_owned())
    }

    #[test]
    fn tokens_rejoin_to_the_expanded_source() {
        let source = "fn main() {\r\n\tlet s = \"a\tb\";\r\n}\r\n";
        let joined: Vec<String> =
            lines(source, "rust").iter().map(|line| line.iter().map(|(text, _)| text.as_str()).collect()).collect();
        assert_eq!(joined, vec!["fn main() {", "    let s = \"a  b\";", "}"]);
    }

    #[test]
    fn tabs_stop_every_four_columns() {
        assert_eq!(expand_tabs("a\tb"), "a   b");
        assert_eq!(expand_tabs("abcd\te"), "abcd    e");
        assert_eq!(expand_tabs("\t\tx"), "        x");
    }

    #[test]
    fn a_wide_character_takes_two_columns_before_a_tab() {
        assert_eq!(expand_tabs("漢\tx"), "漢  x");
        assert_eq!(expand_tabs("😀a\tx"), "😀a x");
        assert_eq!(expand_tabs("é\tx"), "é   x");
    }

    #[test]
    fn keywords_strings_numbers_and_comments_get_their_kinds() {
        let tokens = lines("const name = \"ada\" + 42; // note\n", "ts");
        let line = &tokens[0];
        assert!(line.contains(&pair("const", "keyword")), "{line:?}");
        assert!(line.contains(&pair("\"ada\"", "string")), "{line:?}");
        assert!(line.contains(&pair("42", "number")), "{line:?}");
        assert!(line.iter().any(|(text, kind)| kind == "comment" && text.contains("note")), "{line:?}");
    }

    #[test]
    fn a_block_comment_keeps_its_kind_across_lines() {
        let tokens = lines("/* one\ntwo */ let\n", "ts");
        assert!(tokens[1].iter().any(|(text, kind)| text.contains("two") && kind == "comment"), "{:?}", tokens[1]);
        assert!(tokens[1].contains(&pair("let", "keyword")), "{:?}", tokens[1]);
    }

    #[test]
    fn an_unknown_language_is_plain_text() {
        assert_eq!(lines("let x = 1\n", "cobol"), vec![vec![pair("let x = 1", "plain")]]);
    }

    #[test]
    fn every_listed_language_colours_a_known_token() {
        let samples = [
            ("ts", "const a: number = 1;", "const", "keyword"),
            ("tsx", "const view = <div />;", "const", "keyword"),
            ("js", "const a = 1;", "const", "keyword"),
            ("rust", "fn main() {}", "fn", "keyword"),
            ("python", "def run(): pass", "def", "keyword"),
            ("go", "func main() {}", "func", "keyword"),
            ("json", "{\"a\": true}", "true", "constant"),
            ("css", "a { color: red; }", "color", "type"),
            ("html", "<!-- note -->", "<!-- note -->", "comment"),
            ("sql", "SELECT id FROM users;", "SELECT", "keyword"),
            ("bash", "echo \"hi\" $HOME", "echo", "function"),
            ("java", "class A { int x = 1; }", "class", "keyword"),
            ("c", "int main(void) { return 0; }", "return", "keyword"),
            ("swift", "let x: Int = 1", "let", "keyword"),
            ("kotlin", "val x = 1", "val", "keyword"),
            ("yaml", "key: value", "value", "string"),
            ("toml", "name = \"nsh\"", "\"nsh\"", "string"),
            ("diff", "+const a = 1;", "+", "punctuation"),
        ];
        for (lang, sample, text, kind) in samples {
            let tokens = lines(sample, lang);
            assert!(tokens[0].contains(&pair(text, kind)), "{lang}: {text:?} should be {kind}: {:?}", tokens[0]);
        }
    }

    #[test]
    fn an_empty_listing_has_no_lines() {
        assert!(lines("", "ts").is_empty());
    }

    #[test]
    fn more_than_500_lines_is_an_error_and_500_is_not() {
        let at_limit = "x\n".repeat(500);
        assert_eq!(lines(&at_limit, "plain").len(), 500);
        let over = "x\n".repeat(501);
        let error = tokenize(&json!({ "source": over, "lang": "ts" })).expect_err("over the cap");
        assert!(error.contains("501") && error.contains("500"), "{error}");
    }
}
