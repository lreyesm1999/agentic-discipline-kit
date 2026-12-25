//! From the text of an export to records, without a store.

use super::{
    CONTRACTS, Export, Finding, MANIFEST, MAX_FILE_BYTES, MAX_LINE_BYTES, MAX_NODES, MAX_RELATIONS,
    NODES, RELATIONS, Source, Subject, contracts_fit, valid_id,
};
use crate::record::{record, with};
use crate::{Record, Result, contract};
use adk_assurance::ControlError;
use adk_assurance::error::require;
use adk_assurance::json::{digest, object, py_blank, sha256_hex};
use adk_assurance::secrets::safe_data;
use adk_knowledge::constraints::{self, Severity};
use adk_knowledge::contract::ContextContract;
use adk_knowledge::model::{
    EXTRACTED, EpistemicType, Freshness, KnowledgeEdge, KnowledgeNode, NodeStatus, Origin, Ratio,
};
use adk_knowledge::window::Window;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

type Checked<T> = std::result::Result<T, ControlError>;

pub(super) const ENTITY: &str = "entity";
pub(crate) const RESEARCH_SOURCE: &str = "research_source";
pub(crate) const RESEARCH_FINDING: &str = "research_finding";
pub(crate) const CONTEXT_CONTRACT: &str = "context_contract";

const NODE_FIELDS: [&str; 22] = [
    "id",
    "type",
    "title",
    "statement",
    "domain",
    "tier",
    "scope_id",
    "status",
    "epistemic_type",
    "confidence",
    "applicability",
    "priority",
    "freshness",
    "version",
    "source_ids",
    "tags",
    "payload",
    "created_at",
    "updated_at",
    "semantic_hash",
    "content_hash",
    "superseded_by",
];
/// What the source rewrites without changing the node. Its hashes are not trusted.
const VOLATILE: [&str; 4] = ["created_at", "updated_at", "semantic_hash", "content_hash"];
const RELATION_FIELDS: [&str; 5] = ["source", "target", "relation", "confidence", "payload"];

/// Relations the source uses besides those of ADK.
const SOURCE_RELATIONS: [&str; 11] = [
    "supports",
    "supported_by",
    "contradicts",
    "constrained_by",
    "implements",
    "derived_from",
    "references",
    "resolves",
    "equivalent_to",
    "similar_to",
    "warned_by",
];
/// Relations that mean an order, so a cycle has no meaning.
const ACYCLIC: [&str; 3] = ["depends_on", "constrained_by", "supersedes"];

/// Dates of a node's payload besides its validity window.
const PAYLOAD_DATES: [&str; 4] = [
    "last_verified",
    "revalidate_after",
    "observed_at",
    "retrieved_at",
];
/// Payload fields in which the source says that somebody decided, reviewed or verified.
const PAYLOAD_CLAIMS: [&str; 9] = [
    "authority",
    "observation",
    "decision_authority",
    "decided_by",
    "reviewed_by",
    "last_verified_by",
    "source_review",
    "independence_review",
    "promotion_review",
];

/// One record the export describes.
pub(super) struct Item {
    pub kind: &'static str,
    pub subject: Subject,
    pub id: String,
    pub record_id: String,
    /// The record without what only grows: see `merge`.
    pub content: Record,
    pub blockers: BTreeSet<&'static str>,
    pub obligation: Option<Value>,
    pub relations: Vec<Relation>,
}

pub(super) struct Relation {
    pub relation: String,
    pub target: String,
    pub target_record: String,
    pub confidence: f64,
    pub payload: Map<String, Value>,
}

impl Relation {
    pub fn name(&self, source: &str) -> String {
        relation_name(source, &self.relation, &self.target)
    }
}

fn relation_name(source: &str, relation: &str, target: &str) -> String {
    format!("{source} {relation} {target}")
}

/// A validated export, ready to be merged with a store.
pub struct ImportPlan {
    pub(super) source: Source,
    pub(super) fingerprint: String,
    pub(super) items: Vec<Item>,
    /// Every record the export names, also when it was refused.
    pub(super) named: HashSet<String>,
    pub(super) nodes: usize,
    pub(super) relations: usize,
    pub(super) contracts: usize,
    pub(super) rejected: Vec<Finding>,
    pub(super) downgraded: Vec<Finding>,
    pub(super) blocking_unknowns: Vec<String>,
}

