//! Which agents could start an installed skill without being asked to.
//!
//! Each agent looks in its own places and obeys its own switch, so the answer depends on
//! where a skill goes. The tables follow the documentation of each agent, and for Codex
//! also its source, as of 2026-12-24. An agent can change, and a person can have settings
//! of their own: this describes the files we install, not what a given agent will do.

use crate::disk::{Found, read_below};
use crate::error::SkillError;
use crate::lock::Lockfile;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// What an agent obeys.
enum Switch {
    /// `disable-model-invocation: true` in the frontmatter of `SKILL.md`.
    Frontmatter,
    /// `allow_implicit_invocation: false` under `policy` in `agents/openai.yaml`. It is
    /// the only switch of Codex, which ignores the one in the frontmatter.
    OpenAiYaml,
    /// Its documentation gives no way to turn this off.
    None,
}

struct Agent {
    name: &'static str,
    /// Project directories it reads, at the root of the project or further down.
    reads: &'static [&'static str],
    switch: Switch,
}

const AGENTS: [Agent; 4] = [
    Agent {
        name: "Codex",
        reads: &[".agents/skills", ".codex/skills"],
        switch: Switch::OpenAiYaml,
    },
    Agent {
        name: "Cursor",
        reads: &[
            ".cursor/skills",
            ".agents/skills",
            ".claude/skills",
            ".codex/skills",
        ],
        switch: Switch::Frontmatter,
    },
    Agent {
        name: "Antigravity",
        reads: &[".agents/skills", ".agent/skills"],
        switch: Switch::None,
    },
    Agent {
        name: "Claude Code",
        reads: &[".claude/skills"],
        switch: Switch::Frontmatter,
    },
];

/// One warning for each way in which the files of `roots` can become active unasked.
/// `files` holds the content of every file by its path in the project.
pub(crate) fn warnings(roots: &[String], files: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let mut found = BTreeSet::new();
    for root in roots {
        if readers(root).next().is_none() {
            found.insert(format!(
                "It is not known which agents read {root}, nor whether they start skills on their own"
            ));
        }
    }
    for (path, content) in files {
        // Some agents also look for skills inside a skill.
        let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
        if !name.eq_ignore_ascii_case("SKILL.md") {
            continue;
        }
        for agent in readers(directory) {
            let (switch, off) = match agent.switch {
                Switch::Frontmatter => (path.clone(), frontmatter_forbids(content)),
                Switch::OpenAiYaml => {
                    let path = format!("{directory}/agents/openai.yaml");
                    let off = files.get(&path).is_some_and(|yaml| policy_forbids(yaml));
                    (path, off)
                }
                Switch::None => {
                    let root = roots.iter().find(|root| inside(directory, root));
                    let root = root.map_or(directory, String::as_str);
                    found.insert(format!(
                        "{} can start the skills in {root} on its own: it has no known way to turn that off",
                        agent.name
                    ));
                    continue;
                }
            };
            if !off {
                found.insert(format!(
                    "{} can start {directory} on its own: {switch} does not clearly turn that off",
                    agent.name
                ));
            }
        }
    }
    found.into_iter().collect()
}

/// The [`warnings`] about the skills of `lock` as they will be in `project` once the files
/// in `written` have the content given there.
pub(crate) fn warnings_of(
    project: &Path,
    lock: &Lockfile,
    written: &BTreeMap<String, Vec<u8>>,
) -> Result<Vec<String>, SkillError> {
    let mut roots: Vec<String> = Vec::new();
    for (id, skill) in &lock.skills {
        for destination in &skill.destinations {
            let root = destination.strip_suffix(&format!("/{id}"));
            let root = root.unwrap_or(destination).to_string();
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
    }
    let mut files = BTreeMap::new();
    for file in lock.managed_files() {
        // The others decide nothing, so there is no need to be able to read them.
        let path = file.path.to_ascii_lowercase();
        if !path.ends_with("/skill.md") && !path.ends_with("/agents/openai.yaml") {
            continue;
        }
        let content = match written.get(&file.path) {
            Some(content) => content.clone(),
            None => match read_below(project, &file.path)? {
                Found::File(bytes) => bytes,
                Found::Missing => continue,
                // An agent may read what is there even if we do not.
                Found::Blocked(_) => Vec::new(),
            },
        };
        files.insert(file.path, content);
    }
    Ok(warnings(&roots, &files))
}

/// The agents that look for skills in `directory`.
fn readers(directory: &str) -> impl Iterator<Item = &'static Agent> {
    // Some file systems ignore case, so a different spelling reaches the same agent.
    let directory = format!("/{}/", directory.to_ascii_lowercase());
    AGENTS.iter().filter(move |agent| {
        let mut reads = agent.reads.iter();
        reads.any(|root| directory.contains(&format!("/{root}/")))
    })
}

