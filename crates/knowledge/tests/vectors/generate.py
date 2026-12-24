#!/usr/bin/env python3
"""Record the knowledge vectors by running the Python source this crate was ported from.

    PYTHONPATH=<agentic-intelligence-kit>/src python generate.py [--check]

The source checkout must be at COMMIT with an unmodified `src`. Every case is synthetic
and written for ADK. Python 3.12 or later is required: before it, `sum()` of floats
rounds differently. `--check` compares with the committed files and writes nothing.
"""

from __future__ import annotations

import json
import random
import subprocess
import sys
import tempfile
from dataclasses import asdict
from pathlib import Path
from typing import Any

import agentic_intelligence
from agentic_intelligence.compiler import ContextCompiler
from agentic_intelligence.contradictions import ContradictionDetector, operand_fingerprint
from agentic_intelligence.disclosure import ContextDisclosure
from agentic_intelligence.executable_constraints import ConstraintCompiler
from agentic_intelligence.firewall import ContextFirewall
from agentic_intelligence.models import ContextContract, KnowledgeEdge, KnowledgeNode
from agentic_intelligence.scoring import (
    ApplicabilityFactors,
    ApplicabilityScorer,
    EvidenceFactors,
    EvidenceScorer,
)
from agentic_intelligence.store import KnowledgeStore

COMMIT = "c888bb0799f16c50fe188d5c0deef50f2b59641b"
FOLDER = Path(__file__).resolve().parent
STATUSES = [
    "discovered",
    "understood",
    "validated",
    "approved",
    "implemented",
    "verified",
    "contradicted",
    "ambiguous",
    "unsupported",
    "stale",
    "needs_revalidation",
    "blocked",
]
EPISTEMIC = [
    "fact",
    "user_decision",
    "inference",
    "assumption",
    "recommendation",
    "observation",
]

# Deliberate differences. `in_vectors` says whether a case shows Python and Rust apart.
DEVIATIONS = {
    "resolution-not-accepted": (
        True,
        "Python marks a conflict resolved when the knowledge holds an approved user decision "
        "about it. That approval is self-declared, and only the owner settles a conflict in "
        "ADK, so Rust keeps the conflict open and returns a notice.",
    ),
    "model-review-not-evaluated": (
        True,
        "Python counts a contradiction proposed by a model once its review is approved and "
        "its operand hashes match. Model-based conflicts are deferred, so Rust reports the "
        "edge as a notice instead of a conflict.",
    ),
    "date-forms": (
        True,
        "Python also reads compact dates, ISO week dates and two malformed times (a fraction "
        "after the minutes, a fourth colon group). Rust reads YYYY-MM-DD forms only; it treats "
        "the others as an open bound and returns a notice, which can add a conflict but not "
        "hide one.",
    ),
    "stale-status-excluded": (
        True,
        "Python admits a node whose status is stale or needs_revalidation when its freshness "
        "says otherwise, while its contradiction detector ignores that node, so its conflicts "
        "stay hidden. Rust excludes it, naming the status, unless stale knowledge is allowed.",
    ),
    "threshold-text": (
        True,
        "A minimum confidence written as the integer 1 or 0 appears as 1.0 or 0.0 in the "
        "exclusion reason, because Rust keeps it as a float.",
    ),
    "conflict-order": (
        False,
        "Python lists conflicts in discovery order, which follows node priority. Rust sorts "
        "them by node ids so that input order does not matter. The vectors are sorted.",
    ),
    "closed-input": (
        False,
        "Rust refuses a node with an absent or unknown status, epistemic type or freshness, "
        "or a ratio outside 0..1. In Python the schema of the store does it, not the models.",
    ),
    "root-not-exempt": (
        True,
        "Python selects the root whatever the firewall says. Rust refuses the selection and "
        "names the item and the reason, as for any other mandatory item.",
    ),
    "narrow-duplicates": (
        True,
        "Python drops any later node with the same words, even of another type or when the "
        "first one was itself excluded, so the statement can vanish. Rust compares admitted "
        "nodes of one type, domain, kind of statement and payload, and keeps the best ranked.",
    ),
    "out-of-reach-listed": (
        True,
        "Python says nothing about nodes it did not reach from the root. Rust lists them "
        "among the excluded.",
    ),
    "byte-budget": (
        False,
        "Python decides in tokens, estimated from characters, and can leave out a mandatory "
        "constraint. Rust decides in encoded bytes, counts the conflicts that travel along, "
        "and refuses when mandatory content does not fit.",
    ),
    "score-ties": (
        False,
        "Python keeps equal scores in traversal order. Rust orders them by id.",
    ),
    "tagged-knowledge": (
        False,
        "Python adds unconnected nodes that share a tag with the task. Rust selects what the "
        "edges reach or the caller marks; matching tags is left to the caller.",
    ),
    "view-per-item": (
        False,
        "Python levels choose which types of item a whole pack shows. Rust levels choose how "
        "much of each optional item is shown, so nothing selected is hidden. Views also carry "
        "the title and the authority ADK gives the node.",
    ),
    "source-rows": (
        False,
        "Python adds the URI and licence of each source at L3. Rust gives source ids and the "
        "exact origin; the caller holds the source nodes.",
    ),
    "duplicate-ids": (
        False,
        "Rust refuses to compare two nodes with the same id. The Python store cannot hold them.",
    ),
}


