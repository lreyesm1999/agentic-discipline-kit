"""Conservative source and license metadata checks."""

from __future__ import annotations

from dataclasses import dataclass

from .research_providers import SourceRecord


@dataclass(frozen=True, slots=True)
class LicenseAssessment:
    identifier: str
    can_reference: bool
    can_reuse: bool
    can_copy: bool
    requires_attribution: bool
    copyleft_risk: bool
    unknown: bool


class LicenseAnalyzer:
    PERMISSIVE = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause"}
    COPYLEFT = {"GPL-2.0", "GPL-3.0", "LGPL-2.1", "LGPL-3.0", "AGPL-3.0", "MPL-2.0", "SSPL-1.0"}

    @classmethod
    def analyze(cls, identifier: str | None) -> LicenseAssessment:
        value = (identifier or "unknown").strip()
        if value in cls.PERMISSIVE:
            return LicenseAssessment(value, True, True, True, True, False, False)
        if value in cls.COPYLEFT:
            return LicenseAssessment(value, True, False, False, True, True, False)
        if value.lower() == "proprietary":
            return LicenseAssessment(value, True, False, False, False, False, False)
        return LicenseAssessment(value, True, False, False, False, False, True)


class ProvenanceValidator:
    @staticmethod
    def errors(source: SourceRecord) -> list[str]:
        errors = []
        if not source.id or not source.uri.startswith("https://"):
            errors.append("Source must have an ID and HTTPS URI")
        if not source.title or not source.publisher:
            errors.append("Source must have title and publisher")
        if source.kind == "maintained_oss" and source.license == "unknown":
            errors.append("OSS license is unknown")
        return errors
