//! Interrupting every operation at every step.
//!
//! These tests live inside the crate because only its own unit-test binary contains the
//! code that arms a fault. A step is a call to [`crate::faults::point`]: there is one
//! before every look at the disk and one before or inside every change to it.

#[path = "../tests/suite/disk.rs"]
mod disk;
#[path = "../tests/suite/fixtures.rs"]
mod fixtures;

use crate::apply::{Recovery, apply, apply_rollback, plan_rollback, recover};
use crate::error::SkillError;
use crate::faults::{Fault, STOPPED, arm, disarm};
use crate::hash::raw_hash;
use crate::journal::{PENDING, journal_path, marker_path};
use crate::lock::Source;
use crate::plan::{InstallRequest, plan_install, plan_uninstall};
use crate::{Catalog, InstallPlan};
use disk::Tree;
use fixtures::{FRESH, ONE, TWO, link, project, registry, unlink, view};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const CHILD: &str = "ADK_SKILLS_TEST_CHILD";

type View = BTreeMap<String, Value>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operation {
    Install,
    Update,
    Uninstall,
    Rollback,
    Recover,
}

use Operation::{Install, Recover, Rollback, Uninstall, Update};

impl Operation {
    fn named(name: &str) -> Self {
        *[Install, Update, Uninstall, Rollback, Recover]
            .iter()
            .find(|operation| format!("{operation:?}") == name)
            .unwrap()
    }

    /// A project in the state from which the operation starts.
    fn start(self) -> Tree {
        let project = project();
        if self != Install {
            install(project.path(), registry(false).path()).unwrap();
        }
        if self == Rollback {
            install(project.path(), registry(true).path()).unwrap();
        }
        project
    }

    /// Plan, then carry out the plan with `fault` set. Returns the number of steps.
    fn run(self, project: &Path, fault: Fault) -> (Result<(), SkillError>, usize) {
        let registry = registry(self != Install);
        let result = match self {
            Install | Update => {
                let plan = plan(project, registry.path()).unwrap();
                arm(fault);
                apply(project, &plan)
            }
            Uninstall => {
                let plan = plan_uninstall(project).unwrap();
                arm(fault);
                apply(project, &plan)
            }
            Rollback => {
                let plan = plan_rollback(project).unwrap();
                arm(fault);
                apply_rollback(project, &plan)
            }
            Recover => {
                arm(fault);
                recover(project).map(|_| ())
            }
        };
        (result, disarm())
    }

    /// The number of steps, and the project before and after.
    fn whole(self) -> (usize, View, View) {
        let project = self.start();
        let old = view(&project);
        let (result, steps) = self.run(project.path(), Fault::Fail(usize::MAX));
        result.unwrap();
        let new = view(&project);
        assert_ne!(old, new);
        assert!(steps > 50, "{self:?} has only {steps} steps");
        (steps, old, new)
    }
}

fn plan(project: &Path, registry: &Path) -> Result<InstallPlan, SkillError> {
    let request = InstallRequest {
        skills: vec!["one".into()],
        preset: None,
        destinations: vec![".agents/skills".into(), FRESH.into()],
        overrides: None,
        source: Source::bundled(),
        approval: None,
    };
    plan_install(project, registry, &Catalog::load(registry)?, &request)
}

fn install(project: &Path, registry: &Path) -> Result<(), SkillError> {
    apply(project, &plan(project, registry)?)
}

/// Recover, check that the state is a whole one, and that doing it again changes nothing.
/// Returns whether it is the new state.
fn settle(project: &Tree, old: &View, new: &View, context: &str) -> bool {
    recover(project.path()).unwrap_or_else(|error| panic!("{context}: {error}"));
    let found = view(project);
    assert!(found == *old || found == *new, "{context}: {found:#?}");
    let again = recover(project.path()).unwrap();
    assert_eq!(again, Recovery::Nothing, "{context}");
    assert_eq!(view(project), found, "{context}");
    found == *new
}

/// A process that waits in the middle of an operation.
struct Stopped {
    child: Child,
    /// Its temporary files. It will not get to remove them.
    _scratch: Tree,
}

