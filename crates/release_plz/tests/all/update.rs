use cargo_metadata::camino::{Utf8Path, Utf8PathBuf};
use git_cmd::Repo;
use release_plz_core::fs_utils::Utf8TempDir;

use crate::helpers::{
    assert_cargo_semver_checks_is_installed, assert_locked_versions,
    cmd::{cargo_cmd, release_plz_cmd},
    locked_metadata,
};

#[test]
fn semver_check_preserves_explicit_default_target_directory() {
    for variable in ["CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR"] {
        let (_temp_dir, repo) = update_with_removed_function(|repo, cmd| {
            cmd.env(variable, repo.directory().join("target"));
        });

        // Even when it matches Cargo's default, an explicit target directory
        // must retain the rustdoc build artifacts for reuse on the next run.
        assert!(
            repo.directory().join("target/doc/one.json").exists(),
            "{variable}"
        );
    }
}

#[test]
fn semver_check_preserves_target_directory_from_cargo_config() {
    let (_temp_dir, repo) = update_with_removed_function(|repo, _| {
        let cargo_dir = repo.directory().join(".cargo");
        fs_err::create_dir(&cargo_dir).unwrap();
        fs_err::write(
            cargo_dir.join("config.toml"),
            "[build]\ntarget-dir = \"custom\"\n",
        )
        .unwrap();
    });

    // Unlike the target directory variables, `build.target-dir` is only visible in
    // the cargo metadata, and it must retain the rustdoc build artifacts all the same.
    assert!(repo.directory().join("custom/doc/one.json").exists());
}

#[test]
fn semver_check_builds_in_a_temporary_target_directory_by_default() {
    // Without a configured target directory, release-plz picks one per package.
    let (temp_dir, _repo) = update_with_removed_function(|_, _| {});

    // Without a temporary target directory, cargo-semver-checks would build the
    // baseline in `registry/target`, the default target directory of its workspace.
    assert!(!temp_dir.path().join("registry/target").exists());
}

/// Runs `release-plz update` with semver checks after a `fix:` commit to `one`,
/// whose published version has a public function missing from the local one.
/// The target directory variables are removed, so `configure` decides the target
/// directory. It runs before the commit, as release-plz rejects uncommitted changes.
fn update_with_removed_function(
    configure: impl FnOnce(&Repo, &mut assert_cmd::Command),
) -> (Utf8TempDir, Repo) {
    assert_cargo_semver_checks_is_installed();
    let (temp_dir, repo) = released_workspace(
        &[("one", "version = \"1.0.0\"\n")],
        "",
        "[workspace]\nsemver_check = true\n",
    );
    fs_err::write(
        temp_dir.path().join("registry/one/src/lib.rs"),
        "pub fn removed() {}\n",
    )
    .unwrap();
    let mut cmd = workspace_update_command(&temp_dir, &repo);
    cmd.env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET_DIR");
    configure(&repo, &mut cmd);
    change_package(&repo, "one", "fix: update library");

    cmd.assert().success();

    // The current and the baseline version have the same name and version, so they
    // write the same rustdoc JSON file in the shared target directory. The `fix`
    // commit bumps the major version only if the removed function is still detected.
    assert_locked_versions(repo.directory(), &[("one", "2.0.0")]);
    (temp_dir, repo)
}

#[test]
fn semver_check_uses_publish_features() {
    assert_cargo_semver_checks_is_installed();
    let removed_functions = [
        "default_feature",
        "listed_feature",
        "unlisted_feature",
        "internal_feature",
        "optional_dependency",
    ];
    for (release_plz_toml, expected_reported) in [
        // Values can hold several features, qualified with the package name. `two?/x`
        // doesn't enable the optional dependency, so `optional_dependency` stays hidden.
        (
            "publish_features = [\"one/listed two?/x\"]\n",
            &["default_feature", "listed_feature"][..],
        ),
        // Unlike `two?/x`, `two/x` enables `two`, so cargo-semver-checks must get the `two`
        // feature, as it can't enable features of dependencies. `one?/listed` enables
        // `listed`, because cargo ignores the `?` after the name of the package itself.
        (
            "publish_features = [\"two/x\", \"one?/listed\"]\n",
            &["default_feature", "listed_feature", "optional_dependency"],
        ),
        // `cargo publish --all-features` also enables the unlisted features, including
        // `_internal`, which cargo-semver-checks doesn't enable by default.
        (
            "publish_features = [\"listed\"]\n[[package]]\nname = \"one\"\npublish_all_features = true\n",
            &removed_functions,
        ),
    ] {
        let (temp_dir, repo) = released_workspace(
            &[
                (
                    "one",
                    "version = \"1.0.0\"\n\
                     [dependencies]\n\
                     two = { path = \"../two\", version = \"1.0.0\", optional = true }\n\
                     [features]\n\
                     default = [\"std\"]\n\
                     std = []\n\
                     listed = []\n\
                     unlisted = []\n\
                     _internal = []\n",
                ),
                ("two", "version = \"1.0.0\"\n[features]\nx = []\n"),
            ],
            "",
            &format!("[workspace]\nsemver_check = true\n{release_plz_toml}"),
        );
        // The published version has a function behind each kind of feature, and the
        // `fix` commit removes all of them.
        fs_err::write(
            temp_dir.path().join("registry/one/src/lib.rs"),
            "#[cfg(feature = \"std\")]\npub fn default_feature() {}\n\
             #[cfg(feature = \"listed\")]\npub fn listed_feature() {}\n\
             #[cfg(feature = \"unlisted\")]\npub fn unlisted_feature() {}\n\
             #[cfg(feature = \"_internal\")]\npub fn internal_feature() {}\n\
             #[cfg(feature = \"two\")]\npub fn optional_dependency() {}\n",
        )
        .unwrap();
        change_package(&repo, "one", "fix: remove functions");

        let output = run_workspace_update(&temp_dir, &repo, None);

        // cargo-semver-checks reports a removed function only if it enabled its feature,
        // like `cargo publish` does with the configured features.
        for function in removed_functions {
            assert_eq!(
                output.contains(&format!("function one::{function},")),
                expected_reported.contains(&function),
                "{function} with config:\n{release_plz_toml}\noutput:\n{output}"
            );
        }
    }
}

#[test]
fn semver_check_checks_each_configured_feature_set() {
    assert_cargo_semver_checks_is_installed();
    let (temp_dir, repo) = released_workspace(
        &[
            (
                "one",
                "version = \"1.0.0\"\n\
                 [features]\n\
                 default = [\"std\"]\n\
                 std = []\n\
                 serde = []\n\
                 extra = []\n",
            ),
            // Unlike `one`, `two` has no default features, and `extra` isn't in the
            // workspace set. cargo-semver-checks' heuristic would enable it, though.
            ("two", "version = \"1.0.0\"\n[features]\nextra = []\n"),
        ],
        "",
        // `two` inherits the workspace set, while `one` overrides it with its own sets.
        "[workspace]\n\
         semver_check = true\n\
         semver_check_features = [[\"default\"]]\n\
         [[package]]\n\
         name = \"one\"\n\
         publish_features = [\"extra\"]\n\
         semver_check_features = [[], [\"default\"], [\"std\", \"serde\"]]\n",
    );
    // The published version of `one` has a function behind each feature set, plus one
    // behind the publish features, and the `fix` commit removes all of them.
    fs_err::write(
        temp_dir.path().join("registry/one/src/lib.rs"),
        "#[cfg(not(feature = \"std\"))]\npub fn no_std_function() {}\n\
         #[cfg(feature = \"default\")]\npub fn default_function() {}\n\
         #[cfg(feature = \"serde\")]\npub fn serde_function() {}\n\
         #[cfg(feature = \"extra\")]\npub fn extra_function() {}\n",
    )
    .unwrap();
    // The published version of `two` has a function behind `extra`, and the `fix` commit
    // removes it.
    fs_err::write(
        temp_dir.path().join("registry/two/src/lib.rs"),
        "#[cfg(feature = \"extra\")]\npub fn extra_function() {}\n",
    )
    .unwrap();
    change_package(&repo, "one", "fix: remove functions");
    change_package(&repo, "two", "fix: remove function");

    let output = run_workspace_update(&temp_dir, &repo, None);

    // Each set of `one` reports the functions it enables, after a line with its features.
    // Three labeled reports prove that `one` checks its own sets instead of the workspace one.
    // No set enables `extra`: the sets replace the publish features.
    let reports: Vec<(&str, Vec<&str>)> = output
        .split("Features: ")
        .skip(1)
        .map(|report| {
            let functions = [
                "no_std_function",
                "default_function",
                "serde_function",
                "extra_function",
            ]
            .into_iter()
            .filter(|function| report.contains(&format!("function one::{function},")))
            .collect();
            (report.lines().next().unwrap(), functions)
        })
        .collect();
    assert_eq!(
        reports,
        [
            ("(none)", vec!["no_std_function"]),
            ("default", vec!["default_function"]),
            ("std, serde", vec!["serde_function"]),
        ],
        "{output}"
    );
    // `two` checks the workspace set, as it lacks the features of `one`'s sets. The set doesn't
    // enable `extra`, so removing `extra_function` is compatible. Without the workspace set,
    // cargo-semver-checks' heuristic would enable `extra` and report the removal.
    // Even without default features, `["default"]` is a valid set.
    assert!(
        output.contains("`two`: 1.0.0 -> 1.0.1 (✓ API compatible changes)"),
        "{output}"
    );
}

#[test]
fn update_workspace_without_publishable_packages() {
    let (temp_dir, repo) = released_workspace(
        &[("one", "version = \"1.0.0\"\npublish = false\n")],
        "",
        "[workspace]\nsemver_check = false\n",
    );
    change_package(&repo, "one", "feat: update private package");
    let original_commit = repo.current_commit_hash().unwrap();

    run_workspace_update(&temp_dir, &repo, None);

    repo.is_clean().unwrap();
    assert_eq!(repo.current_commit_hash().unwrap(), original_commit);
    assert!(!repo.directory().join("one/CHANGELOG.md").exists());
}