/// The ADK identity of something in a repository: always the same, so nothing is imported
/// twice.
pub(super) fn record_id(repo: &str, subject: Subject, id: &str) -> String {
    let name = Value::from(vec![subject.as_str(), repo, id]);
    format!("INT-{}", &digest(&name)[..32])
}

/// Validates and maps an export. It fails when the export as a whole cannot be trusted to
/// be complete; anything wrong with a single item is a finding.
pub fn plan(source: &Source, export: &Export) -> Result<ImportPlan> {
    let contracts = export.contracts.iter().map(|(_, text)| text);
    for text in [&export.manifest, &export.nodes, &export.relations]
        .into_iter()
        .chain(contracts)
    {
        require(
            text.len() as u64 <= MAX_FILE_BYTES,
            "IMPORT_LIMIT",
            &format!("A file of an export has at most {MAX_FILE_BYTES} bytes"),
        )?;
    }
    contracts_fit(export.contracts.len())?;
    let nodes = lines(&export.nodes, MAX_NODES)?;
    let relations = lines(&export.relations, MAX_RELATIONS)?;
    let mut plan = ImportPlan {
        source: source.clone(),
        fingerprint: fingerprint(export),
        items: Vec::new(),
        named: HashSet::new(),
        nodes: nodes.len(),
        relations: relations.len(),
        contracts: export.contracts.len(),
        rejected: Vec::new(),
        downgraded: Vec::new(),
        blocking_unknowns: Vec::new(),
    };
    plan.manifest(&export.manifest)?;
    let mut accepted = plan.accept_nodes(&nodes);
    plan.drop_unsourced(&mut accepted);
    plan.check_references(&accepted);
    plan.accept_relations(&relations, &mut accepted);
    plan.items = accepted.into_values().map(|node| node.item).collect();
    for (index, (name, text)) in export.contracts.iter().enumerate() {
        plan.accept_contract(index, name, text);
    }
    Ok(plan)
}

/// The bytes of the export as one hash.
fn fingerprint(export: &Export) -> String {
    let hash = |text: &String| Value::from(sha256_hex(text.as_bytes()));
    let contracts = export.contracts.iter();
    let contracts =
        contracts.map(|(name, text)| Value::from(vec![name.as_str().into(), hash(text)]));
    digest(&object([
        ("manifest", hash(&export.manifest)),
        ("nodes", hash(&export.nodes)),
        ("relations", hash(&export.relations)),
        ("contracts", contracts.collect()),
    ]))
}

/// The lines that are not blank, with their numbers.
fn lines(text: &str, limit: usize) -> Checked<Vec<(usize, &str)>> {
    let numbered = text
        .split('\n')
        .zip(1..)
        .map(|(line, number)| (number, line));
    let found: Vec<(usize, &str)> = numbered
        .filter(|(_, line)| !py_blank(line))
        .take(limit + 1)
        .collect();
    require(
        found.len() <= limit,
        "IMPORT_LIMIT",
        &format!("The export has more than {limit} rows in one file"),
    )?;
    Ok(found)
}

fn row(line: &str) -> Checked<Record> {
    require(
        line.len() <= MAX_LINE_BYTES,
        "IMPORT_LIMIT",
        &format!("A row has at most {MAX_LINE_BYTES} bytes"),
    )?;
    match serde_json::from_str(line) {
        Ok(Value::Object(row)) => Ok(row),
        _ => Err(ControlError::new(
            "INVALID_ROW",
            "The row is not a JSON object",
        )),
    }
}

fn only(row: &Record, fields: &[&str]) -> Checked<()> {
    require(
        row.keys().all(|key| fields.contains(&key.as_str())),
        "UNKNOWN_FIELD",
        "The row has a field the format does not have",
    )
}

/// A field that names something, when it does so validly.
fn identifier<'a>(row: &'a Record, key: &str) -> Checked<&'a str> {
    let id = row.get(key).and_then(Value::as_str);
    id.filter(|id| valid_id(id))
        .ok_or_else(|| ControlError::new("INVALID_ID", format!("{key} is not a valid identifier")))
}

