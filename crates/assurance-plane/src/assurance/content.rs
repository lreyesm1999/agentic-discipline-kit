//! What a change says, whatever its files are called: the words of the names in the lines it
//! adds. A path tells where a change is, and `access/access.py` hides that it is about who may
//! do what.

use crate::baseline::{Baseline, Original};
use crate::start::is_document;
use crate::work::is_test;
use adk_assurance_store::Result;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// The words that speak of each signal of the policy rules. They are whole words of a name:
/// `grant_until` says `grant`, and `trace` does not say `race`. Common ones, such as `token`,
/// `session` or `delete`, are left out: they say nothing about the change.
const WORDS: [(&str, &[&str]); 7] = [
    (
        "auth",
        &[
            "permission",
            "permissions",
            "grant",
            "grants",
            "granted",
            "deny",
            "denied",
            "denial",
            "denials",
            "authorize",
            "authorized",
            "authorization",
            "authenticate",
            "authenticated",
            "authentication",
            "login",
            "oauth",
            "jwt",
            "acl",
        ],
    ),
    (
        "money",
        &[
            "price",
            "prices",
            "invoice",
            "invoices",
            "payment",
            "payments",
            "salary",
            "wage",
            "wages",
            "payslip",
            "payslips",
            "balance",
            "balances",
            "currency",
            "currencies",
            "refund",
            "refunds",
            "tax",
            "taxes",
            "money",
            "billing",
            "cents",
        ],
    ),
    (
        "migration",
        &["migrate", "migrates", "migrated", "migration", "migrations"],
    ),
    (
        "concurrency",
        &[
            "mutex",
            "semaphore",
            "thread",
            "threads",
            "threading",
            "concurrent",
            "deadlock",
        ],
    ),
    (
        "security",
        &[
            "password",
            "passwords",
            "secret",
            "secrets",
            "credential",
            "credentials",
            "encrypt",
            "encrypted",
            "decrypt",
            "decrypted",
            "sanitize",
        ],
    ),
    (
        "destructive",
        &["rmtree", "truncate", "purge", "purges", "purged"],
    ),
    ("crypto", &["cipher", "ciphers", "hmac", "rsa", "aes"]),
];

/// Fewer than this in a whole change is a mention, and not what the change is about.
const ENOUGH: usize = 10;

/// The words of the names in a text, in lower case: `payAmount_due` has three.
fn words(text: &str) -> Vec<String> {
    let (mut found, mut word, mut lower) = (Vec::new(), String::new(), false);
    for letter in text.chars() {
        let begins = letter.is_ascii_uppercase() && lower;
        if (begins || !letter.is_ascii_alphabetic()) && !word.is_empty() {
            found.push(std::mem::take(&mut word));
        }
        if letter.is_ascii_alphabetic() {
            word.push(letter.to_ascii_lowercase());
        }
        lower = letter.is_ascii_lowercase();
    }
    if !word.is_empty() {
        found.push(word);
    }
    found
}

/// The lines of `now` that `before` does not have, however they moved.
fn added<'a>(before: &str, now: &'a str) -> Vec<&'a str> {
    let mut known: HashMap<&str, usize> = HashMap::new();
    for line in before.lines() {
        *known.entry(line.trim()).or_default() += 1;
    }
    now.lines()
        .filter(|line| match known.get_mut(line.trim()) {
            Some(left) if *left > 0 => {
                *left -= 1;
                false
            }
            _ => true,
        })
        .collect()
}

/// The signals that the change raises by what it says, and in which files. Tests and
/// documents speak of everything, so they are not read.
pub fn signals(
    baseline: &Baseline,
    workspace: &Path,
    paths: &[String],
) -> Result<BTreeMap<&'static str, Vec<String>>> {
    let mut said: BTreeMap<&'static str, (usize, Vec<String>)> = BTreeMap::new();
    for path in paths {
        if is_test(path) || is_document(path) {
            continue;
        }
        // A file that went away adds nothing, and neither does one that is not text.
        let Ok(now) = std::fs::read_to_string(workspace.join(path)) else {
            continue;
        };
        let before = match baseline.original(path)? {
            Original::Absent => String::new(),
            Original::Content(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            // All that can be said is about lines that may have been there already.
            Original::Unknown => continue,
        };
        let words = words(&added(&before, &now).join("\n"));
        for (signal, named) in WORDS {
            let times = words.iter().filter(|word| named.contains(&word.as_str()));
            let times = times.count();
            if times > 0 {
                let (total, files) = said.entry(signal).or_default();
                *total += times;
                files.push(path.clone());
            }
        }
    }
    said.retain(|_, (total, _)| *total >= ENOUGH);
    Ok(said
        .into_iter()
        .map(|(signal, (_, files))| (signal, files))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_read_by_its_words() {
        assert_eq!(
            words("def grant_until(payAmount, JWT2x): # Traced"),
            [
                "def", "grant", "until", "pay", "amount", "jwt", "x", "traced"
            ]
        );
        assert!(words("  12 _ ").is_empty());
    }

    #[test]
    fn a_line_is_added_as_many_times_as_it_is_new() {
        assert_eq!(added("a\n  b\n", "b\nc\na\nb\n"), ["c", "b"]);
        assert!(added("a\nb", "b\n\ta").is_empty());
    }
}
