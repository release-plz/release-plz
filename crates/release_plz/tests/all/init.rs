use release_plz_core::fs_utils::Utf8TempDir;

use crate::helpers::{cmd, make_executable};

#[test]
fn checkout_credentials_follow_the_prompt_answer() {
    let dir = Utf8TempDir::new().unwrap();
    cmd::cargo_cmd()
        .current_dir(dir.path())
        .args(["new", "--vcs", "git", "example"])
        .assert()
        .success();
    let project = dir.path().join("example");

    let gh = dir.path().join("gh");
    fs_err::write(
        &gh,
        r#"#!/bin/sh
case "$*" in
    version) ;;
    "repo view --json url "*) echo https://github.com/org/example ;;
    "repo view --json owner "*) echo org ;;
    "repo view --json defaultBranchRef "*) echo trunk ;;
    *) echo "Unexpected gh command: $*" >&2; exit 1 ;;
esac
"#,
    )
    .unwrap();
    make_executable(&gh);
    let path = format!("{}:{}", dir.path(), std::env::var("PATH").unwrap());

    for (answer, expected) in [("", false), ("n", true), ("y", false)] {
        // Use trusted publishing, confirm setup, answer the checkout prompt,
        // confirm PR permissions and decline a personal access token.
        cmd::release_plz_cmd(&dir.path().join("target"))
            .current_dir(&project)
            .env("PATH", &path)
            .args(["init", "--no-toml-check"])
            .write_stdin(format!("y\n\n{answer}\n\nn\n"))
            .assert()
            .success();
        let workflow =
            fs_err::read_to_string(project.join(".github/workflows/release-plz.yml")).unwrap();
        assert!(
            workflow.contains(&format!("persist-credentials: {expected}")),
            "answer {answer:?} generated {workflow}"
        );
    }
}
