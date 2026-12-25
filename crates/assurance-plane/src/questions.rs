//! What is unsettled around a task or the project, as questions for the owner. ADK 3 adds
//! it (ADK3-310, S10).
//!
//! A question is not stored: [`open`] derives it from the records each time, so it goes
//! away with its cause. Its text is ADK's; what the records say is shown apart, as data.
//! [`propose`] stores an answer that changes nothing. [`confirm`] is the owner's: it checks
//! that the question is still the one that was answered and then does what the option says,
//! with the operations the owner already has, in one transaction.
//!
//! An imported record that the owner settles keeps being one the import writes. It says
//! what was settled (`settled`), and that holds while its text is the same: see `merge`.

use crate::compiled_context::{Known, Pool, READING, UNAPPROVED};
use crate::knowledge::{changeset, impact, promote, submit};
use crate::plane::{Env, Plane};
use crate::record::{flag, malformed, record, text, texts, version, with};
use crate::{Record, Result, Store};
use adk_assurance::ControlError;
use adk_assurance::error::require;
use adk_assurance::json::{digest, encode, object, py_blank};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The kind of record an answer is.
pub const ANSWER: &str = "answer";
/// The questions of one call: the most, and how many when nobody says.
pub const MAX_OPEN: i64 = 50;
pub const DEFAULT_OPEN: i64 = 10;
/// The most bytes a question takes in a list. One that needs more is only announced there, so
/// nothing that is written about it leaves less room for the others.
pub const MAX_LISTED_BYTES: usize = 8_000;
/// The most bytes of a question an agent gets when it asks for that one. The owner gets all.
pub const MAX_QUESTION_BYTES: usize = 40_000;
/// The records and the options of a question that is only announced.
pub const MAX_SHOWN: usize = 2;
/// The proposals one question shows.
pub const MAX_SHOWN_ANSWERS: usize = 5;
/// The most bytes of the text and of the reason of an answer.
pub const MAX_TEXT_BYTES: usize = 2_000;
/// The proposals that can wait for one question. The owner can always add another.
pub const MAX_PROPOSED: usize = 20;

const OWNER: &str = "local-owner";
const PROPOSED: &str = "PROPOSED";
const CONFIRMED: &str = "CONFIRMED";
/// The predicate of the claim that says how a requirement is accepted.
const ACCEPTANCE: &str = "acceptance";
/// Only somebody's inference stands behind a requirement.
const INFERRED: &str = "inferred";
/// The labels ADK gives to what is not settled.
const LABELS: [&str; 10] = [
    "contradicted",
    "unsupported",
    "stale",
    "needs_revalidation",
    "superseded",
    "blocked",
    "ambiguous",
    "assumption",
    UNAPPROVED,
    INFERRED,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Claims with different values for one thing.
    Claims,
    /// Two pieces of knowledge that contradict each other.
    Conflict,
    /// A record that is blocked, stale or only inferred.
    Unsettled,
    /// A requirement that nothing says how to accept.
    Acceptance,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Claims => "claims",
            Kind::Conflict => "conflict",
            Kind::Unsettled => "unsettled",
            Kind::Acceptance => "acceptance",
        }
    }

    fn question(self) -> &'static str {
        match self {
            Kind::Claims => "Which of these claims is right?",
            Kind::Conflict => "These two contradict each other. Which one holds?",
            Kind::Unsettled => "Does this hold as it is written?",
            Kind::Acceptance => "How will it be known that this requirement is met?",
        }
    }
}

/// What the owner can decide, and what ADK does then.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Choice {
    /// The record holds as it is written.
    Holds,
    /// The record is retired.
    Retire,
    /// This one of the two holds, and the other is retired.
    Keep(String),
    Both,
    Claim(String),
    /// The text of the answer is the criterion.
    Describe,
}

impl Choice {
    fn id(&self) -> String {
        match self {
            Choice::Holds => "holds".into(),
            Choice::Retire => "retire".into(),
            Choice::Keep(id) => format!("keep:{id}"),
            Choice::Both => "both".into(),
            Choice::Claim(id) => format!("claim:{id}"),
            Choice::Describe => "describe".into(),
        }
    }

