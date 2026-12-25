"""Bind a review to statement bytes. Authentication requires a verified HMAC."""

from __future__ import annotations

import hashlib
import hmac
import json
import re
from dataclasses import dataclass


@dataclass(frozen=True, slots=True)
class ReviewProof:
    method: str
    authenticated: bool
    message: str
    signature: str | None


def review_message(*, subject_id: str, content_hash: str, approved: bool,
                   reviewed_by: str, reason: str) -> str:
    if not reviewed_by.strip() or not reason.strip() or not content_hash:
        raise ValueError("Review message requires reviewer, reason, and content hash")
    payload = {
        "subject_id": subject_id,
        "content_hash": content_hash,
        "approved": approved,
        "reviewed_by": reviewed_by.strip(),
        "reason": reason.strip(),
    }
    return json.dumps(payload, sort_keys=True, separators=(",", ":"))


def sign_review(key: bytes, message: str) -> str:
    if not key:
        raise ValueError("Review signing key is required")
    return hmac.new(key, message.encode(), hashlib.sha256).hexdigest()


def prove_review(*, subject_id: str, content_hash: str, approved: bool, reviewed_by: str,
                 reason: str, signature: str | None = None,
                 signing_key: bytes | None = None) -> ReviewProof:
    """Caller attestation is not authentication. A signature must verify."""
    message = review_message(subject_id=subject_id, content_hash=content_hash, approved=approved,
                             reviewed_by=reviewed_by, reason=reason)
    if signature is None and signing_key is None:
        return ReviewProof("caller_attested", False, message, None)
    if signature is None or signing_key is None or not re.fullmatch(r"[0-9a-f]{64}", signature):
        raise ValueError("Review signature failed verification")
    expected = sign_review(signing_key, message)
    if not hmac.compare_digest(expected, signature):
        raise ValueError("Review signature failed verification")
    return ReviewProof("hmac_sha256", True, message, signature)
