from agentic_intelligence.research import ResearchBudgeter, ResearchDepth, SaturationTracker


def test_high_risk_research_is_deep_or_critical():
    budget = ResearchBudgeter.plan(risk=1.0, novelty=0.9, irreversibility=0.9)
    assert budget.depth in {ResearchDepth.DEEP, ResearchDepth.CRITICAL}
    assert budget.require_primary_sources


def test_research_depth_reflects_security_and_financial_integrity():
    light = ResearchBudgeter.plan(risk=0.1, novelty=0.1, irreversibility=0.1)
    auth = ResearchBudgeter.plan(risk=0.5, novelty=0.1, irreversibility=0.1,
                                 security_relevance=1.0)
    ledger = ResearchBudgeter.plan(risk=0.6, novelty=0.1, irreversibility=0.4,
                                   financial_relevance=1.0, data_integrity_relevance=1.0)
    assert light.depth == ResearchDepth.LIGHT
    assert auth.depth == ResearchDepth.DEEP
    assert ledger.depth == ResearchDepth.CRITICAL


def test_saturation_stops_after_zero_novelty_streak():
    tracker = SaturationTracker(2)
    assert not tracker.observe(0)
    assert tracker.observe(0)


def test_saturation_waits_for_required_category_and_counts_new_risks():
    tracker = SaturationTracker(2)
    assert not tracker.observe(0, missing_required_categories=True)
    assert not tracker.observe(0, missing_required_categories=True)
    assert not tracker.observe(0, new_risks=1)
    assert not tracker.observe(0)
    assert tracker.observe(0)
