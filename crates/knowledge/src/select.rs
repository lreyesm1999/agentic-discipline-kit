//! Selection of context for one task under a byte budget.
//!
//! What the caller marks as mandatory is delivered whole, or the selection is refused
//! with the reason or the size it needs. Ranking, deduplication and levels touch only
//! the rest, and whatever stays out is listed with its reason.

use crate::contract::{BYTES_PER_TOKEN, ContextContract};
use crate::contradictions::{Contradiction, Notice, NoticeKind, detect};
use crate::firewall::{ExclusionReason, exclusion};
use crate::graph::Neighbours;
use crate::model::{EpistemicType, KnowledgeEdge, KnowledgeNode, NodeStatus};
use crate::view::{Level, Mandatory, at_level, whole};
use adk_assurance::ControlError;
use adk_assurance::json::{digest, encode, object, py_blank, py_isspace};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// The task the context is for. It is mandatory whether or not it is marked.
    pub root: &'a str,
    pub nodes: &'a [KnowledgeNode],
    pub edges: &'a [KnowledgeEdge],
    /// The caller's marks, by node id. They are kept apart from the nodes so that no
    /// imported field can set one.
    pub mandatory: &'a BTreeMap<String, Mandatory>,
    pub contract: &'a ContextContract,
    /// Bytes of the encoded items, conflicts and notices. See [`Selection::bytes`].
    pub budget_bytes: usize,
    /// How optional items are shown.
    pub level: Level,
}

/// What the caller knows about a node and the node cannot say of itself. The defaults are
/// those of [`select`].
pub trait Presenter {
    /// How a mandatory item is shown.
    fn mandatory(&self, node: &KnowledgeNode, mark: Mandatory) -> Value {
        whole(node, mark)
    }

    /// How an optional item is shown.
    fn optional(&self, node: &KnowledgeNode, level: Level) -> Value {
        at_level(node, level)
    }

    /// Whether a mandatory item is delivered although the firewall bars it. A caller that
    /// says so has to show it as barred.
    fn delivers_barred(&self, _node: &KnowledgeNode, _reason: ExclusionReason) -> bool {
        false
    }

    /// Whether the owner has looked at a conflict and both sides stand. It is not reported.
    fn is_agreed(&self, _conflict: &Contradiction) -> bool {
        false
    }
}

struct Plain;

impl Presenter for Plain {}

/// Why an item is not in a selection.
#[derive(Debug, Clone, PartialEq)]
pub enum Reason {
    Firewall(ExclusionReason),
    /// Uncertain knowledge, under a contract that does not take it.
    BlockingUncertainty,
    /// Further from the root than the contract's depth, or not connected to it.
    OutOfReach,
    /// It says what a better ranked item says.
    Duplicate {
        of: String,
    },
    /// The bytes it would have added did not fit.
    Budget {
        bytes: usize,
    },
}

impl fmt::Display for Reason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reason::Firewall(reason) => reason.fmt(formatter),
            Reason::BlockingUncertainty => {
                formatter.write_str("blocking uncertainty excluded by contract")
            }
            Reason::OutOfReach => formatter.write_str("out of reach of the root"),
            Reason::Duplicate { of } => write!(formatter, "duplicate of {of}"),
            Reason::Budget { bytes } => write!(formatter, "budget: needs {bytes} more bytes"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub mandatory: Option<Mandatory>,
    /// The rank of an optional item. Not a probability; mandatory items have none.
    pub score: Option<f64>,
    /// The item's sources, and those of the duplicates it stands for.
    pub source_ids: Vec<String>,
    pub view: Value,
    /// Length of the encoded view.
    pub bytes: usize,
    /// Hash of the node and of what is shown of it: it changes with either.
    pub content_hash: String,
}

/// A type the contract or the task asks for and the selection does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unmet {
    pub kind: String,
    /// Some item of the type was admitted and did not fit; otherwise there was none.
    pub by_budget: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Selection {
    pub root: String,
    pub contract: String,
    pub level: Level,
    /// The root, the other mandatory items by id, then the optional ones by rank.
    pub items: Vec<Item>,
    /// Every other node of the request, once, by id.
    pub excluded: Vec<(String, Reason)>,
    pub unmet: Vec<Unmet>,
    /// Uncertain nodes within reach or mandatory, selected or not, by id.
    pub blocking_unknowns: Vec<String>,
    /// The conflicts and notices about a selected item.
    pub conflicts: Vec<Contradiction>,
    pub notices: Vec<Notice>,
    pub budget_bytes: usize,
    /// UTF-8 bytes of the encoded items, conflicts and notices: the measure of the
    /// control plane, and the only one that decides. The list of exclusions is an audit
    /// record and is not counted.
    pub bytes: usize,
    /// The part of `bytes` that no budget may drop.
    pub mandatory_bytes: usize,
}

