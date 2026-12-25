//! Applying, updating, uninstalling and going back, through the public interface.
//! Interruptions are tested in `src/crash_tests.rs`.

use crate::disk::Tree;
use crate::fixtures::{FRESH, ONE, TWO, link, project, registry, unlink, view};
use adk_skills::apply::{Recovery, apply, apply_rollback, forget_history, plan_rollback, recover};
use adk_skills::lock::{LOCK_PATH, Source};
use adk_skills::plan::{Action, ConflictKind};
use adk_skills::{
    Catalog, InstallPlan, InstallRequest, Lockfile, SkillError, plan_install, plan_uninstall,
};
use serde_json::json;
use std::fs;
use std::sync::Barrier;

fn request(skills: &[&str]) -> InstallRequest {
    InstallRequest {
        skills: skills.iter().map(|id| id.to_string()).collect(),
        preset: None,
        destinations: vec![".agents/skills".into(), FRESH.into()],
        overrides: None,
        source: Source::bundled(),
        approval: None,
    }
}

fn plan_with(project: &Tree, registry: &Tree, request: &InstallRequest) -> InstallPlan {
    let catalog = Catalog::load(registry.path()).unwrap();
    plan_install(project.path(), registry.path(), &catalog, request).unwrap()
}

fn plan(project: &Tree, new: bool) -> InstallPlan {
    plan_with(project, &registry(new), &request(&["one"]))
}

fn install(project: &Tree, new: bool) {
    apply(project.path(), &plan(project, new)).unwrap();
}

fn rollback(project: &Tree) -> Result<(), SkillError> {
    apply_rollback(project.path(), &plan_rollback(project.path())?)
}

fn lock(project: &Tree) -> Lockfile {
    Lockfile::parse(&fs::read(project.path().join(LOCK_PATH)).unwrap()).unwrap()
}

#[test]
fn installing_writes_what_the_plan_says() {
    let project = project();
    let planned = plan(&project, false);
    apply(project.path(), &planned).unwrap();
    for write in &planned.writes {
        let found = fs::read(project.path().join(&write.path)).unwrap();
        assert_eq!(found, write.content, "{}", write.path);
    }
    assert_eq!(lock(&project), planned.lock);
    let adopted = &planned.lock.skills["two"].adopted;
    assert_eq!(
        adopted.iter().collect::<Vec<_>>(),
        [&format!("{TWO}/SKILL.md")]
    );
    let again = plan(&project, false);
    assert!(again.writes.iter().all(|w| w.action == Action::Unchanged));
    let before = project.snapshot();
    apply(project.path(), &again).unwrap();
    assert_eq!(project.snapshot(), before);
    let ignored = project.path().join(".agentic/skills-state/.gitignore");
    assert_eq!(fs::read(ignored).unwrap(), b"*\n");
}

#[test]
fn uninstalling_leaves_the_project_as_before() {
    let project = project();
    let before = view(&project);
    install(&project, false);
    install(&project, true);
    let planned = plan_uninstall(project.path()).unwrap();
    let released = planned
        .removals
        .iter()
        .find(|r| r.action == Action::Release);
    assert_eq!(released.unwrap().path, format!("{TWO}/SKILL.md"));
    apply(project.path(), &planned).unwrap();
    // Including the adopted file, and without the directories that were created.
    assert_eq!(view(&project), before);
    let nothing = plan_uninstall(project.path()).unwrap();
    assert!(nothing.removals.is_empty());
    apply(project.path(), &nothing).unwrap();
}

#[test]
fn uninstalling_spares_what_is_not_ours() {
    let project = project();
    install(&project, false);
    project.put("fresh/skills/one/refs/notes.md", b"mine");
    project.put(&format!("{TWO}/SKILL.md"), b"adopted, then edited");
    apply(project.path(), &plan_uninstall(project.path()).unwrap()).unwrap();
    let left = view(&project);
    assert_eq!(left["fresh/skills/one/refs/notes.md"][0], "mine");
    assert_eq!(left[&format!("{TWO}/SKILL.md")][0], "adopted, then edited");
    assert!(!left.contains_key("fresh/skills/one/SKILL.md"));
    assert!(!left.contains_key("fresh/skills/two") && !left.contains_key(ONE));
    assert!(!left.contains_key(LOCK_PATH));
}