def node(node_id: str, kind: str = "note", **changes: Any) -> dict[str, Any]:
    record = {
        "id": node_id,
        "type": kind,
        "title": f"Title {node_id}",
        "statement": f"Statement {node_id}",
        "domain": "orders",
        "tier": "project",
        "status": "understood",
        "epistemic_type": "observation",
        "confidence": 0.8,
        "applicability": 1.0,
        "freshness": "high",
        "source_ids": [],
        "superseded_by": None,
        "payload": {},
    }
    return {**record, **changes}


def case(name: str, given: Any, python: Any, deviation: str = "", rust: Any = None) -> dict:
    record = {"name": name, "input": given, "python": python}
    if deviation:
        assert deviation in DEVIATIONS and rust != python, name
        record |= {"deviation": deviation, "rust": rust}
    return record


# --- firewall --------------------------------------------------------------------------


def firewall_cases() -> list[dict]:
    rules = {
        "excluded_types": ["note"],
        "min_confidence": 0.55,
        "min_applicability": 0.5,
        "allow_stale": False,
        "allowed_domains": ["orders", "billing"],
        "allowed_technologies": ["rust", "sql"],
        "require_provenance": True,
    }
    cases = []

    def add(name: str, record: dict, **changes: Any) -> None:
        contract = {**rules, **changes}
        decision = ContextFirewall().evaluate(KnowledgeNode(**record), ContextContract(**contract))
        python = {"allowed": decision.allowed, "reason": decision.reason}
        given = {"node": record, "rules": contract}
        # Python's rules up to the freshness one still come first.
        earlier = {"excluded node type", "unapproved_discovery_candidate", "superseded"}
        status = record["status"]
        if (
            status in ("stale", "needs_revalidation")
            and not contract["allow_stale"]
            and decision.reason not in {*earlier, "stale knowledge"}
        ):
            rust = {"allowed": False, "reason": f"status={status}"}
            cases.append(case(name, given, python, "stale-status-excluded", rust))
        elif decision.reason in ("confidence<1", "confidence<0"):
            rust = {**python, "reason": decision.reason + ".0"}
            cases.append(case(name, given, python, "threshold-text", rust))
        else:
            cases.append(case(name, given, python))

    add("excluded type", node("N"))
    add("no excluded types", node("N"), excluded_types=[])
    for status in STATUSES:
        add(f"status {status}", node("N", "risk", status=status))
        payload = {"origin": "discovery_extraction"}
        add(f"extraction {status}", node("N", "risk", status=status, payload=payload))
    for status in ("stale", "needs_revalidation"):
        add(f"status {status}, stale allowed", node("N", "risk", status=status), allow_stale=True)
        for changes in ({"freshness": "stale"}, {"superseded_by": "M"}, {"applicability": 0.1}):
            add(f"status {status} and {changes}", node("N", "risk", status=status, **changes))
    add("other origin", node("N", "risk", payload={"origin": "explicit_marker"}))
    add("superseded", node("N", "risk", superseded_by="M"))
    add("superseded by nothing", node("N", "risk", superseded_by=""))
    for freshness in ("high", "medium", "low", "stale"):
        for allow in (True, False):
            record = node("N", "risk", freshness=freshness)
            add(f"{freshness}, stale allowed: {allow}", record, allow_stale=allow)
    for value in (0.0, 0.4999, 0.5, 1.0):
        add(f"applicability {value}", node("N", "risk", applicability=value))
    for domain in ("orders", "billing", "Orders", ""):
        add(f"domain {domain!r}", node("N", "risk", domain=domain))
        add(f"any domain {domain!r}", node("N", "risk", domain=domain), allowed_domains=[])
    for technology in ("rust", "java", "", None, 0, 7, ["rust"], []):
        record = node("N", "risk", payload={"technology": technology})
        add(f"technology {technology!r}", record)
        add(f"any technology {technology!r}", record, allowed_technologies=[])
    for kind in ("evidence", "research_finding", "feedback_signal", "requirement"):
        for sources in ([], ["SOURCE-1"]):
            for required in (True, False):
                record = node("N", kind, source_ids=sources)
                name = f"{kind}, {len(sources)} sources, required: {required}"
                add(name, record, require_provenance=required)
    for epistemic in EPISTEMIC:
        for confidence in (0.0, 0.5499, 0.55):
            record = node("N", "risk", epistemic_type=epistemic, confidence=confidence)
            add(f"{epistemic} at {confidence}", record)
    for minimum in (1, 1.0, 0.1, 0.30000000000000004, 0.00001):
        add(f"minimum {minimum!r}", node("N", "risk", confidence=0.0), min_confidence=minimum)

    pick = random.Random(310)
    for index in range(150):
        payload: dict[str, Any] = {}
        if pick.random() < 0.3:
            payload["origin"] = pick.choice(["discovery_extraction", "explicit_marker"])
        if pick.random() < 0.4:
            payload["technology"] = pick.choice(["rust", "sql", "java"])
        record = node(
            f"N{index}",
            pick.choice(["note", "risk", "evidence", "requirement"]),
            domain=pick.choice(["orders", "billing", "shipping"]),
            status=pick.choice(STATUSES),
            epistemic_type=pick.choice(EPISTEMIC),
            confidence=round(pick.random(), 3),
            applicability=round(1 - pick.random() ** 2, 3),
            freshness=pick.choice(["high", "high", "medium", "low", "stale"]),
            source_ids=pick.choice([[], ["SOURCE-1"]]),
            superseded_by=pick.choice([None, None, None, None, "M"]),
            payload=payload,
        )
        add(
            f"mixed {index}",
            record,
            min_confidence=round(pick.random(), 2),
            min_applicability=round(pick.random() / 2, 2),
            allow_stale=pick.random() < 0.5,
            require_provenance=pick.random() < 0.5,
            allowed_domains=pick.choice([[], ["orders"], ["orders", "billing"]]),
            allowed_technologies=pick.choice([[], ["rust"], ["rust", "sql"]]),
        )
    return cases


