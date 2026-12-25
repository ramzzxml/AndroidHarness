//! Line tokenizer for the chat code blocks, mirroring
//! `app/src/main/java/com/androidharness/app/ui/files/CodeTokenizer.kt`.
//! Offsets are UTF-16 code units, the same units Kotlin strings use.
//! The Kotlin side falls back to its own implementation when this library is
//! missing, so a mismatch here degrades speed, never correctness of output.

use jni::objects::{JObject, JString};
use jni::sys::{jint, jintArray};
use jni::JNIEnv;

pub const KEYWORD_CONTROL: i32 = 0;
pub const KEYWORD: i32 = 1;
pub const TYPE_NAME: i32 = 2;
pub const FUNCTION_NAME: i32 = 3;
pub const HTML_TAG: i32 = 4;
pub const ATTRIBUTE_NAME: i32 = 5;
pub const STRING: i32 = 6;
pub const NUMBER: i32 = 7;
pub const COMMENT: i32 = 8;
pub const ANNOTATION: i32 = 9;
pub const OPERATOR: i32 = 10;
pub const PLAIN: i32 = 11;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Standard,
    Html,
    Json,
    Css,
}

struct Lang {
    id: &'static str,
    mode: Mode,
    keywords: &'static [&'static str],
    control: &'static [&'static str],
    types: &'static [&'static str],
    line_comment: &'static str,
    block_start: &'static str,
    block_end: &'static str,
}

const KOTLIN_CONTROL: &[&str] = &[
    "package", "import", "return", "if", "else", "when", "for", "while", "do", "throw", "try",
    "catch", "finally", "continue", "break",
];
const KOTLIN_KEYWORDS: &[&str] = &[
    "class", "interface", "object", "enum", "fun", "val", "var", "data", "sealed", "abstract",
    "open", "override", "private", "protected", "internal", "public", "in", "is", "as", "this",
    "super", "true", "false", "null", "companion", "constructor", "init", "const", "lateinit",
    "by", "suspend", "typealias", "annotation", "inline", "value", "operator", "infix", "yield",
    "final", "static", "extends", "implements", "native", "synchronized", "transient", "volatile",
];
const KOTLIN_TYPES: &[&str] = &[
    "String", "Int", "Long", "Float", "Double", "Boolean", "Char", "Byte", "Short", "Unit", "Any",
    "List", "Map", "Set", "Array", "Sequence", "Pair", "Triple", "Result", "Throwable", "Exception",
];

const PYTHON_CONTROL: &[&str] = &[
    "import", "from", "as", "return", "if", "elif", "else", "for", "while", "try", "except",
    "finally", "with", "yield", "raise", "pass", "break", "continue",
];
const PYTHON_KEYWORDS: &[&str] = &[
    "def", "class", "in", "is", "not", "and", "or", "True", "False", "None", "lambda", "self",
    "async", "await", "global", "nonlocal", "del", "assert",
];
const PYTHON_TYPES: &[&str] = &[
    "str", "int", "float", "bool", "list", "dict", "set", "tuple", "bytes", "object", "type",
    "Optional", "Union", "Any",
];

const JSTS_CONTROL: &[&str] = &[
    "import", "export", "from", "default", "return", "if", "else", "for", "while", "do", "switch",
    "case", "break", "continue", "throw", "try", "catch", "finally",
];
const JSTS_KEYWORDS: &[&str] = &[
    "function", "const", "let", "var", "class", "new", "this", "super", "true", "false", "null",
    "undefined", "async", "await", "typeof", "instanceof", "interface", "type", "extends",
    "implements", "public", "private", "protected", "readonly", "static", "as", "enum", "namespace",
    "declare", "abstract", "debugger", "in", "of", "void", "delete",
];
const JSTS_TYPES: &[&str] = &[
    "string", "number", "boolean", "any", "void", "never", "unknown", "Promise", "Array", "Record",
    "Object", "Function", "Symbol", "BigInt",
];

const JSON_KEYWORDS: &[&str] = &["true", "false", "null"];

const SHELL_CONTROL: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac", "return",
    "exit", "source",
];
const SHELL_KEYWORDS: &[&str] = &[
    "in", "function", "echo", "export", "local", "alias", "unset", "set", "shift", "sudo", "cd",
    "mkdir", "rm", "cp", "mv",
];

