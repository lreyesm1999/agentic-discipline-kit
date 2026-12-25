"""Persisted, human-authoritative discovery sessions."""

from __future__ import annotations

import json
import re
from dataclasses import asdict, dataclass, field
from pathlib import Path
from uuid import uuid4

from .discovery import CandidateQuestion, QuestionRanker
from .discovery_extraction import DiscoveryCandidateBackend, DiscoveryExtractor
from .models import KnowledgeEdge, KnowledgeNode
from .store import KnowledgeStore


@dataclass(frozen=True, slots=True)
class DomainProfile:
    domain: str
    required_topics: tuple[str, ...]
    recommended_topics: tuple[str, ...] = ()
    optional_topics: tuple[str, ...] = ()
    subdomains: tuple[str, ...] = ()
    common_entities: tuple[str, ...] = ()
    critical_topics: tuple[str, ...] = ()


class DomainRegistry:
    PROFILES = {
        "hospitality": DomainProfile(
            "hospitality",
            (
                "business_goals", "actors", "property_model", "rooms", "room_types",
                "availability", "pricing", "reservations", "payments", "cancellations",
                "roles", "notifications", "operations", "security", "integrations",
            ),
            ("refunds", "check_in", "check_out", "overbooking"),
            ("availability_target", "availability_dates"),
            ("hotel_reservation", "property_management", "payments", "guest_management", "inventory", "pricing"),
            ("property", "room_type", "room", "reservation", "guest", "rate_plan", "payment"),
            ("availability", "overbooking", "cancellation", "refunds", "inventory_consistency"),
        ),
        "marketplace": DomainProfile("marketplace", ("business_goals", "buyers", "sellers", "listings", "orders", "payments", "disputes", "security")),
        "crm": DomainProfile("crm", ("business_goals", "users", "contacts", "accounts", "pipelines", "permissions", "integrations", "privacy")),
        "payments": DomainProfile("payments", ("business_goals", "actors", "payment_methods", "authorization", "settlement", "refunds", "ledger", "security")),
        "inventory": DomainProfile("inventory", ("business_goals", "locations", "items", "stock_movements", "reservations", "consistency", "reconciliation")),
        "general": DomainProfile("general", ("business_goals", "actors", "workflows", "constraints")),
    }

    @classmethod
    def get(cls, domain: str) -> DomainProfile:
        return cls.PROFILES.get(domain, cls.PROFILES["general"])


class DomainClassifier:
    @staticmethod
    def classify(idea: str) -> DomainProfile:
        patterns = (
            ("hospitality", r"\b(hotel|hotels|room|rooms|habitaci[oó]n|habitaciones|hospedaje)\b"),
            ("marketplace", r"\b(marketplace|marketplaces|mercado|vendedores|sellers)\b"),
            ("crm", r"\b(crm|customer relationship|sales pipeline|contactos)\b"),
            ("payments", r"\b(payment|payments|pagos|cobros|refunds)\b"),
            ("inventory", r"\b(inventory|inventario|stock|warehouse|almac[eé]n)\b"),
        )
        for domain, pattern in patterns:
            if re.search(pattern, idea, re.I):
                return DomainRegistry.get(domain)
        return DomainRegistry.get("general")


