//! Texts, documents and patterns: the same answer for the same input.

use crate::common::{Oracle, Rng, setting};
use adk_assurance::json::sha256_hex;
use adk_project::json::{Json, dumps, loads};
use adk_project::{pattern, payload, regex_syntax, skills, text, validation};
use serde_json::{Value, json};

fn cases(factor: u64) -> u64 {
    setting("ADK_DIFF_CASES", 150) * factor
}

fn rng(stream: u64) -> Rng {
    Rng(setting("ADK_DIFF_SEED", 210).wrapping_mul(1_000_003) ^ stream)
}

#[test]
fn the_payload_is_what_the_package_installs() {
    let answer = Oracle::start().ask(&json!({"op": "payload"}));
    let expected = answer["files"].as_object().unwrap();
    let mut names: Vec<&str> = expected.keys().map(String::as_str).collect();
    names.sort_unstable();
    assert_eq!(payload::names("").collect::<Vec<_>>(), names);
    for (name, bytes) in payload::FILES {
        // Its gates are corrected, as `tests/corrected` says.
        if *name == "config/examples/python.json" {
            continue;
        }
        assert_eq!(expected[*name], sha256_hex(bytes), "{name}");
    }
}

#[test]
fn json_documents() {
    let mut oracle = Oracle::start();
    let pieces = [
        "{",
        "}",
        "[",
        "]",
        ",",
        ":",
        "\"a\"",
        "\"b\": ",
        "\"",
        "\\",
        "\\n",
        "\\u00e9",
        "\\u12",
        "\\ud83d\\ude00",
        "null",
        "true",
        "false",
        "nul",
        "NaN",
        "-Infinity",
        "Infinity",
        "0",
        "-0",
        "01",
        "1.50",
        "-2e5",
        "1e999",
        "1E-7",
        "12345678901234567890123",
        "-",
        ".5",
        "1.",
        " ",
        "\n",
        "\t",
        "\r",
        "é",
        "\u{1}",
        "\u{feff}",
        "\"k\": [1, {\"x\": []}]",
        "{}",
        "/",
    ];
    let mut rng = rng(1);
    let mut documents: Vec<String> = ["", " ", "\u{feff}{}", "[1,]", "{\"a\":1,}", "{,}", "[,1]"]
        .map(str::to_owned)
        .to_vec();
    documents.extend((0..cases(20)).map(|_| rng.text(&pieces, 9)));
    for _ in 0..cases(4) {
        // A document that is nearly right.
        let good = "{\"a\": [1, 2.5, \"x\\ty\"], \"b\": {\"c\": null, \"a\": true}, \"a\": -1}\n";
        let mut characters: Vec<char> = good.chars().collect();
        let at = rng.below(characters.len());
        match rng.below(3) {
            0 => drop(characters.remove(at)),
            1 => characters.truncate(at),
            _ => characters.insert(at, *rng.pick(&['"', ',', '}', ']', ':', '\\', '\n', '0'])),
        }
        documents.push(characters.into_iter().collect());
    }
    for document in documents {
        let expected = oracle.ask(&json!({"op": "json", "text": document}));
        let actual = match loads(&document) {
            Ok(value) => json!({"text": dumps(&value)}),
            // Rust text cannot hold what Python makes of half a pair.
            Err(invalid) if invalid.message == "Lone surrogate escape" => continue,
            Err(invalid) => json!({"error": invalid.to_string()}),
        };
        assert_eq!(actual, expected, "{document:?}");
    }
}

