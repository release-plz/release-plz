use cargo_metadata::camino::{Utf8Path, Utf8PathBuf};
use release_plz_core::{
    copy_to_temp_dir, fs_utils::Utf8TempDir, update_request::DEFAULT_MAX_ANALYZE_COMMITS,
};

use crate::helpers::{cmd::release_plz_cmd, test_context::run_set_version};

fn project(fixture: &str) -> (Utf8TempDir, Utf8PathBuf) {
    let dir = copy_to_temp_dir(&Utf8Path::new("../../tests/fixtures").join(fixture)).unwrap();
    git_cmd::Repo::init(dir.path());
    let project = dir.path().join(fixture);
    (dir, project)
}

fn init_config(directory: &Utf8Path) -> assert_cmd::Command {
    let mut cmd = release_plz_cmd("target".into());
    cmd.current_dir(directory)
        .args(["init", "--config", "--no-ci"]);
    cmd
}

#[test]
fn creates_config_next_to_manifest_without_ci() {
    let (dir, project) = project("non-standard-license");
    let mut cmd = init_config(dir.path());
    #[cfg(unix)]
    {
        // Make gh unavailable even on machines where it is installed.
        let gh = dir.path().join("gh");
        fs_err::write(&gh, "#!/bin/sh\nexit 1\n").unwrap();
        crate::helpers::make_executable(&gh);
        let failure = release_plz_cmd("target".into())
            .current_dir(&project)
            .env("PATH", dir.path())
            .args(["init", "--config"])
            .assert()
            .failure();
        assert!(
            String::from_utf8_lossy(&failure.get_output().stderr)
                .contains("gh cli is not installed")
        );
        assert!(!project.join("release-plz.toml").exists());
        assert!(!project.join(".github").exists());
        cmd.env(
            "PATH",
            format!("{}:{}", dir.path(), std::env::var("PATH").unwrap()),
        );
    }
    cmd.args(["--manifest-path", "non-standard-license/Cargo.toml"])
        .assert()
        .success();

    assert!(!dir.path().join("release-plz.toml").exists());
    assert!(!dir.path().join(".github").exists());
    assert!(!project.join(".github").exists());
    let contents = fs_err::read_to_string(project.join("release-plz.toml")).unwrap();
    let config: toml::Value = toml::from_str(&contents).unwrap();
    assert_eq!(config["workspace"]["pr_draft"].as_bool(), Some(false));
    assert_eq!(
        config["workspace"]["max_analyze_commits"].as_integer(),
        Some(i64::from(DEFAULT_MAX_ANALYZE_COMMITS))
    );
}

#[test]
fn preserves_existing_config_without_shadowing_it() {
    for path in [
        "release-plz.toml",
        ".release-plz.toml",
        ".config/release-plz.toml",
    ] {
        let (dir, project) = project("non-standard-license");
        let existing = project.join(path);
        fs_err::create_dir_all(existing.parent().unwrap()).unwrap();
        let contents = "[workspace]\npr_draft = true\n";
        fs_err::write(&existing, contents).unwrap();

        let result = init_config(dir.path())
            .arg("--manifest-path")
            .arg(project.join("Cargo.toml"))
            .assert()
            .success();

        assert!(String::from_utf8_lossy(&result.get_output().stdout).contains(existing.as_str()));
        assert!(!dir.path().join("release-plz.toml").exists());
        assert_eq!(fs_err::read_to_string(existing).unwrap(), contents);
        if path != "release-plz.toml" {
            assert!(!project.join("release-plz.toml").exists());
        }
    }
}

#[test]
fn checks_mandatory_fields_before_writing_unless_disabled() {
    let (_dir, project) = project("set-version-in-package");
    let config = project.join("release-plz.toml");
    let failure = init_config(&project).assert().failure();
    assert!(String::from_utf8_lossy(&failure.get_output().stderr).contains("description"));
    assert!(!config.exists());

    init_config(&project)
        .arg("--no-toml-check")
        .assert()
        .success();
    // Check that the generated file accepts package overrides and loads in another command.
    let contents = fs_err::read_to_string(&config).unwrap();
    fs_err::write(
        config,
        format!("{contents}\n[[package]]\nname = \"set-version-in-package\"\n"),
    )
    .unwrap();
    run_set_version(&project, "0.2.0");
}

#[test]
fn no_ci_requires_config() {
    let failure = release_plz_cmd("target".into())
        .args(["init", "--no-ci"])
        .assert()
        .code(2);
    assert!(String::from_utf8_lossy(&failure.get_output().stderr).contains("--config"));
}