#[test]
fn an_adopted_file_stays_adopted_until_we_write_it_anew() {
    let project = project();
    install(&project, false);
    let newer = registry(true);
    newer.put("skills/two/SKILL.md", b"two, new\n");
    let updated = plan_with(&project, &newer, &request(&["one"]));
    apply(project.path(), &updated).unwrap();
    assert_eq!(lock(&project).skills["two"].adopted.len(), 1);

    fs::remove_file(project.path().join(TWO).join("SKILL.md")).unwrap();
    let restored = plan_with(&project, &newer, &request(&["one"]));
    apply(project.path(), &restored).unwrap();
    assert!(lock(&project).skills["two"].adopted.is_empty());
}

#[test]
fn a_plan_with_conflicts_is_refused() {
    let project = project();
    project.put(&format!("{ONE}/SKILL.md"), b"mine");
    let before = project.snapshot();
    let planned = plan(&project, false);
    assert_eq!(planned.conflicts[0].kind, ConflictKind::Unmanaged);
    let refusal = apply(project.path(), &planned).unwrap_err();
    assert_eq!(refusal.code, "PLAN_HAS_CONFLICTS");
    assert_eq!(project.snapshot(), before);
}

#[test]
fn a_stale_plan_is_refused() {
    let changes: [(&str, Option<&[u8]>); 7] = [
        // One of each kind: updated, unchanged, removed, added, adopted, lock, directory.
        (".agents/skills/one/SKILL.md", Some(b"edited")),
        ("fresh/skills/two/SKILL.md", None),
        ("fresh/skills/one/refs/old.md", Some(b"extra\r\n")),
        (".agents/skills/one/docs/new.md", Some(b"extra\n")),
        (".agents/skills/two/SKILL.md", Some(b"edited")),
        (LOCK_PATH, None),
        ("fresh/skills/one/docs", Some(b"")),
    ];
    for (path, content) in changes {
        let project = project();
        install(&project, false);
        let planned = plan(&project, true);
        match content {
            Some(content) => project.put(path, content),
            None => fs::remove_file(project.path().join(path)).unwrap(),
        }
        let before = view(&project);
        let refusal = apply(project.path(), &planned).unwrap_err();
        assert_eq!(refusal.code, "STALE_PLAN", "{path}");
        assert_eq!(view(&project), before, "{path}");
        assert_eq!(recover(project.path()), Ok(Recovery::Nothing), "{path}");
    }
}

#[test]
fn a_file_that_came_back_after_planning_is_not_left_behind() {
    let project = project();
    install(&project, false);
    let dropped = format!("{ONE}/refs/old.md");
    fs::remove_file(project.path().join(&dropped)).unwrap();
    let planned = plan(&project, true);
    let removal = planned.removals.iter().find(|r| r.path == dropped);
    assert_eq!(removal.unwrap().action, Action::Missing);
    project.put(&dropped, b"extra\n");
    let before = view(&project);
    let refusal = apply(project.path(), &planned).unwrap_err();
    assert_eq!(refusal.code, "STALE_PLAN");
    assert_eq!(view(&project), before);
}

#[test]
fn a_link_made_after_planning_is_refused() {
    // The destination, its parent, and our own state directory.
    for path in [".agents/skills", ".agents", ".agentic"] {
        let project = project();
        install(&project, false);
        let planned = plan(&project, true);
        let outside = Tree::new(&json!({}));
        let (at, moved) = (project.path().join(path), outside.path().join("moved"));
        fs::rename(&at, &moved).unwrap();
        link(&moved, &at);
        let before = outside.snapshot();
        apply(project.path(), &planned).unwrap_err();
        assert_eq!(outside.snapshot(), before, "{path}");
        unlink(&at);
        fs::rename(&moved, &at).unwrap();
        apply(project.path(), &planned).unwrap();
    }
}

#[test]
fn two_installations_at_once_do_not_mix() {
    for _ in 0..20 {
        let project = project();
        install(&project, false);
        let before = view(&project);
        let plans = [
            plan(&project, true),
            plan_uninstall(project.path()).unwrap(),
        ];
        let start = Barrier::new(plans.len());
        let results = std::thread::scope(|scope| {
            let runs = plans.each_ref().map(|plan| {
                scope.spawn(|| {
                    start.wait();
                    apply(project.path(), plan)
                })
            });
            runs.map(|run| run.join().unwrap())
        });
        let [updated, removed] = &results;
        assert!(updated.is_ok() != removed.is_ok(), "{results:?}");
        let found = view(&project);
        assert_ne!(found, before);
        assert_eq!(found.contains_key(LOCK_PATH), updated.is_ok());
        for refusal in results.into_iter().filter_map(Result::err) {
            let expected = ["BUSY", "STALE_PLAN"];
            assert!(expected.contains(&refusal.code), "{refusal}");
        }
        assert_eq!(recover(project.path()), Ok(Recovery::Nothing));
        assert_eq!(view(&project), found);
    }
}