#[test]
fn update_bumps_version_whose_build_metadata_changed_since_release() {
    let (temp_dir, repo) = released_workspace(
        &[("one", "version.workspace = true\n")],
        "\n[workspace.package]\nversion = \"0.2.0+sdk-1.4.363\"\n",
        "[workspace]\nsemver_check = false\n",
    );
    // Only the build metadata changes, so `0.2.0` is still the published version.
    set_workspace_version(&repo, "0.2.0+sdk-1.4.363", "0.2.0+sdk-1.4.370");
    change_package(&repo, "one", "fix: update one");

    let summary = run_workspace_update(&temp_dir, &repo, None);

    assert_locked_versions(repo.directory(), &[("one", "0.2.1+sdk-1.4.370")]);
    assert!(
        summary.contains("`one`: 0.2.0+sdk-1.4.363 -> 0.2.1+sdk-1.4.370"),
        "{summary}"
    );
    let changelog = fs_err::read_to_string(repo.directory().join("one/CHANGELOG.md")).unwrap();
    assert!(
        changelog.contains("/compare/v0.2.0+sdk-1.4.363...v0.2.1+sdk-1.4.370"),
        "{changelog}"
    );
}

#[test]
fn update_ignores_inherited_dev_dependency_requirement_changes() {
    for (kind, released) in [
        ("dev-dependencies", false),
        ("dependencies", true),
        ("build-dependencies", true),
    ] {
        let package = format!("version = \"1.0.0\"\n[{kind}]\nanyhow.workspace = true\n");
        // Patch the registry dependency `anyhow` with a local stub, so cargo resolves it offline.
        let (temp_dir, repo) = released_workspace(
            &[
                ("one", &package),
                ("anyhow", "version = \"1.0.5\"\npublish = false\n"),
            ],
            "[workspace.dependencies]\nanyhow = \"1.0.0\"\n\
             [patch.crates-io]\nanyhow = { path = \"anyhow\" }\n",
            "[workspace]\nsemver_check = false\n",
        );
        // Only the workspace manifest changes: the package has no commits of its own.
        let manifest_path = repo.directory().join("Cargo.toml");
        let manifest = fs_err::read_to_string(&manifest_path).unwrap();
        fs_err::write(
            manifest_path,
            manifest.replace("anyhow = \"1.0.0\"", "anyhow = \"1.0.1\""),
        )
        .unwrap();
        repo.add_all_and_commit("chore: update workspace dependency")
            .unwrap();

        run_workspace_update(&temp_dir, &repo, None);

        if released {
            assert_locked_versions(repo.directory(), &[("one", "1.0.1")]);
            let changelog =
                fs_err::read_to_string(repo.directory().join("one/CHANGELOG.md")).unwrap();
            assert!(
                changelog.contains("update Cargo.toml dependencies"),
                "{changelog}"
            );
        } else {
            // No version bump and no changelog: release-plz didn't touch the repository.
            repo.is_clean().unwrap();
        }
    }
}

#[test]
fn update_changelog_includes_distinct_author_and_committer() {
    for (body, expected) in [
        (
            "{{ commit.author.name }} <{{ commit.author.email }}> committed by {{ commit.committer.name }} <{{ commit.committer.email }}>",
            "Author Person <author@example.com> committed by Committer Person <committer@example.com>",
        ),
        ("{{ commit.author.email }}", "author@example.com"),
    ] {
        let config = format!(
            r#"
[workspace]
semver_check = false
[changelog]
body = """
{{% for commit in commits %}}
{body}
{{% endfor %}}
"""
"#
        );
        let (temp_dir, repo) = released_workspace(&[("one", "version = \"1.0.0\"\n")], "", &config);
        fs_err::write(repo.directory().join("one/src/lib.rs"), "// Updated\n").unwrap();
        repo.git(&["add", "."]).unwrap();
        repo.git(&[
            "-c",
            "user.name=Committer Person",
            "-c",
            "user.email=committer@example.com",
            "commit",
            "--author=Author Person <author@example.com>",
            "-m",
            "fix: update package",
        ])
        .unwrap();

        run_workspace_update(&temp_dir, &repo, None);

        let changelog = fs_err::read_to_string(repo.directory().join("one/CHANGELOG.md")).unwrap();
        assert!(changelog.contains(expected), "{changelog}");
    }
}

#[test]
fn changelog_include_uses_only_the_requested_packages_original_commits() {
    let config = r#"
[workspace]
semver_check = false
[[package]]
name = "one"
changelog_include = ["two", "two"]
[[package]]
name = "two"
changelog_include = ["three"]
"#;
    let (temp_dir, repo) = released_workspace(
        &[
            ("one", "version = \"1.0.0\"\n"),
            ("two", "version = \"1.0.0\"\n"),
            ("three", "version = \"1.0.0\"\n"),
        ],
        "",
        config,
    );
    for name in ["one", "two", "three"] {
        change_package(&repo, name, &format!("fix: update {name}"));
    }

    run_workspace_update(&temp_dir, &repo, None);

    for (name, included) in [
        ("one", vec!["one", "two"]),
        ("two", vec!["two", "three"]),
        ("three", vec!["three"]),
    ] {
        let changelog =
            fs_err::read_to_string(repo.directory().join(name).join("CHANGELOG.md")).unwrap();
        for source in ["one", "two", "three"] {
            assert_eq!(
                changelog.matches(&format!("update {source}")).count(),
                usize::from(included.contains(&source)),
                "{name}: {changelog}",
            );
        }
    }
}

#[test]
fn changelog_include_commits_bump_the_version_at_most_by_a_patch() {
    let config = r#"
[workspace]
semver_check = false
[[package]]
name = "without_commits"
changelog_include = ["core"]
[[package]]
name = "with_feature"
changelog_include = ["core"]
"#;
    let (temp_dir, repo) = released_workspace(
        &[
            ("without_commits", "version = \"1.0.0\"\n"),
            ("with_feature", "version = \"1.0.0\"\n"),
            ("core", "version = \"1.0.0\"\n"),
        ],
        "",
        config,
    );
    change_package(&repo, "core", "feat!: break core");
    change_package(&repo, "with_feature", "feat: update with_feature");

    run_workspace_update(&temp_dir, &repo, None);

    // The breaking change of `core` doesn't break the packages that include its commits.
    assert_locked_versions(
        repo.directory(),
        &[
            // Only the included commits release it, as if `core` was a dependency.
            ("without_commits", "1.0.1"),
            // Its own `feat` commit requires a bigger increment than the included commits.
            ("with_feature", "1.1.0"),
            ("core", "2.0.0"),
        ],
    );
    // The changelog lists the breaking change, even if it only bumps the patch.
    let changelog =
        fs_err::read_to_string(repo.directory().join("without_commits/CHANGELOG.md")).unwrap();
    assert!(changelog.contains("break core"), "{changelog}");
}

#[test]
fn changelog_include_includes_commits_on_initial_git_only_release() {
    let config = r#"
[workspace]
git_only = true
semver_check = false
changelog_update = false
[[package]]
name = "app"
changelog_update = true
changelog_include = ["member"]
"#;
    let (temp_dir, repo) = init_workspace(
        &[
            ("app", "version = \"0.1.0\"\n"),
            ("member", "version = \"0.1.0\"\n"),
        ],
        "",
        config,
    );
    repo.tag_lightweight("app-v0.1.0-beta.1").unwrap();
    change_package(&repo, "app", "feat: update app");
    change_package(&repo, "member", "feat!: update member");

    release_plz_cmd(&temp_dir.path().join("target"))
        .current_dir(repo.directory())
        .arg("update")
        .env("CARGO_NET_OFFLINE", "true")
        .assert()
        .success();

    assert_locked_versions(repo.directory(), &[("app", "0.1.0"), ("member", "0.1.0")]);
    assert!(!repo.directory().join("member/CHANGELOG.md").exists());
    let changelog = fs_err::read_to_string(repo.directory().join("app/CHANGELOG.md")).unwrap();
    assert!(changelog.contains("## [0.1.0]"), "{changelog}");
    assert!(changelog.contains("update app"), "{changelog}");
    assert!(changelog.contains("update member"), "{changelog}");
    assert_eq!(changelog.matches("add README").count(), 1, "{changelog}");
}

#[test]
fn changelog_include_includes_commits_for_unreleased_registry_package() {
    let config = r#"
[workspace]
semver_check = false
[[package]]
name = "app"
changelog_include = ["core"]
"#;
    let (temp_dir, repo) = init_workspace(
        &[
            ("app", "version = \"0.1.0\"\n"),
            ("core", "version = \"1.0.0\"\n"),
        ],
        "",
        config,
    );
    repo.tag_lightweight("core-v1.0.0").unwrap();
    fs_err::write(
        temp_dir.path().join("registry/Cargo.toml"),
        "[workspace]\nmembers = [\"core\"]\nresolver = \"3\"\n",
    )
    .unwrap();
    fs_err::remove_dir_all(temp_dir.path().join("registry/app")).unwrap();
    generate_lockfile(&temp_dir.path().join("registry"));
    change_package(&repo, "app", "feat: update app");
    change_package(&repo, "core", "feat!: break core");

    run_workspace_update(&temp_dir, &repo, None);

    assert_locked_versions(repo.directory(), &[("app", "0.1.0"), ("core", "2.0.0")]);
    let changelog = fs_err::read_to_string(repo.directory().join("app/CHANGELOG.md")).unwrap();
    assert!(changelog.contains("## [0.1.0]"), "{changelog}");
    assert!(changelog.contains("update app"), "{changelog}");
    assert!(changelog.contains("break core"), "{changelog}");
    assert_eq!(changelog.matches("add README").count(), 1, "{changelog}");
}

#[tokio::test]
async fn release_pr_omits_notes_when_all_commits_are_skipped() {
    let previous = "# Changelog\n\n## [Unreleased]\n\n## [1.0.0]\n\n- Previous release\n";
    let (body, release, changelog) =
        dependency_update_pr(previous, "chore(deps): bump support", None).await;

    assert_eq!(changelog, previous);
    assert!(!body.contains("<details>"), "{body}");
    assert_eq!(release.title, None);
    assert_eq!(release.changelog, None);
}

#[tokio::test]
async fn release_pr_keeps_existing_notes_for_the_new_version() {
    let prepared = "# Changelog\n\n## [Unreleased]\n\n## [1.0.1]\n\n- Handwritten notes\n";
    let (body, release, changelog) =
        dependency_update_pr(prepared, "fix: bump support", None).await;

    assert_eq!(changelog, prepared);
    assert!(body.contains("- Handwritten notes"), "{body}");
    assert_eq!(release.title.as_deref(), Some("[1.0.1]"));
    assert_eq!(release.changelog.as_deref(), Some("- Handwritten notes"));
}

