from agentic_intelligence.discovery import CandidateQuestion, QuestionRanker


def test_blocking_high_uncertainty_question_ranks_first():
    low = CandidateQuestion("Q1", "UI color?", 0.4, 1, 0.1, False)
    high = CandidateQuestion("Q2", "Who owns refunds?", 0.9, 4, 0.9, True)
    assert QuestionRanker.rank([low, high])[0].id == "Q2"