fn inside(path: &str, root: &str) -> bool {
    path.strip_prefix(root)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn frontmatter_forbids(content: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(content) else {
        return false;
    };
    let mut lines = text.lines();
    if lines.next() != Some("---") {
        return false;
    }
    let mut block = Vec::new();
    for line in lines {
        if line == "---" {
            let fields = plain_yaml(block.into_iter());
            let value = fields.and_then(|mut fields| fields.remove("disable-model-invocation"));
            return value.is_some_and(|value| ["true", "True", "TRUE"].contains(&value));
        }
        block.push(line);
    }
    false
}

fn policy_forbids(content: &[u8]) -> bool {
    let text = std::str::from_utf8(content).ok();
    let fields = text.and_then(|text| plain_yaml(text.lines()));
    let value = fields.and_then(|mut fields| fields.remove("policy/allow_implicit_invocation"));
    value.is_some_and(|value| ["false", "False", "FALSE"].contains(&value))
}

/// Read the plainest form of YAML: one `key: value` on each line, at most one level deep,
/// as `key` or `key/inner`. `None` for anything else.
///
/// An agent drops the whole block, and the switch with it, if it is not valid YAML. So it
/// is not enough to find the line with the switch: the rest has to be understood too. What
/// this does not understand is reported, which at worst is one warning too many.
fn plain_yaml<'a>(lines: impl Iterator<Item = &'a str>) -> Option<BTreeMap<String, &'a str>> {
    let mut fields = BTreeMap::new();
    // The last key without a value, and how far the lines below it are indented.
    let mut parent: Option<(&str, usize)> = None;
    for line in lines {
        let text = line.trim_start_matches(' ');
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let (key, rest) = text.split_once(':')?;
        let word = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        if key.is_empty() || !key.chars().all(word) || !(rest.is_empty() || rest.starts_with(' ')) {
            return None;
        }
        let value = scalar(rest.trim_matches(' '))?;
        let indent = line.len() - text.len();
        let name = if indent == 0 {
            parent = value.is_empty().then_some((key, 0));
            key.to_string()
        } else {
            let (above, expected) = parent.as_mut()?;
            if *expected == 0 {
                *expected = indent;
            }
            if *expected != indent {
                return None;
            }
            format!("{above}/{key}")
        };
        if fields.insert(name, value).is_some() {
            return None;
        }
    }
    Some(fields)
}

/// A value on one line, without its comment. Quotes stay, since `"true"` is not `true`.
fn scalar(value: &str) -> Option<&str> {
    if value.starts_with('"') {
        return serde_json::from_str::<String>(value)
            .is_ok()
            .then_some(value);
    }
    let value = match value.split_once(" #") {
        _ if value.starts_with('#') => "",
        Some((value, _)) => value.trim_end_matches(' '),
        None => value,
    };
    let special = "!&*?|>%@`\"'{}[],-:";
    let clear = !value.starts_with(|c| special.contains(c))
        && !value.contains(": ")
        && !value.ends_with(':')
        && !value.contains(char::is_control);
    clear.then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_frontmatter_forbids() {
        for (text, forbids) in [
            (
                "---\nname: one\ndisable-model-invocation: true\n---\n",
                true,
            ),
            (
                "---\r\ndisable-model-invocation: True # why\r\n---\r\n",
                true,
            ),
            (
                "---\ndescription: \"a: b\"\n\n# note\ndisable-model-invocation: true\n---",
                true,
            ),
            (
                "---\nmetadata:\n  a: b\ndisable-model-invocation: true\n---\n",
                true,
            ),
            ("---\ndisable-model-invocation: false\n---\n", false),
            ("---\ndisable-model-invocation: \"true\"\n---\n", false),
            ("---\ndisable-model-invocation:true\n---\n", false),
            ("---\ndisable_model_invocation: true\n---\n", false),
            (
                "---\nmetadata:\n  disable-model-invocation: true\n---\n",
                false,
            ),
            // Not a frontmatter at all.
            ("disable-model-invocation: true\n", false),
            ("\n---\ndisable-model-invocation: true\n---\n", false),
            ("\u{feff}---\ndisable-model-invocation: true\n---\n", false),
            ("---\ndisable-model-invocation: true\n", false),
            (
                "---\nname: one\n---\ndisable-model-invocation: true\n---\n",
                false,
            ),
            // Not plain enough to judge.
            ("---\n: a\ndisable-model-invocation: true\n---\n", false),
            // Invalid as a whole, so agents drop the switch as well.
            (
                "---\ndescription: for A: B\ndisable-model-invocation: true\n---\n",
                false,
            ),
            (
                "---\ndescription: \"a\" b\ndisable-model-invocation: true\n---\n",
                false,
            ),
            (
                "---\ndescription: a:\ndisable-model-invocation: true\n---\n",
                false,
            ),
            ("---\n- a\ndisable-model-invocation: true\n---\n", false),
            (
                "---\ntags: [a\ndisable-model-invocation: true\n---\n",
                false,
            ),
            (
                "---\ntags: a\tb\ndisable-model-invocation: true\n---\n",
                false,
            ),
            (
                "---\n  name: one\ndisable-model-invocation: true\n---\n",
                false,
            ),
            (
                "---\nname: one\n  a: b\ndisable-model-invocation: true\n---\n",
                false,
            ),
            (
                "---\nm:\n  a: b\n   c: d\ndisable-model-invocation: true\n---\n",
                false,
            ),
            (
                "---\ndisable-model-invocation: false\ndisable-model-invocation: true\n---\n",
                false,
            ),
        ] {
            assert_eq!(frontmatter_forbids(text.as_bytes()), forbids, "{text}");
        }
        assert!(!frontmatter_forbids(
            b"---\nname: \xff\ndisable-model-invocation: true\n---\n"
        ));
    }

    #[test]
    fn only_a_clear_policy_forbids() {
        for (text, forbids) in [
            ("policy:\n  allow_implicit_invocation: false\n", true),
            (
                "interface:\n  display_name: \"One\"\n\npolicy: # ours\r\n  allow_implicit_invocation: FALSE # not true\r\n",
                true,
            ),
            ("policy:\n  allow_implicit_invocation: true\n", false),
            ("policy:\n  allow_implicit_invocation: \"false\"\n", false),
            ("policy:\n  allow_implicit_invocation:\n    false\n", false),
            ("policy:\n# allow_implicit_invocation: false\n", false),
            ("allow_implicit_invocation: false\n", false),
            ("other:\n  allow_implicit_invocation: false\n", false),
            ("interface: {}\n", false),
            ("", false),
        ] {
            assert_eq!(policy_forbids(text.as_bytes()), forbids, "{text}");
        }
    }
}