#[tokio::test]
async fn release_pr_keeps_the_full_matching_section_in_a_shared_changelog() {
    let previous = "# Changelog\n\n## [Unreleased]\n\n- Manual note\n\n## [1.0.0]\n\n- Old notes\n";
    let template = "## [{{ version }}]\n\n- See [guide]\n\n";
    let (body, _, changelog) =
        dependency_update_pr(previous, "fix: bump support", Some(template)).await;

    for note in [
        "- See [guide]",
        "[guide]: https://example.com/guide",
        "- Manual note",
    ] {
        assert!(changelog.contains(note), "{changelog}");
        assert!(body.contains(note), "{body}");
    }
    assert!(!body.contains("- Old notes"), "{body}");
}

#[tokio::test]
async fn release_pr_uses_the_new_entry_in_a_shared_changelog() {
    let previous = "# Changelog\n\n## [Unreleased]\n\n## [1.0.1]\n\n- Release support\n";
    for template in [
        "## `{{ package }}` - [{{ version }}]\n\n- New notes",
        "## [{{ version }}]\n\n- New notes",
    ] {
        let (body, _, changelog) =
            dependency_update_pr(previous, "fix: bump support", Some(template)).await;
        assert!(changelog.contains("- Release support"), "{changelog}");
        assert!(body.contains("- New notes"), "{body}");
        assert!(!body.contains("- Release support"), "{body}");
    }
}

async fn dependency_update_pr(
    previous: &str,
    commit: &str,
    shared_template: Option<&str>,
) -> (String, release_plz_core::ReleaseInfo, String) {
    let (_temp_dir, repo) = init_workspace(
        &[
            ("support", "version = \"1.0.1\"\n"),
            (
                "consumer",
                "version = \"1.0.0\"\n[dependencies]\nsupport = { path = \"../support\", version = \"1.0\" }\n",
            ),
        ],
        "",
        "",
    );
    let shared_path = shared_template.map(|_| "CHANGELOG.md");
    let changelog = repo
        .directory()
        .join(shared_path.unwrap_or("consumer/CHANGELOG.md"));
    fs_err::write(&changelog, previous).unwrap();
    repo.add_all_and_commit("chore: release").unwrap();
    repo.tag_lightweight("consumer-v1.0.0").unwrap();
    repo.tag_lightweight("support-v1.0.1").unwrap();

    let manifest = repo.directory().join("consumer/Cargo.toml");
    let contents = fs_err::read_to_string(&manifest).unwrap();
    fs_err::write(manifest, contents.replace("\"1.0\"", "\"1.0.1\"")).unwrap();
    repo.add_all_and_commit(commit).unwrap();

    let mut config: git_cliff_core::config::Config = r"
        [changelog]
        render_always = false
        [git]
        commit_parsers = [
            { message = '^chore\(deps\)', skip = true },
            { message = '^fix', group = 'Fixed' },
        ]
    "
    .parse()
    .unwrap();
    if let Some(template) = shared_template {
        config.changelog.body = template.to_string();
        config.changelog.footer = Some("\n\n[guide]: https://example.com/guide\n".to_string());
    }
    let metadata = locked_metadata(repo.directory());
    let request = release_plz_core::update_request::UpdateRequest::new(metadata)
        .unwrap()
        .with_default_package_config(release_plz_core::UpdateConfig {
            git_only: Some(true),
            semver_check: false,
            changelog_path: shared_path.map(Into::into),
            ..Default::default()
        })
        .with_changelog_req(release_plz_core::ChangelogRequest {
            changelog_config: Some(config),
            ..Default::default()
        });

    let (updates, _) = release_plz_core::update(&request).await.unwrap();
    let body = release_plz_core::Pr::new("main", &updates, true, "release-", None, None)
        .unwrap()
        .body;

    assert!(body.contains("`consumer`: 1.0.0 -> 1.0.1"), "{body}");
    (
        body,
        updates.releases().remove(0),
        fs_err::read_to_string(changelog).unwrap(),
    )
}

#[tokio::test]
async fn update_relocated_workspace_preserves_original_manifests() {
    let (temp_dir, repo) = released_workspace(
        &[
            ("support", "version = \"1.0.0\"\n"),
            (
                "consumer",
                "version = \"1.0.0\"\n[dependencies]\nsupport = { path = \"../support\", version = \"=1.0.0\" }\n",
            ),
        ],
        "",
        "[workspace]\nsemver_check = false\n",
    );
    change_package(&repo, "support", "feat: update support");
    let metadata = locked_metadata(repo.directory());
    let copied = release_plz_core::copy_to_temp_dir(repo.directory()).unwrap();
    let copied_project = copied.path().join("project");
    let request = release_plz_core::update_request::UpdateRequest::new(metadata)
        .unwrap()
        .set_local_manifest(copied_project.join("Cargo.toml"))
        .unwrap()
        .with_registry_manifest_path(&temp_dir.path().join("registry/Cargo.toml"))
        .unwrap()
        .with_default_package_config(
            release_plz_core::UpdateConfig::default().with_semver_check(false),
        );

    release_plz_core::update(&request).await.unwrap();

    // release-pr retains the original metadata while updating the copied checkout.
    assert_locked_versions(
        &copied_project,
        &[("support", "1.1.0"), ("consumer", "1.0.1")],
    );
    repo.is_clean().unwrap();
    assert_locked_versions(
        repo.directory(),
        &[("support", "1.0.0"), ("consumer", "1.0.0")],
    );
}

const REPLACEMENTS_CONFIG: &str = r#"
[workspace]
semver_check = false

[[package]]
name = "one"

[[package.replacements]]
file = "web/package.json"
search = '"version": "[^"]+"'
replace = '"version": "{{ version }}"'
exactly = 1

[[package.replacements]]
file = "web/package-lock.json"
search = '("name": "web",\s+"version": )"[^"]+"'
replace = '${1}"{{ version }}"'
exactly = 2
"#;

const PACKAGE_JSON: &str = "{\n  \"name\": \"web\",\n  \"version\": \"1.0.0\"\n}\n";
const PACKAGE_LOCK_JSON: &str = r#"{
  "name": "web",
  "version": "1.0.0",
  "packages": {
    "": {
      "name": "web",
      "version": "1.0.0"
    },
    "node_modules/other": {
      "version": "3.2.1"
    }
  }
}
"#;

/// A released workspace with a `web` directory next to its packages.
fn workspace_with_web_files() -> (Utf8TempDir, Repo) {
    let (temp_dir, repo) =
        released_workspace(&[("one", "version = \"1.0.0\"\n")], "", REPLACEMENTS_CONFIG);
    let web = repo.directory().join("web");
    fs_err::create_dir(&web).unwrap();
    fs_err::write(web.join("package.json"), PACKAGE_JSON).unwrap();
    fs_err::write(web.join("package-lock.json"), PACKAGE_LOCK_JSON).unwrap();
    repo.add_all_and_commit("chore: add web files").unwrap();
    (temp_dir, repo)
}

/// A `[[package.replacements]]` table with `exactly = 1`.
fn replacement_toml(file: &str, search: &str, replace: &str) -> String {
    format!(
        "[[package.replacements]]\nfile = {file:?}\nsearch = {search:?}\nreplace = {replace:?}\nexactly = 1\n"
    )
}

/// A configuration with the `[[package]]` section `name` and the `replacements` of it.
fn package_config(name: &str, replacements: &str) -> String {
    format!("[[package]]\nname = {name:?}\n{replacements}")
}

const WORKSPACE_CONFIG: &str = "[workspace]\nsemver_check = false\n";

/// The text printed to stderr by a failed command.
fn stderr_of_failure(cmd: &mut assert_cmd::Command) -> String {
    let assert = cmd.assert().failure();
    String::from_utf8(assert.get_output().stderr.clone()).unwrap()
}

#[test]
fn update_applies_replacements_of_the_updated_package() {
    let (temp_dir, repo) = workspace_with_web_files();
    change_package(&repo, "one", "feat: update one");

    run_workspace_update(&temp_dir, &repo, None);

    assert_locked_versions(repo.directory(), &[("one", "1.1.0")]);
    let web = repo.directory().join("web");
    assert_eq!(
        fs_err::read_to_string(web.join("package.json")).unwrap(),
        PACKAGE_JSON.replace("1.0.0", "1.1.0")
    );
    assert_eq!(
        fs_err::read_to_string(web.join("package-lock.json")).unwrap(),
        PACKAGE_LOCK_JSON.replace("1.0.0", "1.1.0")
    );
}

#[test]
fn update_does_not_edit_anything_if_a_replacement_has_the_wrong_number_of_matches() {
    let (temp_dir, repo) = workspace_with_web_files();
    let lock = repo.directory().join("web/package-lock.json");
    fs_err::write(&lock, PACKAGE_JSON).unwrap();
    repo.add_all_and_commit("chore: edit lock file").unwrap();
    change_package(&repo, "one", "feat: update one");

    let stderr = stderr_of_failure(&mut workspace_update_command(&temp_dir, &repo));

    assert!(stderr.contains("package `one`"), "{stderr}");
    assert!(stderr.contains("web/package-lock.json"), "{stderr}");
    assert!(stderr.contains("matched 1 time(s)"), "{stderr}");
    assert!(stderr.contains("exactly 2"), "{stderr}");
    // The replacements run before release-plz edits any file.
    repo.is_clean().unwrap();
    assert!(!repo.directory().join("one/CHANGELOG.md").exists());
}

#[test]
fn update_does_not_edit_anything_if_the_file_of_a_replacement_is_missing() {
    let (temp_dir, repo) = workspace_with_web_files();
    fs_err::remove_file(repo.directory().join("web/package.json")).unwrap();
    repo.add_all_and_commit("chore: remove package.json")
        .unwrap();
    change_package(&repo, "one", "feat: update one");

    let stderr = stderr_of_failure(&mut workspace_update_command(&temp_dir, &repo));

    assert!(
        stderr.contains("can't find file `web/package.json`"),
        "{stderr}"
    );
    repo.is_clean().unwrap();
}

