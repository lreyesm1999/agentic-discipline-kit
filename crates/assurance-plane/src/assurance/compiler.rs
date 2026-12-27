//! `compiler.py`: the obligations of a change, each traceable to a contract the project
//! wrote or to a repository policy applied to observed paths.

use super::model::{obligation_id, stronger};
use super::registry::Registry;
use super::{content, impact};
use crate::baseline::Baseline;
use crate::plane::{Env, workspace_root};
use crate::record::{list, record, text, texts, with};
use crate::verification::changed_paths;
use adk_assurance::json::digest;
use adk_assurance::paths::in_scope;
use adk_assurance_store::{Record, Result, Store};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// `risk.PATTERNS`: each is an alternation of plain text, searched in the lowercase path.
const PATTERNS: [(&str, &[&str]); 10] = [
    (
        "auth",
        &[
            "auth",
            "permission",
            "role",
            "policy",
            "jwt",
            "oauth",
            "session",
        ],
    ),
    (
        "money",
        &[
            "payment", "billing", "invoice", "balance", "ledger", "pnl", "price", "money", "wallet",
        ],
    ),
    (
        "migration",
        &[
            "migration",
            "schema",
            "prisma",
            "alembic",
            "ef migrations",
            "ddl",
        ],
    ),
    (
        "public_api",
        &[
            "api/",
            "controller",
            "route",
            "endpoint",
            "openapi",
            "graphql",
        ],
    ),
    (
        "concurrency",
        &[
            "lock",
            "mutex",
            "semaphore",
            "transaction",
            "concurr",
            "race",
            "async",
        ],
    ),
    (
        "security",
        &[
            "security", "secret", "token", "password", "sanitize", "encrypt", "decrypt",
        ],
    ),
    (
        "architecture",
        &["domain/", "core/", "infrastructure/", "architecture"],
    ),
    (
        "infra",
        &[
            "docker",
            "kubernetes",
            "terraform",
            "deploy",
            "ci/",
            "github/workflows",
        ],
    ),
    (
        "destructive",
        &["delete", "drop", "truncate", "purge", "destroy"],
    ),
    (
        "crypto",
        &["crypto", "cipher", "hash", "signature", "rsa", "aes"],
    ),
];

/// (policy, risk signal, claim, acceptable capabilities, minimum criticality).
type Rule = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
);

const POLICY_RULES: [Rule; 10] = [
    (
        "SEC-AUTHZ",
        "auth",
        "Unauthorized callers cannot reach the operations this change touches.",
        &["authorization_boundary", "security"],
        "HIGH",
    ),
    (
        "FIN-STABLE",
        "money",
        "Financial results for existing data change only where the request asks for it.",
        &["historical_stability", "regression"],
        "CRITICAL",
    ),
    (
        "MIG-SAFE",
        "migration",
        "The migration preserves the data that already exists.",
        &["migration_safety", "data_preservation"],
        "CRITICAL",
    ),
    (
        "API-COMPAT",
        "public_api",
        "The published interface stays compatible for existing callers.",
        &["contract_compatibility", "schema_compatibility"],
        "HIGH",
    ),
    (
        "CONC-SAFE",
        "concurrency",
        "Concurrent execution cannot observe or produce an inconsistent state.",
        &["property", "invariant", "integration"],
        "HIGH",
    ),
    (
        "SEC-GENERAL",
        "security",
        "The change introduces no new way to read or forge protected data.",
        &["security", "static_analysis"],
        "HIGH",
    ),
    (
        "CRYPTO-SAFE",
        "crypto",
        "Cryptographic behaviour matches its specified algorithm and parameters.",
        &["property", "security", "regression"],
        "CRITICAL",
    ),
    (
        "DEL-SAFE",
        "destructive",
        "Destructive operations remove only what their contract allows.",
        &["regression", "acceptance", "property"],
        "HIGH",
    ),
    (
        "ARCH-BOUND",
        "architecture",
        "Declared architecture boundaries are not crossed by this change.",
        &["architecture", "static_analysis"],
        "HIGH",
    ),
    (
        "INFRA-SAFE",
        "infra",
        "Deployment and pipeline configuration remains executable as declared.",
        &["static_analysis", "integration"],
        "STANDARD",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// From the declared scope: recorded, not yet enforced.
    Initial,
    /// From the change the task actually made.
    Reconciled,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Initial => "INITIAL",
            Phase::Reconciled => "RECONCILED",
        }
    }
}

