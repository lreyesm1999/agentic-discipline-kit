//! Distances over the edges between known nodes, in either direction.

use crate::model::KnowledgeEdge;
use std::collections::BTreeMap;

pub(crate) struct Neighbours<'a>(BTreeMap<&'a str, Vec<&'a str>>);

impl<'a> Neighbours<'a> {
    /// Edges with an unknown end lead nowhere and are left out.
    pub(crate) fn new(known: impl Fn(&str) -> bool, edges: &'a [KnowledgeEdge]) -> Self {
        let mut neighbours: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for edge in edges {
            let (source, target) = (edge.source.as_str(), edge.target.as_str());
            if known(source) && known(target) {
                neighbours.entry(source).or_default().push(target);
                neighbours.entry(target).or_default().push(source);
            }
        }
        Neighbours(neighbours)
    }

    /// The nodes at most `limit` steps from a root, with the steps to the nearest one.
    pub(crate) fn within<'b>(
        &'b self,
        roots: &[&'b str],
        limit: usize,
    ) -> BTreeMap<&'b str, usize> {
        let mut steps: BTreeMap<&str, usize> = roots.iter().map(|id| (*id, 0)).collect();
        let mut frontier = roots.to_vec();
        for depth in 1..=limit {
            let mut next = Vec::new();
            for id in frontier {
                for &other in self.0.get(id).into_iter().flatten() {
                    if !steps.contains_key(other) {
                        steps.insert(other, depth);
                        next.push(other);
                    }
                }
            }
            frontier = next;
        }
        steps
    }
}
