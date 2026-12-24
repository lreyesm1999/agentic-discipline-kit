from __future__ import annotations

from dataclasses import dataclass

from .models import ContextContract, KnowledgeNode


@dataclass(frozen=True, slots=True)
class FirewallDecision:
    allowed: bool
    reason: str


class ContextFirewall:
    HARD_EXCLUDE_STATUSES = {"contradicted", "unsupported"}

    def evaluate(self, node: KnowledgeNode, contract: ContextContract) -> FirewallDecision:
        if node.type in contract.excluded_types:
            return FirewallDecision(False, "excluded node type")
        if node.status in self.HARD_EXCLUDE_STATUSES:
            return FirewallDecision(False, f"status={node.status}")
        if node.payload.get("origin") == "discovery_extraction" and node.status != "approved":
            return FirewallDecision(False, "unapproved_discovery_candidate")
        if node.superseded_by:
            return FirewallDecision(False, "superseded")
        if node.freshness == "stale" and not contract.allow_stale:
            return FirewallDecision(False, "stale knowledge")
        if node.applicability < contract.min_applicability:
            return FirewallDecision(False, "low_applicability")
        if contract.allowed_domains and node.domain not in contract.allowed_domains:
            return FirewallDecision(False, "domain_mismatch")
        technology = node.payload.get("technology")
        if technology and contract.allowed_technologies and technology not in contract.allowed_technologies:
            return FirewallDecision(False, "technology_mismatch")
        if contract.require_provenance and node.type in {"evidence", "research_finding", "feedback_signal"} and not node.source_ids:
            return FirewallDecision(False, "missing_provenance")
        if node.confidence < contract.min_confidence and node.epistemic_type not in {"user_decision", "fact"}:
            return FirewallDecision(False, f"confidence<{contract.min_confidence}")
        return FirewallDecision(True, "allowed")