fn raises(signal: &str, path: &str) -> bool {
    let path = path.to_lowercase();
    PATTERNS
        .iter()
        .filter(|(name, _)| *name == signal)
        .any(|(_, words)| words.iter().any(|word| path.contains(word)))
}

/// `signals`: the risk signals a set of paths raises.
pub fn signals(paths: &[String]) -> Vec<&'static str> {
    let raised: BTreeSet<&str> = PATTERNS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| paths.iter().any(|path| raises(name, path)))
        .collect();
    raised.into_iter().collect()
}

fn sorted<T: Ord>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    items
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// The files where a change speaks of each signal, for the ones whose names do not.
type Said = BTreeMap<&'static str, Vec<String>>;

/// What distinguishes one derived obligation from another; `build` adds the rest.
struct Draft<'a> {
    origin_key: String,
    claim: String,
    capabilities: Vec<String>,
    criticality: &'a str,
    derivation: &'static str,
    reason: String,
    paths: Vec<String>,
    enforced: bool,
    acceptance_ids: Vec<u64>,
    policy_ids: Vec<&'static str>,
    requirement_ids: Vec<String>,
    architecture_ids: Vec<String>,
    verifiers: Vec<String>,
    mandatory: bool,
}

struct Compiler<'a> {
    task: &'a Record,
    id: &'a str,
    risk: &'a str,
    scope: Vec<String>,
    requirements: Vec<String>,
    boundaries: Vec<String>,
    phase: Phase,
}

impl<'a> Compiler<'a> {
    fn new(task: &'a Record, phase: Phase) -> Result<Compiler<'a>> {
        let mut requirements = texts(task, "requirements")?;
        requirements.sort();
        let mut boundaries = texts(task, "boundaries")?;
        boundaries.sort();
        Ok(Compiler {
            task,
            id: text(task, "id")?,
            risk: text(task, "risk")?,
            scope: texts(task, "scope")?,
            requirements,
            boundaries,
            phase,
        })
    }

    fn enforced(&self) -> bool {
        self.phase == Phase::Reconciled
    }

    fn draft(&self, origin_key: String, claim: &str, capabilities: &[&str]) -> Draft<'a> {
        Draft {
            origin_key,
            claim: claim.to_owned(),
            capabilities: capabilities.iter().map(|name| (*name).to_owned()).collect(),
            criticality: self.risk,
            derivation: "POLICY",
            reason: String::new(),
            paths: Vec::new(),
            enforced: self.enforced(),
            acceptance_ids: Vec::new(),
            policy_ids: Vec::new(),
            requirement_ids: self.requirements.clone(),
            architecture_ids: Vec::new(),
            verifiers: Vec::new(),
            mandatory: true,
        }
    }

    fn build(&self, draft: Draft) -> Record {
        let origin = record([
            ("requirement_ids", draft.requirement_ids.into()),
            ("acceptance_ids", draft.acceptance_ids.into()),
            ("policy_ids", draft.policy_ids.into()),
            ("architecture_ids", draft.architecture_ids.into()),
            ("generated_reason", draft.reason.into()),
        ]);
        let nothing = || Value::Array(Vec::new());
        record([
            ("id", obligation_id(self.id, &draft.origin_key).into()),
            ("task_id", self.id.into()),
            ("claim", draft.claim.into()),
            ("origin", origin.into()),
            ("derivation", draft.derivation.into()),
            ("criticality", draft.criticality.into()),
            ("mandatory", draft.mandatory.into()),
            ("status", "UNRESOLVED".into()),
            ("phase", self.phase.as_str().into()),
            ("enforced", draft.enforced.into()),
            (
                "acceptable_proof_capabilities",
                sorted(draft.capabilities).into(),
            ),
            ("required_verifiers", sorted(draft.verifiers).into()),
            ("affected_paths", sorted(draft.paths).into()),
            ("affected_symbols", nothing()),
            ("dependencies", nothing()),
        ])
    }