/// Splits rows by whether their key is unique. Of several rows with one key none is taken:
/// nothing says which is right.
fn unique<K: Ord + Clone, T>(rows: Vec<(K, T)>) -> (Vec<(K, T)>, Vec<K>) {
    let mut times: BTreeMap<K, usize> = BTreeMap::new();
    for (key, _) in &rows {
        *times.entry(key.clone()).or_default() += 1;
    }
    let (single, repeated): (Vec<_>, Vec<_>) =
        rows.into_iter().partition(|(key, _)| times[key] == 1);
    (single, repeated.into_iter().map(|(key, _)| key).collect())
}

/// The nodes that can be on a cycle: what is left after taking away, again and again, those
/// that nothing leads to and those that lead nowhere.
pub(super) fn cyclic<'a>(edges: &[(&'a str, &'a str)]) -> HashSet<&'a str> {
    let mut left: HashSet<&str> = edges.iter().flat_map(|(from, to)| [*from, *to]).collect();
    for forward in [true, false] {
        let mut arriving: HashMap<&str, usize> = HashMap::new();
        let mut next: HashMap<&str, Vec<&str>> = HashMap::new();
        for (from, to) in edges {
            // What a node on or after a cycle leads to is also after it, so it is left too.
            if left.contains(from) {
                let (from, to) = if forward { (from, to) } else { (to, from) };
                *arriving.entry(to).or_default() += 1;
                next.entry(from).or_default().push(to);
            }
        }
        let mut free: Vec<&str> = left.iter().copied().collect();
        free.retain(|node| !arriving.contains_key(node));
        while let Some(node) = free.pop() {
            left.remove(node);
            for to in next.remove(node).unwrap_or_default() {
                if let Some(count) = arriving.get_mut(to) {
                    *count -= 1;
                    if *count == 0 {
                        free.push(to);
                    }
                }
            }
        }
    }
    left
}

struct Accepted {
    node: KnowledgeNode,
    item: Item,
}

impl ImportPlan {
    fn reject(&mut self, subject: Subject, id: &str, refusal: ControlError) {
        self.rejected.push(Finding::refusal(subject, id, refusal));
    }

    /// The manifest says how much the export has, so a cut one is noticed. What it says
    /// about being ready is not used.
    fn manifest(&mut self, text: &str) -> Checked<()> {
        let refuse = |message: &str| ControlError::new("INVALID_EXPORT", message);
        let manifest: Value =
            serde_json::from_str(text).map_err(|_| refuse("The manifest is not JSON"))?;
        require(
            manifest["format"] == "agentic-intelligence-handoff" && manifest["version"] == 1,
            "INVALID_EXPORT",
            "The manifest is not of a known format and version",
        )?;
        require(
            manifest["nodes"] == self.nodes && manifest["edges"] == self.relations,
            "INVALID_EXPORT",
            "The export does not have as many rows as its manifest says",
        )?;
        let unknowns = manifest["blocking_unknowns"]
            .as_array()
            .ok_or_else(|| refuse("The manifest must list its blocking unknowns"))?;
        let mut found = BTreeSet::new();
        for unknown in unknowns {
            // The source joins the ids of a conflict with commas.
            for id in unknown.as_str().unwrap_or_default().split(',') {
                if valid_id(id) {
                    found.insert(id.to_owned());
                } else {
                    let detail = "A blocking unknown is not a valid identifier";
                    self.reject(
                        Subject::Manifest,
                        MANIFEST,
                        ControlError::new("INVALID_ID", detail),
                    );
                }
            }
        }
        self.blocking_unknowns = found.into_iter().collect();
        if manifest["ready_for_agentic_discipline"] != false {
            self.downgraded.push(Finding::new(
                Subject::Manifest,
                MANIFEST,
                "READINESS_NOT_ACCEPTED",
                "Readiness is decided in ADK",
            ));
        }
        Ok(())
    }