# --- scoring ---------------------------------------------------------------------------


def scoring_cases() -> list[dict]:
    cases = []

    def add(name: str, factors: list[float]) -> None:
        python = {}
        for key, scorer, record in (
            ("evidence", EvidenceScorer, EvidenceFactors),
            ("applicability", ApplicabilityScorer, ApplicabilityFactors),
        ):
            try:
                python[key] = {"score": scorer.score(record(*factors))}
            except ValueError as error:
                python[key] = {"error": str(error)}
        cases.append(case(name, factors, python))

    add("all zero", [0.0] * 5)
    add("all one", [1.0] * 5)
    for position in range(5):
        for value in (1.0, -0.0, -0.001, 1.0000000000000002):
            factors = [0.0 if value == 1.0 else 0.5] * 5
            factors[position] = value
            add(f"factor {position} is {value!r}", factors)
    pick = random.Random(311)
    # Three decimals often land on a rounding tie; sixteen almost never do.
    for places in (1, 2, 3, 16):
        for index in range(100):
            factors = [round(pick.random(), places) for _ in range(5)]
            add(f"{places} places, {index}", factors)
    return cases


# --- constraints -----------------------------------------------------------------------


def constraint_cases() -> list[dict]:
    good = {
        "scope": "checkout",
        "rule": "one_charge_per_order",
        "severity": "mandatory",
        "verification": "automated_test",
    }
    cases = []

    def add(name: str, record: dict) -> None:
        try:
            compiled = ConstraintCompiler.compile(KnowledgeNode(**record))
            python: Any = compiled.to_dict() if compiled else None
        except ValueError as error:
            python = {"error": str(error)}
        cases.append(case(name, record, python))

    for kind in ("constraint", "invariant", "requirement"):
        add(f"{kind} without a rule", node("C", kind))
        add(f"{kind} with a rule", node("C", kind, payload={"constraint": good}))
    for spec in (None, [], "text", 3, {}):
        add(f"rule is {spec!r}", node("C", "constraint", payload={"constraint": spec}))
    for field in ("scope", "rule", "verification", "severity"):
        for value in (None, "", " \t\u001c", 5, "  padded\u2003", "Mandatory"):
            payload = {"constraint": {**good, field: value}}
            add(f"{field} is {value!r}", node("C", "constraint", payload=payload))
        payload = {"constraint": {key: text for key, text in good.items() if key != field}}
        add(f"{field} is absent", node("C", "constraint", payload=payload))
    for severity in ("mandatory", "recommended", "informational"):
        for epistemic in EPISTEMIC:
            for status in STATUSES if severity == "mandatory" else ("approved", "discovered"):
                record = node(
                    "C",
                    "constraint",
                    status=status,
                    epistemic_type=epistemic,
                    source_ids=["REQ-1", "REQ-0"],
                    payload={"constraint": {**good, "severity": severity}},
                )
                add(f"{severity} {epistemic} {status}", record)
    return cases


