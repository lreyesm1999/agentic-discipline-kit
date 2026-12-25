//! `json.dumps` as v2 calls it for people: with spaces, and with an indent of two.

use crate::json::{number_text, write_string};
use serde_json::Value;

/// `json.dumps(value, sort_keys=True)`.
pub fn dumps_sorted(value: &Value) -> String {
    let mut out = String::new();
    write(&mut out, value, None, true);
    out
}

/// `json.dumps(value, indent=2)`: the keys keep their order.
pub fn dumps_indented(value: &Value) -> String {
    let mut out = String::new();
    write(&mut out, value, Some(0), false);
    out
}

/// Starts the next item: on its own line with an indent, and after a space without one.
fn separate(out: &mut String, first: bool, depth: Option<usize>) {
    match (first, depth) {
        (true, None) => {}
        (false, None) => out.push_str(", "),
        (_, Some(depth)) => {
            out.push_str(if first { "\n" } else { ",\n" });
            out.push_str(&"  ".repeat(depth));
        }
    }
}

fn close(out: &mut String, bracket: char, depth: Option<usize>) {
    if let Some(depth) = depth {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    }
    out.push(bracket);
}

fn write(out: &mut String, value: &Value, depth: Option<usize>, sort: bool) {
    let below = depth.map(|depth| depth + 1);
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => out.push_str(&number_text(number)),
        Value::String(text) => write_string(out, text),
        Value::Array(items) if items.is_empty() => out.push_str("[]"),
        Value::Object(map) if map.is_empty() => out.push_str("{}"),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                separate(out, index == 0, below);
                write(out, item, below, sort);
            }
            close(out, ']', depth);
        }
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            if sort {
                entries.sort_by_key(|(key, _)| *key);
            }
            out.push('{');
            for (index, (key, item)) in entries.into_iter().enumerate() {
                separate(out, index == 0, below);
                write_string(out, key);
                out.push_str(": ");
                write(out, item, below, sort);
            }
            close(out, '}', depth);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn both_forms_are_those_of_python() {
        let value = json!({"b": [1, 2.0, {}], "a": {"ñ": null, "t": [true, []]}});
        assert_eq!(
            dumps_sorted(&value),
            r#"{"a": {"t": [true, []], "\u00f1": null}, "b": [1, 2.0, {}]}"#
        );
        assert_eq!(
            dumps_indented(&value),
            "{\n  \"b\": [\n    1,\n    2.0,\n    {}\n  ],\n  \"a\": {\n    \"\\u00f1\": null,\n    \"t\": [\n      true,\n      []\n    ]\n  }\n}"
        );
    }
}