    /// `contract_obligations`: one per acceptance criterion, with the verifiers it names.
    fn contract(&self, registry: &Registry) -> Result<Vec<Record>> {
        let verification = list(self.task, "verification")?;
        let mut result = Vec::new();
        for (index, criterion) in texts(self.task, "acceptance")?.iter().enumerate() {
            let position = Value::from(index);
            let covering = verification.iter().filter(|spec| {
                spec["acceptance"]
                    .as_array()
                    .is_some_and(|indexes| indexes.contains(&position))
            });
            let mut draft = self.draft(format!("acceptance:{index}"), criterion, &[]);
            for spec in covering {
                let kind = spec["kind"].as_str().unwrap_or_default();
                draft.capabilities.extend(registry.get(kind)?.capabilities);
                draft.verifiers.push(digest(spec));
            }
            draft.derivation = "CONTRACT";
            draft.reason = "acceptance criterion declared in the task contract".into();
            draft.paths.clone_from(&self.scope);
            draft.enforced = true;
            draft.acceptance_ids = vec![index as u64];
            draft.architecture_ids.clone_from(&self.boundaries);
            result.push(self.build(draft));
        }
        Ok(result)
    }

    /// `policy_obligations`; `because` marks the ones an indirect dependency raised.
    fn policy(&self, paths: &[String], said: &Said, because: Option<&str>) -> Vec<Record> {
        let mut result = Vec::new();
        for (policy, signal, claim, capabilities, minimum) in POLICY_RULES {
            let mut matched: Vec<String> = paths
                .iter()
                .filter(|path| raises(signal, path))
                .cloned()
                .collect();
            let named = !matched.is_empty();
            if !named {
                let Some(files) = said.get(signal) else {
                    continue;
                };
                matched.clone_from(files);
            }
            let mut draft = self.draft(format!("policy:{policy}"), claim, capabilities);
            draft.reason = if named {
                format!("observed {signal} surface in {}", first_five(&matched))
            } else {
                format!("the change speaks of {signal} in {}", first_five(&matched))
            };
            if let Some(because) = because {
                draft.derivation = "IMPACT";
                draft.reason += &format!("; reached through {because}");
            }
            draft.criticality = stronger(self.risk, minimum);
            draft.paths = matched;
            draft.policy_ids = vec![policy];
            result.push(self.build(draft));
        }
        result
    }

    /// `human_obligation`: critical work needs a person to have accepted it.
    fn human(&self, paths: &[String]) -> Option<Record> {
        if self.risk != "CRITICAL" {
            return None;
        }
        let mut observed = paths.to_vec();
        observed.sort();
        if observed.is_empty() {
            observed.clone_from(&self.scope);
        }
        let mut draft = self.draft(
            "policy:HUMAN-ACCEPTANCE".into(),
            "A human explicitly accepted this critical change.",
            &["human_judgment"],
        );
        draft.reason = format!(
            "CRITICAL risk requires a recorded human acceptance of {}",
            observed[..observed.len().min(5)].join(", ")
        );
        draft.paths = observed;
        draft.policy_ids = vec!["HUMAN-ACCEPTANCE"];
        draft.architecture_ids.clone_from(&self.boundaries);
        Some(self.build(draft))
    }

    /// `falsification_obligation`: risky work needs its own tests put to the test.
    fn falsification(&self, paths: &[String]) -> Option<Record> {
        if !matches!(self.risk, "HIGH" | "CRITICAL") {
            return None;
        }
        let mut draft = self.draft(
            "policy:TEST-STRENGTH".into(),
            "The tests covering this change detect meaningful implementation errors.",
            &["falsification", "test_strength", "falsification_review"],
        );
        draft.reason = format!(
            "{} risk requires falsifying the strength of its tests",
            self.risk
        );
        draft.paths = if paths.is_empty() {
            self.scope.clone()
        } else {
            paths.to_vec()
        };
        draft.policy_ids = vec!["TEST-STRENGTH"];
        Some(self.build(draft))
    }

