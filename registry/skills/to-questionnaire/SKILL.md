---
name: to-questionnaire
description: "Convert unresolved decisions into a short questionnaire another person can answer without reconstructing the entire project. Use when progress depends on product, policy, domain, or operational choices outside the current agent's authority."
disable-model-invocation: true
---

# To Questionnaire

Create the smallest set of questions whose answers materially change the work.

For each question include the decision being made, why it matters, mutually exclusive options when known, consequences of each option, and a safe default only when one genuinely exists. Group questions by owner and dependency order. Preserve context needed to answer, but omit implementation detail that does not affect the choice.

Do not ask for information already available in the repository, disguise a recommendation as a neutral question, or add an open-ended "anything else" section by default. Mark which work can continue while answers are pending.
