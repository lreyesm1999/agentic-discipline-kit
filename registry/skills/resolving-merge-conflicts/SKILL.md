---
name: resolving-merge-conflicts
description: "Resolve Git merge or rebase conflicts by reconstructing both sides' intent, preserving compatible behavior, and verifying the combined result. Use only when a merge or rebase is actually in progress or requested."
disable-model-invocation: true
---

# Resolving Merge Conflicts

1. Confirm the Git operation, base, incoming side, and exact conflicted paths.
2. Inspect the common ancestor and both versions. Reconstruct the behavior each side intended rather than choosing by recency or size.
3. Resolve one logical conflict at a time, preserving compatible changes and escalating genuinely incompatible product decisions.
4. Remove conflict markers and inspect the resulting diff for accidental duplication or deletion.
5. Run focused checks for affected behavior, then the repository's required merge validation.
6. Continue the merge or rebase only after the index contains the intended resolution.

Do not discard unrelated local changes, rewrite history, or use destructive reset commands without explicit authorization.