# --- validity windows ------------------------------------------------------------------


def window_cases() -> list[dict]:
    cases = []

    def add(name: str, left: dict, right: dict, unread: bool = False) -> None:
        nodes = [KnowledgeNode(**node(i, payload=p)) for i, p in (("A", left), ("B", right))]
        python = ContradictionDetector._intervals_overlap(*nodes)
        given = {"left": left, "right": right}
        if unread and not python:
            cases.append(case(name, given, python, "date-forms", True))
        else:
            cases.append(case(name, given, python))

    # Each text is probed on both sides of 2026-03-01T10:20:30.4 UTC and far away.
    texts = [
        "2026-03-01",
        "2026-03-01T10",
        "2026-03-01T10:20",
        "2026-03-01T10:20:30",
        "2026-03-01 10:20:30.4",
        "2026-03-01x10:20:30,4",
        "2026-03-01T10:20:30.400000Z",
        "2026-03-01T10:20:30.39999999",
        "2026-03-01T12:20:30.4+02:00",
        "2026-03-01T04:50:30.4-05:30",
        "2026-03-01T12:20:30.4+02",
        "2026-02-28T23:59:59.999999Z",
        "2026-03-01T10:20:30.4+00:00:01",
        "2024-02-29",
        "2000-02-29",
        "0001-01-01",
        "9999-12-31",
        "2026-02-29",
        "1900-02-29",
        "2026-13-01",
        "2026-00-10",
        "2026-04-31",
        "2026-01-00",
        "0000-01-01",
        "2026-03-01T24:00",
        "2026-03-01T10:60",
        "2026-03-01T10:20:60",
        "2026-03-01T",
        "2026-03-01T1",
        "2026-03-01T10:2",
        "2026-03-01T10:20:30:40",
        "2026-03-01T10:20:30.",
        "2026-03-01T10:20.5",
        "2026-03-01T10:20:30.4x",
        "2026-03-01T10:20+24:00",
        "2026-03-01T10:20+",
        "2026-3-1",
        "2026/03/01",
        " 2026-03-01",
        "not-a-date",
        "2026",
        "",
        None,
        False,
        0,
        True,
        2026,
        "2026-03-01Z",
        "\u00e92026-03-01",
        "2026-03-0\u0661",
    ]
    probes = ["2026-03-01T10:20:30.4Z", "2026-03-01T10:20:30.399999Z", "2026-02-28", "9000-01-01"]
    for text in texts:
        unread = text in ("2026-03-01T10:20:30:40", "2026-03-01T10:20.5")
        for probe in probes:
            add(
                f"until {text!r}, from {probe}",
                {"effective_to": text},
                {"effective_from": probe},
                unread,
            )
        for probe in (*probes[:3], "1000-01-01"):
            add(
                f"until {probe}, from {text!r}",
                {"effective_to": probe},
                {"effective_from": text},
                unread,
            )
    for text in ("20260301", "2026-W09-7", 20260301):
        late = {"effective_from": "9000-01-01"}
        add(f"compact form {text!r}", {"effective_to": text}, late, unread=True)
    old = {"effective_from": "2025-01-01", "effective_to": "2025-12-31"}
    backwards = {"effective_from": "2026-01-02", "effective_to": "2026-01-01"}
    add("the same window", old, old)
    add("one day apart", old, {"effective_from": "2026-01-01"})
    add("a reversed window", backwards, {})
    add("no window", {}, {"other": "2026-01-01"})
    return cases


# --- contradictions --------------------------------------------------------------------


def edge(source: str, target: str, relation: str = "contradicts", **payload: Any) -> dict:
    return {"source": source, "target": target, "relation": relation, "payload": payload}