#[test]
fn regular_expressions() {
    let mut oracle = Oracle::start();
    let pieces = [
        "a",
        "b",
        "\\d",
        "\\w",
        "\\b",
        "\\Z",
        "\\1",
        "\\2",
        "\\8",
        "\\07",
        "\\123",
        "\\400",
        "\\777",
        "\\x4",
        "\\x41",
        "\\u12",
        "\\u0041",
        "\\U0010ffff",
        "\\U00110000",
        "\\q",
        "\\N",
        "\\",
        "\\\\",
        "\\é",
        "(",
        ")",
        "(",
        ")",
        "(?:",
        "(?P<n>",
        "(?P<m>",
        "(?P=n)",
        "(?P<1>",
        "(?P<>",
        "(?P",
        "(?Px",
        "(?=",
        "(?!",
        "(?<=",
        "(?<!",
        "(?<x",
        "(?>",
        "(?#c)",
        "(?#",
        "(?i)",
        "(?i:",
        "(?-i:",
        "(?i-i:",
        "(?a-x:",
        "(?x)",
        "(?x:",
        "(?L)",
        "(?au)",
        "(?-u:",
        "(?y)",
        "(?i",
        "(?i-",
        "(?(1)",
        "(?(2)",
        "(?(n)",
        "(?(0)",
        "(?(é)",
        "(?",
        "[",
        "]",
        "[^",
        "[a-z]",
        "[z-a]",
        "[\\d-x]",
        "[]a]",
        "a-",
        "-",
        "*",
        "+",
        "?",
        "{",
        "}",
        "{2}",
        "{2,1}",
        "{,3}",
        "{1,",
        "{99999999999}",
        "|",
        "|",
        ".",
        "^",
        "$",
        " ",
        "#",
        "\n",
        "é",
        "&&",
        "<",
        ">",
        "=",
        "TOTAL\\s+\\d+",
    ];
    let mut rng = rng(2);
    let mut patterns: Vec<String> = [
        "(?<=a+)b",
        "(?<=ab|c)",
        "(?<=(a)\\1)",
        "(a)(?<=\\1)",
        "(?P<n>a)(?P<n>b)",
        "((a)",
        "(?<=(?:ab){2})",
        "(?<=a{2,3})",
        "a**",
        "a*?+",
        "(?:^)*",
        "^*",
        "x(?i)",
        "(?#c)(?i)a",
        "(?i)(?x)a b",
        "(a)(?(1)b|c|d)",
        "(?(1)b)(a)",
        "(?(1)b)",
        "(?<=(?(1)a|b))(a)",
        "(?<=$)",
        "(?P<a>(?P=a))",
        "(?x)a # (\n)",
        "(?x: a b )c",
        "(?<=(?=a*)b)",
        "(?<=\\Z\\bx)",
        "[a",
        "[\\",
        "(?P<é>x)(?P=é)",
        "(?P<a b>x)",
        "a{3}{4}",
        "(?<=((a))\\2)",
        "(?(00001)a)",
        "\\0a",
        "[\\8]",
        "(?<=(a)|b)(?<=\\1)",
        "(?i-",
        "(?-",
        "(?-)",
        "(?--:",
        "(?i-s:a)(?-sx:b)",
        "(?s-is:x)",
    ]
    .map(str::to_owned)
    .to_vec();
    patterns.extend((0..cases(60)).map(|_| rng.text(&pieces, 7)));
    // The names of characters are not known here.
    patterns.retain(|pattern| !pattern.contains("\\N{"));
    for pattern in patterns {
        let expected = oracle.ask(&json!({"op": "regex", "pattern": pattern}));
        let actual = regex_syntax::check(&pattern).err();
        assert_eq!(json!(actual), expected["error"], "{pattern:?}");
    }
}

/// A value that a schema may or may not want.
fn value(rng: &mut Rng, depth: usize) -> Value {
    let kinds = if depth == 0 { 9 } else { 11 };
    match rng.below(kinds) {
        0 => Value::Null,
        1 => json!(rng.below(2) == 0),
        2 => json!(rng.below(3)),
        3 => json!(*rng.pick(&[0.5, 1.0, -3.0, 1e20, 90000.0])),
        4 => json!(""),
        5 => json!("a'\"é\u{200b}\n"),
        6 => json!(*rng.pick(&[
            "PASS", "AC-1", "AC-1\n", "VER-A.1", "json", "regex", "[", "x"
        ])),
        7 => json!("a".repeat(64)),
        8 => json!(-1),
        9 => (0..rng.below(3)).map(|_| value(rng, depth - 1)).collect(),
        _ => json!({"name": value(rng, depth - 1), "x": value(rng, depth - 1)}),
    }
}

/// A document near what `schema` wants, with something wrong now and then.
fn document(rng: &mut Rng, schema: &Value) -> Value {
    if rng.below(12) == 0 {
        return value(rng, 2);
    }
    let one_of = schema["oneOf"].as_array().or(schema["enum"].as_array());
    if let Some(choices) = one_of {
        let choice = rng.pick(choices).clone();
        return if schema["enum"].is_array() {
            choice
        } else {
            document(rng, &choice)
        };
    }
    if !schema["const"].is_null() {
        return schema["const"].clone();
    }
    let kind = schema["type"].as_str().or(schema["type"][0].as_str());
    match kind.unwrap_or("string") {
        "object" => {
            let mut made = serde_json::Map::new();
            for (name, rule) in schema["properties"].as_object().into_iter().flatten() {
                if rng.below(6) > 0 {
                    made.insert(name.clone(), document(rng, rule));
                }
            }
            for extra in ["é x", "zz"] {
                if rng.below(12) == 0 || schema["additionalProperties"].is_object() {
                    let rule = &schema["additionalProperties"];
                    let made_up = if rule.is_object() {
                        document(rng, rule)
                    } else {
                        json!(1)
                    };
                    made.insert(extra.into(), made_up);
                }
            }
            made.into()
        }
        "array" => {
            let count = rng.below(4);
            let item = document(rng, &schema["items"]);
            let mut items: Vec<Value> = (0..count)
                .map(|_| document(rng, &schema["items"]))
                .collect();
            if count == 3 {
                items.extend([item.clone(), item]);
            }
            items.into()
        }
        "number" | "integer" => json!(*rng.pick(&[0, 1, 5, 86400, 86401])),
        "boolean" => json!(rng.below(2) == 0),
        _ if schema["pattern"].is_string() => {
            json!(*rng.pick(&["AC-1", "VER-A.1", "VER-", "AC-12\n", &"0".repeat(64)]))
        }
        _ => json!(*rng.pick(&["a", "b", "", "[", "(\\d+", "../x", "C:x", "a/b"])),
    }
}