    fn consequence(&self) -> &'static str {
        match self {
            Choice::Holds => {
                "Its blocks are lifted and ADK takes it as approved by the owner. Imports \
                 still update it, and if its text changes what the new text says of itself \
                 counts again."
            }
            Choice::Retire => {
                "It is retired. A task that names it is not ready until it is replaced, and \
                 no import writes it again."
            }
            Choice::Keep(_) => {
                "The other one is retired: a task that names it is not ready until it is \
                 replaced, and no import writes it again."
            }
            Choice::Both => {
                "Both stay in force and ADK stops reporting this pair until one of them \
                 changes."
            }
            Choice::Claim(_) => {
                "It becomes the owner's word, and the other claims about the same thing are \
                 superseded."
            }
            Choice::Describe => {
                "The text becomes the owner's word on when the requirement is met, and every \
                 context of a task that needs the requirement has it."
            }
        }
    }

    fn takes_text(&self) -> bool {
        *self == Choice::Describe
    }

    /// Whether taking this option takes this record as it is written.
    fn approves(&self, id: &str) -> bool {
        match self {
            Choice::Holds | Choice::Both | Choice::Describe => true,
            Choice::Retire => false,
            Choice::Keep(kept) | Choice::Claim(kept) => kept == id,
        }
    }

    /// `sizes` has the records the options are about, and the bytes of what each says.
    fn to_json(&self, sizes: &[(&str, usize)]) -> Value {
        let (approved, discarded): (Vec<_>, Vec<_>) =
            sizes.iter().copied().partition(|(id, _)| self.approves(id));
        let bytes: usize = discarded.iter().map(|(_, bytes)| bytes).sum();
        object([
            ("option", self.id().into()),
            ("consequence", self.consequence().into()),
            ("takes_text", self.takes_text().into()),
            ("approves", approved.into_iter().map(|(id, _)| id).collect()),
            (
                "discards",
                object([("records", discarded.len().into()), ("bytes", bytes.into())]),
            ),
        ])
    }
}

/// How much of a question is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Detail {
    /// What it is about, and that there is more.
    Announced,
    /// Everything but the answers proposed.
    Records,
    Whole,
}

struct Question {
    kind: Kind,
    id: String,
    /// It changes when a record concerned, its reasons or the options do.
    fingerprint: String,
    reasons: BTreeSet<String>,
    /// The records it is about, in the order they are shown.
    concerns: Vec<String>,
    /// The kind each of those is in the store, when it is knowledge.
    stored: HashMap<String, &'static str>,
    choices: Vec<Choice>,
    /// How many relations reach the records concerned. Claims about them do not count, since
    /// any agent can add one.
    weight: usize,
}

impl Question {
    fn new(
        pool: &Pool,
        kind: Kind,
        about: &[&str],
        concerns: Vec<String>,
        reasons: BTreeSet<String>,
        choices: Vec<Choice>,
    ) -> Question {
        let id = digest(&[&[kind.as_str()], about].concat().into());
        let stored = concerns.iter();
        let stored = stored.filter_map(|id| Some((id.clone(), pool.known[id].knowledge?)));
        Question {
            kind,
            id: format!("QUESTION-{}", &id[..24]),
            fingerprint: fingerprint(pool, kind, &concerns, &reasons),
            reasons,
            stored: stored.collect(),
            concerns,
            choices,
            weight: 0,
        }
    }

    /// As much of the question as fits in `most` bytes. What others proposed is left out
    /// before what the question is about.
    fn within(&self, pool: &Pool, answers: &[&Record], most: usize) -> Value {
        let details = [Detail::Whole, Detail::Records].into_iter();
        let mut shown = details.map(|detail| self.to_json(pool, answers, detail));
        shown
            .find(|shown| encode(shown).len() <= most)
            .unwrap_or_else(|| self.to_json(pool, answers, Detail::Announced))
    }