    fn accept_nodes(&mut self, rows: &[(usize, &str)]) -> BTreeMap<String, Accepted> {
        let mut named = Vec::new();
        for (number, line) in rows {
            let read = row(line).and_then(|row| Ok((identifier(&row, "id")?.to_owned(), row)));
            match read {
                Ok(node) => named.push(node),
                Err(refusal) => self.reject(Subject::Node, &format!("{NODES}:{number}"), refusal),
            }
        }
        for (id, _) in &named {
            self.named
                .insert(record_id(&self.source.repo, Subject::Node, id));
        }
        let (single, repeated) = unique(named);
        for id in repeated {
            let refusal = ControlError::new("DUPLICATE", "Several nodes have this identifier");
            self.reject(Subject::Node, &id, refusal);
        }
        let mut accepted = BTreeMap::new();
        for (id, row) in single {
            match map_node(&self.source, row) {
                Ok(found) => {
                    accepted.insert(id, found);
                }
                Err(refusal) => self.reject(Subject::Node, &id, refusal),
            }
        }
        accepted
    }

    /// A finding needs sources that are here. Refusing one can leave others without theirs.
    fn drop_unsourced(&mut self, accepted: &mut BTreeMap<String, Accepted>) {
        let mut citing: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut pending: Vec<&str> = Vec::new();
        for (id, found) in accepted.iter().filter(|(_, found)| found.node.is_sourced()) {
            let sources = &found.node.source_ids;
            if sources.is_empty() || !sources.iter().all(|s| s != id && accepted.contains_key(s)) {
                pending.push(id);
            }
            for source in sources {
                citing.entry(source).or_default().push(id);
            }
        }
        let mut dropped = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if dropped.insert(id.to_owned()) {
                pending.extend(citing.remove(id).unwrap_or_default());
            }
        }
        for id in dropped {
            accepted.remove(&id);
            let detail = "A finding must cite sources that are in the export and accepted";
            self.reject(
                Subject::Node,
                &id,
                ControlError::new("MISSING_PROVENANCE", detail),
            );
        }
    }

    /// References of accepted nodes that lead nowhere. The node stays, with its block.
    fn check_references(&mut self, accepted: &BTreeMap<String, Accepted>) {
        for (id, found) in accepted {
            let node = &found.node;
            let mut lower = |code, detail: &str| {
                self.downgraded
                    .push(Finding::new(Subject::Node, id, code, detail));
            };
            if !node.source_ids.iter().all(|s| accepted.contains_key(s)) {
                lower(
                    "MISSING_SOURCE",
                    "A cited source is not in the export or was refused",
                );
            }
            let successor = node.superseded_by.as_ref().filter(|next| !next.is_empty());
            if let Some(next) = successor {
                let valid = accepted.get(next).is_some_and(|next| {
                    next.node.kind == node.kind
                        && next.node.domain == node.domain
                        && next.node.id != *id
                });
                if !valid {
                    let detail =
                        "The successor is not an accepted node of the same type and domain";
                    lower("INVALID_SUPERSESSION", detail);
                }
            }
            for (code, detail) in claims(node) {
                self.downgraded
                    .push(Finding::new(Subject::Node, id, code, detail));
            }
        }
    }

    fn accept_relations(
        &mut self,
        rows: &[(usize, &str)],
        accepted: &mut BTreeMap<String, Accepted>,
    ) {
        let mut named = Vec::new();
        for (number, line) in rows {
            match read_relation(line) {
                Ok(found) => {
                    let key = (found.0.source, found.0.relation, found.0.target);
                    named.push((key, (found.0.payload, found.1)));
                }
                Err(refusal) => {
                    self.reject(Subject::Relation, &format!("{RELATIONS}:{number}"), refusal);
                }
            }
        }
        let (single, repeated) = unique(named);
        for (source, relation, target) in repeated {
            let refusal = ControlError::new("DUPLICATE", "The relation is there several times");
            let name = relation_name(&source, &relation, &target);
            self.reject(Subject::Relation, &name, refusal);
        }
        let (known, dangling): (Vec<_>, Vec<_>) =
            single.into_iter().partition(|((source, _, target), _)| {
                accepted.contains_key(source) && accepted.contains_key(target)
            });
        for ((source, relation, target), _) in dangling {
            let detail = "An end of the relation is not in the export or was refused";
            let name = relation_name(&source, &relation, &target);
            self.reject(
                Subject::Relation,
                &name,
                ControlError::new("DANGLING", detail),
            );
        }
        let ordered = |relation: &String| ACYCLIC.contains(&relation.as_str());
        let steps: Vec<(&str, &str)> = known
            .iter()
            .filter(|((_, relation, _), _)| ordered(relation))
            .map(|((source, _, target), _)| (source.as_str(), target.as_str()))
            .collect();
        let looping: HashSet<String> = cyclic(&steps).into_iter().map(str::to_owned).collect();
        for ((source, relation, target), (payload, confidence)) in known {
            if ordered(&relation) && looping.contains(&source) && looping.contains(&target) {
                let detail = "The relation is on a cycle, or between two";
                let name = relation_name(&source, &relation, &target);
                self.reject(Subject::Relation, &name, ControlError::new("CYCLE", detail));
                continue;
            }
            let target_record = record_id(&self.source.repo, Subject::Node, &target);
            if let Some(found) = accepted.get_mut(&source) {
                found.item.relations.push(Relation {
                    relation,
                    target,
                    target_record,
                    confidence,
                    payload,
                });
            }
        }
    }

    fn accept_contract(&mut self, index: usize, name: &str, text: &str) {
        let place = format!("{CONTRACTS}:{}", index + 1);
        if !valid_id(name) {
            let detail = "The file name is not a valid identifier";
            let refusal = ControlError::new("INVALID_ID", detail);
            return self.reject(Subject::Contract, &place, refusal);
        }
        self.named
            .insert(record_id(&self.source.repo, Subject::Contract, name));
        match map_contract(&self.source, name, text) {
            Ok(item) => self.items.push(item),
            Err(refusal) => self.reject(Subject::Contract, name, refusal),
        }
    }
}