def detect(nodes: list[dict], edges: list[dict]) -> list[dict]:
    with tempfile.TemporaryDirectory() as folder:
        store = KnowledgeStore(Path(folder) / "state.db")
        try:
            store.import_nodes(KnowledgeNode(**record) for record in nodes)
            store.import_edges(KnowledgeEdge(**record) for record in edges)
            found = ContradictionDetector(store).detect()
        finally:
            store.close()
    return sorted(
        (
            {
                "id": item.id,
                "topic": item.topic,
                "node_ids": list(item.node_ids),
                "values": list(item.values),
                "kind": item.kind,
                "status": item.status,
                "affected": list(item.affected),
            }
            for item in found
        ),
        key=lambda item: item["node_ids"],
    )


def fingerprint(record: dict) -> str:
    """The hash the source store gives a node when it is first written."""
    with tempfile.TemporaryDirectory() as folder:
        store = KnowledgeStore(Path(folder) / "state.db")
        try:
            store.upsert_node(KnowledgeNode(**record))
            stored = store.get_node(record["id"])
            assert stored is not None
            return operand_fingerprint(stored)
        finally:
            store.close()


def contradiction_cases() -> list[dict]:
    cases = []

    def add(name: str, nodes: list[dict], *edges: dict, deviation: str = "") -> None:
        python = detect(nodes, list(edges))
        given = {"nodes": nodes, "edges": list(edges)}
        rust = None
        if deviation == "resolution-not-accepted":
            rust = [{**item, "status": "unresolved"} for item in python]
        elif deviation == "model-review-not-evaluated":
            rust = [item for item in python if item["kind"] != "source"]
        cases.append(case(name, given, python, deviation, rust))

    def topic(node_id: str, value: Any, subject: Any = "refund window", **changes: Any) -> dict:
        window = changes.pop("window", {})
        payload = {"topic": subject, "value": value, **window}
        return node(node_id, "business_rule", payload=payload, **changes)

    def claim(node_id: str, polarity: Any, verb: Any = "may_edit", **changes: Any) -> dict:
        window = changes.pop("window", {})
        payload = {"subject": "clerk", "predicate": verb, "object": "invoice", **window}
        return node(node_id, "requirement", payload={**payload, "polarity": polarity}, **changes)

    values = [
        ("30d", "14d"),
        ("30d", "30d"),
        (1, 1.0),
        (1, True),
        (1, "1"),
        (None, "x"),
        (0.1, 0.2),
        ([1, 2], [2, 1]),
        ({"a": 1, "b": 2}, {"b": 2, "a": 1}),
        ({"a": "it's"}, {"a": None}),
        ("\u00e9", "z"),
    ]
    for left, right in values:
        add(f"values {left!r} and {right!r}", [topic("A", left), topic("B", right)])
    add("no value", [topic("A", "x"), node("B", payload={"topic": "refund window"})])
    add("topics are trimmed", [topic("A", 1, " fee\u2003"), topic("B", 2, "fee")])
    add("topics keep their case", [topic("A", 1, "Fee"), topic("B", 2, "fee")])
    add("blank topics", [topic("A", 1, " "), topic("B", 2, " ")])
    add(
        "topics that are not text",
        [topic("A", 1, 7), topic("B", 2, "7"), topic("C", 3, None), topic("D", 4, "None")],
    )
    add("another domain", [topic("A", 1), topic("B", 2, domain="billing")])
    add("three values", [topic("B", 1), topic("A", 2), topic("C", 3)])
    for status in STATUSES:
        add(f"value with status {status}", [topic("A", 1, status=status), topic("B", 2)])
    add("no other value for a stale node", [topic("A", 1, status="stale"), node("B")])
    revalidate = {"status": "needs_revalidation"}
    add("both values stale", [topic("A", 1, status="stale"), topic("B", 2, **revalidate)])
    add("a stale denial", [claim("A", True), claim("B", False, **revalidate)])
    past, future = {"effective_to": "2025-12-31"}, {"effective_from": "2026-01-01"}
    add("windows apart", [topic("A", 1, window=past), topic("B", 2, window=future)])
    add("windows together", [topic("A", 1, window=past), topic("B", 2)])
    add("an unreadable window", [topic("A", 1, window={"effective_to": "soon"}), topic("B", 2)])
    backwards = {"effective_from": "2026-01-02", "effective_to": "2026-01-01"}
    add("a reversed window", [topic("A", 1, window=backwards), topic("B", 2)])
    add("affirmed and denied", [claim("A", True), claim("B", False)])
    add("affirmed twice", [claim("A", True), claim("B", 1)])
    add("another predicate", [claim("A", True), claim("B", False, "may_view")])
    add("denied later", [claim("A", True, window=past), claim("B", False, window=future)])
    both = {**topic("A", 1)["payload"], **claim("A", True)["payload"]}
    other = {**topic("B", 2)["payload"], **claim("B", False)["payload"]}
    add("value before claim", [node("A", payload=both), node("B", payload=other)], edge("A", "B"))
    plain = [node("B"), node("A"), node("C", status="stale")]
    add("explicit edge", plain, edge("B", "A"), edge("A", "B"))
    add("edge to a stale or absent node", plain, edge("A", "C"))
    add("edge of another relation", plain, edge("A", "B", "supports"))
    chain = [
        topic("A", 1),
        topic("B", 2),
        node("T1", "task"),
        node("T2", "acceptance_test"),
        node("M1"),
        node("T3", "task", status="stale"),
        node("T4", "task"),
    ]
    add(
        "affected within three steps",
        chain,
        edge("T1", "A", "depends_on"),
        edge("A", "M1", "uses"),
        edge("M1", "T3", "uses"),
        edge("T2", "T3", "tests"),
        edge("T2", "T4", "uses"),
    )

    # A decision recorded in the knowledge, in the exact form the source accepts.
    rivals = [topic("A", 1), topic("B", 2)]
    conflict = detect(rivals, [])[0]["id"]
    payload = {
        "conflict_id": conflict,
        "chosen_node_id": "A",
        "decided_by": "example",
        "reason": "synthetic",
        "decision_authority": "explicit_user_answer",
        "operand_hashes": {record["id"]: fingerprint(record) for record in rivals},
    }
    decision = node(
        f"ADR-{conflict}",
        "decision",
        status="approved",
        epistemic_type="user_decision",
        payload=payload,
    )
    add("a recorded decision", [*rivals, decision], deviation="resolution-not-accepted")
    add("an unapproved decision", [*rivals, {**decision, "status": "discovered"}])
    review = {"origin": "semantic_conflict_review", "review_status": "approved"}
    pair = [node("A"), node("B")]
    hashes = {record["id"]: fingerprint(record) for record in pair}
    add(
        "an approved model review",
        pair,
        edge("A", "B", **review, operand_hashes=hashes),
        deviation="model-review-not-evaluated",
    )
    add("a model review of other text", pair, edge("A", "B", **review, operand_hashes={}))

    pick = random.Random(312)
    for index in range(60):
        nodes = []
        for number in range(pick.randint(2, 9)):
            built: dict[str, Any] = {}
            if pick.random() < 0.6:
                built |= {"topic": pick.choice(["fee", "limit"]), "value": pick.randint(1, 3)}
            if pick.random() < 0.5:
                built |= {
                    "subject": "clerk",
                    "predicate": pick.choice(["edits", "views"]),
                    "object": "invoice",
                    "polarity": pick.random() < 0.5,
                }
            if pick.random() < 0.3:
                built["effective_from"] = f"202{pick.randint(4, 7)}-01-01"
            if pick.random() < 0.3:
                built["effective_to"] = f"202{pick.randint(4, 7)}-12-31T23:59:59Z"
            nodes.append(
                node(
                    f"N{number}",
                    pick.choice(["note", "task", "acceptance_test", "requirement"]),
                    domain=pick.choice(["orders", "orders", "billing"]),
                    status=pick.choice(["approved", "discovered", "contradicted", "stale"]),
                    payload=built,
                )
            )
        edges = {}
        for _ in range(pick.randint(0, 8)):
            source, target = pick.sample([record["id"] for record in nodes], 2)
            relation = pick.choice(["contradicts", "depends_on", "tests"])
            edges[source, target, relation] = edge(source, target, relation)
        pick.shuffle(nodes)
        add(f"graph {index}", nodes, *edges.values())
    return cases