#[test]
fn documents_against_every_schema() {
    let mut oracle = Oracle::start();
    let mut rng = rng(3);
    for name in payload::names("schemas/") {
        let schema: Value = serde_json::from_str(payload::text(name)).unwrap();
        let name = name.strip_prefix("schemas/").unwrap();
        for _ in 0..cases(1) {
            let text = document(&mut rng, &schema).to_string();
            let expected = oracle.ask(&json!({"op": "schema", "name": name, "text": text}));
            let mut actual = validation::validate_schema(&loads(&text).unwrap(), name).unwrap();
            // Python's `$` also accepted a line break at the end.
            actual.retain(|error| {
                let broken = error.strip_suffix(r"\n' does not match '^AC-[0-9]+$'");
                !broken.is_some_and(|start| start.ends_with("'AC-1") || start.ends_with("'AC-12"))
            });
            assert_eq!(json!(actual), expected["errors"], "{name} {text}");
        }
    }
}

#[test]
fn quality_configurations() {
    let mut oracle = Oracle::start();
    let mut rng = rng(4);
    let mut compare = |text: &str| {
        let expected = oracle.ask(&json!({"op": "quality", "text": text}));
        let actual = validation::validate_quality_config(&loads(text).unwrap()).unwrap();
        assert_eq!(json!(actual), expected["errors"], "{text}");
        actual.is_empty()
    };
    let mut good = 0;
    let texts = ["\"\"", "\"a\"", "\"é\\u200b'\"", "[]", "1", "null"];
    let patterns = [
        "\"(\\\\d+)\"",
        "\"[\"",
        "\"(?<=a*)\"",
        "null",
        "[]",
        "{}",
        "\"a\\n(\"",
    ];
    let limits = [
        "1",
        "NaN",
        "1e999",
        "-Infinity",
        "true",
        "\"1\"",
        "123456789012345678901234567890",
    ];
    let paths = [
        "\".\"",
        "\"..\"",
        "\"a/../b\"",
        "\"C:x\"",
        "\"/x\"",
        "\"\\\\\\\\s\"",
        "\"a..b\"",
        "3",
    ];
    for _ in 0..cases(6) {
        let mut gates = Vec::new();
        for _ in 0..rng.below(4) {
            let mut gate = vec![format!("\"name\": {}", rng.pick(&texts))];
            let command = rng.pick(&["\"x\"", "[\"x\", \"y\"]", "[]", "\"\"", "[1]", "{}"]);
            gate.push(format!("\"command\": {command}"));
            if rng.below(2) == 0 {
                gate.push(format!(
                    "\"required\": {}",
                    rng.pick(&["true", "false", "1"])
                ));
            }
            if rng.below(2) == 0 {
                gate.push(format!("\"working_directory\": {}", rng.pick(&paths)));
            }
            if rng.below(3) == 0 {
                gate.push(format!("\"timeout_seconds\": {}", rng.pick(&limits)));
            }
            if rng.below(2) == 0 {
                let kind = rng.pick(&["\"regex\"", "\"json\"", "\"xml\""]);
                let metric = rng.pick(&patterns);
                gate.push(format!(
                    "\"parser\": {{\"type\": {kind}, \"metrics\": {{\"m\": {metric}}}}}"
                ));
            }
            if rng.below(2) == 0 {
                let metric = rng.pick(&["m", "é"]);
                let (operator, limit) = (rng.pick(&["min", "max", "eq", "ne"]), rng.pick(&limits));
                gate.push(format!(
                    "\"thresholds\": {{\"{metric}\": {{\"{operator}\": {limit}}}}}"
                ));
            }
            gates.push(format!("{{{}}}", gate.join(", ")));
        }
        compare(&format!(
            "{{\"project\": \"p\", \"gates\": [{}]}}",
            gates.join(", ")
        ));
    }
    for name in payload::names("config/examples/") {
        good += usize::from(compare(payload::text(name)));
    }
    assert_eq!(good, 4);
    for text in [
        "{}",
        "{\"gates\": 3}",
        "{\"gates\": [1, []]}",
        "{\"gates\": []}",
    ] {
        assert!(!compare(text));
    }
}