#[test]
fn one_step_back_and_forth() {
    let project = project();
    assert_eq!(rollback(&project).unwrap_err().code, "NO_HISTORY");
    let original = view(&project);
    install(&project, false);
    let first = view(&project);
    install(&project, true);
    let second = view(&project);

    rollback(&project).unwrap();
    assert_eq!(view(&project), first);
    rollback(&project).unwrap();
    assert_eq!(view(&project), second);
    apply(project.path(), &plan_uninstall(project.path()).unwrap()).unwrap();
    assert_eq!(view(&project), original);
    rollback(&project).unwrap();
    assert_eq!(view(&project), second);

    forget_history(project.path()).unwrap();
    assert_eq!(rollback(&project).unwrap_err().code, "NO_HISTORY");
    assert_eq!(view(&project), second);
}

#[test]
fn only_one_previous_state_is_kept() {
    let project = project();
    let state = project.path().join(".agentic/skills-state");
    for round in 0..6 {
        install(&project, round % 2 == 1);
        let mut kept: Vec<String> = fs::read_dir(&state)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        kept.sort();
        assert_eq!(kept, [".gitignore", "guard", "previous"]);
    }
    let copies = fs::read_dir(state.join("previous")).unwrap().count();
    // The journal, the mark, and the files that the last update replaced or removed: in
    // each destination SKILL.md, manifest.json and the dropped file, and the lockfile.
    assert_eq!(copies, 2 + 2 * 3 + 1);
}

#[test]
fn a_rollback_has_the_conflicts_of_an_install() {
    let updated = format!("{ONE}/SKILL.md");
    let added = format!("{ONE}/docs/new.md");
    let dropped = format!("{ONE}/refs/old.md");
    for (path, kind) in [
        (&updated, ConflictKind::LocalEdit),
        (&added, ConflictKind::LocalEdit),
        (&dropped, ConflictKind::Unmanaged),
    ] {
        let project = project();
        install(&project, false);
        install(&project, true);
        project.put(path, b"mine");
        let before = view(&project);
        let planned = plan_rollback(project.path()).unwrap();
        assert_eq!(planned.conflicts.len(), 1);
        assert_eq!(planned.conflicts[0].kind, kind);
        assert_eq!(planned.conflicts[0].skill, "one");
        assert_eq!(planned.to_value()["clean"], false);
        let refusal = apply_rollback(project.path(), &planned).unwrap_err();
        assert_eq!(refusal.code, "PLAN_HAS_CONFLICTS");
        assert_eq!(view(&project), before);
    }

    let project = project();
    install(&project, false);
    let first = view(&project);
    install(&project, true);
    // Neither of these loses anything: a deleted file, and one already put back by hand.
    fs::remove_file(project.path().join(&added)).unwrap();
    project.put(&updated, b"one, old\n");
    let planned = plan_rollback(project.path()).unwrap();
    assert!(planned.is_clean());
    let action = |path: &String| planned.files.iter().find(|(p, _)| p == path).unwrap().1;
    assert_eq!(action(&added), Action::Missing);
    assert_eq!(action(&updated), Action::Unchanged);
    apply_rollback(project.path(), &planned).unwrap();
    assert_eq!(view(&project), first);
}

#[test]
fn a_rollback_conflict_names_the_skill_of_the_file() {
    let project = project();
    install(&project, false);
    for skill in ["one", "two"] {
        project.put(&format!("{FRESH}/{skill}/SKILL.md"), b"mine");
    }
    let mut found: Vec<_> = plan_rollback(project.path())
        .unwrap()
        .conflicts
        .into_iter()
        .map(|conflict| (conflict.path, conflict.skill))
        .collect();
    found.sort();
    let expected = ["one", "two"].map(|id| (format!("{FRESH}/{id}/SKILL.md"), id.to_string()));
    assert_eq!(found, expected);
}

#[test]
fn a_rollback_needs_the_lockfile_it_left() {
    let project = project();
    install(&project, false);
    let planned = plan_rollback(project.path()).unwrap();
    project.put(LOCK_PATH, b"{}");
    let refusal = apply_rollback(project.path(), &planned).unwrap_err();
    assert_eq!(refusal.code, "STALE_PLAN");
    let refusal = plan_rollback(project.path()).unwrap_err();
    assert_eq!(refusal.code, "HISTORY_STALE");
}