    fn to_json(&self, pool: &Pool, answers: &[&Record], detail: Detail) -> Value {
        let is_whole = detail != Detail::Announced;
        let most = if is_whole { usize::MAX } else { MAX_SHOWN };
        let sizes: Vec<(&str, usize)> = self
            .concerns
            .iter()
            .map(|id| (id.as_str(), encode(&says(&pool.known[id]).into()).len()))
            .collect();
        let bytes: usize = sizes.iter().map(|(_, bytes)| bytes).sum();
        let incomplete = format!(
            "Its records have {bytes} bytes and are not all here. Asked for by its id, an agent \
             gets a question of up to {MAX_QUESTION_BYTES} bytes and the owner gets any"
        );
        // Nobody chooses between a claim and what it is about.
        let about = &sizes[usize::from(self.kind == Kind::Claims)..];
        let concerns = self.concerns.iter().take(most);
        let concerns = concerns.map(|id| shown_record(&pool.known[id], is_whole));
        let choices = self.choices.iter().take(most);
        let shown = match detail {
            Detail::Whole => answers.iter().take(MAX_SHOWN_ANSWERS),
            _ => answers.iter().take(0),
        };
        object([
            ("id", self.id.as_str().into()),
            // Who has it has been given all that it stands for.
            (
                "fingerprint",
                is_whole.then_some(self.fingerprint.as_str()).into(),
            ),
            ("kind", self.kind.as_str().into()),
            ("question", self.kind.question().into()),
            ("reasons", self.reasons.iter().cloned().collect()),
            ("incomplete", (!is_whole).then_some(incomplete).into()),
            ("concerns", concerns.collect()),
            ("concerns_total", self.concerns.len().into()),
            (
                "options",
                choices.map(|choice| choice.to_json(about)).collect(),
            ),
            ("options_total", self.choices.len().into()),
            (
                "answers",
                shown
                    .map(|answer| Value::Object((*answer).clone()))
                    .collect(),
            ),
            ("answers_total", answers.len().into()),
        ])
    }
}

/// The start of a text, at most `limit` bytes of it.
pub(crate) fn clip(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    format!("{}…", &text[..text.floor_char_boundary(limit)])
}

/// What a record says: all of it, whoever wrote each part. Only the version is always ADK's.
fn says(known: &Known) -> Record {
    let mut content = known.content.clone();
    content.retain(|key, _| key != "version");
    let relations = known.relations.clone();
    content.extend(relations.map(|relations| ("relations".to_owned(), relations)));
    content
}

/// Whether a field of a piece of knowledge is only what ADK notes of its state, which an
/// answer to another question or an import may change. The name is not enough: the owner can
/// write any field of an entity, and a claim has those its author sent.
fn is_state(pool: &Pool, key: &str, value: &Value) -> bool {
    let labels = |value: &Value| {
        let mut labels = value.as_array().into_iter().flatten();
        value.is_array() && labels.all(|label| LABELS.iter().any(|known| label == known))
    };
    match key {
        "stale" => value.is_boolean(),
        "import_version" => value.is_i64(),
        "blockers" => labels(value),
        "settled" => value.as_object().is_some_and(|settled| {
            let decision = value["decision"].as_str();
            settled.len() == 2
                && labels(&value["reasons"])
                && decision.is_some_and(|id| pool.decided.contains(id))
        }),
        _ => false,
    }
}

/// A record with the start of its texts and, if it is `whole`, with all it says.
fn shown_record(known: &Known, whole: bool) -> Value {
    let (title, statement) = if whole { (200, 400) } else { (100, 200) };
    object([
        ("id", known.node.id.as_str().into()),
        ("type", known.node.kind.as_str().into()),
        ("title", clip(&known.node.title, title).into()),
        ("statement", clip(&known.node.statement, statement).into()),
        ("authority", known.authority.as_str().into()),
        ("observation", known.observation.as_str().into()),
        ("origin", known.origin.clone()),
        ("content", whole.then(|| says(known)).into()),
    ])
}

/// Whether the owner has settled this of the record as it is written now.
pub(crate) fn is_settled(record: &Record, reason: &str) -> bool {
    let settled = record.get("settled").and_then(|s| s["reasons"].as_array());
    settled.is_some_and(|reasons| reasons.iter().any(|settled| settled == reason))
}

/// Identifies a question together with what its records say, and not with what ADK notes of
/// them.
fn fingerprint(pool: &Pool, kind: Kind, concerns: &[String], reasons: &BTreeSet<String>) -> String {
    let all = |id: &String| -> Value {
        let known = &pool.known[id];
        let mut content = says(known);
        content.retain(|key, value| known.knowledge.is_none() || !is_state(pool, key, value));
        vec![Value::from(id.as_str()), content.into()].into()
    };
    let parts: Vec<Value> = vec![
        kind.as_str().into(),
        concerns.iter().map(all).collect(),
        reasons.iter().cloned().collect(),
    ];
    digest(&parts.into())
}

