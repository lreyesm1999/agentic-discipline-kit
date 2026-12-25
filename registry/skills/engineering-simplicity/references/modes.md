# Simplicity modes

## Focused review

Review only the selected change. Report removable code, avoidable indirection, duplicate state, unnecessary dependencies, and native capabilities that replace custom machinery. Separate safe deletions from changes requiring migration or measurement.

## Repository audit

Sample architecture boundaries, dependency concentration, duplicated utilities, configuration layers, and operational workflows. Rank opportunities by recurring cost, confidence, blast radius, and verification effort. Do not treat code volume alone as evidence of waste.

## Debt decision

For a shortcut or deferred improvement, record the current constraint, accepted risk, owner, measurable ceiling, and upgrade trigger. A date without a trigger is not a useful debt policy.

## Scorecard

When comparison helps, report before/after values that can be reproduced: files, dependencies, concepts, configuration keys, build steps, runtime services, or measured latency. Never invent savings.