impl Selection {
    /// An estimate for display. It decides nothing.
    pub fn estimated_tokens(&self) -> usize {
        self.bytes.div_ceil(BYTES_PER_TOKEN)
    }

    /// The version of this context: equal ids deliver equal content.
    pub fn id(&self) -> String {
        let items = self.items.iter().map(|i| i.content_hash.as_str());
        let content = object([
            ("root", self.root.as_str().into()),
            ("contract", self.contract.as_str().into()),
            ("level", self.level.as_str().into()),
            ("items", items.collect()),
            (
                "conflicts",
                self.conflicts.iter().map(Contradiction::to_json).collect(),
            ),
            (
                "notices",
                self.notices.iter().map(Notice::to_json).collect(),
            ),
        ]);
        format!("CTX-{}", digest(&content)[..12].to_uppercase())
    }
}

/// Why there is no selection at all.
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    /// The mandatory content does not fit. `needed` is the smallest budget that works.
    Budget {
        needed: usize,
        budget: usize,
    },
    /// The firewall would keep these mandatory items out, by id.
    Excluded(Vec<(String, ExclusionReason)>),
    Invalid(ControlError),
}

impl From<ControlError> for Refusal {
    fn from(error: ControlError) -> Refusal {
        Refusal::Invalid(error)
    }
}

impl From<Refusal> for ControlError {
    fn from(refusal: Refusal) -> ControlError {
        match refusal {
            Refusal::Budget { needed, budget } => ControlError::new(
                "CONTEXT_BUDGET",
                format!("Mandatory context needs {needed} bytes and the budget is {budget}"),
            ),
            Refusal::Excluded(items) => {
                let items: Vec<String> = items.iter().map(|(i, r)| format!("{i} ({r})")).collect();
                let message = format!(
                    "The firewall excludes mandatory items: {}",
                    items.join(", ")
                );
                ControlError::new("MANDATORY_EXCLUDED", message)
            }
            Refusal::Invalid(error) => error,
        }
    }
}

pub fn select(request: &Request<'_>) -> Result<Selection, Refusal> {
    select_as(request, &Plain)
}

