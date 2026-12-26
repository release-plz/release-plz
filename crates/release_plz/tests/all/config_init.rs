use cargo_metadata::camino::{Utf8Path, Utf8PathBuf};
use release_plz_core::{
    CHANGELOG_FILENAME, copy_to_temp_dir, fs_utils::Utf8TempDir,
    update_request::DEFAULT_MAX_ANALYZE_COMMITS,
};

use crate::helpers::{assert_locked_versions, cmd::release_plz_cmd, test_context::run_set_version};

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
fn creates_config_in_working_directory_without_ci() {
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
        .success()
        .stdout("Created default config file at release-plz.toml\n");

    assert!(!project.join("release-plz.toml").exists());
    assert!(!dir.path().join(".github").exists());
    assert!(!project.join(".github").exists());
    let contents = fs_err::read_to_string(dir.path().join("release-plz.toml")).unwrap();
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
        let existing = dir.path().join(path);
        fs_err::create_dir_all(existing.parent().unwrap()).unwrap();
        let contents = "[workspace]\npr_draft = true\n";
        fs_err::write(&existing, contents).unwrap();

        init_config(dir.path())
            .arg("--manifest-path")
            .arg(project.join("Cargo.toml"))
            .assert()
            .success()
            .stdout(format!("Config file already exists at {path}\n"));

        assert!(!project.join("release-plz.toml").exists());
        assert_eq!(fs_err::read_to_string(existing).unwrap(), contents);
        if path != "release-plz.toml" {
            assert!(!dir.path().join("release-plz.toml").exists());
        }
    }
}

#[test]
#[cfg(unix)]
fn preserves_config_symlinks_and_reports_missing_targets() {
    let (_dir, project) = project("non-standard-license");
    let link = project.join(".release-plz.toml");
    std::os::unix::fs::symlink("shared.toml", &link).unwrap();

    let failure = init_config(&project).assert().failure();
    assert!(String::from_utf8_lossy(&failure.get_output().stderr).contains(".release-plz.toml"));
    assert!(link.is_symlink());
    assert!(!project.join("release-plz.toml").exists());

    fs_err::write(
        project.join("shared.toml"),
        "[workspace]\npr_draft = true\n",
    )
    .unwrap();
    init_config(&project)
        .assert()
        .success()
        .stdout("Config file already exists at .release-plz.toml\n");
    assert!(link.is_symlink());
    assert!(!project.join("release-plz.toml").exists());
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
    assert!(config.is_file());
}

#[test]
fn set_version_uses_generated_config_with_nested_manifest() {
    let (dir, project) = project("set-version-in-package");
    let manifest = "set-version-in-package/Cargo.toml";
    // A config next to the manifest should be ignored by both commands.
    fs_err::write(
        project.join("release-plz.toml"),
        "[workspace]\nchangelog_update = true\n",
    )
    .unwrap();
    init_config(dir.path())
        .args(["--manifest-path", manifest, "--no-toml-check"])
        .assert()
        .success();

    let config = dir.path().join("release-plz.toml");
    let contents = fs_err::read_to_string(&config).unwrap();
    fs_err::write(
        config,
        format!(
            r#"{contents}
[[package]]
name = "set-version-in-package"
changelog_update = false
"#
        ),
    )
    .unwrap();

    let changelog = project.join(CHANGELOG_FILENAME);
    let original = fs_err::read_to_string(&changelog).unwrap();
    run_set_version(dir.path(), &format!("--manifest-path {manifest} 0.2.0"));
    assert_locked_versions(&project, &[("set-version-in-package", "0.2.0")]);
    assert_eq!(fs_err::read_to_string(changelog).unwrap(), original);
}

#[test]
fn no_ci_requires_config() {
    let failure = release_plz_cmd("target".into())
        .args(["init", "--no-ci"])
        .assert()
        .code(2);
    assert!(String::from_utf8_lossy(&failure.get_output().stderr).contains("--config"));
}