#[test]
fn text_and_front_matter() {
    let mut oracle = Oracle::start();
    let mut rng = rng(5);
    let pieces = [
        "---",
        "---",
        "\n",
        "\n",
        "\n",
        "\r\n",
        "\r",
        "\u{b}",
        "\u{85}",
        "\u{2028}",
        "\u{1c}",
        " ",
        "id: x",
        "id: ",
        "name: agentic-x",
        "description: d e: f",
        "title: 'T'",
        "when_to_use: ",
        "When you",
        "Before it",
        "Élan",
        "globs: a, ,b",
        "globs: ,",
        "always: TRUE",
        "phase: p",
        ":",
        "novalue",
        "'",
        "\"",
        "\\",
        "# Title",
        "body",
        "ß",
        "é",
        "it's",
        "\t",
        "\u{200b}",
        "\u{a0}",
        "\u{ad}",
        "\u{1F600}",
        "\u{e000}",
        "\u{7f}",
        "\u{0}",
        "日本",
    ];
    for _ in 0..cases(12) {
        let sample = rng.text(&pieces, 8);
        let expected = oracle.ask(&json!({"op": "text", "text": sample}));
        let word = match text::first_word(&sample) {
            Ok(word) => json!(word),
            Err(error) => json!({"error": error.to_string()}),
        };
        assert_eq!(text::str_repr(&sample), expected["repr"], "{sample:?}");
        assert_eq!(
            json!(text::splitlines(&sample)),
            expected["lines"],
            "{sample:?}"
        );
        assert_eq!(word, expected["word"], "{sample:?}");
        let ascii: String = sample.chars().filter(char::is_ascii).collect();
        let expected = oracle.ask(&json!({"op": "text", "text": ascii}));
        assert_eq!(text::title(&ascii), expected["title"], "{ascii:?}");
        let start = "---\nid: some id\nname: n\n";
        for sample in [
            sample.clone(),
            format!("---\n{sample}"),
            format!("{start}{sample}\n---\n{sample}"),
        ] {
            let expected = oracle.ask(&json!({"op": "frontmatter", "text": sample}));
            let actual = match skills::parse_frontmatter(&sample, "label") {
                Ok((fields, body)) => json!({"fields": fields, "body": body}),
                Err(error) => json!({"error": error.to_string()}),
            };
            assert_eq!(actual, expected, "{sample:?}");
            let expected = oracle.ask(&json!({"op": "discipline", "text": sample}));
            // `load_discipline` reads a file, where every line ending is a line feed.
            let read = text::universal_newlines(sample.clone());
            let actual = match skills::parse_discipline(&read, "label", "slug") {
                Ok(found) => json!({"fields": {
                    "id": found.id, "name": found.name, "title": found.title,
                    "description": found.description, "when_to_use": found.when_to_use,
                    "globs": found.globs, "always": found.always, "phase": found.phase,
                    "body": found.body, "slug": found.slug, "summary": found.summary(),
                }}),
                Err(error) => json!({"error": error.to_string()}),
            };
            assert_eq!(actual, expected, "{sample:?}");
        }
    }
}

#[test]
fn file_name_patterns() {
    let mut oracle = Oracle::start();
    let mut rng = rng(6);
    let pieces = [
        "a", "b", "-", "!", "[", "]", "*", "?", "\\", "^", "&", ".", "é", "a-c", "c-a", "--",
    ];
    let letters = ["a", "b", "c", "-", "!", "[", "]", "\\", "^", "&", ".", "é"];
    for _ in 0..cases(20) {
        let sample = rng.text(&pieces, 7);
        let names: Vec<String> = (0..12).map(|_| rng.text(&letters, 4)).collect();
        let request = json!({"op": "fnmatch", "pattern": sample, "names": names});
        let expected = oracle.ask(&request);
        let actual: Vec<bool> = names
            .iter()
            .map(|name| pattern::fits(name, &sample))
            .collect();
        assert_eq!(json!(actual), expected["matches"], "{request}");
    }
}

#[test]
fn values_reach_other_readers() {
    let value = loads("{\"i\": -5, \"u\": 18446744073709551615, \"b\": 1e2, \"n\": NaN}").unwrap();
    let expected = json!({"i": -5, "u": u64::MAX, "b": 100.0, "n": null});
    assert_eq!(value.to_value(), expected);
    assert_eq!(Json::from(&expected).to_value(), expected);
}