/// Check that release-plz refuses the replacement of `file` in `released_workspace`,
/// whose repository contains `outside.txt` next to the `project` directory.
fn assert_replacement_outside_repository_is_refused(file: &str, prepare: impl FnOnce(&Repo)) {
    let config = format!(
        "{WORKSPACE_CONFIG}{}",
        package_config("one", &replacement_toml(file, "1.0.0", "{{ version }}"))
    );
    let (temp_dir, repo) = released_workspace(&[("one", "version = \"1.0.0\"\n")], "", &config);
    // `project` is the root of the repository.
    let outside = temp_dir.path().join("outside.txt");
    fs_err::write(&outside, "1.0.0\n").unwrap();
    prepare(&repo);
    change_package(&repo, "one", "feat: update one");

    let stderr = stderr_of_failure(&mut workspace_update_command(&temp_dir, &repo));

    assert!(stderr.contains("outside of the git repository"), "{stderr}");
    assert_eq!(fs_err::read_to_string(outside).unwrap(), "1.0.0\n");
    repo.is_clean().unwrap();
}

#[test]
fn update_refuses_a_replacement_in_a_file_outside_the_repository() {
    assert_replacement_outside_repository_is_refused("../outside.txt", |_| {});
}

#[cfg(unix)]
#[test]
fn update_refuses_a_replacement_in_a_symbolic_link_to_a_file_outside_the_repository() {
    assert_replacement_outside_repository_is_refused("link.txt", |repo| {
        std::os::unix::fs::symlink("../outside.txt", repo.directory().join("link.txt")).unwrap();
        repo.add_all_and_commit("chore: add link").unwrap();
    });
}

#[test]
fn update_renders_the_released_version_as_previous_version_after_a_manual_bump() {
    let config = format!(
        "{WORKSPACE_CONFIG}{}",
        package_config(
            "one",
            &replacement_toml(
                "web/notes.txt",
                "^release: .*$",
                "release: {{ package }} {{ previous_version }} -> {{ version }}",
            ),
        )
    );
    let (temp_dir, repo) = released_workspace(&[("one", "version = \"1.0.0\"\n")], "", &config);
    let web = repo.directory().join("web");
    fs_err::create_dir(&web).unwrap();
    fs_err::write(web.join("notes.txt"), "first\nrelease: none\nlast\n").unwrap();
    // The version in the manifest is bumped before release-plz runs.
    // The published version is still 1.0.0.
    let manifest_path = repo.directory().join("one/Cargo.toml");
    let manifest = fs_err::read_to_string(&manifest_path).unwrap();
    fs_err::write(manifest_path, manifest.replace("1.0.0", "1.1.0")).unwrap();
    generate_lockfile(repo.directory());
    repo.add_all_and_commit("chore: bump one").unwrap();
    change_package(&repo, "one", "feat: update one");

    run_workspace_update(&temp_dir, &repo, None);

    assert_locked_versions(repo.directory(), &[("one", "1.1.0")]);
    assert_eq!(
        fs_err::read_to_string(web.join("notes.txt")).unwrap(),
        "first\nrelease: one 1.0.0 -> 1.1.0\nlast\n"
    );
}

#[test]
fn update_replaces_the_version_and_the_date_of_a_citation_file() {
    let config = format!(
        "{WORKSPACE_CONFIG}{}",
        package_config(
            "one",
            &[
                replacement_toml("CITATION.cff", "^version: .*$", "version: {{ version }}"),
                replacement_toml(
                    "CITATION.cff",
                    "^date-released: .*$",
                    "date-released: {{ date }}",
                ),
            ]
            .concat(),
        )
    );
    let (temp_dir, repo) = released_workspace(&[("one", "version = \"1.0.0\"\n")], "", &config);
    let citation = repo.directory().join("CITATION.cff");
    fs_err::write(
        &citation,
        "cff-version: 1.2.0\nversion: 1.0.0\ndate-released: 2015-05-15\n",
    )
    .unwrap();
    repo.add_all_and_commit("chore: add citation file").unwrap();
    change_package(&repo, "one", "feat: update one");

    // The second run is after the merge of the release PR and before the publication.
    // It keeps the date, like the changelog.
    for date in ["2026-01-02", "2026-01-03"] {
        workspace_update_command(&temp_dir, &repo)
            .args(["--release-date", date])
            .assert()
            .success();
        assert_eq!(
            fs_err::read_to_string(&citation).unwrap(),
            "cff-version: 1.2.0\nversion: 1.1.0\ndate-released: 2026-01-02\n"
        );
        if date == "2026-01-02" {
            repo.add_all_and_commit("chore: release").unwrap();
        }
    }
    repo.is_clean().unwrap();
}

#[test]
fn update_applies_replacements_of_different_packages_to_the_same_file() {
    let config = format!(
        "{WORKSPACE_CONFIG}{}{}",
        package_config(
            "one",
            &replacement_toml("versions.txt", "^one = .*$", "one = {{ version }}")
        ),
        package_config(
            "two",
            &replacement_toml("versions.txt", "^two = .*$", "two = {{ version }}")
        ),
    );
    let (temp_dir, repo) = released_workspace(
        &[
            ("one", "version = \"1.0.0\"\n"),
            ("two", "version = \"1.0.0\"\n"),
        ],
        "",
        &config,
    );
    fs_err::write(
        repo.directory().join("versions.txt"),
        "one = 1.0.0\ntwo = 1.0.0\n",
    )
    .unwrap();
    repo.add_all_and_commit("chore: add versions").unwrap();
    change_package(&repo, "one", "fix: update one");
    change_package(&repo, "two", "feat: update two");

    run_workspace_update(&temp_dir, &repo, None);

    assert_eq!(
        fs_err::read_to_string(repo.directory().join("versions.txt")).unwrap(),
        "one = 1.0.1\ntwo = 1.1.0\n"
    );
}

#[test]
fn update_applies_replacements_of_a_package_that_inherits_the_workspace_version() {
    let text = "{{ package }} {{ previous_version }} -> {{ version }}";
    let config = format!(
        "{WORKSPACE_CONFIG}{}{}release = false\n{}",
        package_config("one", &replacement_toml("one.txt", "^old$", text)),
        "[[package]]\nname = \"two\"\n",
        replacement_toml("two.txt", "^old$", text),
    );
    let (temp_dir, repo) = released_workspace(
        &[
            ("one", "version.workspace = true\n"),
            ("two", "version.workspace = true\n"),
        ],
        "\n[workspace.package]\nversion = \"1.0.0\"\n",
        &config,
    );
    for file in ["one.txt", "two.txt"] {
        fs_err::write(repo.directory().join(file), "old\n").unwrap();
    }
    repo.add_all_and_commit("chore: add text files").unwrap();
    change_package(&repo, "one", "fix: update one");

    run_workspace_update(&temp_dir, &repo, None);

    assert_locked_versions(repo.directory(), &[("one", "1.0.1"), ("two", "1.0.1")]);
    assert_eq!(
        fs_err::read_to_string(repo.directory().join("one.txt")).unwrap(),
        "one 1.0.0 -> 1.0.1\n"
    );
    // Release-plz doesn't release `two`, even if it inherits the new workspace version.
    assert_eq!(
        fs_err::read_to_string(repo.directory().join("two.txt")).unwrap(),
        "old\n"
    );
}

/// A repository with the Cargo workspace in the `rust` directory and a `web` directory
/// next to it. Return the directory of the workspace.
fn nested_workspace_with_web_files() -> (Utf8TempDir, Repo, Utf8PathBuf) {
    let config = format!(
        "{WORKSPACE_CONFIG}{}",
        package_config(
            "one",
            &replacement_toml("../web/package.json", "1.0.0", "{{ version }}")
        )
    );
    let (temp_dir, repo) =
        released_workspace_in("rust", &[("one", "version = \"1.0.0\"\n")], "", &config);
    let web = repo.directory().join("web");
    fs_err::create_dir(&web).unwrap();
    fs_err::write(web.join("package.json"), PACKAGE_JSON).unwrap();
    repo.add_all_and_commit("chore: add web files").unwrap();
    let workspace_dir = repo.directory().join("rust");
    fs_err::write(
        workspace_dir.join("one/src/lib.rs"),
        "// feat: update one\n",
    )
    .unwrap();
    repo.add_all_and_commit("feat: update one").unwrap();
    (temp_dir, repo, workspace_dir)
}

#[tokio::test]
async fn update_relocated_workspace_applies_replacements_to_the_copy_only() {
    let (temp_dir, repo, workspace_dir) = nested_workspace_with_web_files();
    // The version is already bumped and the request has no changelog configuration.
    // The changelog doesn't contain the version yet, so `date` is replaced.
    let manifest_path = workspace_dir.join("one/Cargo.toml");
    let manifest = fs_err::read_to_string(&manifest_path).unwrap();
    fs_err::write(manifest_path, manifest.replace("1.0.0", "1.1.0")).unwrap();
    generate_lockfile(&workspace_dir);
    repo.add_all_and_commit("chore: bump one").unwrap();
    let metadata = locked_metadata(&workspace_dir);
    let copied = release_plz_core::copy_to_temp_dir(repo.directory()).unwrap();
    let copied_project = copied.path().join("project");
    let update_config = release_plz_core::UpdateConfig::default().with_semver_check(false);
    let replacement = release_plz_core::Replacement {
        file: "../web/package.json".into(),
        search: "1.0.0".to_string(),
        replace: "{{ version }} {{ date }}".to_string(),
        min: 1,
        max: Some(1),
    };
    let request = release_plz_core::update_request::UpdateRequest::new(metadata)
        .unwrap()
        .set_local_manifest(copied_project.join("rust/Cargo.toml"))
        .unwrap()
        .with_registry_manifest_path(&temp_dir.path().join("registry/Cargo.toml"))
        .unwrap()
        .with_changelog_req(release_plz_core::ChangelogRequest {
            release_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 2),
            changelog_config: None,
        })
        .with_default_package_config(update_config.clone())
        .with_package_config(
            "one",
            release_plz_core::PackageUpdateConfig {
                generic: update_config,
                replacements: vec![replacement],
                ..Default::default()
            },
        );

    release_plz_core::update(&request).await.unwrap();

    assert_eq!(
        fs_err::read_to_string(copied_project.join("web/package.json")).unwrap(),
        PACKAGE_JSON.replace("1.0.0", "1.1.0 2026-01-02")
    );
    repo.is_clean().unwrap();
}

#[test]
fn update_reuses_package_files_after_source_content_changes() {
    // The three historical snapshots differ only in Rust source contents. Cargo
    // is invoked once for the local history and once for the released source tree.
    assert_package_file_listings_with_change("source contents", |_| {}, 2, 2);
}