impl Stopped {
    /// SIGKILL on Unix, `TerminateProcess` on Windows.
    fn kill(mut self) {
        self.child.kill().unwrap();
        assert!(!self.child.wait().unwrap().success());
    }
}

/// A process that runs `operation` and waits at `step`; `None` if it ended before.
fn stopped_child(operation: Operation, project: &Path, step: usize) -> Option<Stopped> {
    let scratch = Tree::new(&json!({}));
    let mut command = Command::new(std::env::current_exe().unwrap());
    for variable in ["TMPDIR", "TMP", "TEMP"] {
        command.env(variable, scratch.path());
    }
    let mut child = command
        .args(["crash_tests::child", "--exact", "--nocapture"])
        .env(CHILD, format!("{operation:?} {step}"))
        .env(format!("{CHILD}_PROJECT"), project)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let output = BufReader::new(child.stdout.take().unwrap());
    let stopped = output
        .lines()
        .map_while(Result::ok)
        .any(|line| line.contains(STOPPED));
    if stopped {
        return Some(Stopped {
            child,
            _scratch: scratch,
        });
    }
    assert!(child.wait().unwrap().success());
    None
}

/// The body of the child process. In a normal run of the tests it does nothing.
#[test]
fn child() {
    let Ok(order) = std::env::var(CHILD) else {
        return;
    };
    let project = PathBuf::from(std::env::var(format!("{CHILD}_PROJECT")).unwrap());
    let (operation, step) = order.split_once(' ').unwrap();
    let fault = Fault::Stop(step.parse().unwrap());
    let (result, _) = Operation::named(operation).run(&project, fault);
    result.unwrap();
}

fn killed_at_every_step(operation: Operation) {
    let (steps, old, new) = operation.whole();
    let mut outcomes = BTreeSet::new();
    for step in 0..steps {
        let project = operation.start();
        let child = stopped_child(operation, project.path(), step);
        let child = child.unwrap_or_else(|| panic!("{operation:?} ended before step {step}"));
        child.kill();
        let context = format!("{operation:?} killed at step {step}");
        let applied = project.path().join(marker_path(PENDING)).exists();
        let is_new = settle(&project, &old, &new, &context);
        assert!(
            is_new || !applied,
            "{context}: a finished operation was undone"
        );
        outcomes.insert(is_new);
    }
    assert_eq!(outcomes.len(), 2, "{operation:?} must end in both states");
    let project = operation.start();
    assert!(stopped_child(operation, project.path(), steps).is_none());
}

#[test]
fn an_installation_survives_a_kill_at_any_step() {
    killed_at_every_step(Install);
}

#[test]
fn an_update_survives_a_kill_at_any_step() {
    killed_at_every_step(Update);
}

#[test]
fn an_uninstallation_survives_a_kill_at_any_step() {
    killed_at_every_step(Uninstall);
}

#[test]
fn a_rollback_survives_a_kill_at_any_step() {
    killed_at_every_step(Rollback);
}

/// Leave an operation as a kill at `step` would. A process whose every later operation
/// fails cannot change anything more, and this is much faster than starting one.
fn interrupt(operation: Operation, step: usize) -> Tree {
    let project = operation.start();
    operation.run(project.path(), Fault::FailFrom(step)).0.ok();
    project
}

#[test]
fn a_recovery_survives_a_kill_at_any_step() {
    let mut kills = 0;
    for operation in [Install, Update, Uninstall, Rollback] {
        let (steps, old, new) = operation.whole();
        // A late step leaves the most to undo; the last ones only tidy up.
        for step in [steps * 3 / 4, steps - 8] {
            for second in 0.. {
                let project = interrupt(operation, step);
                let Some(child) = stopped_child(Recover, project.path(), second) else {
                    break;
                };
                child.kill();
                kills += 1;
                let context = format!("{operation:?} {step}, recovery killed at {second}");
                settle(&project, &old, &new, &context);
            }
        }
    }
    assert!(kills > 100, "{kills}");
}