/// What the owner confirmed.
#[derive(Default)]
pub(crate) struct Closed {
    /// The questions that ended without a change in their records, by their fingerprints.
    pub(crate) closed: BTreeSet<String>,
    /// What each answer left written.
    pub(crate) decided: BTreeSet<String>,
}

pub(crate) fn closed(store: &Store) -> Result<Closed> {
    let mut found = Closed::default();
    for answer in store.list(ANSWER)? {
        if text(&answer, "state")? != CONFIRMED {
            continue;
        }
        let choice = text(&answer, "option")?;
        if choice == Choice::Both.id() || choice == Choice::Describe.id() {
            found
                .closed
                .insert(text(&answer, "fingerprint")?.to_owned());
        }
        found.decided.insert(text(&answer, "outcome")?.to_owned());
    }
    Ok(found)
}

/// Whether the owner said that both of these hold, and they still say the same.
pub(crate) fn is_agreed(pool: &Pool, pair: &[String; 2]) -> bool {
    let is_known = pair.iter().all(|id| pool.known.contains_key(id));
    let mark = || fingerprint(pool, Kind::Conflict, pair, &BTreeSet::new());
    is_known && !pool.closed.is_empty() && pool.closed.contains(&mark())
}

struct Open {
    questions: Vec<Question>,
    /// The contradictions that were not looked for, and why.
    unexamined: Option<String>,
}

impl Open {
    /// This question, or why it is not there.
    fn find(&self, id: &str, code: &'static str, message: &str) -> Result<&Question> {
        let found = self.questions.iter().find(|question| question.id == id);
        Ok(found.ok_or_else(|| match &self.unexamined {
            Some(why) => ControlError::new(
                "CONTEXT_LIMIT",
                format!("The question is not open, or it is about what was not examined. {why}"),
            ),
            None => ControlError::new(code, message),
        })?)
    }
}

fn is_requirement(known: &Known) -> bool {
    known.own("graph") == "requirement"
        && matches!(known.node.kind.as_str(), "requirement" | "business_rule")
}

fn reasons(known: &Known) -> BTreeSet<String> {
    let mut reasons = known.blocked.clone();
    if is_requirement(known)
        && known.authority == "inference"
        && !is_settled(&known.content, INFERRED)
    {
        reasons.insert(INFERRED.into());
    }
    reasons
}