#[test]
fn update_lists_package_files_again_after_changes_beyond_source_contents() {
    // Only some cases change Cargo's file list. The others, such as the
    // lockfile, the build configuration or the workspace license, show that
    // any tree change beyond the contents of Rust sources makes Cargo list the
    // files again.
    for (path, contents) in [
        (
            "one/Cargo.toml",
            "[package]\nname = \"one\"\nversion = \"1.0.0\"\nedition = \"2024\"\ninclude = [\"src/**\"]\n",
        ),
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"one\"]\nresolver = \"3\"\n[workspace.package]\nlicense = \"MIT\"\n",
        ),
        ("one/.gitignore", "ignored\n"),
        (".cargo/config.toml", "[build]\njobs = 1\n"),
        ("one/src/extra.rs", "// Another module\n"),
        (
            "one/nested/Cargo.toml",
            "[package]\nname = \"nested\"\nversion = \"0.1.0\"\n[workspace]\n",
        ),
        (
            "Cargo.lock",
            "# Changed lockfile\nversion = 4\n[[package]]\nname = \"one\"\nversion = \"1.0.0\"\n",
        ),
    ] {
        // HEAD and its parent must each ask Cargo. The parent and initial
        // release differ only in Rust contents and share the second list.
        assert_package_file_listings_with_change(
            path,
            |repo| {
                let changed = repo.directory().join(path);
                fs_err::create_dir_all(changed.parent().unwrap()).unwrap();
                fs_err::write(changed, contents).unwrap();
            },
            3,
            1,
        );
    }
}

#[cfg(unix)]
#[test]
fn update_lists_package_files_again_after_mode_changes() {
    // Executable scripts can be Cargo or rustc wrappers. As for other changes
    // beyond source contents, HEAD and its parent must each ask Cargo.
    assert_package_file_listings_with_change(
        "executable source",
        |repo| crate::helpers::make_executable(&repo.directory().join("one/src/lib.rs")),
        3,
        1,
    );
}

#[test]
fn update_lists_package_files_again_after_changes_in_skipped_commits() {
    // Both fixes change only Rust sources, but the path-limited walk skips the
    // build configuration commit between them, so the first fix differs from
    // HEAD, the previous checkout, beyond source contents. HEAD and the first
    // fix each ask Cargo, and the release snapshot reuses the second list.
    assert_package_file_listings_with_change(
        "skipped commits",
        |repo| {
            let config = repo.directory().join(".cargo/config.toml");
            fs_err::create_dir_all(config.parent().unwrap()).unwrap();
            fs_err::write(config, "[build]\njobs = 1\n").unwrap();
            repo.add_all_and_commit("chore: build config").unwrap();
        },
        3,
        1,
    );
}

#[test]
fn update_lists_package_files_again_after_changes_beyond_the_first_batch() {
    // The walk has more snapshots than the first `diff-tree` batch compares,
    // and a commit in a later batch adds a Rust source. HEAD and the parent of
    // that commit each ask Cargo, and every other snapshot reuses a list.
    assert_package_file_listings_with_change(
        "later batch",
        |repo| {
            for i in 0..20 {
                if i == 10 {
                    fs_err::write(repo.directory().join("one/src/extra.rs"), "").unwrap();
                }
                change_package(repo, "one", &format!("fix: change {i}"));
            }
        },
        3,
        21,
    );
}

#[cfg(unix)]
#[test]
fn update_lists_package_files_when_checkout_hooks_change_files() {
    for (event, configured) in [
        ("post-checkout", false),
        ("post-index-change", false),
        ("reference-transaction", false),
        ("post-checkout", true),
    ] {
        let case = format!("{event}, configured={configured}");
        let (temp_dir, repo) = single_package_workspace();
        change_package(&repo, "one", "fix: first change");
        change_package(&repo, "one", "fix: second change");
        // Some checkout hooks also run when committing, so install the hook
        // after the setup commits.
        if configured {
            // Git 2.54 and later also run hooks defined in the configuration.
            // Older Git ignores them, but they still disable reuse.
            let script = ".git/generate-package-file";
            install_checkout_hook(&repo.directory().join(script));
            repo.git(&["config", "hook.generate.event", event]).unwrap();
            repo.git(&["config", "hook.generate.command", script])
                .unwrap();
        } else {
            install_checkout_hook(&repo.directory().join(".git/hooks").join(event));
        }

        // The hook removes the generated file at the released snapshot. A list
        // reused from its successor would hide the equal released snapshot and
        // bring the initial commit into the changelog.
        assert_package_file_listings(&temp_dir, &repo, &case, 4, 0);
    }
}

#[cfg(unix)]
#[test]
fn update_lists_package_files_when_older_snapshots_track_a_checkout_hook() {
    let (temp_dir, repo) = single_package_workspace();
    repo.git(&["config", "core.hooksPath", ".hooks"]).unwrap();
    let hook = repo.directory().join(".hooks/post-checkout");
    install_checkout_hook(&hook);
    repo.git(&["add", "."]).unwrap();
    repo.git(&["commit", "--amend", "--no-edit"]).unwrap();
    change_package(&repo, "one", "fix: first change");
    // The hook is absent at HEAD but runs at older snapshots. Checking for it
    // only when the walk starts would still reuse a stale list.
    fs_err::remove_file(&hook).unwrap();
    change_package(&repo, "one", "fix: second change");
    // Neither HEAD nor the second change has the hook, so the second change
    // reuses HEAD's list. The hook's removal makes the first change ask Cargo,
    // and the release snapshot must check for the hook again rather than keep
    // the answer for the newer checkouts.
    change_package(&repo, "one", "fix: third change");

    assert_package_file_listings(&temp_dir, &repo, "tracked hook", 4, 1);
}

/// Install at `hook` an executable script that removes the untracked file
/// `one/generated.txt` when `one/src/lib.rs` still has the contents written by
/// [`init_workspace`], and creates it otherwise.
#[cfg(unix)]
fn install_checkout_hook(hook: &Utf8Path) {
    fs_err::create_dir_all(hook.parent().unwrap()).unwrap();
    fs_err::write(
        hook,
        "#!/bin/sh\n\
         if grep -q 'Initial release' one/src/lib.rs; then\n\
             rm -f one/generated.txt\n\
         else\n\
             echo 'generated data' > one/generated.txt\n\
         fi\n",
    )
    .unwrap();
    crate::helpers::make_executable(hook);
}

#[cfg(unix)]
#[test]
fn update_lists_package_files_with_a_symlinked_manifest() {
    let (temp_dir, repo) = init_workspace(
        &[("one", "version = \"1.0.0\"\ninclude = [\"src/**\"]\n")],
        "",
        "[workspace]\nsemver_check = false\n",
    );
    for dir in [
        repo.directory().to_path_buf(),
        temp_dir.path().join("registry"),
    ] {
        fs_err::write(dir.join("one/src/extra.rs"), "// Initial extra module\n").unwrap();
    }
    let package = repo.directory().join("one");
    let manifest = package.join("manifest.rs");
    fs_err::rename(package.join("Cargo.toml"), &manifest).unwrap();
    std::os::unix::fs::symlink("manifest.rs", package.join("Cargo.toml")).unwrap();
    repo.git(&["add", "."]).unwrap();
    repo.git(&["commit", "--amend", "-m", "feat!: initial API"])
        .unwrap();

    fs_err::write(package.join("src/extra.rs"), "// Extra capability\n").unwrap();
    repo.add_all_and_commit("feat: extra capability").unwrap();
    let contents = fs_err::read_to_string(&manifest).unwrap();
    fs_err::write(&manifest, contents.replace("src/**", "src/lib.rs")).unwrap();
    change_package(&repo, "one", "fix: select sources");

    let logs = run_workspace_update_with_logs(&temp_dir, &repo);

    // The symlink itself is unchanged, but its regular .rs target changes
    // Cargo's file selection. Reusing HEAD's list also hides the equal released
    // snapshot, bringing the already released breaking change into this update.
    assert_locked_versions(repo.directory(), &[("one", "1.1.0")]);
    let changelog = fs_err::read_to_string(package.join("CHANGELOG.md")).unwrap();
    assert!(changelog.contains("extra capability"), "{changelog}");
    assert!(changelog.contains("select sources"), "{changelog}");
    assert!(!changelog.contains("initial API"), "{changelog}");
    assert!(
        !logs.contains("reusing historical package file list"),
        "{logs}"
    );
}

#[cfg(unix)]
#[test]
fn update_restores_the_lockfile_rewritten_by_cargo_before_1_87() {
    let (temp_dir, repo) = single_package_workspace();
    change_package(&repo, "one", "fix: first change");
    // Cargo rewrites this hand-written lockfile when it resolves the workspace to
    // package a lockfile. Left rewritten, it would stop the walk from checking
    // out the first change, which has another lockfile.
    fs_err::write(
        repo.directory().join("Cargo.lock"),
        "# Hand-written lockfile\nversion = 3\n[[package]]\nname = \"one\"\nversion = \"1.0.0\"\n",
    )
    .unwrap();
    change_package(&repo, "one", "fix: second change");
    // Emulate a Cargo that predates `--exclude-lockfile` and rejects it.
    let old_cargo = temp_dir.path().join("old-cargo");
    fs_err::write(
        &old_cargo,
        r#"#!/bin/sh
for arg do
    if [ "$arg" = --exclude-lockfile ]; then
        echo "error: unexpected argument '--exclude-lockfile' found" >&2
        exit 1
    fi
done
exec "$REAL_CARGO" "$@"
"#,
    )
    .unwrap();
    crate::helpers::make_executable(&old_cargo);

    let output = workspace_update_command(&temp_dir, &repo)
        .env("CARGO", &old_cargo)
        .env("REAL_CARGO", env!("CARGO"))
        .env("RELEASE_PLZ_LOG", "release_plz_core=debug")
        .assert()
        .success();

    // Each listing falls back to packaging the lockfile.
    let logs = String::from_utf8(output.get_output().stderr.clone()).unwrap();
    assert!(
        logs.contains("Run `cargo package --list --quiet --allow-dirty` in"),
        "{logs}"
    );
    assert_patch_release(&repo, "old cargo", &["first change", "second change"]);
}

/// Run [`assert_package_file_listings`] on a [`single_package_workspace`]
/// after the commits `fix: first change` and `fix: second change` to the Rust
/// source of `one`. `change` runs before the second source change is committed.
/// Changes it leaves uncommitted are committed with that source change, so they
/// land in a walked commit, while a change it commits on its own outside the
/// package directory is skipped by the path-limited walk.
fn assert_package_file_listings_with_change(
    case: &str,
    change: impl FnOnce(&Repo),
    cargo_runs: usize,
    reuses: usize,
) {
    let (temp_dir, repo) = single_package_workspace();
    change_package(&repo, "one", "fix: first change");
    change(&repo);
    change_package(&repo, "one", "fix: second change");
    assert_package_file_listings(&temp_dir, &repo, case, cargo_runs, reuses);
}