fn read_relation(line: &str) -> Checked<(KnowledgeEdge, f64)> {
    let row = row(line)?;
    only(&row, &RELATION_FIELDS)?;
    let (source, target) = (identifier(&row, "source")?, identifier(&row, "target")?);
    require(
        source != target,
        "SELF_RELATION",
        "A node cannot be related to itself",
    )?;
    let confidence = match row.get("confidence") {
        None => Some(1.0),
        Some(value) => value.as_f64().and_then(Ratio::new).map(Ratio::get),
    };
    let row = Value::Object(row);
    let relation = KnowledgeEdge::from_json(&row)?;
    let name = relation.relation.as_str();
    require(
        contract::RELATIONS.contains(&name) || SOURCE_RELATIONS.contains(&name),
        "UNKNOWN_RELATION",
        "The relation is of a type ADK does not know",
    )?;
    let confidence = confidence.ok_or_else(|| {
        ControlError::new(
            "INVALID_KNOWLEDGE",
            "confidence must be a number between 0 and 1",
        )
    })?;
    safe_data(&row)?;
    Ok((relation, confidence))
}

/// Where each type of node belongs. Sources and findings stay out of the graphs: nothing
/// in an export is ever ADK evidence.
fn destination(kind: &str) -> Checked<(&'static str, Option<&'static str>)> {
    let graph = match kind {
        "source" | "raw_source" => return Ok((RESEARCH_SOURCE, None)),
        "evidence" | "research_finding" | "feedback_signal" => return Ok((RESEARCH_FINDING, None)),
        "requirement" | "business_rule" | "acceptance_test" => "requirement",
        "constraint" | "invariant" | "pattern" | "anti_pattern" | "risk" | "failure_mode"
        | "project" | "actor" | "workflow" => "architecture",
        "decision" | "assumption" => "decision",
        "task" => "execution",
        "code_symbol" | "test_symbol" => {
            return Err(ControlError::new(
                "OBSERVED_BY_ADK",
                "ADK reads the code itself; symbols are not imported",
            ));
        }
        _ => {
            return Err(ControlError::new(
                "UNKNOWN_TYPE",
                "The node is of a type ADK does not know",
            ));
        }
    };
    Ok((ENTITY, Some(graph)))
}

fn is_date(value: &Value) -> bool {
    let alone = Map::from_iter([("effective_from".to_owned(), value.clone())]);
    value.as_str().is_some_and(|text| !text.is_empty()) && !Window::of(&alone).malformed
}