/// The questions about any of these records, or about all of them: first those that keep
/// something from being settled, and of each kind of urgency the most connected. Those that
/// exist because of a claim come last: any agent can make as many as it likes.
fn derive(store: &Store, pool: &Pool, scope: Option<&BTreeSet<String>>) -> Result<Open> {
    let asked = |id: &str| scope.is_none_or(|scope| scope.contains(id));
    let conflicts = pool.conflicts(&asked)?;
    // A context has both sides of a conflict, so what is unsettled in either matters.
    let sides = conflicts.found.iter().flatten();
    let sides: BTreeSet<&str> = sides.map(String::as_str).collect();
    let within = |id: &str| asked(id) || sides.contains(id);
    let mut accepted: BTreeSet<String> = BTreeSet::new();
    for task in store.list("task")? {
        // A task cannot be created without acceptance criteria.
        if !matches!(text(&task, "state")?, "CANCELLED" | "SUPERSEDED") {
            accepted.extend(texts(&task, "requirements")?);
        }
    }
    let tests = pool.links.iter().filter(|link| {
        link.relation == "verified_by" && pool.known.get(&link.target).is_some_and(|t| t.is_active)
    });
    accepted.extend(tests.map(|link| link.source.clone()));

    let mut questions = Vec::new();
    let mut claims: BTreeMap<(&str, String), Vec<&Known>> = BTreeMap::new();
    let active = pool.claims.iter().map(|id| &pool.known[id]);
    for claim in active.filter(|claim| claim.is_active) {
        let predicate = claim.content.get("predicate").map(encode);
        let key = (claim.own("subject"), predicate.unwrap_or_default());
        claims.entry(key).or_default().push(claim);
    }
    for (id, known) in pool.known.iter().filter(|(_, known)| known.is_active) {
        if known.knowledge.is_none() || known.is_code() || !within(id) {
            continue;
        }
        let reasons = reasons(known);
        let concerns = vec![id.clone()];
        if !reasons.is_empty() {
            let choices = vec![Choice::Holds, Choice::Retire];
            let kind = Kind::Unsettled;
            questions.push(Question::new(pool, kind, &[id], concerns, reasons, choices));
        } else if is_requirement(known) && !accepted.contains(id) {
            let choices = vec![Choice::Describe, Choice::Retire];
            let kind = Kind::Acceptance;
            let question = Question::new(pool, kind, &[id], concerns, reasons, choices);
            if !pool.closed.contains(&question.fingerprint) {
                questions.push(question);
            }
        }
    }
    for ((subject, predicate), group) in &claims {
        let is_open = group.iter().any(|c| c.own("disposition") == "CONFLICTING");
        // One about something stale waits for what makes it stale.
        let standing = pool.known.get(*subject);
        let stands = standing.is_some_and(|s| s.is_active && !flag(&s.content, "stale"));
        if is_open && stands && within(subject) {
            let ids: Vec<String> = group.iter().map(|claim| claim.node.id.clone()).collect();
            let choices = ids.iter().cloned().map(Choice::Claim).collect();
            let concerns = [&[(*subject).to_owned()][..], &ids].concat();
            let about = [*subject, predicate.as_str()];
            let none = BTreeSet::new();
            let kind = Kind::Claims;
            questions.push(Question::new(pool, kind, &about, concerns, none, choices));
        }
    }
    for pair in &conflicts.found {
        let keep = pair.iter().cloned().map(Choice::Keep);
        let choices = keep.chain([Choice::Both]).collect();
        let about = [pair[0].as_str(), pair[1].as_str()];
        let (none, kind) = (BTreeSet::new(), Kind::Conflict);
        let concerns = pair.to_vec();
        questions.push(Question::new(pool, kind, &about, concerns, none, choices));
    }
    let mut degree: HashMap<&str, usize> = HashMap::new();
    for link in pool.links.iter().filter(|link| link.relation != "about") {
        *degree.entry(&link.source).or_default() += 1;
        *degree.entry(&link.target).or_default() += 1;
    }
    for question in &mut questions {
        let ids = question.concerns.iter();
        question.weight = ids.filter_map(|id| degree.get(id.as_str())).sum();
    }
    questions.sort_by(|a, b| {
        let urgency = |kind: Kind| match kind {
            Kind::Unsettled | Kind::Conflict => 0,
            Kind::Acceptance => 1,
            Kind::Claims => 2,
        };
        let key = |q: &Question| (urgency(q.kind), Reverse(q.weight), q.kind);
        key(a).cmp(&key(b)).then_with(|| a.id.cmp(&b.id))
    });
    Ok(Open {
        questions,
        unexamined: conflicts.unexamined,
    })
}

/// The records of the plane and the questions about them, or about what a task needs and
/// has to obey.
fn gather(plane: &Plane, task_id: Option<&str>) -> Result<(Pool, Open)> {
    let store = &plane.store;
    let mut pool = Pool::of(store)?;
    let scope = match task_id {
        None => None,
        Some(id) => {
            let task = store.get(id, Some("task"))?;
            let roots = pool.mark_named(plane, &task)?;
            let mut scope = pool.needed(&roots);
            pool.mark_knowledge(&scope, &roots);
            let marked = pool.known.iter().filter(|(_, known)| !known.why.is_empty());
            scope.extend(marked.map(|(id, _)| id.clone()));
            Some(scope)
        }
    };
    let open = derive(store, &pool, scope.as_ref())?;
    Ok((pool, open))
}

/// The answers that wait for the owner, by the fingerprint of their question. A question
/// shows the first [`MAX_SHOWN_ANSWERS`].
fn waiting(answers: &[Record]) -> Result<HashMap<&str, Vec<&Record>>> {
    let mut waiting: HashMap<&str, Vec<&Record>> = HashMap::new();
    for answer in answers {
        if text(answer, "state")? == PROPOSED {
            let answered = text(answer, "fingerprint")?;
            waiting.entry(answered).or_default().push(answer);
        }
    }
    Ok(waiting)
}

/// Which open questions to show.
#[derive(Debug, Clone, Copy, Default)]
pub struct Query<'a> {
    /// Only what this task needs or has to obey.
    pub task_id: Option<&'a str>,
    /// Only this one, wherever it is in the list.
    pub question_id: Option<&'a str>,
    pub limit: Option<i64>,
    /// How many to pass over.
    pub offset: Option<i64>,
}