/// Assert that updating the [`single_package_workspace`] of `repo` runs
/// `cargo package --list` `cargo_runs` times, including once for the released
/// source tree, and reuses a historical package file list `reuses` times, while
/// the update still finds the package changes `fix: first change` and
/// `fix: second change` but not the initial commit.
fn assert_package_file_listings(
    temp_dir: &Utf8TempDir,
    repo: &Repo,
    case: &str,
    cargo_runs: usize,
    reuses: usize,
) {
    let logs = run_workspace_update_with_logs(temp_dir, repo);

    assert_eq!(
        logs.matches("Run `cargo package --list").count(),
        cargo_runs,
        "{case}: {logs}"
    );
    assert_eq!(
        logs.matches("reusing historical package file list").count(),
        reuses,
        "{case}: {logs}"
    );
    assert_patch_release(repo, case, &["first change", "second change"]);
}

/// Creates a workspace with [`init_workspace`] whose only package `one` is at 1.0.0.
fn single_package_workspace() -> (Utf8TempDir, Repo) {
    let (temp_dir, repo) = init_workspace(
        &[("one", "version = \"1.0.0\"\n")],
        "",
        "[workspace]\nsemver_check = false\n",
    );
    // Converted line endings would make every snapshot differ from the release.
    repo.git(&["config", "core.autocrlf", "false"]).unwrap();
    // Ignore a global hooks path: its hooks would disable package file list
    // reuse, and it would hide the hooks that tests install in .git/hooks.
    repo.git(&["config", "core.hooksPath", ".git/hooks"])
        .unwrap();
    (temp_dir, repo)
}

/// Assert that the update released `one` as 1.0.1 with a changelog that lists
/// `messages` but not the initial commit, "add README".
fn assert_patch_release(repo: &Repo, case: &str, messages: &[&str]) {
    assert_locked_versions(repo.directory(), &[("one", "1.0.1")]);
    let changelog = fs_err::read_to_string(repo.directory().join("one/CHANGELOG.md")).unwrap();
    for message in messages {
        assert!(changelog.contains(message), "{case}: {changelog}");
    }
    assert!(!changelog.contains("add README"), "{case}: {changelog}");
}

#[test]
fn update_lists_package_files_of_replaced_commits() {
    let (temp_dir, repo) = single_package_workspace();
    let release = repo.current_commit_hash().unwrap();
    repo.git(&["commit", "--allow-empty", "-m", "fix: add extra"])
        .unwrap();
    let replaced = repo.current_commit_hash().unwrap();
    change_package(&repo, "one", "fix: second change");
    // Checkouts of the empty commit follow its replacement, which adds a
    // packaged file. The empty commit's own tree differs from HEAD's only in a
    // Rust source.
    repo.git(&["checkout", "--detach", &release]).unwrap();
    fs_err::write(repo.directory().join("one/extra.txt"), "extra\n").unwrap();
    repo.add_all_and_commit("fix: add extra").unwrap();
    let replacement = repo.current_commit_hash().unwrap();
    repo.git(&["checkout", "-"]).unwrap();
    repo.git(&["replace", &replaced, &replacement]).unwrap();

    let logs = run_workspace_update_with_logs(&temp_dir, &repo);

    // Reusing HEAD's file list would miss the added file and make the replaced
    // commit equal the release, stopping the walk there.
    assert!(
        !logs.contains("reusing historical package file list"),
        "{logs}"
    );
    assert_patch_release(&repo, "replaced commits", &["add extra", "second change"]);
}

#[test]
fn update_refreshes_package_files_for_each_historical_snapshot() {
    let (temp_dir, repo) = init_workspace(
        &[("one", "version = \"1.0.0\"\n")],
        "",
        "[workspace]\nsemver_check = false\n",
    );
    let package = repo.directory().join("one");
    fs_err::write(package.join("src/old.rs"), "pub fn added() {}\n").unwrap();
    repo.add_all_and_commit("feat: add module").unwrap();
    fs_err::rename(package.join("src/old.rs"), package.join("src/new.rs")).unwrap();
    repo.add_all_and_commit("fix: rename module").unwrap();

    run_workspace_update(&temp_dir, &repo, None);

    assert_locked_versions(repo.directory(), &[("one", "1.1.0")]);
    let changelog = fs_err::read_to_string(package.join("CHANGELOG.md")).unwrap();
    assert!(changelog.contains("add module"), "{changelog}");
    assert!(changelog.contains("rename module"), "{changelog}");
    // There is no release tag: the initial snapshot bounds the walk by package
    // equality. Reusing HEAD's file list would miss that boundary and include
    // the initial commit, whose message Repo::init sets to "add README".
    assert!(!changelog.contains("add README"), "{changelog}");
}

#[test]
fn update_detects_readme_changes_outside_the_package() {
    let (temp_dir, repo) = init_workspace(
        &[("one", "version = \"1.0.0\"\nreadme = \"../README.md\"\n")],
        "",
        "[workspace]\nsemver_check = false\n",
    );
    fs_err::copy(
        repo.directory().join("README.md"),
        temp_dir.path().join("registry/README.md"),
    )
    .unwrap();
    run_workspace_update(&temp_dir, &repo, None);
    repo.is_clean().unwrap();

    // Cargo lists the external README under a generated package-relative name.
    // Package contents can compare equal, so the separate README check matters.
    fs_err::write(
        repo.directory().join("README.md"),
        "# Updated documentation\n",
    )
    .unwrap();
    repo.add_all_and_commit("fix: improve documentation")
        .unwrap();

    run_workspace_update(&temp_dir, &repo, None);

    assert_locked_versions(repo.directory(), &[("one", "1.0.1")]);
    let changelog = fs_err::read_to_string(repo.directory().join("one/CHANGELOG.md")).unwrap();
    assert!(changelog.contains("improve documentation"), "{changelog}");
    assert!(!changelog.contains("add README"), "{changelog}");
}

#[test]
fn update_workspace_with_detached_head() {
    update_detached_workspace(None);
}

#[test]
fn update_workspace_with_detached_head_and_explicit_repo_url() {
    update_detached_workspace(Some("https://github.com/test/explicit"));
}

fn update_detached_workspace(repo_url: Option<&str>) {
    let (temp_dir, repo) = init_workspace(
        &[
            ("one", "version = \"0.1.0\"\n"),
            ("two", "version = \"0.1.0\"\n"),
        ],
        "",
        "[workspace]\nsemver_check = false\n",
    );
    if repo_url.is_none() {
        repo.git(&["remote", "add", "origin", "https://github.com/test/project"])
            .unwrap();
    }
    // Model a colocated jj repository without requiring jj to be installed in CI.
    repo.git(&["checkout", "--detach"]).unwrap();
    // Both packages must be updated even though comparing the first walks older commits.
    for name in ["one", "two"] {
        fs_err::write(
            repo.directory().join(name).join("src/lib.rs"),
            format!("// Fix {name}\n"),
        )
        .unwrap();
        repo.add_all_and_commit(&format!("fix: update {name}"))
            .unwrap();
    }
    let original_commit = repo.current_commit_hash().unwrap();

    run_workspace_update(&temp_dir, &repo, repo_url);

    for name in ["one", "two"] {
        let package_dir = repo.directory().join(name);
        let manifest = fs_err::read_to_string(package_dir.join("Cargo.toml")).unwrap();
        assert!(manifest.contains("version = \"0.1.1\""), "{manifest}");
        let changelog = fs_err::read_to_string(package_dir.join("CHANGELOG.md")).unwrap();
        assert!(changelog.contains(&format!("update {name}")), "{changelog}");
        let url = repo_url.unwrap_or("https://github.com/test/project");
        assert!(
            changelog.contains(&format!("{url}/compare/{name}-v0.1.0...{name}-v0.1.1")),
            "{changelog}"
        );
    }
    assert_eq!(repo.current_commit_hash().unwrap(), original_commit);
    assert!(repo.is_head_detached().unwrap());
}

#[test]
fn release_commits_leaves_filtered_workspace_unchanged() {
    let (temp_dir, repo) = workspace_with_feat_release_commits_filter(&[
        ("one", "version.workspace = true\n"),
        ("two", "version.workspace = true\n"),
    ]);
    change_package(&repo, "one", "fix: update one");
    change_package(&repo, "two", "chore: update two");

    run_workspace_update(&temp_dir, &repo, None);

    // Everything was committed before the update, so a clean repository proves
    // that neither Cargo.toml nor Cargo.lock was touched.
    repo.is_clean().unwrap();
    assert_locked_versions(repo.directory(), &[("one", "1.0.0"), ("two", "1.0.0")]);
}

#[test]
fn release_commits_preserves_shared_workspace_version_calculation() {
    let (temp_dir, repo) = workspace_with_feat_release_commits_filter(&[
        ("one", "version.workspace = true\n"),
        ("two", "version.workspace = true\n"),
    ]);
    change_package(&repo, "one", "feat: update one");
    change_package(&repo, "two", "fix!: update two");

    run_workspace_update(&temp_dir, &repo, None);

    // Changing the shared version also changes the filtered sibling's version,
    // so its breaking change still determines the workspace version.
    assert_locked_versions(repo.directory(), &[("one", "2.0.0"), ("two", "2.0.0")]);
    let changelog = fs_err::read_to_string(repo.directory().join("one/CHANGELOG.md")).unwrap();
    assert!(changelog.contains("## [2.0.0]"), "{changelog}");
}

#[test]
fn release_commits_does_not_bump_workspace_for_independent_release() {
    let (temp_dir, repo) = workspace_with_feat_release_commits_filter(&[
        ("one", "version.workspace = true\n"),
        ("two", "version = \"1.0.0\"\n"),
    ]);
    change_package(&repo, "one", "fix: update one");
    change_package(&repo, "two", "feat: update two");

    run_workspace_update(&temp_dir, &repo, None);

    // `one` inherits the workspace version, so it staying at 1.0.0 proves the
    // workspace version was not bumped.
    assert_locked_versions(repo.directory(), &[("one", "1.0.0"), ("two", "1.1.0")]);
    assert!(!repo.directory().join("one/CHANGELOG.md").exists());
    assert!(repo.directory().join("two/CHANGELOG.md").exists());
}

