---
name: git-worktrees
description: "Create, inspect, use, or remove isolated Git worktrees for concurrent or branch-specific work without disturbing the current checkout."
disable-model-invocation: true
---

# Git Worktrees

Use worktrees only when isolation provides real value. Protect uncommitted work, existing worktrees, branch ownership, and repository-specific placement rules.

## Inspect first

1. Resolve the repository root, current branch, status, remotes, existing worktrees, and target base branch.
2. Read repository instructions and identify the configured or preferred worktree directory.
3. Confirm the desired branch does not already belong to another worktree and the target path does not contain user files.
4. For a project-local worktree directory, verify it is ignored before creating it. Do not silently edit ignore rules.

## Create or select

1. Reuse the existing worktree when it already owns the requested branch and is healthy.
2. Otherwise create a new branch from the verified base or attach an existing unclaimed branch, following the repository's branch naming policy.
3. Use an explicit absolute target path outside generated or dependency directories.
4. Install dependencies only through documented commands and avoid sharing mutable environment, cache, or database state when isolation matters.
5. Run a small baseline check before making changes and record pre-existing failures.

## Safety rules

- Never force-add a branch already checked out elsewhere.
- Never remove a worktree with uncommitted changes or unpushed commits without explicit authorization and recovery instructions.
- Do not assume one worktree's ignored files, environment variables, dependencies, or generated artifacts exist in another.
- Keep commits and pushes scoped to the target branch; verify branch and status immediately before them.
- Use `git worktree prune` only after confirming entries are stale; pruning metadata does not replace reviewing the filesystem target.

## Removal

Inspect status and ahead/behind state, preserve any needed artifacts, and use the normal Git worktree removal path. Delete the branch separately only when the user authorized it and the commits are safely merged or otherwise recoverable.

## Handoff

Report the absolute worktree path, branch, base commit, baseline result, dependency setup, and any existing failure or cleanup still required.