/// The open questions, with the answers that wait for the owner. It only reads.
pub fn open(plane: &Plane, query: &Query<'_>, by_owner: bool) -> Result<Record> {
    let limit = query.limit.unwrap_or(DEFAULT_OPEN);
    let offset = query.offset.unwrap_or(0);
    require(
        (1..=MAX_OPEN).contains(&limit) && offset >= 0,
        "INVALID_QUERY",
        &format!("Ask for 1 to {MAX_OPEN} questions, after passing over 0 or more"),
    )?;
    let (pool, found) = gather(plane, query.task_id)?;
    let answers = plane.store.list(ANSWER)?;
    let waiting = waiting(&answers)?;
    let (page, most): (Vec<&Question>, usize) = match query.question_id {
        None => {
            let after = found.questions.iter().skip(offset as usize);
            (after.take(limit as usize).collect(), MAX_LISTED_BYTES)
        }
        Some(id) => {
            let message = "No open question has this id; it may be settled";
            let named = found.find(id, "NOT_FOUND", message)?;
            let most = if by_owner {
                usize::MAX
            } else {
                MAX_QUESTION_BYTES
            };
            (vec![named], most)
        }
    };
    let count = |questions: &mut dyn Iterator<Item = &Question>| -> Record {
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for question in questions {
            *kinds.entry(question.kind.as_str()).or_default() += 1;
        }
        let kinds = kinds.into_iter();
        kinds.map(|(kind, n)| (kind.to_owned(), n.into())).collect()
    };
    let here: BTreeSet<&str> = page.iter().map(|question| question.id.as_str()).collect();
    let others = found.questions.iter();
    let omitted = count(&mut others.filter(|question| !here.contains(question.id.as_str())));
    let next = offset.saturating_add(page.len() as i64);
    let is_last = query.question_id.is_some() || next >= found.questions.len() as i64;
    let listed = page.iter().map(|question| {
        let answers = waiting.get(question.fingerprint.as_str());
        question.within(&pool, answers.map(Vec::as_slice).unwrap_or_default(), most)
    });
    Ok(record([
        ("reading", READING.into()),
        ("task_id", query.task_id.into()),
        ("total", found.questions.len().into()),
        ("by_kind", count(&mut found.questions.iter()).into()),
        ("truncated", (!omitted.is_empty()).into()),
        ("omitted", omitted.into()),
        ("next_offset", (!is_last).then_some(next).into()),
        ("unexamined", found.unexamined.as_deref().into()),
        ("questions", listed.collect()),
    ]))
}

/// An answer as it is given.
#[derive(Debug, Clone, Copy)]
pub struct Proposal<'a> {
    pub question_id: &'a str,
    /// Of the question as it was read.
    pub fingerprint: &'a str,
    pub option: &'a str,
    /// Only for an option that takes one.
    pub text: Option<&'a str>,
    pub reason: &'a str,
    /// The task the question was asked for, if it was.
    pub task_id: Option<&'a str>,
}

/// The question as it is now, if it still is the one that was answered.
fn unchanged<'a>(found: &'a Open, id: &str, fingerprint: &str) -> Result<&'a Question> {
    let message = "The question was settled or what it is about has changed; read it again";
    let question = found.find(id, "STALE_ANSWER", message)?;
    require(question.fingerprint == fingerprint, "STALE_ANSWER", message)?;
    Ok(question)
}

/// The questions about these records as the store has them now.
fn current(store: &Store, concerns: &[String]) -> Result<Open> {
    let scope = concerns.iter().cloned().collect();
    derive(store, &Pool::of(store)?, Some(&scope))
}