# --- selection and views ---------------------------------------------------------------


def with_store(nodes: list[dict], edges: list[dict], use: Any) -> Any:
    with tempfile.TemporaryDirectory() as folder:
        store = KnowledgeStore(Path(folder) / "state.db")
        try:
            store.import_nodes(KnowledgeNode(**record) for record in nodes)
            store.import_edges(KnowledgeEdge(**record) for record in edges)
            return use(store)
        finally:
            store.close()


def compiled(nodes: list[dict], edges: list[dict], contract: dict) -> dict:
    pack = with_store(
        nodes,
        edges,
        lambda store: ContextCompiler(store).compile("T", ContextContract(**contract)),
    )
    return {
        "scores": {i.node.id: i.score for i in pack.items if i.node.id != "T"},
        "excluded": sorted([item["id"], item["reason"]] for item in pack.excluded),
        "blocking_unknowns": pack.blocking_unknowns,
    }


def selection_cases() -> list[dict]:
    roles = [json.loads(text) for text in role_contracts().values()]
    cases = []

    def task(**changes: Any) -> dict:
        return node("T", "task", status="approved", confidence=0.9, **changes)

    def rule(node_id: str, words: str, **changes: Any) -> dict:
        return node(node_id, changes.pop("kind", "requirement"), statement=words, **changes)

    def add(
        name: str,
        nodes: list[dict],
        edges: list[dict],
        deviation: str = "",
        rust: Any = None,
        **changes: Any,
    ) -> None:
        # The budget is ample: the two sides measure it differently.
        contract = asdict(ContextContract(max_tokens=1_000_000)) | changes
        given = {"nodes": nodes, "edges": edges, "contract": contract}
        if callable(rust):
            rust = rust(contract)
        cases.append(case(name, given, compiled(nodes, edges, contract), deviation, rust))

    def linked(*ids: str) -> list[dict]:
        return [edge("T", node_id, "uses") for node_id in ids]

    add("the root alone", [task()], [], required_types=["requirement", "task"])
    asks = task(payload={"required_context_types": ["risk", "note"]})
    add("types the task asks for", [asks, node("A", "risk")], linked("A"))
    path = [task(), node("A"), node("B"), node("C"), node("D")]
    steps = [edge("A", "T", "uses"), edge("A", "B", "uses"), edge("C", "B", "uses")]
    far = {**steps[0], "source": "C", "target": "D"}
    for depth in (3, 4):
        reached = compiled(path[:4], steps, asdict(ContextContract()))
        row = ["D", "out of reach of the root"]
        listed = {**reached, "excluded": [*reached["excluded"], row]}
        extra = ("out-of-reach-listed", listed) if depth == 3 else ()
        add(f"four steps, depth {depth}", path, [*steps, far], *extra, max_depth=depth)
    same = [task(), rule("A", "Refunds take  ten days"), rule("B", " refunds TAKE\tten days ")]
    add("the same words", same, linked("A", "B"))
    for name, first in (
        ("the same words, another type", rule("A", "Refunds take ten days", kind="risk")),
        ("the same words, excluded first", rule("A", "Refunds take ten days", freshness="stale")),
    ):
        apart = [task(), first, rule("B", "Another text")]
        add(
            name,
            [task(), first, same[2]],
            linked("A", "B"),
            "narrow-duplicates",
            lambda contract, apart=apart: compiled(apart, linked("A", "B"), contract),
        )
    refused = {"refused": [["T", "status=contradicted"]]}
    broken = [{**task(), "status": "contradicted"}, node("A")]
    add("a contradicted root", broken, linked("A"), "root-not-exempt", refused)

    rivals = [rule(i, f"Limit {i}", payload={"topic": "limit", "value": i}) for i in ("A", "B")]
    conflict = detect(rivals, [])[0]["id"]
    payload = {
        "conflict_id": conflict,
        "chosen_node_id": "A",
        "decided_by": "example",
        "reason": "synthetic",
        "decision_authority": "explicit_user_answer",
        "operand_hashes": {record["id"]: fingerprint(record) for record in rivals},
    }
    name = f"ADR-{conflict}"
    changes = {"status": "approved", "epistemic_type": "user_decision"}
    decided = [task(), *rivals, node(name, "decision", payload=payload, **changes)]
    plain = [task(), *rivals, node(name, "decision", **changes)]
    add(
        "a recorded decision",
        decided,
        linked("A", "B", name),
        "resolution-not-accepted",
        lambda contract: compiled(plain, linked("A", "B", name), contract),
    )

    pick = random.Random(313)
    kinds = [
        "constraint",
        "requirement",
        "business_rule",
        "invariant",
        "acceptance_test",
        "decision",
        "risk",
        "pattern",
        "anti_pattern",
        "evidence",
        "research_finding",
        "note",
        "raw_source",
    ]
    for index in range(80):
        role = roles[index % len(roles)]
        nodes, edges = [task()], []
        for number in range(pick.randint(1, 10)):
            nodes.append(
                node(
                    f"N{number}",
                    pick.choice(kinds),
                    status=pick.choice(["approved", "discovered", "contradicted", "ambiguous"]),
                    epistemic_type=pick.choice(EPISTEMIC),
                    confidence=round(1 - pick.random() ** 2, 3),
                    applicability=round(1 - pick.random() ** 3, 3),
                    freshness=pick.choice(["high", "high", "low", "stale"]),
                    priority=pick.randint(0, 100),
                    source_ids=pick.choice([[], ["SOURCE-1"]]),
                )
            )
            ends = [nodes[-1]["id"], pick.choice(nodes[:-1])["id"]]
            pick.shuffle(ends)
            edges.append(edge(*ends, "uses"))
        add(
            f"{role['name']} {index}",
            nodes,
            edges,
            **{
                key: value
                for key, value in role.items()
                if key not in ("name", "max_tokens", "max_depth")
            },
            max_depth=12,
            include_blocking_unknowns=pick.random() < 0.7,
        )
    return cases


