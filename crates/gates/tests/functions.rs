//! The parts that decide by text alone, compared with Python over generated input.

mod common;

use adk_gates::GateError;
use adk_gates::integrity::{IntegrityFinding, audit_changes, audit_diff};
use adk_gates::json::{Json, Refusal, loads};
use adk_gates::pattern::{IGNORECASE, MULTILINE, Match, Pattern, characters};
use adk_gates::{files, shell, text, unicode};
use common::{Differences, Oracle, Rng, cases, rng};
use serde_json::{Value, json};

fn ranges(allowed: impl Fn(char) -> bool) -> Value {
    let mut found: Vec<[u32; 2]> = Vec::new();
    for code in ('\0'..=char::MAX).filter(|c| allowed(*c)).map(u32::from) {
        match found.last_mut() {
            Some(last) if last[1] + 1 == code => last[1] = code,
            _ => found.push([code, code]),
        }
    }
    json!(found)
}

#[test]
fn character_classes_are_those_of_python() {
    let python = Oracle::start().ask(&json!({"op": "unicode"}));
    let mut differences = Differences::default();
    let mut class = |name: &str, rust: Value| differences.compare(name, &python[name], &rust);
    let pattern = |text: &str| Pattern::new(text, 0).expect("pattern");
    let matches = |pattern: Pattern| ranges(move |c| pattern.is_match(&[c]));
    class("word", matches(pattern(r"\w")));
    class("digit", matches(pattern(r"\d")));
    class("space", matches(pattern(r"\s")));
    class("printable", ranges(unicode::is_printable));
    class("start", ranges(|c| unicode::is_identifier(&c.to_string())));
    class("rest", ranges(|c| unicode::is_identifier(&format!("a{c}"))));
    let values: Vec<u32> = ('\0'..=char::MAX)
        .filter_map(unicode::digit_value)
        .collect();
    class("values", json!(values));
    for (letter, python) in python["folded"].as_object().expect("letters") {
        let code: u32 = letter.parse().expect("code");
        let pattern = Pattern::new(&format!("\\U{code:08x}"), IGNORECASE).expect("letter");
        let rust = ranges(|c| pattern.is_match(&[c]));
        differences.compare(&format!("U+{code:04x}"), python, &rust);
    }
    differences.finish("classes");
}

const PATTERN_PARTS: [&str; 78] = [
    "a", "b", "é", "S", "i", "K", " ", "\n", "0", "1", "٣", "_", ".", "^", "$", "|", "|", "*", "+",
    "?", "*?", "+?", "??", "*+", "++", "{2}", "{1,2}", "{,2}", "{1,}?", "{0,2}+", "{", "}", "{,",
    "(", "(", "(", ")", ")", ")", "(?:", "(?:", "(?>", "(?=", "(?!", "(?<=", "(?<!", "(?P<n>",
    "(?P=n)", "(?P<m>", "(?(1)", "(?(n)", "(?i:", "(?-i:", "(?s-m:", "(?a:", "(?x:", "(?i)",
    "(?#c)", r"\1", r"\2", r"\b", r"\B", r"\A", r"\Z", r"\w", r"\W", r"\d", r"\s", r"\S", r"\x41",
    r"\u0130", r"\.", r"\101", r"\8", "[", "]", "[^", "-",
];

const SET_PARTS: [&str; 22] = [
    "a",
    "b",
    "é",
    "S",
    "ſ",
    "K",
    "-",
    "^",
    "]",
    "[",
    r"\w",
    r"\D",
    r"\s",
    r"\b",
    r"\n",
    r"\]",
    "a-z",
    "A-Z",
    "0-9",
    "Α-Ω",
    r"\x41-\x5a",
    "&&",
];

const SUBJECT_PARTS: [&str; 26] = [
    "a", "a", "b", "ab", "A", "B", "é", "É", "s", "S", "ſ", "i", "I", "İ", "ı", "K", "k", "0", "1",
    "٣", "_", " ", "\n", "\u{301}", "\r", "Σς",
];

/// Mostly well-formed: a group or a set is closed before the next part.
fn pattern(rng: &mut Rng, depth: usize) -> String {
    let mut out = String::new();
    for _ in 0..=rng.below(4) {
        match rng.below(8) {
            0..=2 => out.push_str(rng.pick(&PATTERN_PARTS[..12])),
            3 if depth > 0 => {
                let open = rng.pick(&PATTERN_PARTS[33..56]);
                let open = if open.starts_with('(') { open } else { "(" };
                out.push_str(&format!("{open}{})", pattern(rng, depth - 1)));
            }
            4 => out.push_str(&format!(
                "[{}{}]",
                if rng.once_in(3) { "^" } else { "" },
                rng.text(&SET_PARTS, 3)
            )),
            5 => out.push_str(rng.pick(&PATTERN_PARTS[17..30])),
            6 => out.push('|'),
            _ => out.push_str(rng.pick(&PATTERN_PARTS)),
        }
    }
    out
}