#[test]
fn a_recovery_can_fail_anywhere() {
    for operation in [Install, Update, Uninstall, Rollback] {
        let (steps, old, new) = operation.whole();
        for step in (0..steps).step_by(31) {
            for second in 0.. {
                let project = interrupt(operation, step);
                let (result, _) = Recover.run(project.path(), Fault::FailFrom(second));
                let context = format!("{operation:?} {step}, recovery failed at {second}");
                settle(&project, &old, &new, &context);
                if result.is_ok() {
                    break;
                }
            }
        }
    }
}

#[test]
fn every_operation_can_fail_once() {
    for operation in [Install, Update, Uninstall, Rollback] {
        let (steps, old, new) = operation.whole();
        let mut undone = 0;
        for step in 0..steps {
            let project = operation.start();
            let (result, _) = operation.run(project.path(), Fault::Fail(step));
            let found = view(&project);
            let context = format!("{operation:?} failed at step {step}: {result:?}");
            match &result {
                Ok(()) => assert_eq!(found, new, "{context}"),
                Err(error) if error.code == "RECOVERY_NEEDED" => {}
                Err(_) => {
                    undone += 1;
                    assert_eq!(found, old, "{context}");
                }
            }
            settle(&project, &old, &new, &context);
        }
        assert!(undone > steps / 2, "{operation:?}: {undone} of {steps}");
    }
}

#[test]
fn the_disk_can_fail_for_good_at_any_step() {
    for operation in [Install, Update, Uninstall, Rollback] {
        let (steps, old, new) = operation.whole();
        for step in 0..steps {
            let project = interrupt(operation, step);
            let context = format!("{operation:?} without a disk from step {step}");
            settle(&project, &old, &new, &context);
        }
    }
}

#[test]
fn an_empty_directory_that_was_removed_comes_back() {
    let start = || {
        let project = Update.start();
        // Its only file is gone, so nothing but the directory itself is left to restore.
        let dropped = project.path().join(FRESH).join("one/refs/old.md");
        fs::remove_file(dropped).unwrap();
        project
    };
    let finished = start();
    let old = view(&finished);
    let (result, steps) = Update.run(finished.path(), Fault::Fail(usize::MAX));
    result.unwrap();
    let new = view(&finished);
    assert!(!new.contains_key("fresh/skills/one/refs"));
    for step in 0..steps {
        let project = start();
        Update.run(project.path(), Fault::FailFrom(step)).0.ok();
        settle(&project, &old, &new, &format!("interrupted at step {step}"));
    }
}

#[test]
fn an_edit_after_the_interruption_is_never_overwritten() {
    let file = format!("{ONE}/SKILL.md");
    for operation in [Install, Update, Uninstall, Rollback] {
        let (steps, old, _) = operation.whole();
        let mut blocked = 0;
        for step in 0..steps {
            let project = interrupt(operation, step);
            if !project.path().join(ONE).is_dir() {
                continue;
            }
            project.put(&file, b"edited");
            let before = view(&project);
            let result = recover(project.path());
            let context = format!("{operation:?} interrupted at step {step}: {result:?}");
            assert_eq!(view(&project)[&file][0], "edited", "{context}");
            let Err(error) = result else { continue };
            assert_eq!(error.code, "RECOVERY_BLOCKED", "{context}");
            assert!(error.message.contains(&file), "{context}");
            assert_eq!(view(&project), before, "{context}");

            // The way out that the message gives.
            blocked += 1;
            fs::rename(project.path().join(&file), project.path().join("kept")).unwrap();
            assert_eq!(recover(project.path()), Ok(Recovery::Undone), "{context}");
            let mut found = view(&project);
            assert_eq!(found.remove("kept").unwrap()[0], "edited", "{context}");
            assert_eq!(found, old, "{context}");
        }
        assert!(blocked > 10, "{operation:?}: {blocked}");
    }
}

