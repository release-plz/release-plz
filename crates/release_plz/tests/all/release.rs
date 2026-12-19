use release_plz_core::fs_utils::Utf8TempDir;

use crate::helpers::{package::TestPackage, release_stdout, test_context::TestContext};

const TAG_COLLISION_ERROR: &str = "Packages `one` and `two` resolve to the same git tag `v0.1.0`";

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_rejects_duplicate_git_tags_before_publishing() {
    let context = TestContext::new_workspace(&["one", "two"]).await;
    context.write_release_plz_toml(
        r#"
[workspace]
git_tag_name = "v{{ version }}"
"#,
    );

    let error = context.run_release().failure().to_string();
    assert!(error.contains(TAG_COLLISION_ERROR), "{error}");

    context.repo.git(&["fetch", "--tags"]).unwrap();
    assert!(context.repo.get_all_tags().is_empty());
    let dest_dir = Utf8TempDir::new().unwrap();
    let packages = context
        .package_downloader(["one", "two"], dest_dir.path())
        .download()
        .await
        .unwrap();
    assert!(packages.is_empty());

    // A previous partial release must not turn the invalid configuration into a no-op.
    context.repo.tag("v0.1.0", "Partial release").unwrap();
    let error = context.run_release().failure().to_string();
    assert!(error.contains(TAG_COLLISION_ERROR), "{error}");
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_rejects_rendered_tag_collisions_in_dry_run() {
    const NO_TAG_OR_RELEASE: &str = "git_tag_enable = false\ngit_release_enable = false";
    let context = TestContext::new_workspace(&["one", "two"]).await;
    // In each case, one package is published and the other one creates the tag.
    for (one_config, two_config) in [
        ("", NO_TAG_OR_RELEASE),
        ("git_tag_enable = false", NO_TAG_OR_RELEASE),
        (NO_TAG_OR_RELEASE, "git_only = true"),
    ] {
        context.write_release_plz_toml(&format!(
            r#"
[[package]]
name = "one"
git_tag_name = "v{{{{ version }}}}"
{one_config}

[[package]]
name = "two"
git_tag_name = "v0.1.0"
{two_config}
"#,
        ));
        let error = context
            .release_command()
            .arg("--dry-run")
            .assert()
            .failure()
            .to_string();
        assert!(error.contains(TAG_COLLISION_ERROR), "{error}");
    }
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_supports_the_documented_single_tag_configuration() {
    let context = TestContext::new_workspace(&["one", "two"]).await;
    context.write_release_plz_toml(
        r#"
[workspace]
git_release_enable = false
git_tag_enable = false

[[package]]
name = "one"
git_tag_name = "v{{ version }}"
git_tag_enable = true
git_release_enable = true
"#,
    );

    context.run_release().success();
    context.repo.git(&["fetch", "--tags"]).unwrap();
    assert_eq!(context.repo.get_all_tags(), ["v0.1.0"]);
    let dest_dir = Utf8TempDir::new().unwrap();
    let packages = context
        .package_downloader(["one", "two"], dest_dir.path())
        .download()
        .await
        .unwrap();
    assert_eq!(packages.len(), 2);
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_allows_tag_templates_that_resolve_to_different_names() {
    let context = TestContext::new_workspace(&["one", "two"]).await;
    context.set_package_version("two", &cargo_metadata::semver::Version::new(0, 2, 0));
    context.run_cargo_check();
    context.write_release_plz_toml(
        r#"
[workspace]
git_tag_name = "v{{ version }}"
"#,
    );

    context.run_release().success();
    context.repo.git(&["fetch", "--tags"]).unwrap();
    assert_eq!(context.repo.get_all_tags(), ["v0.1.0", "v0.2.0"]);
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_allows_duplicate_tag_names_when_no_tags_or_releases_are_created() {
    let context = TestContext::new_workspace(&["one", "two"]).await;
    context.write_release_plz_toml(
        r#"
[workspace]
git_tag_name = "v{{ version }}"
git_tag_enable = false
git_release_enable = false
"#,
    );

    context.run_release().success();
    context.repo.git(&["fetch", "--tags"]).unwrap();
    assert!(context.repo.get_all_tags().is_empty());
    let dest_dir = Utf8TempDir::new().unwrap();
    let packages = context
        .package_downloader(["one", "two"], dest_dir.path())
        .download()
        .await
        .unwrap();
    assert_eq!(packages.len(), 2);
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_allows_git_only_packages_to_share_the_tag_of_a_published_package() {
    let context = TestContext::new_workspace(&["one", "two"]).await;
    context.write_release_plz_toml(
        r#"
[workspace]
git_only = true
git_tag_name = "v{{ version }}"
git_tag_enable = false
git_release_enable = false

[[package]]
name = "one"
git_only = false
git_tag_enable = true
git_release_enable = true
"#,
    );

    context.run_release().success();
    context.repo.git(&["fetch", "--tags"]).unwrap();
    assert_eq!(context.repo.get_all_tags(), ["v0.1.0"]);
    let dest_dir = Utf8TempDir::new().unwrap();
    let packages = context
        .package_downloader(["one"], dest_dir.path())
        .download()
        .await
        .unwrap();
    assert_eq!(packages.len(), 1);

    // The shared tag already exists, so both packages are skipped.
    let outcome = context.run_release().success();
    outcome.stdout("{\"releases\":[]}\n");
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_ignores_tag_collisions_with_unreleased_packages() {
    let context = TestContext::new_workspace_with_packages(&[
        TestPackage::new("one"),
        TestPackage::new("two"),
        TestPackage::new("private").with_publish(false),
    ])
    .await;
    context.write_release_plz_toml(
        r#"
[workspace]
git_tag_name = "v{{ version }}"

[[package]]
name = "two"
release = false
"#,
    );

    let outcome = context.run_release().success();
    let expected_stdout = serde_json::json!({
        "releases": [
            {
                "package_name": "one",
                "prs": [],
                "tag": "v0.1.0",
                "version": "0.1.0",
            }
        ]
    })
    .to_string();
    outcome.stdout(format!("{expected_stdout}\n"));
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_info_contains_prs_in_changelog() {
    let context = TestContext::new().await;

    let changelog = r"
# Changelog
All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.6.5](https://github.com/release-plz/release-plz/compare/git_cmd-v0.6.4...git_cmd-v0.6.5) - 2024-05-05

### Other
- add clippy lints ([#1439](https://github.com/release-plz/release-plz/pull/1439))
- improve uncommitted changes error message ([#1434](https://github.com/release-plz/release-plz/pull/1434))
";
    context.write_changelog(changelog);

    let crate_name = &context.gitea.repo;

    let outcome = context.run_release().success();
    let expected_stdout = serde_json::json!({
        "releases": [
            {
                "package_name": crate_name,
                "tag": "v0.1.0",
                "version": "0.1.0",
                "prs": [
                    {
                        "html_url":"https://github.com/release-plz/release-plz/pull/1439",
                        "number":1439
                    },
                    {
                        "html_url":"https://github.com/release-plz/release-plz/pull/1434",
                        "number":1434
                    }
                ],
            }
        ]
    })
    .to_string();
    outcome.stdout(format!("{expected_stdout}\n"));
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_plz_releases_a_new_project_with_custom_tag_name() {
    let context = TestContext::new().await;

    let config = r#"
    [workspace]
    git_tag_name = "{{ package }}--{{ version }}"
    "#;
    context.write_release_plz_toml(config);

    let crate_name = &context.gitea.repo;

    let expected_tag = format!("{crate_name}--0.1.0");
    let is_tag_created = || {
        context.repo.git(&["fetch", "--tags"]).unwrap();
        context.repo.tag_exists(&expected_tag).unwrap()
    };

    assert!(!is_tag_created());

    let outcome = context.run_release().success();
    outcome.stdout(release_stdout(crate_name, &expected_tag, "0.1.0"));

    assert!(is_tag_created());
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_plz_does_not_release_a_new_project_if_release_always_is_false() {
    let context = TestContext::new().await;

    let config = r"
    [workspace]
    release_always = false
    ";
    context.write_release_plz_toml(config);

    // Running `release` doesn't release the project
    // because the last commit doesn't belong to a release PR.
    let outcome = context.run_release().success();
    outcome.stdout("{\"releases\":[]}\n");

    let dest_dir = Utf8TempDir::new().unwrap();
    let packages = context.download_package(dest_dir.path()).await;
    assert_eq!(packages, []);

    // TODO: Gitea doesn't detect associated PRs. I don't know why.
    // context.run_release_pr().success();
    // context.merge_release_pr().unwrap();

    // // Running `release` releases the project
    // // because the last commit belongs to a release PR.
    // let outcome = context.run_release().success();
    // outcome.success();
    // assert_eq!(packages().len(), 1);
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_plz_releases_a_new_project_with_custom_release() {
    let context = TestContext::new().await;

    let config = r#"
    [workspace]
    git_release_name = "{{ package }}--{{ version }}"
    git_release_body = "Welcome to this new release!\n{{ changelog }}"
    "#;
    context.write_release_plz_toml(config);

    let crate_name = &context.gitea.repo;

    let expected_tag = "v0.1.0";
    let expected_release = format!("{crate_name}--0.1.0");

    context.run_release().success();

    let gitea_release = context.gitea.get_gitea_release(expected_tag).await;
    assert_eq!(gitea_release.name, expected_release);
    // There's no changelog, so {{ changelog }} should be empty
    expect_test::expect!["Welcome to this new release!\n"].assert_eq(&gitea_release.body);
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_plz_releases_after_release_pr_merged() {
    let context = TestContext::new().await;

    let config = r#"
    [workspace]
    git_release_name = "{{ package }}--{{ version }}"
    git_release_body = "Welcome to this new release! Changes:\n\n{{ changelog }}"
    "#;
    context.write_release_plz_toml(config);

    context.run_release_pr().success();
    context.merge_release_pr().await;

    let crate_name = &context.gitea.repo;

    let expected_tag = "v0.1.0";
    let expected_release = format!("{crate_name}--0.1.0");

    context.run_release().success();

    let gitea_release = context.gitea.get_gitea_release(expected_tag).await;
    assert_eq!(gitea_release.name, expected_release);
    expect_test::expect![[r"
        Welcome to this new release! Changes:

        ### Other

        - add config file
        - cargo init
        - Initial commit"]]
    .assert_eq(&gitea_release.body);
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_plz_does_not_releases_twice() {
    let context = TestContext::new().await;

    let crate_name = &context.gitea.repo;

    // Running `release` the first time, releases the project
    let outcome = context.run_release().success();
    outcome.stdout(release_stdout(crate_name, "v0.1.0", "0.1.0"));

    // Running `release` the second time, releases nothing.
    let outcome = context.run_release().success();
    outcome.stdout("{\"releases\":[]}\n");
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_plz_publishes_with_the_token_of_the_package_registry() {
    let context = TestContext::new().await;

    let crate_name = &context.gitea.repo;

    // Without `--registry`, the package is published to the test registry because it's
    // the one in its `publish` field. The crates.io token is invalid for the test registry,
    // so `cargo publish` only succeeds if release-plz uses the token of the test registry.
    let outcome = context
        .release_command_without_registry()
        .env("CARGO_REGISTRY_TOKEN", "crates-io-token")
        .assert()
        .success();
    outcome.stdout(release_stdout(crate_name, "v0.1.0", "0.1.0"));
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_plz_can_do_backports() {
    let context = TestContext::new().await;

    let crate_name = &context.gitea.repo;

    // Running `release` the first time, releases the project
    let outcome = context.run_release().success();
    outcome.stdout(release_stdout(crate_name, "v0.1.0", "0.1.0"));

    // Publish a new breaking release
    context.set_package_version(crate_name, &cargo_metadata::semver::Version::new(0, 2, 0));
    // We need to update the Cargo.lock file to reflect the new version
    context.run_cargo_check();
    context.push_all_changes("breaking release");
    let outcome = context.run_release().success();
    outcome.stdout(release_stdout(crate_name, "v0.2.0", "0.2.0"));

    // Publish a backport release.
    // It's a backport because v0.1.1 < v0.2.0.
    context.set_package_version(crate_name, &cargo_metadata::semver::Version::new(0, 1, 1));
    // We need to update the Cargo.lock file to reflect the new version
    context.run_cargo_check();
    context.push_all_changes("backport release");
    let outcome = context.run_release().success();
    outcome.stdout(release_stdout(crate_name, "v0.1.1", "0.1.1"));
}

#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_rejects_only_explicit_publish_of_unpublishable_package() {
    let context = TestContext::new_workspace_with_packages(&[
        TestPackage::new("published"),
        TestPackage::new("private").with_publish(false),
    ])
    .await;

    // Cargo can't publish `private`, so asking release-plz to publish it is a mistake.
    context.write_release_plz_toml(
        r#"
[[package]]
name = "private"
publish = true
"#,
    );
    let error = context.run_release().failure().to_string();
    assert!(
        error.contains("Remove `publish = true` from its `[[package]]` section"),
        "unexpected error: {error}"
    );

    // A `[[package]]` section that doesn't set `publish` doesn't ask to publish the
    // package, even if it inherits `publish = true` from `[workspace]`.
    context.write_release_plz_toml(
        r#"
[workspace]
publish = true

[[package]]
name = "private"
"#,
    );
    let outcome = context.run_release().success();
    // `private` is skipped because it's unpublishable.
    outcome.stdout(release_stdout("published", "published-v0.1.0", "0.1.0"));
}

/// How [`CARGO_WRAPPER`] and the registry behave during the release.
#[cfg(unix)]
#[derive(Debug)]
enum Scenario {
    /// `cargo publish` confirms that the package is in the registry.
    Confirmed,
    /// `cargo publish` doesn't print the `Published` status,
    /// like a Cargo whose wait for the package timed out.
    Unconfirmed,
    /// `cargo publish` confirms the package, but Cargo resolves dependencies from a
    /// mirror of the registry, which catches up only after the first failed check
    /// following publication.
    LaggingMirror,
    /// `cargo publish` confirms the package, and Cargo resolves dependencies from a
    /// local directory, which never receives the published package.
    VendoredSource,
}

/// Cargo wrapper that records the subcommands run by release-plz
/// and simulates the [`Scenario`] passed in `SCENARIO`.
#[cfg(unix)]
const CARGO_WRAPPER: &str = r#"#!/bin/sh
echo "$1" >> "$WRAPPER_DIR/calls"
if [ "$1" = info ] && [ "$SCENARIO" = LaggingMirror ] && grep -qx publish "$WRAPPER_DIR/calls" && [ ! -f "$WRAPPER_DIR/mirror_updated" ]; then
    "$REAL_CARGO" "$@"
    status=$?
    if [ "$status" = 0 ]; then
        echo 'mirror unexpectedly contains the new package' >&2
        exit 1
    fi
    git -C "$WRAPPER_DIR/mirror" pull --ff-only >&2 || exit 1
    touch "$WRAPPER_DIR/mirror_updated"
    exit "$status"
fi
if [ "$1" = publish ]; then
    "$REAL_CARGO" "$@" 2> "$WRAPPER_DIR/publish_stderr"
    status=$?
    if [ "$SCENARIO" = Unconfirmed ]; then
        grep -v Published "$WRAPPER_DIR/publish_stderr" >&2
    else
        cat "$WRAPPER_DIR/publish_stderr" >&2
    fi
    exit $status
fi
exec "$REAL_CARGO" "$@"
"#;

/// Release a new project through [`CARGO_WRAPPER`] in the given `scenario` and return
/// the `cargo info` and `cargo publish` subcommands run by release-plz, in order.
#[cfg(unix)]
async fn release_cargo_calls(scenario: Scenario) -> Vec<String> {
    let context = TestContext::new().await;
    let wrapper_dir = Utf8TempDir::new().unwrap();
    let cargo = wrapper_dir.path().join("cargo");
    fs_err::write(&cargo, CARGO_WRAPPER).unwrap();
    crate::helpers::make_executable(&cargo);

    let index = context.gitea.cargo_index_url();
    let replacement = match scenario {
        Scenario::Confirmed | Scenario::Unconfirmed => None,
        Scenario::LaggingMirror => {
            let mirror = wrapper_dir.path().join("mirror");
            assert_cmd::Command::new("git")
                .args(["clone", &index, mirror.as_str()])
                .assert()
                .success();
            let mirror_url = url::Url::from_directory_path(&mirror).unwrap();
            Some(format!("registry = {:?}", mirror_url.as_str()))
        }
        Scenario::VendoredSource => {
            let vendor = wrapper_dir.path().join("vendor");
            fs_err::create_dir(&vendor).unwrap();
            // If release-plz waited for the package to appear in the directory,
            // fail after a few seconds instead of the default 30 minutes.
            context.write_release_plz_toml("[workspace]\npublish_timeout = \"10s\"\n");
            Some(format!("directory = {:?}", vendor.as_str()))
        }
    };
    if let Some(replacement) = replacement {
        // The source name deliberately differs from the registry name: Cargo
        // matches replacements by index URL, not by registry name.
        context.append_cargo_config(&format!(
            "\n[source.origin]\nregistry = {index:?}\nreplace-with = \"replacement\"\n\
             [source.replacement]\n{replacement}\n"
        ));
        context.push_all_changes("replace registry source");
    }

    context
        .release_command()
        .env("CARGO", &cargo)
        .env("REAL_CARGO", env!("CARGO"))
        .env("WRAPPER_DIR", wrapper_dir.path())
        .env("SCENARIO", format!("{scenario:?}"))
        .assert()
        .success();

    if !matches!(scenario, Scenario::Unconfirmed) {
        let stderr = fs_err::read_to_string(wrapper_dir.path().join("publish_stderr")).unwrap();
        assert!(stderr.contains("Published"), "{stderr}");
    }
    let calls = fs_err::read_to_string(wrapper_dir.path().join("calls")).unwrap();
    calls
        .lines()
        .filter(|subcommand| ["info", "publish"].contains(subcommand))
        .map(str::to_string)
        .collect()
}

#[cfg(unix)]
#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_trusts_cargo_publish_confirmation() {
    // The first `cargo info` checks whether the package was already published.
    assert_eq!(
        release_cargo_calls(Scenario::Confirmed).await,
        ["info", "publish"]
    );
}

#[cfg(unix)]
#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_waits_for_package_if_cargo_publish_does_not_confirm() {
    assert_eq!(
        release_cargo_calls(Scenario::Unconfirmed).await,
        ["info", "publish", "info"]
    );
}

#[cfg(unix)]
#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_waits_for_mirror_after_cargo_publish_confirms() {
    assert_eq!(
        release_cargo_calls(Scenario::LaggingMirror).await,
        ["info", "publish", "info", "info"]
    );
}

#[cfg(unix)]
#[tokio::test]
#[cfg_attr(not(feature = "docker-tests"), ignore = "requires Docker")]
async fn release_trusts_cargo_publish_confirmation_with_vendored_sources() {
    // The directory never receives the package, so release-plz must not wait for it.
    assert_eq!(
        release_cargo_calls(Scenario::VendoredSource).await,
        ["info", "publish"]
    );
}