const LANGS: [Lang; 7] = [
    Lang { id: "kotlin", mode: Mode::Standard, keywords: KOTLIN_KEYWORDS, control: KOTLIN_CONTROL, types: KOTLIN_TYPES, line_comment: "//", block_start: "/*", block_end: "*/" },
    Lang { id: "python", mode: Mode::Standard, keywords: PYTHON_KEYWORDS, control: PYTHON_CONTROL, types: PYTHON_TYPES, line_comment: "#", block_start: "", block_end: "" },
    Lang { id: "jsts", mode: Mode::Standard, keywords: JSTS_KEYWORDS, control: JSTS_CONTROL, types: JSTS_TYPES, line_comment: "//", block_start: "/*", block_end: "*/" },
    Lang { id: "html", mode: Mode::Html, keywords: &[], control: &[], types: &[], line_comment: "<!--", block_start: "<!--", block_end: "-->" },
    Lang { id: "json", mode: Mode::Json, keywords: JSON_KEYWORDS, control: &[], types: &[], line_comment: "", block_start: "", block_end: "" },
    Lang { id: "css", mode: Mode::Css, keywords: &[], control: &[], types: &[], line_comment: "/*", block_start: "/*", block_end: "*/" },
    Lang { id: "shell", mode: Mode::Standard, keywords: SHELL_KEYWORDS, control: SHELL_CONTROL, types: &[], line_comment: "#", block_start: "", block_end: "" },
];

type U = u16;
type Tok = (i32, i32, i32);

fn as_ch(c: U) -> Option<char> {
    char::from_u32(c as u32)
}
fn is_letter(c: U) -> bool {
    as_ch(c).map_or(false, |x| x.is_alphabetic())
}
fn is_digit(c: U) -> bool {
    as_ch(c).map_or(false, |x| x.is_numeric())
}
fn is_alnum(c: U) -> bool {
    is_letter(c) || is_digit(c)
}
fn is_ws(c: U) -> bool {
    as_ch(c).map_or(false, |x| x.is_whitespace())
}
fn u(c: u8) -> U {
    c as U
}
fn find(h: &[U], needle: &str, from: usize) -> Option<usize> {
    let n: Vec<U> = needle.encode_utf16().collect();
    if n.is_empty() || from + n.len() > h.len() {
        return None;
    }
    (from..=h.len() - n.len()).find(|&i| &h[i..i + n.len()] == &n[..])
}
fn in_set(set: &[&str], word: &str) -> bool {
    set.iter().any(|k| *k == word)
}
fn lang_by_id(id: &str) -> Option<&'static Lang> {
    LANGS.iter().find(|l| l.id == id)
}

fn is_operator_char(c: U) -> bool {
    matches!(
        c,
        x if x == u(b'+') || x == u(b'-') || x == u(b'*') || x == u(b'/') || x == u(b'=')
            || x == u(b'!') || x == u(b'<') || x == u(b'>') || x == u(b'&') || x == u(b'|')
            || x == u(b'%') || x == u(b'^') || x == u(b'?') || x == u(b':') || x == u(b'.')
            || x == u(b',') || x == u(b';') || x == u(b'(') || x == u(b')') || x == u(b'{')
            || x == u(b'}') || x == u(b'[') || x == u(b']')
    )
}

pub fn tokenize_line(lang_id: &str, line: &str) -> Vec<Tok> {
    let lang = match lang_by_id(lang_id) {
        Some(l) => l,
        None => return Vec::new(),
    };
    let h: Vec<U> = line.encode_utf16().collect();
    if h.is_empty() || h.iter().all(|&c| is_ws(c)) {
        return Vec::new();
    }
    let mut out = Vec::new();
    match lang.mode {
        Mode::Html => tok_html(lang, &h, 0, &mut out),
        Mode::Json => tok_json(lang, &h, &mut out),
        Mode::Css => tok_css(lang, &h, &mut out),
        Mode::Standard => tok_standard(lang, &h, &mut out),
    }
    out
}