fn spans(found: Option<&Match>) -> Value {
    let Some(found) = found else {
        return Value::Null;
    };
    let spans = (0..=found.groups()).map(|group| found.span(group));
    spans.map(|span| json!(span)).collect()
}

fn searched(pattern: &str, flags: u8, text: &str) -> Value {
    let pattern = match Pattern::new(pattern, flags) {
        Ok(pattern) => pattern,
        Err(error) => return json!({"error": error}),
    };
    let text = characters(text);
    let all = pattern.find_all(&text);
    json!({
        "search": spans(pattern.search(&text).as_ref()),
        "match": spans(pattern.match_start(&text).as_ref()),
        "full": spans(pattern.full_match(&text).as_ref()),
        "all": all.iter().map(|found| spans(Some(found))).collect::<Vec<_>>(),
    })
}

#[test]
fn patterns_match_as_in_python() {
    let oracle = Oracle::start();
    let mut rng = rng();
    let mut differences = Differences::default();
    let mut valid = 0;
    for _ in 0..cases() * 40 {
        let pattern = pattern(&mut rng, 2);
        let (python_flags, flags) =
            *rng.pick(&[(0, 0), (2, IGNORECASE), (10, IGNORECASE | MULTILINE)]);
        for _ in 0..2 {
            let text = rng.text(&SUBJECT_PARTS, 7);
            let request = json!({
                "op": "search", "pattern": pattern, "flags": python_flags, "text": text,
            });
            let python = oracle.ask(&request);
            valid += usize::from(python.get("error").is_none());
            let rust = searched(&pattern, flags, &text);
            differences.compare(&request.to_string(), &python, &rust);
        }
    }
    eprintln!("{valid} searches with a valid pattern");
    assert!(valid > cases() * 10, "too few valid patterns: {valid}");
    differences.finish("patterns");
}

const JSON_PARTS: [&str; 44] = [
    "{",
    "}",
    "[",
    "]",
    ",",
    ":",
    "{}",
    "[]",
    "\"a\"",
    "\"b\":",
    "\"a\":1",
    "1",
    "0",
    "-",
    "-0",
    "01",
    "1.5",
    "1.",
    ".5",
    "1e5",
    "1E+400",
    "1e-7",
    "-1.0",
    "true",
    "false",
    "null",
    "NaN",
    "Infinity",
    "-Infinity",
    "nul",
    " ",
    "\n",
    "\t",
    "\"é\u{1F600}\u{7f}\"",
    "\"",
    "\\u0041",
    "\"\\u00e9\\n\\/\"",
    "\"\\ud83d\\ude00\"",
    "\"\\x\"",
    "\"\\u12\"",
    "18446744073709551616",
    "-340282366920938463463374607431768211457",
    "\u{feff}",
    "\"\u{1}\"",
];

fn json_text(rng: &mut Rng, depth: usize) -> String {
    if depth == 0 || rng.once_in(3) {
        return rng.pick(&JSON_PARTS[8..]).to_string();
    }
    let items: Vec<String> = (0..rng.below(4))
        .map(|_| json_text(rng, depth - 1))
        .collect();
    if rng.once_in(2) {
        return format!("[{}]", items.join(", "));
    }
    let pairs = items.iter().map(|item| {
        let key = rng.pick(&["\"a\"", "\"b\"", "\"it's\"", "\"\\u00e9\""]);
        format!("{key}: {item}")
    });
    format!("{{{}}}", pairs.collect::<Vec<_>>().join(","))
}

fn loaded(text: &str) -> Value {
    match loads(text) {
        Ok(loaded) => json!({
            "shown": [loaded.json.pretty(), loaded.json.sorted_line(), loaded.json.repr()],
        }),
        Err(Refusal::Syntax {
            message,
            line,
            column,
        }) => json!({"syntax": [message, line, column]}),
        Err(Refusal::Value(message)) => json!({"value": message}),
    }
}