/// Dates are kept as they are written, so one that cannot be read is refused here.
fn check_dates(row: &Record, node: &KnowledgeNode) -> Checked<()> {
    let unreadable = |key: &str| {
        ControlError::new(
            "INVALID_DATE",
            format!("{key} is not a date that can be read"),
        )
    };
    let stated = |value: &&Value| !value.is_null();
    for key in ["effective_from", "effective_to"] {
        if !node.payload.get(key).filter(stated).is_none_or(is_date) {
            return Err(unreadable(key));
        }
    }
    let others = PAYLOAD_DATES
        .iter()
        .map(|key| (key, node.payload.get(*key)));
    let own = ["created_at", "updated_at"];
    for (key, value) in others.chain(own.iter().map(|key| (key, row.get(*key)))) {
        // The source writes an empty text when it has no date.
        let value = value.filter(|value| stated(value) && **value != "");
        if !value.is_none_or(is_date) {
            return Err(unreadable(key));
        }
    }
    require(
        !Window::of(&node.payload).malformed,
        "REVERSED_WINDOW",
        "The node stops being valid before it starts",
    )
}

/// The rule a node makes mandatory, whether or not the source calls it approved.
fn obligation(node: &KnowledgeNode) -> Checked<Option<Value>> {
    let carries = node.payload.get("constraint").is_some_and(|c| !c.is_null());
    if !carries {
        return Ok(None);
    }
    let compiled = constraints::compile(node)?;
    Ok(compiled
        .filter(|rule| rule.severity == Severity::Mandatory)
        .map(|rule| {
            object([
                ("scope", rule.scope.into()),
                ("rule", rule.rule.into()),
                ("severity", rule.severity.as_str().into()),
                ("verification", rule.verification.into()),
                ("statement", rule.statement.into()),
                ("normative", rule.normative.into()),
            ])
        }))
}

/// Why a node does not settle anything yet, in the words of its source.
fn blockers(node: &KnowledgeNode) -> BTreeSet<&'static str> {
    let mut found = BTreeSet::new();
    match node.status {
        NodeStatus::Contradicted
        | NodeStatus::Unsupported
        | NodeStatus::Stale
        | NodeStatus::NeedsRevalidation
        | NodeStatus::Blocked
        | NodeStatus::Ambiguous => {
            found.insert(node.status.as_str());
        }
        _ => {}
    }
    if node.epistemic_type == EpistemicType::Assumption {
        found.insert("assumption");
    }
    if node.freshness == Freshness::Stale {
        found.insert("stale");
    }
    if node.superseded_by.as_ref().is_some_and(|s| !s.is_empty()) {
        found.insert("superseded");
    }
    found
}

/// What a node says of itself that ADK does not take from an export.
fn claims(node: &KnowledgeNode) -> Vec<(&'static str, String)> {
    let mut found = Vec::new();
    if node.epistemic_type == EpistemicType::UserDecision {
        let detail = "Nothing proves who decided; the owner can confirm it in ADK";
        found.push(("DECISION_NOT_AUTHENTICATED", detail.into()));
    }
    if matches!(
        node.status,
        NodeStatus::Approved
            | NodeStatus::Verified
            | NodeStatus::Implemented
            | NodeStatus::Validated
    ) {
        let detail = format!(
            "status {} is only what the source says",
            node.status.as_str()
        );
        found.push(("STATUS_NOT_ACCEPTED", detail));
    }
    if node.payload.get("origin").and_then(Value::as_str) == Some(EXTRACTED) {
        let detail = "An agent took it from prose, so it is an inference";
        found.push(("EXTRACTED_BY_AGENT", detail.into()));
    }
    for key in PAYLOAD_CLAIMS {
        if node.payload.contains_key(key) {
            found.push((
                "CLAIM_NOT_ACCEPTED",
                format!("payload.{key} gives no authority"),
            ));
        }
    }
    found
}