def view_cases() -> list[dict]:
    cases = []
    found = {"evidence_locations": {"SOURCE-1": "section:3"}, "locator": "p. 4", "other": 1}
    for kind in ("requirement", "risk", "evidence", "research_finding", "feedback_signal"):
        for payload in ({}, found):
            shown = node("A", kind, source_ids=["SOURCE-1"], payload=payload)
            nodes = [node("T", "task"), shown]
            edges = [edge("T", "A", "uses")]

            def rows(store: KnowledgeStore, level: str) -> dict | None:
                pack = ContextCompiler(store).compile("T", ContextContract())
                view = ContextDisclosure(store).render(pack, level)
                parts = ("domain_context", "task_context", "evidence")
                items = [item for part in parts for item in view.get(part, [])]
                return next((item for item in items if item["id"] == "A"), None)

            for level in ("L2", "L3"):
                python = with_store(nodes, edges, lambda store, at=level: rows(store, at))
                # Python hides evidence at L2, see view-per-item.
                if python is not None:
                    name = f"{kind} at {level}, {len(payload)} payload fields"
                    cases.append(case(name, {"node": shown, "level": level}, python))
    return cases


def role_contracts() -> dict[str, str]:
    """The role contracts of the source, exactly as they are."""
    folder = Path(agentic_intelligence.__file__).resolve().parent / "contracts"
    return {path.name: path.read_text(encoding="utf-8") for path in sorted(folder.glob("*.json"))}


