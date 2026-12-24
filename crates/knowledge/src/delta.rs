//! What changed between two selections, for a reader that already has the first.

use crate::contradictions::{Contradiction, Notice};
use crate::select::Selection;
use std::collections::BTreeMap;

/// Ids are sorted. The content of added and changed items is in the newer selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delta {
    /// The selections compared, by [`Selection::id`]. A reader that does not hold `from`
    /// needs the whole selection.
    pub from: String,
    pub to: String,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// Items whose content hash differs: the node changed, or what is shown of it.
    pub changed: Vec<String>,
    pub added_conflicts: Vec<Contradiction>,
    pub removed_conflicts: Vec<Contradiction>,
    pub added_notices: Vec<Notice>,
    pub removed_notices: Vec<Notice>,
}

impl Delta {
    pub fn between(from: &Selection, to: &Selection) -> Delta {
        let hashes = |selection: &Selection| -> BTreeMap<String, String> {
            let items = selection.items.iter();
            items
                .map(|i| (i.id.clone(), i.content_hash.clone()))
                .collect()
        };
        let (old, new) = (hashes(from), hashes(to));
        let absent = |ids: &BTreeMap<String, String>, other: &BTreeMap<String, String>| {
            let ids = ids.keys().filter(|id| !other.contains_key(*id));
            ids.cloned().collect()
        };
        Delta {
            from: from.id(),
            to: to.id(),
            added: absent(&new, &old),
            removed: absent(&old, &new),
            changed: new
                .iter()
                .filter(|(id, hash)| old.get(*id).is_some_and(|h| h != *hash))
                .map(|(id, _)| id.clone())
                .collect(),
            added_conflicts: missing(&to.conflicts, &from.conflicts),
            removed_conflicts: missing(&from.conflicts, &to.conflicts),
            added_notices: missing(&to.notices, &from.notices),
            removed_notices: missing(&from.notices, &to.notices),
        }
    }
}

fn missing<T: Clone + PartialEq>(items: &[T], other: &[T]) -> Vec<T> {
    let items = items.iter().filter(|i| !other.contains(i));
    items.cloned().collect()
}