#[test]
fn release_commits_keeps_workspace_bump_for_dependency_updates() {
    let (temp_dir, repo) = workspace_with_feat_release_commits_filter(&[
        (
            "one",
            "version.workspace = true\n[dependencies]\ntwo = { path = \"../two\", version = \"=1.0.0\" }\n",
        ),
        ("two", "version = \"1.0.0\"\n"),
    ]);
    change_package(&repo, "one", "fix: update one");
    change_package(&repo, "two", "feat: update two");

    run_workspace_update(&temp_dir, &repo, None);

    // Although its own commits are filtered out, `one` must be updated because
    // its dependency requirement changes when `two` is released.
    assert_locked_versions(repo.directory(), &[("one", "1.0.1"), ("two", "1.1.0")]);
    let changelog = fs_err::read_to_string(repo.directory().join("one/CHANGELOG.md")).unwrap();
    assert!(changelog.contains("## [1.0.1]"), "{changelog}");
}

#[test]
fn dependency_updates_match_renamed_packages_among_unrelated_updates() {
    let (temp_dir, repo) = released_workspace(
        &[
            ("support", "version = \"1.0.0\"\n"),
            ("unrelated", "version = \"1.0.0\"\n"),
            (
                "consumer",
                "version = \"1.0.0\"\n[target.'cfg(unix)'.build-dependencies]\nshared.workspace = true\n",
            ),
        ],
        "[workspace.dependencies]\nshared = { package = \"support\", path = \"support\", version = \"=1.0.0\" }\n",
        "[workspace]\nsemver_check = false\n",
    );
    change_package(&repo, "support", "feat: update support");
    change_package(&repo, "unrelated", "fix: update unrelated");

    run_workspace_update(&temp_dir, &repo, None);

    assert_locked_versions(
        repo.directory(),
        &[
            ("support", "1.1.0"),
            ("unrelated", "1.0.1"),
            ("consumer", "1.0.1"),
        ],
    );
    let changelog = fs_err::read_to_string(repo.directory().join("consumer/CHANGELOG.md")).unwrap();
    assert!(
        changelog.contains("updated the following local packages: support"),
        "{changelog}"
    );
    assert!(!changelog.contains("unrelated"), "{changelog}");
}

#[test]
fn dependency_updates_preserve_shared_changelog_entries_and_previous_versions() {
    // Both packages are released as 1.0.1, the version of the entry that support
    // has just added to the shared changelog.
    update_shared_changelog(
        "fix: update support",
        "",
        &[
            "/compare/support-v1.0.0...support-v1.0.1",
            "/compare/consumer-v1.0.0...consumer-v1.0.1",
        ],
    );
}

#[test]
fn dependency_updates_preserve_shared_changelog_previous_versions_when_versions_differ() {
    update_shared_changelog(
        "feat: update support",
        "",
        &[
            "/compare/support-v1.0.0...support-v1.1.0",
            "/compare/consumer-v1.0.0...consumer-v1.0.1",
        ],
    );
}

#[test]
fn dependency_updates_pass_previous_versions_to_shared_changelog_template() {
    update_shared_changelog(
        "fix: update support",
        PREVIOUS_VERSION_CHANGELOG_CONFIG,
        &[
            "## [1.0.1] support previous=1.0.0",
            "## [1.0.1] consumer previous=1.0.0",
        ],
    );
}

#[test]
fn dependency_updates_pass_previous_versions_to_shared_changelog_template_when_versions_differ() {
    update_shared_changelog(
        "feat: update support",
        PREVIOUS_VERSION_CHANGELOG_CONFIG,
        &[
            "## [1.1.0] support previous=1.0.0",
            "## [1.0.1] consumer previous=1.0.0",
        ],
    );
}

#[test]
fn shared_changelog_previous_version_of_bumped_package_is_its_registry_version() {
    let (temp_dir, repo) = released_workspace(
        &[
            ("published", "version.workspace = true\n"),
            ("unpublished", "version.workspace = true\n"),
        ],
        "\n[workspace.package]\nversion = \"1.0.0\"\n",
        &format!(
            "[workspace]\nsemver_check = false\nchangelog_path = \"CHANGELOG.md\"\n{PREVIOUS_VERSION_CHANGELOG_CONFIG}"
        ),
    );
    // Bump the workspace version, but only publish `published` at 1.1.0.
    set_workspace_version(&repo, "1.0.0", "1.1.0");
    repo.tag_lightweight("published-v1.1.0").unwrap();
    let registry_dir = temp_dir.path().join("registry");
    let path = registry_dir.join("published/Cargo.toml");
    let manifest = fs_err::read_to_string(&path).unwrap();
    fs_err::write(
        path,
        manifest.replace("version.workspace = true", "version = \"1.1.0\""),
    )
    .unwrap();
    generate_lockfile(&registry_dir);
    change_package(&repo, "published", "fix: update published");
    change_package(&repo, "unpublished", "fix: update unpublished");

    let summary = run_workspace_update(&temp_dir, &repo, None);

    assert!(
        summary.contains("`unpublished`: 1.0.0 -> 1.1.1"),
        "{summary}"
    );
    let changelog = fs_err::read_to_string(repo.directory().join("CHANGELOG.md")).unwrap();
    // `unpublished` never released 1.1.0, its local version.
    for line in [
        "## [1.1.1] published previous=1.1.0",
        "## [1.1.1] unpublished previous=1.0.0",
    ] {
        assert!(changelog.contains(line), "{line}: {changelog}");
    }
}

/// Renders the package name and its previous version in each release header.
const PREVIOUS_VERSION_CHANGELOG_CONFIG: &str = r#"
[changelog]
body = """
## [{{ version }}] {{ package }} previous={{ previous.version | default(value="none") }}
{% for commit in commits %}- {{ commit.message }}
{% endfor %}
"""
"#;

/// Releases `support` with `support_commit` and its dependent `consumer`, which
/// share a changelog, and checks that the changelog keeps the entries of both
/// packages and contains every `expected` line.
fn update_shared_changelog(support_commit: &str, changelog_config: &str, expected: &[&str]) {
    let (temp_dir, repo) = released_workspace(
        &[
            ("support", "version = \"1.0.0\"\n"),
            (
                "consumer",
                "version = \"1.0.0\"\n[dependencies]\nsupport = { path = \"../support\", version = \"=1.0.0\" }\n",
            ),
        ],
        "",
        &format!(
            "[workspace]\nsemver_check = false\nchangelog_path = \"CHANGELOG.md\"\n{changelog_config}"
        ),
    );
    change_package(&repo, "support", support_commit);

    run_workspace_update(&temp_dir, &repo, None);

    let changelog = fs_err::read_to_string(repo.directory().join("CHANGELOG.md")).unwrap();
    assert!(changelog.contains("update support"), "{changelog}");
    assert!(
        changelog.contains("updated the following local packages: support"),
        "{changelog}"
    );
    for line in expected {
        assert!(changelog.contains(line), "{line}: {changelog}");
    }
}

#[test]
fn shared_changelog_keeps_entry_matching_another_package_release() {
    let (temp_dir, repo) = released_workspace(
        &[
            ("support", "version = \"1.0.1\"\n"),
            (
                "consumer",
                "version = \"1.0.0\"\n[dependencies]\nsupport = { path = \"../support\", version = \"1.0.1\" }\n",
            ),
        ],
        "",
        "[workspace]\nsemver_check = false\nchangelog_path = \"CHANGELOG.md\"\n",
    );
    // The latest entry of the shared changelog belongs to `support`, but it has
    // the version that `consumer` is about to release.
    fs_err::write(
        repo.directory().join("CHANGELOG.md"),
        "# Changelog\n\n## [Unreleased]\n\n## [1.0.1] - 2026-01-01\n\n- release support\n",
    )
    .unwrap();
    repo.add_all_and_commit("chore: release").unwrap();
    change_package(&repo, "support", "fix: update support");
    change_package(&repo, "consumer", "fix: update consumer");

    let summary = run_workspace_update(&temp_dir, &repo, None);

    assert!(summary.contains("`consumer`: 1.0.0 -> 1.0.1"), "{summary}");
    let changelog = fs_err::read_to_string(repo.directory().join("CHANGELOG.md")).unwrap();
    for entry in ["update support", "update consumer", "release support"] {
        assert!(changelog.contains(entry), "{changelog}");
    }
}

#[test]
fn dependency_updates_propagate_through_the_shared_workspace_version() {
    update_through_shared_workspace_version("", None, "1.0.1", true);
}

#[test]
fn dependency_updates_propagate_through_a_release_commits_filtered_sibling() {
    update_through_shared_workspace_version("release_commits = \"^feat:\"\n", None, "1.0.1", false);
}

#[test]
fn dependency_updates_propagate_through_a_breaking_filtered_sibling() {
    // A filtered breaking change still determines the shared version once
    // the consumer needs a dependency-only release.
    let (_temp_dir, repo) = update_through_shared_workspace_version(
        "release_commits = \"^feat:\"\n",
        Some("fix!: update sibling"),
        "2.0.0",
        false,
    );
    let changelog = fs_err::read_to_string(repo.directory().join("consumer/CHANGELOG.md")).unwrap();
    assert!(!changelog.contains("## [1.0.1]"), "{changelog}");
}

#[test]
fn dependency_updates_propagate_through_a_release_disabled_sibling() {
    update_through_shared_workspace_version(
        "[[package]]\nname = \"sibling\"\nrelease = false\n",
        None,
        "1.0.1",
        false,
    );
}