@dataclass(slots=True)
class DiscoverySession:
    id: str
    project: str
    idea: str
    domain: str
    started_at: str
    status: str = "active"
    answers: dict[str, str] = field(default_factory=dict)
    stakeholders: list[str] = field(default_factory=list)
    coverage_snapshot: dict[str, object] = field(default_factory=dict)
    unresolved_questions: list[str] = field(default_factory=list)
    assumptions: list[str] = field(default_factory=list)
    decisions: list[str] = field(default_factory=list)
    candidates: list[str] = field(default_factory=list)

    @classmethod
    def start(cls, project: str, idea: str, store: KnowledgeStore,
              backend: DiscoveryCandidateBackend | None = None) -> DiscoverySession:
        from datetime import datetime, timezone

        candidates = DiscoveryExtractor.extract(idea, backend)
        profile = DomainClassifier.classify(idea)
        session = cls(
            id=f"DISC-{uuid4().hex[:12].upper()}", project=project, idea=idea,
            domain=profile.domain, started_at=datetime.now(timezone.utc).isoformat(),
        )
        store.upsert_node(KnowledgeNode(
            id=f"PROJECT-{session.id}", type="project", title=project, statement=idea,
            domain=profile.domain, status="discovered", epistemic_type="observation",
            payload={"discovery_session": session.id},
        ))
        session.candidates.extend(DiscoveryExtractor.persist(
            store, session_id=session.id, topic="initial_idea", text=idea,
            source_id=f"PROJECT-{session.id}", domain=profile.domain, candidates=candidates,
        ))
        return session

    @classmethod
    def load(cls, path: Path) -> DiscoverySession:
        return cls(**json.loads(path.read_text(encoding="utf-8")))

    def save(self, path: Path) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        self.coverage_snapshot = self.coverage()
        self.unresolved_questions = [str(question["topic"]) for question in self.next_questions(
            limit=len(DomainRegistry.get(self.domain).required_topics))]
        path.write_text(json.dumps(asdict(self), indent=2), encoding="utf-8")

    def coverage(self) -> dict[str, object]:
        profile = DomainRegistry.get(self.domain)
        known = [topic for topic in profile.required_topics if topic in self.answers]
        missing = [topic for topic in profile.required_topics if topic not in self.answers]
        return {"known": known, "missing": missing, "percent": round(100 * len(known) / len(profile.required_topics))}

    def next_questions(self, limit: int = 3) -> list[dict[str, object]]:
        profile = DomainRegistry.get(self.domain)
        questions = []
        for index, topic in enumerate(profile.required_topics):
            if topic in self.answers:
                continue
            questions.append(CandidateQuestion(
                id=topic, question=f"What should be decided about {topic.replace('_', ' ')}?",
                uncertainty=1.0, affected_domains=5 if topic in {"business_goals", "reservations", "payments", "security"} else 2,
                dependency_centrality=1.0 - index / max(len(profile.required_topics), 1),
                blocking=topic in {"business_goals", "availability", "payments", "security"},
            ))
        return [{"topic": q.id, "question": q.question, "information_gain": QuestionRanker.information_gain(q)}
                for q in QuestionRanker.rank(questions)[:limit]]

    def answer(self, topic: str, answer: str, store: KnowledgeStore,
               backend: DiscoveryCandidateBackend | None = None) -> KnowledgeNode:
        profile = DomainRegistry.get(self.domain)
        if topic not in (*profile.required_topics, *profile.optional_topics):
            raise ValueError(f"Unknown discovery topic: {topic}")
        if not answer.strip():
            raise ValueError("Answer cannot be empty")
        answer = answer.strip()
        candidates = DiscoveryExtractor.extract(answer, backend)
        previous = self.answers.get(topic)
        if previous is not None and previous != answer:
            dependent_topics = {
                "availability": ("availability_target", "availability_dates"),
                "availability_target": ("availability_dates",),
            }
            invalidated = {topic}
            for dependent_topic in dependent_topics.get(topic, ()):
                if dependent_topic not in self.answers:
                    continue
                self.answers.pop(dependent_topic)
                invalidated.add(dependent_topic)
                dependent = store.get_node(f"ADR-{self.id}-{dependent_topic.upper()}")
                if dependent is not None:
                    dependent.status = "needs_revalidation"
                    dependent.freshness = "stale"
                    store.upsert_node(dependent)
            for candidate_id in self.candidates:
                prior = store.get_node(candidate_id)
                if prior is not None and prior.payload.get("topic") in invalidated:
                    prior.status = "needs_revalidation"
                    prior.freshness = "stale"
                    store.upsert_node(prior)
        self.answers[topic] = answer
        node = KnowledgeNode(
            id=f"ADR-{self.id}-{topic.upper()}", type="decision", title=topic.replace("_", " ").title(),
            statement=answer, domain=self.domain, status="approved",
            epistemic_type="user_decision", confidence=1.0,
            payload={"topic": topic, "session_id": self.id, "decision_authority": "explicit_user_answer"},
        )
        store.upsert_node(node)
        store.add_edge(KnowledgeEdge(f"PROJECT-{self.id}", node.id, "contains"))
        if node.id not in self.decisions:
            self.decisions.append(node.id)
        for candidate_id in DiscoveryExtractor.persist(
            store, session_id=self.id, topic=topic, text=answer,
            source_id=node.id, domain=self.domain, candidates=candidates,
        ):
            if candidate_id not in self.candidates:
                self.candidates.append(candidate_id)
        return node