fn tok_standard(lang: &Lang, h: &[U], out: &mut Vec<Tok>) {
    if !lang.block_start.is_empty() && !lang.block_end.is_empty() {
        if let Some(cs) = find(h, lang.block_start, 0) {
            let bs = lang.block_start.encode_utf16().count();
            if let Some(ce) = find(h, lang.block_end, cs + bs) {
                code_chars(lang, &h[..cs], 0, out);
                let be = lang.block_end.encode_utf16().count();
                out.push((cs as i32, (ce + be) as i32, COMMENT));
                let rest = ce + be;
                let mut tail = Vec::new();
                code_chars(lang, &h[rest..], rest as i32, &mut tail);
                out.extend(tail);
                return;
            }
            code_chars(lang, &h[..cs], 0, out);
            out.push((cs as i32, h.len() as i32, COMMENT));
            return;
        }
    }
    let lc = if !lang.line_comment.is_empty() {
        find(h, lang.line_comment, 0)
    } else {
        None
    };
    if let Some(pos) = lc {
        code_chars(lang, &h[..pos], 0, out);
        out.push((pos as i32, h.len() as i32, COMMENT));
    } else {
        code_chars(lang, h, 0, out);
    }
}

fn code_chars(lang: &Lang, part: &[U], offset: i32, out: &mut Vec<Tok>) {
    let n = part.len();
    let mut i = 0usize;
    while i < n {
        let c = part[i];
        if c == u(b'"') || c == u(b'\'') || c == u(b'`') {
            let start = i;
            i += 1;
            while i < n && part[i] != c {
                if part[i] == u(b'\\') && i + 1 < n {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if i < n {
                i += 1;
            }
            out.push((offset + start as i32, offset + i as i32, STRING));
        } else if c == u(b'@') {
            let start = i;
            i += 1;
            while i < n && (is_alnum(part[i]) || part[i] == u(b'_') || part[i] == u(b'.')) {
                i += 1;
            }
            out.push((offset + start as i32, offset + i as i32, ANNOTATION));
        } else if is_digit(c) {
            let start = i;
            while i < n && (is_alnum(part[i]) || part[i] == u(b'.') || part[i] == u(b'_')) {
                i += 1;
            }
            out.push((offset + start as i32, offset + i as i32, NUMBER));
        } else if is_letter(c) || c == u(b'_') || c == u(b'$') {
            let start = i;
            while i < n && (is_alnum(part[i]) || part[i] == u(b'_') || part[i] == u(b'$')) {
                i += 1;
            }
            let word = String::from_utf16_lossy(&part[start..i]);
            let mut look = i;
            while look < n && is_ws(part[look]) {
                look += 1;
            }
            let invocation = look < n && part[look] == u(b'(');
            let first_upper = word.chars().next().map_or(false, |ch| ch.is_uppercase());
            let all_upper = word
                .chars()
                .all(|ch| ch.is_uppercase() || ch == '_');
            let ty = if in_set(lang.control, &word) {
                KEYWORD_CONTROL
            } else if in_set(lang.keywords, &word) {
                KEYWORD
            } else if in_set(lang.types, &word) {
                TYPE_NAME
            } else if invocation {
                FUNCTION_NAME
            } else if first_upper && !all_upper {
                TYPE_NAME
            } else {
                PLAIN
            };
            out.push((offset + start as i32, offset + i as i32, ty));
        } else if is_operator_char(c) {
            out.push((offset + i as i32, offset + i as i32 + 1, OPERATOR));
            i += 1;
        } else {
            i += 1;
        }
    }
}

fn tok_json(lang: &Lang, h: &[U], out: &mut Vec<Tok>) {
    let n = h.len();
    let mut i = 0usize;
    while i < n {
        let c = h[i];
        if c == u(b'"') || c == u(b'\'') {
            let start = i;
            i += 1;
            while i < n && h[i] != c {
                if h[i] == u(b'\\') && i + 1 < n {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if i < n {
                i += 1;
            }
            let mut look = i;
            while look < n && is_ws(h[look]) {
                look += 1;
            }
            let is_key = look < n && h[look] == u(b':');
            out.push((
                start as i32,
                i as i32,
                if is_key { ATTRIBUTE_NAME } else { STRING },
            ));
        } else if c == u(b':')
            || c == u(b',')
            || c == u(b'{')
            || c == u(b'}')
            || c == u(b'[')
            || c == u(b']')
        {
            out.push((i as i32, i as i32 + 1, OPERATOR));
            i += 1;
        } else if is_digit(c) || (c == u(b'-') && i + 1 < n && is_digit(h[i + 1])) {
            let start = i;
            i += 1;
            while i < n
                && (is_digit(h[i])
                    || h[i] == u(b'.')
                    || h[i] == u(b'e')
                    || h[i] == u(b'E')
                    || h[i] == u(b'+')
                    || h[i] == u(b'-'))
            {
                i += 1;
            }
            out.push((start as i32, i as i32, NUMBER));
        } else if is_letter(c) {
            let start = i;
            while i < n && is_letter(h[i]) {
                i += 1;
            }
            let word = String::from_utf16_lossy(&h[start..i]);
            let ty = if in_set(lang.keywords, &word) {
                KEYWORD
            } else {
                PLAIN
            };
            out.push((start as i32, i as i32, ty));
        } else {
            i += 1;
        }
    }
}

fn tok_css(lang: &Lang, h: &[U], out: &mut Vec<Tok>) {
    let _ = lang;
    let n = h.len();
    let mut i = 0usize;
    while i < n {
        let c = h[i];
        if c == u(b'/') && i + 1 < n && h[i + 1] == u(b'*') {
            let start = i;
            match find(h, "*/", start + 2) {
                Some(end) => {
                    out.push((start as i32, (end + 2) as i32, COMMENT));
                    i = end + 2;
                }
                None => {
                    out.push((start as i32, n as i32, COMMENT));
                    i = n;
                }
            }
        } else if c == u(b'"') || c == u(b'\'') {
            let start = i;
            i += 1;
            while i < n && h[i] != c {
                if h[i] == u(b'\\') && i + 1 < n {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if i < n {
                i += 1;
            }
            out.push((start as i32, i as i32, STRING));
        } else if c == u(b'{') || c == u(b'}') || c == u(b':') || c == u(b';') || c == u(b',') {
            out.push((i as i32, i as i32 + 1, OPERATOR));
            i += 1;
        } else if c == u(b'#') {
            let start = i;
            i += 1;
            while i < n && (is_alnum(h[i]) || h[i] == u(b'-')) {
                i += 1;
            }
            out.push((start as i32, i as i32, NUMBER));
        } else if is_digit(c) {
            let start = i;
            while i < n && (is_alnum(h[i]) || h[i] == u(b'.') || h[i] == u(b'%')) {
                i += 1;
            }
            out.push((start as i32, i as i32, NUMBER));
        } else if is_letter(c) || c == u(b'-') || c == u(b'.') {
            let start = i;
            i += 1;
            while i < n && (is_alnum(h[i]) || h[i] == u(b'-') || h[i] == u(b'_')) {
                i += 1;
            }
            let mut look = i;
            while look < n && is_ws(h[look]) {
                look += 1;
            }
            let is_prop = look < n && h[look] == u(b':');
            out.push((
                start as i32,
                i as i32,
                if is_prop { ATTRIBUTE_NAME } else { KEYWORD },
            ));
        } else {
            i += 1;
        }
    }
}

fn tok_html(lang: &Lang, h: &[U], base: i32, out: &mut Vec<Tok>) {
    let n = h.len();
    if let Some(cs) = find(h, "<!--", 0) {
        match find(h, "-->", cs + 4) {
            Some(ce) => {
                if cs > 0 {
                    tok_html(lang, &h[..cs], base, out);
                }
                out.push((base + cs as i32, base + (ce + 3) as i32, COMMENT));
                if ce + 3 < n {
                    tok_html(lang, &h[ce + 3..], base + (ce + 3) as i32, out);
                }
                return;
            }
            None => {
                if cs > 0 {
                    tok_html(lang, &h[..cs], base, out);
                }
                out.push((base + cs as i32, base + n as i32, COMMENT));
                return;
            }
        }
    }
    let mut i = 0usize;
    while i < n {
        if h[i] == u(b'<') {
            let tag_start = i;
            i += 1;
            let closing = i < n && h[i] == u(b'/');
            if closing {
                i += 1;
            }
            let doc_type = i < n && h[i] == u(b'!');
            if doc_type {
                while i < n && !is_ws(h[i]) && h[i] != u(b'>') {
                    i += 1;
                }
                out.push((base + tag_start as i32, base + i as i32, HTML_TAG));
            } else {
                while i < n
                    && (is_alnum(h[i]) || h[i] == u(b'-') || h[i] == u(b'_') || h[i] == u(b':'))
                {
                    i += 1;
                }
                out.push((base + tag_start as i32, base + i as i32, HTML_TAG));
            }
            while i < n && h[i] != u(b'>') {
                let c = h[i];
                if c == u(b'"') || c == u(b'\'') {
                    let str_start = i;
                    i += 1;
                    while i < n && h[i] != c {
                        if h[i] == u(b'\\') && i + 1 < n {
                            i += 2;
                        } else {
                            i += 1;
                        }
                    }
                    if i < n {
                        i += 1;
                    }
                    out.push((base + str_start as i32, base + i as i32, STRING));
                } else if c == u(b'=') || c == u(b'/') {
                    out.push((base + i as i32, base + i as i32 + 1, OPERATOR));
                    i += 1;
                } else if is_alnum(c)
                    || c == u(b'-')
                    || c == u(b'_')
                    || c == u(b':')
                    || c == u(b'@')
                    || c == u(b'#')
                {
                    let attr_start = i;
                    while i < n
                        && (is_alnum(h[i])
                            || h[i] == u(b'-')
                            || h[i] == u(b'_')
                            || h[i] == u(b':')
                            || h[i] == u(b'.')
                            || h[i] == u(b'@')
                            || h[i] == u(b'#'))
                    {
                        i += 1;
                    }
                    out.push((base + attr_start as i32, base + i as i32, ATTRIBUTE_NAME));
                } else {
                    i += 1;
                }
            }
            if i < n && h[i] == u(b'>') {
                out.push((base + i as i32, base + i as i32 + 1, HTML_TAG));
                i += 1;
            }
        } else {
            let text_start = i;
            while i < n && h[i] != u(b'<') {
                i += 1;
            }
            out.push((base + text_start as i32, base + i as i32, PLAIN));
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_androidharness_app_ui_files_RustCodeTokenizer_nativeTokenizeLine<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    lang_id: JString<'local>,
    line: JString<'local>,
) -> jintArray {
    let call = |env: &mut JNIEnv<'local>| -> Result<jintArray, jni::errors::Error> {
        let lang: String = env.get_string(&lang_id)?.into();
        let text: String = env.get_string(&line)?.into();
        let tokens = tokenize_line(&lang, &text);
        let mut flat: Vec<jint> = Vec::with_capacity(tokens.len() * 3);
        for (start, end, ty) in tokens {
            flat.push(start);
            flat.push(end);
            flat.push(ty);
        }
        let arr = env.new_int_array(flat.len() as i32)?;
        env.set_int_array_region(&arr, 0, &flat)?;
        Ok(arr.into_raw())
    };
    match call(&mut env) {
        Ok(ptr) => ptr,
        Err(_) => std::ptr::null_mut(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(lang: &str, line: &str, expected: &[(i32, i32, i32)]) {
        assert_eq!(tokenize_line(lang, line), expected, "line: {line}");
    }

    #[test]
    fn json_key_and_number() {
        check(
            "json",
            r#"{"a": 1}"#,
            &[
                (0, 1, OPERATOR),
                (1, 4, ATTRIBUTE_NAME),
                (4, 5, OPERATOR),
                (6, 7, NUMBER),
                (7, 8, OPERATOR),
            ],
        );
    }

    #[test]
    fn kotlin_line_with_comment() {
        check(
            "kotlin",
            "val x = foo(1) // hi",
            &[
                (0, 3, KEYWORD),
                (4, 5, PLAIN),
                (6, 7, OPERATOR),
                (8, 11, FUNCTION_NAME),
                (11, 12, OPERATOR),
                (12, 13, NUMBER),
                (13, 14, OPERATOR),
                (15, 20, COMMENT),
            ],
        );
    }

    #[test]
    fn html_tag_attributes_and_text() {
        check(
            "html",
            r#"<a href="x">t</a>"#,
            &[
                (0, 2, HTML_TAG),
                (3, 7, ATTRIBUTE_NAME),
                (7, 8, OPERATOR),
                (8, 11, STRING),
                (11, 12, HTML_TAG),
                (12, 13, PLAIN),
                (13, 16, HTML_TAG),
                (16, 17, HTML_TAG),
            ],
        );
    }

    #[test]
    fn css_selector_and_property() {
        check(
            "css",
            ".a { color: red; }",
            &[
                (0, 2, KEYWORD),
                (3, 4, OPERATOR),
                (5, 10, ATTRIBUTE_NAME),
                (10, 11, OPERATOR),
                (12, 15, KEYWORD),
                (15, 16, OPERATOR),
                (17, 18, OPERATOR),
            ],
        );
    }

    #[test]
    fn shell_command_and_comment() {
        check(
            "shell",
            "echo $HOME # go",
            &[(0, 4, KEYWORD), (5, 10, PLAIN), (11, 15, COMMENT)],
        );
    }

    #[test]
    fn blank_line_is_empty() {
        check("kotlin", "   ", &[]);
        check("python", "\t", &[]);
    }
}
