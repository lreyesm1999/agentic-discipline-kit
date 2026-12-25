//! `skills.py`: the disciplines and what each one says about when it applies.

use crate::error::{Result, agentic};
use crate::payload;
use crate::text::{rstrip, splitlines, str_repr, strip, title};

const FENCE: &str = "---";
const REQUIRED_KEYS: [&str; 3] = ["id", "name", "description"];

/// `Discipline`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discipline {
    pub id: String,
    pub name: String,
    pub title: String,
    pub description: String,
    pub when_to_use: String,
    pub globs: Vec<String>,
    pub always: bool,
    pub phase: String,
    pub body: String,
    pub slug: String,
}

impl Discipline {
    pub fn glob_list(&self) -> String {
        self.globs.join(",")
    }

    /// What it is and when to use it in one text, for tools with a single field.
    pub fn summary(&self) -> String {
        let trigger = &self.when_to_use;
        let mut letters = trigger.chars();
        let Some(first) = letters.next() else {
            return self.description.clone();
        };
        let openers = ["When ", "Before ", "After ", "During "];
        let lower = format!("{}{}", first.to_lowercase(), letters.as_str());
        let clause = if openers.iter().any(|opener| trigger.starts_with(opener)) {
            format!("Use {lower}")
        } else {
            format!("Use when: {lower}")
        };
        format!("{} {clause}", self.description)
    }
}

/// The fields before a document, in the order in which it has them.
pub type Fields = Vec<(String, String)>;

fn field<'a>(fields: &'a Fields, key: &str) -> Option<&'a str> {
    let found = fields.iter().find(|(name, _)| name == key);
    found.map(|(_, value)| value.as_str())
}

/// `_unquote`.
fn unquote(value: &str) -> &str {
    let inside = |quote| value.strip_prefix(quote)?.strip_suffix(quote);
    inside('\'').or_else(|| inside('"')).unwrap_or(value)
}

/// `parse_frontmatter`.
pub fn parse_frontmatter(text: &str, label: &str) -> Result<(Fields, String)> {
    let lines = splitlines(text);
    if lines.first().is_none_or(|line| strip(line) != FENCE) {
        return Ok((Fields::new(), text.to_owned()));
    }
    let mut fields = Fields::new();
    for (index, line) in lines.iter().enumerate().skip(1) {
        if strip(line) == FENCE {
            let body = lines[index + 1..].join("\n");
            return Ok((fields, body.trim_start_matches('\n').to_owned()));
        }
        if strip(line).is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            let line = str_repr(line);
            return agentic(format!("invalid frontmatter line in {label}: {line}"));
        };
        let (key, value) = (strip(key), unquote(strip(value)).to_owned());
        match fields.iter_mut().find(|(name, _)| name == key) {
            Some(known) => known.1 = value,
            None => fields.push((key.to_owned(), value)),
        }
    }
    agentic(format!("unterminated frontmatter in {label}"))
}

/// `render_frontmatter`.
pub fn render_frontmatter(fields: &[(&str, String)]) -> String {
    let mut text = format!("{FENCE}\n");
    for (key, value) in fields {
        let quoted = value.starts_with(['*', '[', '{', '&', '!', '#']) || value.contains(": ");
        let quote = if quoted { "'" } else { "" };
        text += &format!("{key}: {quote}{value}{quote}\n");
    }
    text + FENCE + "\n"
}

/// `load_discipline`, of a text that was already read.
pub fn parse_discipline(text: &str, label: &str, slug: &str) -> Result<Discipline> {
    let (fields, body) = parse_frontmatter(text, label)?;
    let given = |key: &str| field(&fields, key);
    let missing: Vec<&str> = REQUIRED_KEYS
        .into_iter()
        .filter(|key| given(key).is_none_or(str::is_empty))
        .collect();
    if !missing.is_empty() {
        let missing = missing.join(", ");
        return agentic(format!(
            "discipline {label} is missing frontmatter keys: {missing}"
        ));
    }
    let text = |key: &str, otherwise: &str| given(key).unwrap_or(otherwise).to_owned();
    let id = text("id", "");
    let globs = text("globs", "**");
    let globs: Vec<String> = globs
        .split(',')
        .map(strip)
        .filter(|glob| !glob.is_empty())
        .map(str::to_owned)
        .collect();
    let mut lines = splitlines(strip(&body));
    if lines.first().is_some_and(|line| line.starts_with("# ")) {
        lines.remove(0);
    }
    Ok(Discipline {
        title: text("title", &title(&id)),
        id,
        name: text("name", ""),
        description: text("description", ""),
        when_to_use: text("when_to_use", ""),
        globs: if globs.is_empty() {
            vec!["**".into()]
        } else {
            globs
        },
        always: text("always", "").to_lowercase() == "true",
        phase: text("phase", "implementation"),
        body: format!("{}\n", strip(&lines.join("\n"))),
        slug: slug.to_owned(),
    })
}

/// `load_disciplines`.
pub fn load_disciplines() -> Result<Vec<Discipline>> {
    payload::names("disciplines/")
        .map(|name| {
            let slug = name.split('/').nth(1).unwrap_or_default();
            parse_discipline(payload::text(name), name, slug)
        })
        .collect()
}

/// `load_constitution`.
pub fn load_constitution() -> String {
    let core = payload::text("agentic/constitution/CORE.md");
    format!("{}\n", rstrip(core))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_payload_has_every_discipline_once() {
        let disciplines = load_disciplines().unwrap();
        assert_eq!(disciplines.len(), crate::readiness::EXPECTED_DISCIPLINES);
        let mut ids: Vec<&str> = disciplines.iter().map(|d| d.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), disciplines.len());
    }
}