/// Stores an answer for the owner to look at. It changes nothing else, whoever gives it.
/// Giving the same answer again returns the one there is.
pub fn propose(plane: &mut Plane, given: &Proposal<'_>, by_owner: bool) -> Result<Record> {
    for said in [Some(given.reason), given.text].into_iter().flatten() {
        require(
            !py_blank(said) && said.len() <= MAX_TEXT_BYTES,
            "INVALID_ANSWER",
            &format!("The text and the reason have 1 to {MAX_TEXT_BYTES} bytes"),
        )?;
    }
    let actor = if by_owner { OWNER } else { "agent" };
    let (_, found) = gather(plane, given.task_id)?;
    let asked = unchanged(&found, given.question_id, given.fingerprint)?;
    let concerns = &asked.concerns;
    plane.store.transaction(|store| {
        let found = current(store, concerns)?;
        let question = unchanged(&found, given.question_id, given.fingerprint)?;
        let choice = question.choices.iter().find(|c| c.id() == given.option);
        let choice = choice.ok_or_else(|| {
            ControlError::new("INVALID_ANSWER", "The question does not have this option")
        })?;
        require(
            choice.takes_text() == given.text.is_some(),
            "INVALID_ANSWER",
            "Give a text with the options that take one, and only with them",
        )?;
        let answer = record([
            ("question_id", given.question_id.into()),
            ("fingerprint", given.fingerprint.into()),
            ("concerns", concerns.clone().into()),
            ("option", given.option.into()),
            ("text", given.text.into()),
            ("reason", given.reason.into()),
            ("state", PROPOSED.into()),
            ("authority", "inference".into()),
            ("observation", "INFERRED".into()),
            ("proposed_by", actor.into()),
        ]);
        let waiting: Vec<Record> = store
            .list(ANSWER)?
            .into_iter()
            .filter(|other| {
                ["fingerprint", "state"]
                    .iter()
                    .all(|key| other.get(*key) == answer.get(*key))
            })
            .collect();
        let same = |other: &&Record| {
            answer
                .iter()
                .all(|(key, value)| other.get(key) == Some(value))
        };
        if let Some(same) = waiting.iter().find(same) {
            return Ok(same.clone());
        }
        require(
            by_owner || waiting.len() < MAX_PROPOSED,
            "TOO_MANY_ANSWERS",
            "The question has enough answers waiting for the owner",
        )?;
        store.put(ANSWER, &answer, None, actor)
    })
}

/// The owner accepts an answer, and ADK does what its option says. Refused when the
/// question is no longer the one that was answered, or when it does not show this answer.
///
/// The fingerprint of the answer stands for all that the records say, and is only given
/// together with it. Whoever calls this shows the owner what the option approves.
pub fn confirm(plane: &mut Plane, id: &str, reason: &str) -> Result<Record> {
    require(
        !py_blank(reason),
        "DECISION_REQUIRED",
        "Confirming an answer needs the reason of the owner",
    )?;
    let Plane { env, store, .. } = plane;
    store.transaction(|store| {
        let answer = store.get(id, Some(ANSWER))?;
        require(
            text(&answer, "state")? == PROPOSED,
            "ALREADY_CONFIRMED",
            "This answer was confirmed before",
        )?;
        let concerns = texts(&answer, "concerns")?;
        let found = current(store, &concerns)?;
        let id = text(&answer, "question_id")?;
        let question = unchanged(&found, id, text(&answer, "fingerprint")?)?;
        let answers = store.list(ANSWER)?;
        let waiting = waiting(&answers)?;
        let mut shown = waiting[question.fingerprint.as_str()]
            .iter()
            .take(MAX_SHOWN_ANSWERS);
        // The owner knows their own words, but not those of somebody else that no list has.
        require(
            text(&answer, "proposed_by")? == OWNER
                || shown.any(|shown| shown["id"] == answer["id"]),
            "ANSWER_NOT_SHOWN",
            "Too many answers wait for this question and it does not show this one; the owner \
             can give it as their own",
        )?;
        let option = text(&answer, "option")?;
        let choice = question.choices.iter().find(|c| c.id() == option);
        let choice = choice.ok_or_else(|| malformed("answer option"))?;
        let done = carry_out(env, store, question, choice, &answer, reason)?;
        let answer = store.put(
            ANSWER,
            &with(
                &answer,
                [
                    ("state", CONFIRMED.into()),
                    ("confirmation", reason.into()),
                    ("outcome", done.outcome.as_str().into()),
                ],
            ),
            Some(version(&answer)?),
            OWNER,
        )?;
        Ok(record([
            ("answer", answer.into()),
            ("changed", done.changed.into()),
            ("affected", done.affected.into()),
        ]))
    })
}