/// [`select`], with the caller's own views. They are what the budget measures.
pub fn select_as(request: &Request<'_>, presenter: &dyn Presenter) -> Result<Selection, Refusal> {
    // Conflicts are looked for among all the nodes: one with an excluded node still
    // concerns the reader of the selected one.
    let mut detection = detect(request.nodes, request.edges)?;
    detection
        .conflicts
        .retain(|conflict| !presenter.is_agreed(conflict));
    let nodes: BTreeMap<&str, &KnowledgeNode> =
        request.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let marked = request.mandatory.keys().map(String::as_str);
    if let Some(absent) = marked
        .chain([request.root])
        .find(|id| !nodes.contains_key(id))
    {
        let message = format!("Mandatory item {absent} is not among the nodes");
        return Err(ControlError::new("UNKNOWN_MANDATORY", message).into());
    }
    let root = nodes[request.root];
    let contract = request.contract;
    let required = required_types(contract, root);
    let neighbours = Neighbours::new(|id| nodes.contains_key(id), request.edges);
    let reach = neighbours.within(&[request.root], contract.max_depth);

    let mut whole_items = Vec::new();
    let mut ranked = Vec::new();
    let mut refused = Vec::new();
    let mut excluded: BTreeMap<&str, Reason> = BTreeMap::new();
    let mut blocking_unknowns = Vec::new();
    for (&id, &node) in &nodes {
        let unmarked = (id == request.root).then_some(Mandatory::Contract);
        let mark = request.mandatory.get(id).copied().or(unmarked);
        let depth = reach.get(id);
        let uncertain = matches!(node.status, NodeStatus::Ambiguous | NodeStatus::Blocked)
            || node.epistemic_type == EpistemicType::Assumption;
        if uncertain && (mark.is_some() || depth.is_some()) {
            blocking_unknowns.push(id.to_owned());
        }
        let barred = exclusion(node, &contract.rules);
        match (mark, depth, barred) {
            (Some(_), _, Some(reason)) if !presenter.delivers_barred(node, reason) => {
                refused.push((id.to_owned(), reason))
            }
            (Some(mark), _, _) => whole_items.push((node, mark)),
            (None, None, _) => {
                excluded.insert(id, Reason::OutOfReach);
            }
            (None, _, Some(reason)) => {
                excluded.insert(id, Reason::Firewall(reason));
            }
            (None, _, None) if uncertain && !contract.include_blocking_unknowns => {
                excluded.insert(id, Reason::BlockingUncertainty);
            }
            (None, Some(depth), None) => {
                ranked.push((score(node, *depth, &required, contract), node.clone()));
            }
        }
    }
    if !refused.is_empty() {
        return Err(Refusal::Excluded(refused));
    }

    // Best first. Equal scores follow the order of the ids, which the loop above kept.
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    whole_items.sort_by_key(|(node, _)| node.id != request.root);
    let optional = without_duplicates(&whole_items, ranked, &nodes, &mut excluded);

    let mut load = Load::new(&detection.conflicts, &detection.notices);
    for (node, mark) in &whole_items {
        let view = presenter.mandatory(node, *mark);
        load.add(item(node, Some(*mark), None, view), None);
    }
    let mandatory_bytes = load.bytes;
    if mandatory_bytes > request.budget_bytes {
        return Err(Refusal::Budget {
            needed: mandatory_bytes,
            budget: request.budget_bytes,
        });
    }

    // The best item of each required type goes first, then all the others by rank.
    let mut first = Vec::new();
    for kind in &required {
        if !whole_items.iter().any(|(node, _)| node.kind == *kind) {
            first.extend(optional.iter().position(|(_, node)| node.kind == *kind));
        }
    }
    let rest = (0..optional.len()).filter(|i| !first.contains(i));
    let order: Vec<usize> = first.iter().copied().chain(rest).collect();
    let mut admitted_kinds = BTreeSet::new();
    for index in order {
        let (score, node) = &optional[index];
        admitted_kinds.insert(node.kind.as_str());
        let view = presenter.optional(node, request.level);
        let candidate = item(node, None, Some(*score), view);
        if let Some(bytes) = load.add(candidate, Some(request.budget_bytes)) {
            excluded.insert(
                nodes[node.id.as_str()].id.as_str(),
                Reason::Budget { bytes },
            );
        }
    }

    let mut items = load.items;
    let ranks: BTreeMap<&str, usize> = optional
        .iter()
        .enumerate()
        .map(|(rank, (_, node))| (node.id.as_str(), rank))
        .collect();
    // What is mandatory has no rank and goes first.
    items.sort_by_key(|i| ranks.get(i.id.as_str()).copied());
    let unmet = required
        .iter()
        .filter(|kind| !items.iter().any(|i| i.kind == **kind))
        .map(|kind| Unmet {
            kind: kind.clone(),
            by_budget: admitted_kinds.contains(kind.as_str()),
        })
        .collect();
    let carried = load.carried;
    let split = detection.conflicts.len();
    let carry = |index: usize| carried.contains(&index);
    let conflicts = detection.conflicts.iter().enumerate();
    let notices = detection.notices.iter().enumerate();
    Ok(Selection {
        root: request.root.to_owned(),
        contract: contract.name.clone(),
        level: request.level,
        items,
        excluded: excluded
            .into_iter()
            .map(|(id, reason)| (id.to_owned(), reason))
            .collect(),
        unmet,
        blocking_unknowns,
        conflicts: conflicts
            .filter(|(i, _)| carry(*i))
            .map(|(_, c)| c.clone())
            .collect(),
        notices: notices
            .filter(|(i, _)| carry(split + i))
            .map(|(_, n)| n.clone())
            .collect(),
        budget_bytes: request.budget_bytes,
        bytes: load.bytes,
        mandatory_bytes,
    })
}

/// The types of the contract, then those the task asks for, without repeats. They only
/// order optional items, so a task may declare its own.
fn required_types(contract: &ContextContract, root: &KnowledgeNode) -> Vec<String> {
    let declared = root.payload.get("required_context_types");
    let declared = declared.and_then(Value::as_array).into_iter().flatten();
    let declared = declared.filter_map(Value::as_str).map(str::to_owned);
    let mut types: Vec<String> = Vec::new();
    for kind in contract.required_types.iter().cloned().chain(declared) {
        if !types.contains(&kind) {
            types.push(kind);
        }
    }
    types
}

fn score(
    node: &KnowledgeNode,
    depth: usize,
    required: &[String],
    contract: &ContextContract,
) -> f64 {
    let kind = match node.kind.as_str() {
        "constraint" => 28,
        "requirement" => 26,
        "business_rule" | "invariant" => 25,
        "acceptance_test" => 22,
        "decision" => 20,
        "risk" => 18,
        "pattern" | "anti_pattern" => 14,
        "evidence" | "research_finding" => 8,
        _ => 5,
    };
    let needed = if required.contains(&node.kind) { 30 } else { 0 };
    let useful = if contract.optional_types.contains(&node.kind) {
        8
    } else {
        0
    };
    let near = [24, 16, 8].get(depth).copied().unwrap_or(0);
    f64::from(needed + useful + near + kind)
        + node.confidence.get() * 20.0
        + node.applicability.get() * 20.0
        + f64::from(node.priority) / 5.0
}