fn map_node(source: &Source, row: Record) -> Checked<Accepted> {
    only(&row, &NODE_FIELDS)?;
    let value = Value::Object(row.clone());
    let node = KnowledgeNode::from_json(&value)?;
    let valid = |key: &str, test: fn(&Value) -> bool| row.get(key).is_none_or(test);
    require(
        valid("version", |v| {
            v.as_u64().is_some_and(|version| version >= 1)
        }),
        "INVALID_KNOWLEDGE",
        "version must be a positive integer",
    )?;
    require(
        valid("tags", |v| {
            v.as_array()
                .is_some_and(|tags| tags.iter().all(Value::is_string))
        }),
        "INVALID_KNOWLEDGE",
        "tags must be a list of text",
    )?;
    let (kind, graph) = destination(&node.kind)?;
    check_dates(&row, &node)?;
    let obligation = obligation(&node)?;
    safe_data(&value)?;
    let mut hashed = row.clone();
    hashed.retain(|key, _| !VOLATILE.contains(&key.as_str()));
    let content_hash = digest(&Value::Object(hashed));
    let title = if py_blank(&node.title) {
        &node.id
    } else {
        &node.title
    };
    let mut content = base(source, &node.kind, title, &node.id, content_hash);
    let standing = node.standing();
    content.extend(record([
        ("authority", standing.authority.as_str().into()),
        ("observation", standing.observation.into()),
        ("confidence", node.confidence.get().into()),
        ("tier", node.tier.as_str().into()),
        ("epistemic_type", node.epistemic_type.as_str().into()),
        ("applicability", node.applicability.get().into()),
        ("node", value),
    ]));
    if let Some(graph) = graph {
        content.insert("graph".into(), graph.into());
    }
    let item = Item {
        kind,
        subject: Subject::Node,
        record_id: record_id(&source.repo, Subject::Node, &node.id),
        id: node.id.clone(),
        content,
        blockers: blockers(&node),
        obligation,
        relations: Vec::new(),
    };
    Ok(Accepted { node, item })
}

/// What every imported record has. `source_ref` names the source and is no path, so it
/// never coincides with a file of the project.
fn base(source: &Source, kind: &str, name: &str, id: &str, content_hash: String) -> Record {
    let origin = Origin {
        repo: source.repo.clone(),
        commit: source.commit.clone(),
        node_id: id.to_owned(),
        content_hash,
    };
    record([
        ("type", kind.into()),
        ("name", name.into()),
        (
            "source_ref",
            format!("intelligence:{}#{id}", source.repo).into(),
        ),
        ("lifecycle", "ACTIVE".into()),
        ("origin", origin.to_json()),
    ])
}

/// A project's own context contract. It may narrow what an agent sees, not widen it.
fn map_contract(source: &Source, name: &str, text: &str) -> Checked<Item> {
    let invalid = || ControlError::new("INVALID_CONTRACT", "Not a valid context contract");
    let value: Value = serde_json::from_str(text).map_err(|_| invalid())?;
    let contract = ContextContract::from_json(&value).map_err(|_| invalid())?;
    require(
        contract.name == name,
        "INVALID_CONTRACT",
        "The contract has another name",
    )?;
    require(
        !ContextContract::role_names().contains(&name),
        "SHIPPED_CONTRACT",
        "An import does not replace the contract of a role",
    )?;
    let default = object([("name", name.into())]);
    let default = ContextContract::from_json(&default).map_err(|_| invalid())?;
    require(
        !loosens(&default, &contract),
        "LOOSE_CONTRACT",
        "The contract admits what the default one keeps out",
    )?;
    safe_data(&value)?;
    let content = base(source, CONTEXT_CONTRACT, name, name, digest(&value));
    Ok(Item {
        kind: CONTEXT_CONTRACT,
        subject: Subject::Contract,
        record_id: record_id(&source.repo, Subject::Contract, name),
        id: name.to_owned(),
        content: with(
            &content,
            [
                ("authority", "documentation".into()),
                ("observation", "DECLARED".into()),
                ("contract", value),
            ],
        ),
        blockers: BTreeSet::new(),
        obligation: None,
        relations: Vec::new(),
    })
}

/// Whether `new` admits something that `old` keeps out.
pub(crate) fn loosens(old: &ContextContract, new: &ContextContract) -> bool {
    // An empty list of what is allowed means anything is.
    let widens = |old: &[String], new: &[String]| {
        !old.is_empty() && (new.is_empty() || !new.iter().all(|item| old.contains(item)))
    };
    let (before, after) = (&old.rules, &new.rules);
    after.min_confidence < before.min_confidence
        || after.min_applicability < before.min_applicability
        || (after.allow_stale && !before.allow_stale)
        || (before.require_provenance && !after.require_provenance)
        || (old.include_blocking_unknowns && !new.include_blocking_unknowns)
        || !before
            .excluded_types
            .iter()
            .all(|kind| after.excluded_types.contains(kind))
        || widens(&before.allowed_domains, &after.allowed_domains)
        || widens(&before.allowed_technologies, &after.allowed_technologies)
}