#[test]
fn external_content_needs_approval_of_its_exact_bytes() {
    let project = project();
    let registry = registry(false);
    let mut wanted = request(&["one"]);
    wanted.source = Source::github("owner/name", "v1");
    let before = project.snapshot();
    let refused = |wanted: &InstallRequest| {
        let planned = plan_with(&project, &registry, wanted);
        assert_eq!(planned.to_value()["needs_approval"], true);
        let refusal = apply(project.path(), &planned).unwrap_err();
        assert_eq!(refusal.code, "NOT_APPROVED");
        planned.approval_digest()
    };
    let digest = refused(&wanted);
    wanted.approval = Some(digest.clone());
    // One byte, even a line ending that the lockfile ignores, is other content.
    registry.put("skills/two/SKILL.md", b"two\r\n");
    assert_ne!(refused(&wanted), digest);
    registry.put("skills/two/SKILL.md", b"two\n");
    wanted.source = Source::github("owner/name", "v2");
    assert_ne!(refused(&wanted), digest);
    assert_eq!(project.snapshot(), before);

    wanted.source = Source::github("owner/name", "v1");
    apply(project.path(), &plan_with(&project, &registry, &wanted)).unwrap();
    // Nothing new comes in with these.
    wanted.approval = None;
    apply(project.path(), &plan_with(&project, &registry, &wanted)).unwrap();
    apply(project.path(), &plan_uninstall(project.path()).unwrap()).unwrap();
}

#[test]
fn there_is_nothing_to_recover_in_a_new_project() {
    let project = project();
    let before = project.snapshot();
    assert_eq!(recover(project.path()), Ok(Recovery::Nothing));
    forget_history(project.path()).unwrap();
    assert_eq!(project.snapshot(), before);
}

/// No file system takes this name: looking at it fails, which is not the same as absence.
#[test]
fn a_project_that_cannot_be_examined_is_an_error() {
    let project = project();
    let refusal = recover(&project.path().join("x\0")).unwrap_err();
    assert_eq!(refusal.code, "WRITE_FAILED");
}

/// The system administrator is not bound by permissions, so this fails for `root`.
#[test]
fn a_directory_that_cannot_be_removed_is_an_error() {
    let project = project();
    install(&project, false);
    let planned = plan_uninstall(project.path()).unwrap();
    assert!(planned.remove_directories.iter().any(|path| path == FRESH));
    // Windows protects a directory by its own attribute, Unix by the one above it.
    let at = project
        .path()
        .join(if cfg!(windows) { FRESH } else { "fresh" });
    let writable = fs::metadata(&at).unwrap().permissions();
    let mut protected = writable.clone();
    protected.set_readonly(true);
    fs::set_permissions(&at, protected).unwrap();
    let before = view(&project);
    let result = apply(project.path(), &planned);
    let after = view(&project);
    fs::set_permissions(&at, writable).unwrap();
    assert_eq!(result.unwrap_err().code, "WRITE_FAILED");
    assert_eq!(after, before);
}

/// A directory that can be changed but not opened, so its names cannot be made to last.
/// As above, this fails for `root`.
#[cfg(unix)]
#[test]
fn a_change_that_may_not_last_is_an_error() {
    use std::os::unix::fs::PermissionsExt;
    let project = project();
    install(&project, false);
    let before = view(&project);
    let planned = plan(&project, true);
    let at = project.path().join(ONE);
    let readable = fs::metadata(&at).unwrap().permissions();
    fs::set_permissions(&at, fs::Permissions::from_mode(0o300)).unwrap();
    let result = apply(project.path(), &planned);
    fs::set_permissions(&at, readable).unwrap();
    // Undoing needs the same directory, so that waits for `recover`.
    assert_eq!(result.unwrap_err().code, "RECOVERY_NEEDED");
    assert_eq!(recover(project.path()), Ok(Recovery::Undone));
    assert_eq!(view(&project), before);
}

#[cfg(unix)]
#[test]
fn permissions_are_kept() {
    use std::os::unix::fs::PermissionsExt;
    let project = project();
    install(&project, false);
    let mode = |path: &str| {
        let metadata = fs::metadata(project.path().join(path)).unwrap();
        metadata.permissions().mode() & 0o777
    };
    let (updated, dropped) = (format!("{ONE}/SKILL.md"), format!("{ONE}/refs/old.md"));
    for path in [&updated, &dropped] {
        let full = project.path().join(path);
        fs::set_permissions(full, fs::Permissions::from_mode(0o750)).unwrap();
    }
    install(&project, true);
    assert_eq!(mode(&updated), 0o750);
    // Going back restores the permissions of then, whatever they are now.
    let full = project.path().join(&updated);
    fs::set_permissions(full, fs::Permissions::from_mode(0o700)).unwrap();
    rollback(&project).unwrap();
    assert_eq!((mode(&updated), mode(&dropped)), (0o750, 0o750));
}