/// Updates a workspace after a `feat:` commit to `support` and, if given,
/// `sibling_commit` to `sibling`. `consumer` depends on `support` and shares the
/// workspace version with `sibling`, which `downstream` depends on, so the
/// release of `support` must reach `downstream` even when `release_sibling` is
/// false.
fn update_through_shared_workspace_version(
    release_plz_toml: &str,
    sibling_commit: Option<&str>,
    shared_version: &str,
    release_sibling: bool,
) -> (Utf8TempDir, Repo) {
    let (temp_dir, repo) = released_workspace(
        &[
            ("support", "version = \"1.0.0\"\n"),
            (
                "consumer",
                "version.workspace = true\n[dependencies]\nsupport = { path = \"../support\", version = \"=1.0.0\" }\n",
            ),
            ("sibling", "version.workspace = true\n"),
            (
                "downstream",
                "version = \"1.0.0\"\n[dependencies]\nsibling = { path = \"../sibling\", version = \"=1.0.0\" }\n",
            ),
        ],
        "\n[workspace.package]\nversion = \"1.0.0\"\n",
        &format!("[workspace]\nsemver_check = false\n{release_plz_toml}"),
    );
    change_package(&repo, "support", "feat: update support");
    if let Some(commit_message) = sibling_commit {
        change_package(&repo, "sibling", commit_message);
    }

    let summary = run_workspace_update(&temp_dir, &repo, None);

    assert_locked_versions(
        repo.directory(),
        &[
            ("support", "1.1.0"),
            ("consumer", shared_version),
            ("sibling", shared_version),
            ("downstream", "1.0.1"),
        ],
    );
    let mut released = vec![("consumer", shared_version), ("downstream", "1.0.1")];
    if release_sibling {
        released.push(("sibling", shared_version));
    } else {
        // Skipping the sibling's release doesn't stop its inherited version from
        // changing, which must still propagate to downstream.
        assert!(!repo.directory().join("sibling/CHANGELOG.md").exists());
        assert!(!summary.contains("`sibling`"), "{summary}");
    }
    for (name, version) in released {
        let changelog =
            fs_err::read_to_string(repo.directory().join(name).join("CHANGELOG.md")).unwrap();
        assert!(
            changelog.contains(&format!("## [{version}]")),
            "{name}: {changelog}"
        );
        assert!(
            summary.contains(&format!("`{name}`: 1.0.0 -> {version}")),
            "{summary}"
        );
    }
    (temp_dir, repo)
}

#[test]
fn dependency_updates_respect_prerelease_workspace_versions() {
    update_workspace_version_consumer("", "1.0.0-alpha.1", None, "1.0.0-alpha.2");
}

#[test]
fn dependency_updates_respect_pre_bumped_workspace_versions() {
    update_workspace_version_consumer("", "1.0.0", Some("1.1.0"), "1.1.0");
}

#[test]
fn dependency_updates_respect_pre_bumped_workspace_versions_with_release_commits_filter() {
    update_workspace_version_consumer(
        "release_commits = \"^feat:\"\n",
        "1.0.0",
        Some("1.1.0"),
        "1.1.0",
    );
}

#[test]
fn dependency_updates_bump_workspace_versions_whose_build_metadata_changed() {
    update_workspace_version_consumer(
        "",
        "0.2.0+sdk-1.4.363",
        Some("0.2.0+sdk-1.4.370"),
        "0.2.1+sdk-1.4.370",
    );
}

/// Releases `support` in a workspace published at `published_version`, whose
/// `consumer` depends on `support` and inherits the workspace version, which is
/// manually set to `bumped_version` after the release, if any.
fn update_workspace_version_consumer(
    release_plz_toml: &str,
    published_version: &str,
    bumped_version: Option<&str>,
    next_version: &str,
) {
    let (temp_dir, repo) = released_workspace(
        &[
            ("support", "version = \"1.0.0\"\n"),
            (
                "consumer",
                "version.workspace = true\n[dependencies]\nsupport = { path = \"../support\", version = \"=1.0.0\" }\n",
            ),
        ],
        &format!("\n[workspace.package]\nversion = \"{published_version}\"\n"),
        &format!("[workspace]\nsemver_check = false\n{release_plz_toml}"),
    );
    if let Some(bumped_version) = bumped_version {
        set_workspace_version(&repo, published_version, bumped_version);
    }
    change_package(&repo, "support", "feat: update support");

    let summary = run_workspace_update(&temp_dir, &repo, None);

    assert_locked_versions(
        repo.directory(),
        &[("consumer", next_version), ("support", "1.1.0")],
    );
    assert!(
        summary.contains(&format!(
            "`consumer`: {published_version} -> {next_version}"
        )),
        "{summary}"
    );
    let changelog = fs_err::read_to_string(repo.directory().join("consumer/CHANGELOG.md")).unwrap();
    assert!(
        changelog.contains(&format!("## [{next_version}]")),
        "{changelog}"
    );
}

/// Creates a workspace at `1.0.0` whose packages are already tagged as released
/// and whose config only treats `feat:` commits as release commits.
fn workspace_with_feat_release_commits_filter(packages: &[(&str, &str)]) -> (Utf8TempDir, Repo) {
    released_workspace(
        packages,
        "\n[workspace.package]\nversion = \"1.0.0\"\n",
        "[workspace]\nsemver_check = false\nrelease_commits = \"^feat:\"\n",
    )
}

/// Creates a workspace with [`init_workspace`] whose packages are already tagged
/// as released at their current version, and whose `origin` remote is on GitHub.
fn released_workspace(
    packages: &[(&str, &str)],
    workspace_package_toml: &str,
    release_plz_toml: &str,
) -> (Utf8TempDir, Repo) {
    released_workspace_in("", packages, workspace_package_toml, release_plz_toml)
}

/// Like [`released_workspace`], but the Cargo workspace is in the `workspace_subdirectory`
/// of the repository. The published workspace is still at the root of its directory.
fn released_workspace_in(
    workspace_subdirectory: &str,
    packages: &[(&str, &str)],
    workspace_package_toml: &str,
    release_plz_toml: &str,
) -> (Utf8TempDir, Repo) {
    let (temp_dir, repo) = init_workspace_in(
        workspace_subdirectory,
        packages,
        workspace_package_toml,
        release_plz_toml,
    );
    repo.git(&["remote", "add", "origin", "https://github.com/test/project"])
        .unwrap();
    let workspace_dir = repo.directory().join(workspace_subdirectory);
    for package in locked_metadata(&workspace_dir).workspace_packages() {
        repo.tag_lightweight(&format!("{}-v{}", package.name, package.version))
            .unwrap();
    }
    (temp_dir, repo)
}

/// Changes the workspace version in the root `Cargo.toml` of `repo` from `from`
/// to `to`, and commits the change.
fn set_workspace_version(repo: &Repo, from: &str, to: &str) {
    let path = repo.directory().join("Cargo.toml");
    let manifest = fs_err::read_to_string(&path).unwrap();
    fs_err::write(path, manifest.replace(from, to)).unwrap();
    generate_lockfile(repo.directory());
    repo.add_all_and_commit("chore: bump workspace version")
        .unwrap();
}

/// Creates a `project` workspace with its git repository and a matching `registry`
/// workspace, which models the published versions.
///
/// `packages` maps each package name to the manifest lines appended after
/// `[package] name/edition`, and `workspace_package_toml` is appended to the root
/// `Cargo.toml`.
fn init_workspace(
    packages: &[(&str, &str)],
    workspace_package_toml: &str,
    release_plz_toml: &str,
) -> (Utf8TempDir, Repo) {
    init_workspace_in("", packages, workspace_package_toml, release_plz_toml)
}

/// Like [`init_workspace`], but the Cargo workspace of `project` is in the
/// `workspace_subdirectory` of the repository.
fn init_workspace_in(
    workspace_subdirectory: &str,
    packages: &[(&str, &str)],
    workspace_package_toml: &str,
    release_plz_toml: &str,
) -> (Utf8TempDir, Repo) {
    let temp_dir = Utf8TempDir::new().unwrap();
    let project_dir = temp_dir.path().join("project");
    let workspace_dir = project_dir.join(workspace_subdirectory);
    let registry_dir = temp_dir.path().join("registry");
    let members: Vec<_> = packages.iter().map(|(name, _)| name).collect();
    for dir in [&workspace_dir, &registry_dir] {
        fs_err::create_dir_all(dir).unwrap();
        fs_err::write(
            dir.join("Cargo.toml"),
            format!(
                "[workspace]\nmembers = {members:?}\nresolver = \"3\"\n{workspace_package_toml}"
            ),
        )
        .unwrap();
        for (name, manifest) in packages {
            let package_dir = dir.join(name);
            fs_err::create_dir_all(package_dir.join("src")).unwrap();
            fs_err::write(
                package_dir.join("Cargo.toml"),
                format!("[package]\nname = {name:?}\nedition = \"2024\"\n{manifest}"),
            )
            .unwrap();
            fs_err::write(package_dir.join("src/lib.rs"), "// Initial release\n").unwrap();
        }
        generate_lockfile(dir);
    }
    fs_err::write(workspace_dir.join("release-plz.toml"), release_plz_toml).unwrap();
    let repo = Repo::init(&project_dir);
    (temp_dir, repo)
}

fn generate_lockfile(dir: &Utf8Path) {
    cargo_cmd()
        .current_dir(dir)
        .args(["generate-lockfile", "--offline"])
        .assert()
        .success();
}

/// Commit `commit_message` with a change to the Rust source of package `name`.
/// The source contains the message, so commits with distinct messages always
/// change it, even for the same package.
fn change_package(repo: &Repo, name: &str, commit_message: &str) {
    fs_err::write(
        repo.directory().join(name).join("src/lib.rs"),
        format!("// {commit_message}\n"),
    )
    .unwrap();
    repo.add_all_and_commit(commit_message).unwrap();
}

fn run_workspace_update(temp_dir: &Utf8TempDir, repo: &Repo, repo_url: Option<&str>) -> String {
    let mut cmd = workspace_update_command(temp_dir, repo);
    if let Some(url) = repo_url {
        cmd.args(["--repo-url", url]);
    }
    let output = cmd.assert().success().get_output().stdout.clone();
    String::from_utf8(output).unwrap()
}

/// Run [`workspace_update_command`] and return its debug logs.
fn run_workspace_update_with_logs(temp_dir: &Utf8TempDir, repo: &Repo) -> String {
    let output = workspace_update_command(temp_dir, repo)
        .env("RELEASE_PLZ_LOG", "release_plz_core=debug")
        .assert()
        .success()
        .get_output()
        .stderr
        .clone();
    String::from_utf8(output).unwrap()
}

/// `release-plz update` for a workspace created by [`init_workspace`].
fn workspace_update_command(temp_dir: &Utf8TempDir, repo: &Repo) -> assert_cmd::Command {
    let mut cmd = release_plz_cmd(&temp_dir.path().join("target"));
    cmd.current_dir(repo.directory())
        .args(["update", "--registry-manifest-path"])
        .arg(temp_dir.path().join("registry/Cargo.toml"))
        // The fixtures resolve only local or patched packages, so cargo never needs the network.
        .env("CARGO_NET_OFFLINE", "true");
    cmd
}
