use release_plz_core::fs_utils::Utf8TempDir;

use crate::helpers::{cmd, make_executable};

const WORKFLOW: &str = "example/.github/workflows/release-plz.yml";

fn github_app_command(dir: &Utf8TempDir) -> assert_cmd::Command {
    let project = dir.path().join("example");
    fs_err::create_dir_all(project.join("src")).unwrap();
    fs_err::write(project.join("src/lib.rs"), "").unwrap();
    fs_err::write(
        project.join("Cargo.toml"),
        "[workspace]\n[package]\nname = 'example'\nversion = '0.1.0'\nedition = '2024'\n",
    )
    .unwrap();
    git_cmd::Repo::init(&project);

    let gh = dir.path().join("gh");
    fs_err::write(
        &gh,
        r#"#!/bin/sh
case "$*" in
    version) ;;
    "repo view --json url "*) echo https://github.com/org/example ;;
    "repo view --json owner "*) echo org ;;
    "repo view --json isInOrganization "*) echo "$IN_ORGANIZATION" ;;
    "repo view --json defaultBranchRef "*) echo trunk ;;
    "secret set CARGO_REGISTRY_TOKEN") echo "Stored registry token" ;;
    *) echo "Unexpected gh command: $*" >&2; exit 1 ;;
esac
"#,
    )
    .unwrap();
    make_executable(&gh);
    let path = format!("{}:{}", dir.path(), std::env::var("PATH").unwrap());
    let mut command = cmd::release_plz_cmd(&dir.path().join("target"));
    command
        .current_dir(&project)
        .env("PATH", path)
        .env("IN_ORGANIZATION", "true")
        .args(["init", "--github-app-oidc", "--no-toml-check"]);
    command
}

fn init_with_github_app(answers: &str) -> (String, String) {
    let dir = Utf8TempDir::new().unwrap();
    let result = github_app_command(&dir)
        .write_stdin(answers.to_owned())
        .assert()
        .success();
    let stdout = String::from_utf8_lossy(&result.get_output().stdout).into_owned();
    let workflow = fs_err::read_to_string(dir.path().join(WORKFLOW)).unwrap();
    (stdout, workflow)
}

#[test]
fn github_app_oidc_rejects_personal_repositories_before_setup() {
    let dir = Utf8TempDir::new().unwrap();
    let result = github_app_command(&dir)
        .env("IN_ORGANIZATION", "false")
        .write_stdin("\nn\nn\n")
        .assert()
        .failure();
    let output = result.get_output();
    assert!(String::from_utf8_lossy(&output.stderr).contains("organization-owned repository"));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("Stored registry token"));
    assert!(!dir.path().join(WORKFLOW).exists());
}

#[test]
fn app_and_trusted_publishing_need_no_secrets() {
    // Confirm app setup, trusted publishing, publisher setup and disabling credential persistence.
    let (stdout, workflow) = init_with_github_app("\ny\n\ny\n");
    assert!(stdout.contains("trunk"));
    assert!(stdout.contains("APP_CLIENT_ID"));
    assert!(stdout.contains("First deploy `environment: release-plz` on the release job only"));
    assert!(stdout.contains("Require the `release-plz` environment"));
    assert!(!stdout.contains("create and approve pull requests"));
    assert!(!stdout.contains("Stored registry token"));
    assert!(!stdout.contains("secrets stored"));
    assert!(!workflow.contains("secrets."));
    assert!(workflow.contains("persist-credentials: false"));
    assert!(!workflow.contains("token: ${{ steps.app-token.outputs.token }}"));

    let (release, pr) = workflow.split_once("  release-plz-pr:").unwrap();
    assert!(release.contains("environment: release-plz"));
    assert!(!pr.contains("environment:"));
    for (job, access) in [(release, "read"), (pr, "write")] {
        assert!(job.contains("contents: read\n      id-token: write"));
        assert!(job.contains("uses: actions/create-github-app-token@v3.5.0"));
        assert!(!job.contains("private-key:"));
        assert!(!job.contains("app-id:"));
        assert!(job.contains("client-id: ${{ vars.APP_CLIENT_ID }}"));
        assert!(job.contains("permission-contents: write"));
        assert!(job.contains(&format!("permission-pull-requests: {access}")));
        assert!(job.contains("GITHUB_TOKEN: ${{ steps.app-token.outputs.token }}"));
    }
}

#[test]
fn app_with_a_registry_token_and_persisted_checkout_credentials() {
    // Confirm app setup, decline trusted publishing and keep checkout credentials for tag signing.
    let (stdout, workflow) = init_with_github_app("\nn\nn\n");
    assert!(stdout.contains("Stored registry token"));
    assert!(workflow.contains("CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}"));
    assert_eq!(workflow.matches("id-token: write").count(), 2);
    assert!(!workflow.contains("environment:"));
    assert!(workflow.contains(
        "persist-credentials: true\n          token: ${{ steps.app-token.outputs.token }}"
    ));
    for job in workflow.split("  release-plz-pr:") {
        assert!(job.find("id: app-token").unwrap() < job.find("checkout").unwrap());
    }
}