#[test]
fn an_edit_during_the_operation_is_never_lost() {
    let file = format!("{ONE}/SKILL.md");
    for operation in [Install, Update, Uninstall, Rollback] {
        let (steps, _, _) = operation.whole();
        let mut refused = 0;
        for step in 0..steps {
            let project = operation.start();
            let full = project.path().join(&file);
            let edit = {
                let full = full.clone();
                move || {
                    fs::create_dir_all(full.parent().unwrap()).unwrap();
                    fs::write(&full, "edited").unwrap();
                }
            };
            let fault = Fault::Meddle(step, Box::new(edit));
            let (result, _) = operation.run(project.path(), fault);
            let context = format!("{operation:?} with an edit at step {step}: {result:?}");
            assert_eq!(fs::read(&full).unwrap(), b"edited", "{context}");
            recover(project.path()).ok();
            assert_eq!(fs::read(&full).unwrap(), b"edited", "{context}");
            refused += usize::from(result.is_err());
        }
        assert!(refused > 0, "{operation:?}");
    }
}

#[test]
fn a_directory_swapped_for_a_link_is_never_followed() {
    for operation in [Install, Update, Uninstall, Rollback] {
        let (steps, old, new) = operation.whole();
        // A directory that is there from the start and that the operation changes.
        let place = if operation == Install { TWO } else { ONE };
        let mut refused = 0;
        for step in 0..steps {
            let project = operation.start();
            // The same files as in the project, so that only the link gives it away.
            let outside = operation.start();
            let untouched = outside.snapshot();
            let (at, aside) = (project.path().join(place), project.path().join("aside"));
            let target = outside.path().join(place);
            let swap = {
                let (at, aside) = (at.clone(), aside.clone());
                move || {
                    // Windows refuses while one of our files in it is open.
                    if fs::rename(&at, &aside).is_ok() {
                        link(&target, &at);
                    }
                }
            };
            let fault = Fault::Meddle(step, Box::new(swap));
            let (result, _) = operation.run(project.path(), fault);
            let context = format!("{operation:?} with a link at step {step}: {result:?}");
            assert_eq!(outside.snapshot(), untouched, "{context}");
            refused += usize::from(result.is_err());
            if aside.exists() {
                unlink(&at);
                fs::rename(&aside, &at).unwrap();
            }
            recover(project.path()).unwrap_or_else(|error| panic!("{context}: {error}"));
            let found = view(&project);
            assert!(found == old || found == new, "{context}: {found:#?}");
        }
        assert!(refused > 0, "{operation:?}");
    }
}

#[test]
fn a_running_process_keeps_the_lock_and_a_dead_one_does_not() {
    let project = Update.start();
    let plan = plan(project.path(), registry(true).path()).unwrap();
    let (steps, old, new) = Update.whole();
    let child = stopped_child(Update, project.path(), steps / 2).unwrap();
    let during = view(&project);
    assert_eq!(apply(project.path(), &plan).unwrap_err().code, "BUSY");
    assert_eq!(recover(project.path()).unwrap_err().code, "BUSY");
    let refusal = plan_uninstall(project.path()).unwrap_err();
    assert_eq!(refusal.code, "RECOVERY_NEEDED");
    assert_eq!(view(&project), during);

    child.kill();
    let refusal = apply(project.path(), &plan).unwrap_err();
    assert_eq!(refusal.code, "RECOVERY_NEEDED");
    assert!(!settle(&project, &old, &new, "after the kill"));
    apply(project.path(), &plan).unwrap();
    assert_eq!(view(&project), new);
}

#[test]
fn a_damaged_copy_is_not_restored() {
    let (steps, _, _) = Update.whole();
    let project = interrupt(Update, steps * 3 / 4);
    let journal = journal_path(PENDING);
    assert!(project.path().join(&journal).is_file());
    let before = view(&project);
    let copies = project.snapshot().into_iter().filter(|(path, _)| {
        let name = path.file_name().unwrap().to_str().unwrap();
        name.starts_with("old-")
    });
    for (path, content) in copies {
        let mut bytes = content.unwrap();
        bytes.push(b'!');
        assert_ne!(raw_hash(&bytes), raw_hash(b""));
        fs::write(path, bytes).unwrap();
    }
    assert_eq!(recover(project.path()).unwrap_err().code, "DAMAGED_COPY");
    assert_eq!(view(&project), before);
}
