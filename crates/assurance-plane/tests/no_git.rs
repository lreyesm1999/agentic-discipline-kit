//! A machine without git. The test starts itself again with an empty `PATH`.

use adk_assurance_plane::measure::git_bytes;
use std::path::Path;
use std::process::Command;

const AGAIN: &str = "ADK_TEST_WITHOUT_GIT";

#[test]
fn without_git_there_is_no_answer_and_without_a_folder_there_is_an_error() {
    if std::env::var_os(AGAIN).is_none() {
        let done = Command::new(std::env::current_exe().expect("this test"))
            .env(AGAIN, "1")
            .env("PATH", "")
            .output()
            .expect("it runs");
        assert!(done.status.success(), "{done:?}");
        return;
    }
    let here = std::env::temp_dir();
    assert_eq!(git_bytes(&here, &["--version"]).expect("no error"), None);
    assert!(git_bytes(Path::new("/no/such/folder"), &["--version"]).is_err());
}
