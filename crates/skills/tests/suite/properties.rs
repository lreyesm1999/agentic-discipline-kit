use crate::disk::manifest;
use adk_skills::paths::{
    check_collisions, check_id, destination_path, package_path, relative_path,
};
use adk_skills::{Catalog, Manifest};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

const FRAGMENTS: [&str; 34] = [
    "a", "b", "A", "skill", ".x", "/", "/", "/", ".", ".", "..", "../", "\\", "C:", ":", "nul",
    "NUL", "con", "com1", "~1", " ", "\0", "\n", "-", "_", "\u{e9}", "\u{202e}", "*", "?", "|",
    "agentic-", ".git", ".agentic", "@",
];

fn hostile() -> impl Strategy<Value = String> {
    vec(select(&FRAGMENTS[..]), 0..8).prop_map(|parts| parts.concat())
}

/// Skills `s0`, `s1`... with the given dependencies and conflicts.
type Graph = Vec<(BTreeSet<usize>, BTreeSet<usize>)>;

fn graph() -> impl Strategy<Value = Graph> {
    (1usize..9).prop_flat_map(|size| {
        let some = |most| proptest::collection::btree_set(0..size, 0..most);
        vec((some(3), some(2)), size)
    })
}

fn name(index: usize) -> String {
    format!("s{index}")
}

fn catalog(graph: &Graph, reversed: bool) -> Catalog {
    let names = |items: &BTreeSet<usize>| items.iter().map(|i| name(*i)).collect::<Vec<_>>();
    let mut manifests: Vec<Manifest> = graph
        .iter()
        .enumerate()
        .map(|(index, (dependencies, conflicts))| {
            let extra = json!({"dependencies": names(dependencies), "conflicts": names(conflicts)});
            Manifest::parse(&manifest(&name(index), extra)).unwrap()
        })
        .collect();
    if reversed {
        manifests.reverse();
    }
    Catalog::new(manifests, Vec::new(), BTreeMap::new(), BTreeMap::new()).unwrap()
}

/// Everything reachable from `start`, and whether any of it can reach itself.
fn reach(graph: &Graph, start: &[usize]) -> (BTreeSet<usize>, bool) {
    let closure = |from: Vec<usize>| {
        let (mut seen, mut pending) = (BTreeSet::new(), from);
        while let Some(index) = pending.pop() {
            if seen.insert(index) {
                pending.extend(&graph[index].0);
            }
        }
        seen
    };
    let all = closure(start.to_vec());
    let cyclic = all
        .iter()
        .any(|index| closure(graph[*index].0.iter().copied().collect()).contains(index));
    (all, cyclic)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn resolution_is_deterministic_and_dependency_ordered(
        graph in graph(),
        picks in vec(any::<prop::sample::Index>(), 0..5),
    ) {
        let start: Vec<usize> = picks.iter().map(|pick| pick.index(graph.len())).collect();
        let requested: Vec<String> = start.iter().map(|index| name(*index)).collect();
        let (one, other) = (catalog(&graph, false), catalog(&graph, true));
        let resolved = one.resolve(&requested);
        prop_assert_eq!(&resolved, &other.resolve(&requested));

        let (needed, cyclic) = reach(&graph, &start);
        match resolved {
            Ok(resolution) => {
                prop_assert!(!cyclic);
                let order: Vec<&str> = resolution.skills.iter().map(|s| s.id.as_str()).collect();
                let distinct: BTreeSet<String> = order.iter().map(|id| id.to_string()).collect();
                prop_assert_eq!(distinct.len(), order.len());
                prop_assert_eq!(distinct, needed.iter().map(|i| name(*i)).collect());
                let position = |id: &str| order.iter().position(|other| *other == id).unwrap();
                for skill in &resolution.skills {
                    for dependency in &skill.dependencies {
                        prop_assert!(position(dependency) < position(&skill.id));
                    }
                    // Every conflict inside the set is reported, never dropped.
                    for conflict in &skill.conflicts {
                        let pair = (skill.id.clone(), conflict.clone());
                        prop_assert!(
                            *conflict == skill.id
                                || !order.contains(&conflict.as_str())
                                || resolution.one_sided_conflicts.contains(&pair)
                        );
                    }
                }
            }
            Err(error) if error.code == "DEPENDENCY_CYCLE" => prop_assert!(cyclic),
            Err(error) => prop_assert_eq!(error.code, "SKILL_CONFLICT"),
        }
    }

    #[test]
    fn no_accepted_path_escapes_the_root(value in hostile()) {
        for accepted in [relative_path(&value), package_path(&value), destination_path(&value)]
            .into_iter()
            .flatten()
        {
            // Both readings of a path: this system's, and Windows'.
            let parts: Vec<_> = Path::new(&accepted).components().collect();
            prop_assert!(!parts.is_empty());
            prop_assert!(parts.iter().all(|part| matches!(part, Component::Normal(_))));
            prop_assert!(!accepted.contains(['\\', ':', '\0']));
            for part in accepted.split('/') {
                prop_assert!(!part.is_empty() && !part.ends_with(['.', ' ']));
            }
            prop_assert_eq!(relative_path(&accepted), Ok(accepted.clone()));
        }
        if let Ok(id) = check_id(&value) {
            prop_assert!(package_path(id).is_ok());
            prop_assert!(!id.starts_with("agentic-"));
        }
    }

    #[test]
    fn accepted_sets_of_paths_fit_where_names_ignore_case(
        paths in vec(vec(select(&["a", "A", "b", "c"][..]), 1..4), 1..6),
    ) {
        let paths: Vec<String> = paths.iter().map(|parts| parts.join("/")).collect();
        let lower: Vec<String> = paths.iter().map(|path| path.to_lowercase()).collect();
        let distinct: BTreeSet<&String> = lower.iter().collect();
        let nested = lower
            .iter()
            .any(|one| lower.iter().any(|other| other.starts_with(&format!("{one}/"))));
        let fits = check_collisions(paths.iter().map(String::as_str)).is_ok();
        prop_assert!(!fits || (distinct.len() == paths.len() && !nested));
    }
}
