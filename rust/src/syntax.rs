//! One cached, linear-time lexer for code snippets. Offsets are retained so
//! color changes never modify the text copied from fenced code.
use regex::Regex;
use std::sync::LazyLock;
static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?xs)
    // [^\n]* | /\* .*? \*/ | \# [^\n]*
    | "(?:\\.|[^"\\\n])*" | '(?:\\.|[^'\\\n])*' | \x60 (?:\\.|[^\x60\\])* \x60
    | \b (?:0[xX][0-9a-fA-F]+|[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?) [uUfFlL]* \b
    | [a-zA-Z_][a-zA-Z_0-9]* | [\n]
"#,
    )
    .expect("code token patterns")
});
#[derive(Debug)]
pub struct Token<'a> {
    pub text: &'a str,
    pub color: i32,
}
pub fn colorize(s: &str, lang: &str, mut emit: impl FnMut(Token<'_>)) {
    if lang.is_empty() || matches!(lang, "text" | "txt" | "plain") || s.len() > 512 * 1024 {
        emit(Token { text: s, color: 2 });
        return;
    }
    let mut start = 0;
    for m in TOKENS.find_iter(s) {
        let t = m.as_str();
        let color = match t {
            "\n" => 2,
            _ if t.starts_with('#') || t.starts_with("//") || t.starts_with("/*") => 4,
            _ if t.starts_with(['\'', '"', '\u{60}']) => 6,
            _ if t.as_bytes()[0].is_ascii_digit() => 7,
            "let" | "as" | "use" | "return" | "fn" | "mut" | "static" | "def" | "pub" | "const"
            | "void" | "auto" | "inline" | "unsigned" | "signed" | "if" | "else" | "in" | "for"
            | "class" | "from" | "import" | "while" | "do" | "case" | "default" | "switch"
            | "async" | "await" | "function" | "export" | "type" | "interface" | "self"
            | "match" | "break" | "continue" | "struct" | "typedef" | "namespace" | "try"
            | "except" | "catch" | "finally" | "throw" | "raise" | "new" | "public" | "private"
            | "protected" | "super" | "enum" | "impl" | "yield" | "trait" => 3,
            "true" | "false" | "null" | "True" | "False" | "None" | "NULL" | "int" | "float"
            | "bool" | "string" | "double" | "char" | "number" | "long" | "short" => 8,
            _ if s[m.end()..].starts_with('(') => 7,
            _ => continue,
        };
        if m.start() > start {
            emit(Token {
                text: &s[start..m.start()],
                color: 2,
            });
        }
        emit(Token { text: t, color });
        start = m.end();
    }
    if start < s.len() {
        emit(Token {
            text: &s[start..],
            color: 2,
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keep_code() {
        let s = "const 电机 = \"中文\";\n// 🙂\nreturn value(12);";
        let mut buf = String::new();
        colorize(s, "ts", |t| buf.push_str(t.text));
        assert_eq!(s, buf);
    }
}