/// What two nodes must share to say the same: all but where they were found. Conflicting
/// values, other rules or another kind of statement are not duplicates.
fn meaning(node: &KnowledgeNode) -> String {
    // Nodes without a statement say only their title.
    let blank = py_blank(&node.statement);
    let words = if blank { &node.title } else { &node.statement }.to_lowercase();
    let words: Vec<&str> = words.split(py_isspace).filter(|w| !w.is_empty()).collect();
    let mut payload = node.payload.clone();
    payload.retain(|key, _| key != "evidence_locations" && key != "locator");
    encode(&Value::from(vec![
        node.kind.as_str().into(),
        node.domain.as_str().into(),
        node.epistemic_type.as_str().into(),
        words.join(" ").into(),
        Value::Object(payload),
    ]))
}

/// Keeps the best ranked of each group of duplicates and adds the others' sources to it.
/// A mandatory item comes before any optional one and is left as it is.
fn without_duplicates<'a>(
    whole_items: &[(&KnowledgeNode, Mandatory)],
    ranked: Vec<(f64, KnowledgeNode)>,
    nodes: &BTreeMap<&'a str, &'a KnowledgeNode>,
    excluded: &mut BTreeMap<&'a str, Reason>,
) -> Vec<(f64, KnowledgeNode)> {
    let mut mandatory: BTreeMap<String, &str> = BTreeMap::new();
    for (node, _) in whole_items {
        mandatory.entry(meaning(node)).or_insert(&node.id);
    }
    let mut kept: Vec<(f64, KnowledgeNode)> = Vec::new();
    let mut places: BTreeMap<String, usize> = BTreeMap::new();
    for (score, node) in ranked {
        let key = meaning(&node);
        let of = if let Some(id) = mandatory.get(&key) {
            (*id).to_owned()
        } else if let Some(&place) = places.get(&key) {
            let sources = &mut kept[place].1.source_ids;
            for source in node.source_ids {
                if !sources.contains(&source) {
                    sources.push(source);
                }
            }
            kept[place].1.id.clone()
        } else {
            places.insert(key, kept.len());
            kept.push((score, node));
            continue;
        };
        excluded.insert(
            nodes[node.id.as_str()].id.as_str(),
            Reason::Duplicate { of },
        );
    }
    kept
}

fn item(
    node: &KnowledgeNode,
    mandatory: Option<Mandatory>,
    score: Option<f64>,
    view: Value,
) -> Item {
    let hashed = object([("node", node.to_json()), ("view", view.clone())]);
    Item {
        id: node.id.clone(),
        kind: node.kind.clone(),
        mandatory,
        score,
        source_ids: node.source_ids.clone(),
        bytes: encode(&view).len(),
        content_hash: digest(&hashed),
        view,
    }
}

/// The items chosen so far, with the conflicts and notices they bring.
struct Load {
    /// By node id, the conflicts (first) and notices about it, by position.
    about: BTreeMap<String, Vec<usize>>,
    sizes: Vec<usize>,
    items: Vec<Item>,
    carried: BTreeSet<usize>,
    bytes: usize,
}

impl Load {
    fn new(conflicts: &[Contradiction], notices: &[Notice]) -> Load {
        let mut load = Load {
            about: BTreeMap::new(),
            sizes: Vec::new(),
            items: Vec::new(),
            carried: BTreeSet::new(),
            bytes: 0,
        };
        for conflict in conflicts {
            load.attach(&conflict.to_json(), touched(conflict));
        }
        for notice in notices {
            // Only the decision is named, but it matters to whoever sees the conflict.
            let settled = conflicts.iter().filter(|c| {
                notice.kind == NoticeKind::ResolutionNotAccepted
                    && notice.node_ids.contains(&c.decision_id())
            });
            let ids = notice.node_ids.iter().chain(settled.flat_map(touched));
            load.attach(&notice.to_json(), ids);
        }
        load
    }

    fn attach<'a>(&mut self, value: &Value, ids: impl IntoIterator<Item = &'a String>) {
        for id in ids {
            let about = self.about.entry(id.clone()).or_default();
            about.push(self.sizes.len());
        }
        self.sizes.push(encode(value).len());
    }

    /// Adds an item, or returns the bytes it would add when they pass the limit.
    fn add(&mut self, item: Item, limit: Option<usize>) -> Option<usize> {
        let about = self.about.get(&item.id).into_iter().flatten();
        let new: BTreeSet<usize> = about
            .copied()
            .filter(|i| !self.carried.contains(i))
            .collect();
        let bytes = item.bytes + new.iter().map(|i| self.sizes[*i]).sum::<usize>();
        if limit.is_some_and(|limit| self.bytes + bytes > limit) {
            return Some(bytes);
        }
        self.carried.extend(new);
        self.bytes += bytes;
        self.items.push(item);
        None
    }
}

/// The nodes a conflict is about, and the tasks and tests near it.
fn touched(conflict: &Contradiction) -> impl Iterator<Item = &String> {
    conflict.node_ids.iter().chain(&conflict.affected)
}