    /// `impact_obligations`: what the change reaches beyond the paths it edited.
    fn impact(&self, store: &Store, reach: &Record) -> Result<Vec<Record>> {
        let mut result = self.policy(
            &texts(reach, "dependent_paths")?,
            &Said::new(),
            Some("recorded dependencies of the changed files"),
        );
        for id in texts(reach, "dependent_requirements")? {
            let entity = store.get(&id, None)?;
            let name = text(&entity, "name")?;
            let mut draft = self.draft(
                format!("impact:requirement:{id}"),
                &format!("Requirement {name} still holds after this change."),
                &["regression", "acceptance", "integration"],
            );
            draft.criticality = stronger(self.risk, "STANDARD");
            draft.derivation = "IMPACT";
            draft.reason = format!("{name} depends on a file this change modified");
            draft.paths = texts(reach, "changed_paths")?;
            draft.requirement_ids = vec![id];
            draft.mandatory = matches!(text(&entity, "authority")?, "human" | "contract");
            result.push(self.build(draft));
        }
        Ok(result)
    }
}

fn first_five(paths: &[String]) -> String {
    let mut paths = paths.to_vec();
    paths.sort();
    paths.truncate(5);
    paths.join(", ")
}

/// What `compile_obligations` returns.
pub struct Compiled {
    pub observed_paths: Vec<String>,
    pub signals: Vec<&'static str>,
    pub impact: Option<Record>,
    /// In identifier order, one per claim.
    pub obligations: Vec<Record>,
}

pub fn compile_obligations(
    env: &Env,
    store: &Store,
    task: &Record,
    registry: &Registry,
    phase: Phase,
) -> Result<Compiled> {
    let (paths, said, reach) = match phase {
        Phase::Initial => (texts(task, "scope")?, Said::new(), None),
        Phase::Reconciled => {
            let paths = changed_paths(env, store, task)?;
            let reach = impact::reached(store, &paths)?;
            let workspace = workspace_root(env, store, task)?;
            let said = content::signals(&Baseline::of(env, store, task)?, &workspace, &paths)?;
            (paths, said, Some(reach))
        }
    };
    let compiler = Compiler::new(task, phase)?;
    let mut obligations = compiler.contract(registry)?;
    obligations.extend(compiler.policy(&paths, &said, None));
    obligations.extend(compiler.human(&paths));
    obligations.extend(compiler.falsification(&paths));
    if let Some(reach) = &reach {
        obligations.extend(compiler.impact(store, reach)?);
        let symbols = texts(reach, "observed_symbols")?;
        for obligation in &mut obligations {
            let affected = texts(obligation, "affected_paths")?;
            let touched: Vec<&String> = symbols
                .iter()
                .filter(|symbol| in_scope(symbol.split("::").next().unwrap_or(""), &affected))
                .collect();
            let touched = sorted(touched.into_iter().cloned());
            obligation.insert("affected_symbols".into(), touched.into());
        }
    }
    // A policy can be raised both by a changed path and by one the change reaches; the
    // copies only differ in where they were seen.
    let mut merged: BTreeMap<String, Record> = BTreeMap::new();
    for obligation in obligations {
        let id = text(&obligation, "id")?.to_owned();
        let combined = match merged.get(&id) {
            None => obligation,
            Some(previous) => {
                let mut paths = texts(previous, "affected_paths")?;
                paths.extend(texts(&obligation, "affected_paths")?);
                with(previous, [("affected_paths", sorted(paths).into())])
            }
        };
        merged.insert(id, combined);
    }
    let mut signals = signals(&paths);
    signals.extend(said.keys());
    Ok(Compiled {
        signals: sorted(signals),
        observed_paths: paths,
        impact: reach,
        obligations: merged.into_values().collect(),
    })
}