struct Done {
    /// The `decision` or the canonical `claim` the confirmation left.
    outcome: String,
    /// Records with a new version.
    changed: Vec<String>,
    /// What needs, at some distance, something that was retired.
    affected: Vec<String>,
}

fn carry_out(
    env: &Env,
    store: &mut Store,
    question: &Question,
    choice: &Choice,
    answer: &Record,
    reason: &str,
) -> Result<Done> {
    let first = question.concerns[0].as_str();
    let claim = match choice {
        Choice::Claim(id) => Some(id.clone()),
        Choice::Describe => {
            let claim = record([
                ("subject", first.into()),
                ("predicate", ACCEPTANCE.into()),
                ("value", answer["text"].clone()),
                ("source_ref", answer["id"].clone()),
                ("authority", "inference".into()),
                ("confidence", 1.into()),
                ("observation", "INFERRED".into()),
            ]);
            Some(text(&submit(env, store, &claim)?, "id")?.to_owned())
        }
        _ => None,
    };
    if let Some(claim) = claim {
        // It writes the decision itself.
        promote(store, &claim, reason)?;
        return Ok(Done {
            changed: vec![claim.clone()],
            outcome: claim,
            affected: Vec::new(),
        });
    }
    let decision = store.put(
        "decision",
        &record([
            ("question", question.kind.question().into()),
            ("question_id", question.id.as_str().into()),
            ("answer_id", answer["id"].clone()),
            ("concerns", question.concerns.clone().into()),
            ("decision", choice.id().into()),
            ("reason", reason.into()),
            ("state", "DECIDED".into()),
            ("authority", "human".into()),
        ]),
        None,
        OWNER,
    )?;
    let outcome = text(&decision, "id")?.to_owned();
    let retired = match choice {
        Choice::Retire => Some(first),
        Choice::Keep(kept) => question
            .concerns
            .iter()
            .map(String::as_str)
            .find(|id| id != kept),
        _ => None,
    };
    let (mut changed, mut affected) = (Vec::new(), Vec::new());
    if let Some(id) = retired {
        let retire = [
            ("lifecycle", "RETIRED".into()),
            ("lifecycle_reason", reason.into()),
        ];
        let kind = question.stored[id];
        write(store, kind, id, reason, |found| Ok(with(found, retire)))?;
        if kind == "entity" {
            let reached = impact(store, id, "in", 4)?;
            affected = reached
                .iter()
                .map(|e| text(e, "id").map(str::to_owned))
                .collect::<Result<_>>()?;
        }
        changed.push(id.to_owned());
    } else if *choice == Choice::Holds {
        write(store, question.stored[first], first, reason, |found| {
            settle(found, question, &outcome)
        })?;
        changed.push(first.to_owned());
    }
    Ok(Done {
        outcome,
        changed,
        affected,
    })
}

/// The record with its blocks lifted. One that is as an import left it stays so, and the
/// next import can write it.
fn settle(found: &Record, question: &Question, decision: &str) -> Result<Record> {
    let mut reasons = question.reasons.clone();
    let before = found.get("settled").and_then(|s| s["reasons"].as_array());
    let before = before.into_iter().flatten().filter_map(Value::as_str);
    reasons.extend(before.map(str::to_owned));
    let mut lifted = with(
        found,
        [
            ("stale", false.into()),
            (
                "settled",
                object([
                    ("reasons", reasons.into_iter().collect()),
                    ("decision", decision.into()),
                ]),
            ),
        ],
    );
    if lifted.contains_key("blockers") {
        lifted.insert("blockers".into(), Vec::<Value>::new().into());
    }
    if found.get("import_version") == found.get("version") {
        lifted.insert("import_version".into(), (version(found)? + 1).into());
    }
    Ok(lifted)
}

/// Writes a piece of knowledge as the owner.
fn write(
    store: &mut Store,
    kind: &str,
    id: &str,
    reason: &str,
    change: impl FnOnce(&Record) -> Result<Record>,
) -> Result<()> {
    let found = store.get(id, Some(kind))?;
    let (changed, expected) = (change(&found)?, version(&found)?);
    if kind == "entity" {
        let changed = with(&changed, [("expected_version", expected.into())]);
        let base = store.knowledge_version()?;
        changeset(store, &[changed], base, reason, OWNER)?;
    } else {
        store.bump()?;
        store.put(kind, &changed, Some(expected), OWNER)?;
    }
    Ok(())
}