def render(kind: str, field: str, items: list[Any]) -> str:
    header = {
        "format": "adk-knowledge-vectors/1",
        "kind": kind,
        "generator": "generate.py",
        "source": {"repository": "agentic-intelligence-kit", "commit": COMMIT},
    }
    lines = ",\n".join(json.dumps(item, ensure_ascii=True) for item in items)
    return json.dumps(header, indent=1)[:-2] + f',\n "{field}": [\n{lines}\n]}}\n'


def main() -> int:
    source = Path(agentic_intelligence.__file__).resolve().parents[2]
    git = ["git", "-C", str(source)]
    head = subprocess.run([*git, "rev-parse", "HEAD"], capture_output=True, text=True, check=True)
    status = [*git, "status", "--porcelain", "--", "src"]
    changed = subprocess.run(status, capture_output=True, text=True, check=True)
    if head.stdout.strip() != COMMIT or changed.stdout.strip() or sys.version_info < (3, 12):
        print(f"needs Python 3.12 and a clean source at {COMMIT}", file=sys.stderr)
        return 2
    deviations = [
        {"id": name, "in_vectors": shown, "reason": reason}
        for name, (shown, reason) in DEVIATIONS.items()
    ]
    files = {"deviations.json": render("deviations", "deviations", deviations)}
    for kind, build in (
        ("firewall", firewall_cases),
        ("scoring", scoring_cases),
        ("constraints", constraint_cases),
        ("windows", window_cases),
        ("contradictions", contradiction_cases),
        ("selection", selection_cases),
        ("views", view_cases),
    ):
        cases = build()
        files[f"{kind}.json"] = render(kind, "cases", cases)
        print(f"{kind}: {len(cases)} cases")
    contracts = FOLDER.parents[1] / "contracts"
    contracts.mkdir(exist_ok=True)
    files |= {f"../../contracts/{name}": text for name, text in role_contracts().items()}
    different = []
    for name, text in files.items():
        path = FOLDER / name
        if "--check" not in sys.argv[1:]:
            path.write_text(text, encoding="utf-8", newline="\n")
        elif not path.is_file() or path.read_text(encoding="utf-8") != text:
            different.append(name)
    if different:
        print("different: " + ", ".join(different), file=sys.stderr)
    return 1 if different else 0


if __name__ == "__main__":
    raise SystemExit(main())