#[test]
fn json_is_read_and_written_as_in_python() {
    let oracle = Oracle::start();
    let mut rng = rng();
    let mut differences = Differences::default();
    let long = "9".repeat(4301);
    let mut texts = vec![long[1..].to_owned(), long.clone(), format!("-{long}")];
    for _ in 0..cases() * 20 {
        texts.push(rng.text(&JSON_PARTS, 6));
        let mut whole = json_text(&mut rng, 3);
        if rng.once_in(3) {
            let cut = rng.below(whole.chars().count() + 1);
            whole = whole.chars().take(cut).collect();
        }
        texts.push(whole);
    }
    for text in &texts {
        let python = oracle.ask(&json!({"op": "loads", "text": text}));
        differences.compare(&format!("{text:?}"), &python, &loaded(text));
    }
    let half = loads(r#"["\ud800"]"#).expect("Python reads half a pair");
    assert!(half.replaced && half.json == Json::List(vec!["\u{fffd}".into()]));
    differences.finish("json");
}

const TEXT_PARTS: [&str; 52] = [
    "a",
    "b",
    " ",
    "  ",
    "\t",
    "\n",
    "\r\n",
    "\r",
    "\x0b",
    "\x0c",
    "\x1c",
    "\x1d",
    "\x1f",
    "\u{85}",
    "\u{a0}",
    "\u{2028}",
    "\u{200b}",
    "é",
    "\u{e000}",
    "\u{ad}",
    "😀",
    "\u{e0001}",
    "'",
    "\"",
    "\\",
    "\\\\",
    "'a b'",
    "\"a b\"",
    "#",
    "/",
    "//",
    ".",
    "..",
    "./",
    "-",
    "+",
    "_",
    "0",
    "1",
    "12",
    "1_0",
    "٣",
    "e5",
    "e",
    "inf",
    "nan",
    "Infinity",
    "\u{0}",
    "\u{c3}\u{a9}",
    "\u{e2}\u{82}",
    "\u{f0}\u{9f}",
    "\u{ff}",
];

fn words(split: Result<Vec<String>, GateError>) -> Value {
    match split {
        Ok(words) => json!(words),
        Err(error) => json!(format!("ValueError: {error}")),
    }
}

#[test]
fn text_is_cut_and_shown_as_in_python() {
    let oracle = Oracle::start();
    let mut rng = rng();
    let mut differences = Differences::default();
    for case in 0..cases() * 30 {
        let parts = if case % 3 == 0 {
            &TEXT_PARTS[34..47]
        } else {
            &TEXT_PARTS[..]
        };
        let value = rng.text(parts, 6);
        let python = oracle.ask(&json!({"op": "text", "text": value}));
        let bytes: Vec<u8> = value
            .chars()
            .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
            .collect();
        let mut check = |what: &str, rust: Value| {
            differences.compare(&format!("{what} {value:?}"), &python[what], &rust);
        };
        check("lines", json!(text::split_lines(&value)));
        check("strip", json!(text::strip(&value)));
        check("split", json!(text::words(&value).collect::<Vec<_>>()));
        check("repr", json!(text::repr(&value)));
        check("posix", words(shell::split(&value, true)));
        check("other", words(shell::split(&value, false)));
        let joined: Vec<String> = value.split('a').map(str::to_owned).collect();
        check("join", json!(shell::join(&joined)));
        check("path", json!(files::show(&files::path(&value))));
        check("identifier", json!(unicode::is_identifier(&value)));
        check("replace", json!(String::from_utf8_lossy(&bytes)));
        check(
            "decode",
            match text::decode(&bytes) {
                Ok(text) => json!(text),
                Err(error) => json!(format!("ValueError: {error}")),
            },
        );
        let refused = |what: &str, rust: Option<String>| match rust {
            Some(shown) => json!(shown),
            // Only that it is refused matters: no answer shows the reason.
            None if python[what]
                .as_str()
                .is_some_and(|p| p.starts_with("ValueError")) =>
            {
                python[what].clone()
            }
            None => Value::Null,
        };
        let float = text::float(&value).map(|f| Json::Float(f).repr());
        check("float", refused("float", float));
        let index = text::index(&value).map(|index| index.to_string());
        check("int", refused("int", index));
    }
    differences.finish("text");
}

pub const LINE_PARTS: [&str; 84] = [
    "test.skip",
    "describe.skip(",
    "TEST.SKIP",
    "teſt.sKip",
    "xit",
    " xit(",
    "xdescribe",
    "pytest.skip",
    "@Disabled",
    "@dİsabled",
    "pragma:",
    "no cover",
    "no  cover",
    "istanbul ignore",
    "stryker",
    "disable",
    "mutation",
    "MUTATİON",
    "exclude",
    "eslint-disable",
    "type:",
    "ignore",
    "@ts-ignore",
    "except Exception:",
    "except  exception :",
    "pass",
    "...",
    "catch (e) {",
    "}",
    "catch(",
    ")",
    "{ }",
    "\"command\": ",
    "'command' :",
    "[",
    "\"true\"",
    "'echo",
    "\"exit 0\"",
    "true",
    "coverage",
    "threshold",
    "fail-under",
    "fail_under",
    "80",
    "٣",
    "= ",
    "if: ",
    "false",
    "${{ false }}",
    "continue-on-error: ",
    "assert ",
    "assert",
    "Assert.",
    "aſſert",
    "expect(",
    "expect (",
    "def test_a():",
    "def test_b():",
    "it(",
    "test (",
    "run",
    "command",
    "security",
    "protected",
    "def foo():",
    "async def bar(x):",
    "class Baz",
    "export function qux(",
    "foo(1)",
    "bar (2)",
    "Baz()",
    "qux()",
    "gone(foo())",
    "déf(1)",
    " ",
    " ",
    "\t",
    "\u{a0}",
    "\u{1f}",
    "\u{301}",
    "é",
    "_",
    ".",
    "#",
];

const DIFF_FILES: [&str; 12] = [
    "tests/test_a.py",
    "pkg/tests/t.js",
    "src/a.py",
    "src/a.py",
    "pyproject.toml",
    "tox.ini",
    ".github/workflows/ci.yml",
    ".agentic/config/q.json",
    "docs/v2/evidence/log.txt",
    "tests",
    "mytests/a.py",
    "é/tests/a.py",
];

const LINE_ENDS: [&str; 9] = [
    "\n", "\n", "\n", "\n", "\r\n", "\r", "\u{2028}", "\x0c", "\u{85}",
];

fn diff(rng: &mut Rng) -> String {
    let mut out = String::new();
    if rng.once_in(3) {
        // Code that goes, and tests that go with it.
        let definitions = [
            "def foo():",
            "class Baz",
            "  async def bar(x):",
            "function déf(",
        ];
        out.push_str("--- a/src/a.py\n+++ b/src/a.py\n");
        for _ in 0..=rng.below(3) {
            out.push_str(&format!("-{}\n", rng.pick(&definitions)));
        }
        out.push_str("--- a/tests/test_b.py\n+++ b/tests/test_b.py\n");
        for _ in 0..rng.below(8) {
            out.push_str(rng.pick(&[
                "-def test_a():\n",
                "-def test_b(): assert bar (2)\n",
                "-    assert foo(1) == Baz()\n",
                "-    assert déf(1)\n",
                "-    assert other(1)\n",
                "-    x = 1\n",
                "+    y = 1\n",
                "@@ -9 +9 @@\n",
            ]));
        }
    }
    for _ in 0..=rng.below(4) {
        let file = rng.pick(&DIFF_FILES);
        match rng.below(6) {
            0 => out.push_str(&format!("--- a/{file}\n+++ /dev/null\n")),
            1 => out.push_str(&format!("--- /dev/null\n+++ b/{file}\n")),
            2 => out.push_str(&format!("--- \"a/{file}\"\n+++ \"b/{file}\"\n")),
            _ => out.push_str(&format!("--- a/{file}\n+++ b/{file}\n")),
        }
        for _ in 0..rng.below(9) {
            let sign = rng.pick(&[
                "+", "+", "+", "-", "-", "-", "-", " ", "@@ ", "++", "--", "",
            ]);
            let mut line = rng.text(&LINE_PARTS, 5);
            if rng.once_in(60) {
                line = format!("{}{line}", "é".repeat(499));
            }
            out.push_str(&format!("{sign}{line}{}", rng.pick(&LINE_ENDS)));
        }
    }
    out
}

fn shown(findings: &[IntegrityFinding]) -> Value {
    let findings = findings
        .iter()
        .map(|f| json!({"file": f.file, "pattern": f.pattern, "line": f.line}));
    findings.collect()
}

#[test]
fn diffs_are_audited_as_in_python() {
    let oracle = Oracle::start();
    let mut rng = rng();
    let mut differences = Differences::default();
    let (mut found, mut retired) = (0, 0);
    for _ in 0..cases() * 30 {
        let diff = diff(&mut rng);
        let names = ["foo", "bar", "Baz", "qux", "déf"];
        let defined: Vec<&str> = names.into_iter().filter(|_| rng.once_in(4)).collect();
        let request = json!({"op": "audit", "diff": diff, "defined": defined});
        let python = oracle.ask(&request);
        let audit = audit_changes(&diff, |name| Ok(defined.contains(&name))).expect("audit");
        found += audit.findings.len();
        retired += audit.retired.len();
        let rust = json!({
            "findings": shown(&audit.findings),
            "retired": shown(&audit.retired),
            "plain": shown(&audit_diff(&diff)),
        });
        differences.compare(&request.to_string(), &python, &rust);
    }
    eprintln!("{found} findings, {retired} retired");
    assert!(
        found > cases() && retired > cases() / 10,
        "the input shows too little"
    );
    differences.finish("audit");
}
