---
toc_max_heading_level: 4
---

# Configuration

This section describes how you can customize the behavior of release-plz
with the `release-plz.toml` file.

This configuration file is optional — release-plz is designed to work out of the box,
with decent defaults.

:::tip
If you are just trying out release-plz, you can skip this section and come back to it later.
If you are using release-plz to release important projects, make sure to check the
[`release_always`](#the-release_always-field) field.
:::

Release-plz looks for the configuration file in the directory where you run it,
checking these paths in order and using the first one that exists:

1. `release-plz.toml`
2. `.release-plz.toml`
3. `.config/release-plz.toml`

## Example

Here's an example configuration file for a cargo workspace.
`package_a`, `package_b` and `package_c` override some fields from the default configuration `[workspace]`,
while the other packages inherit the default configuration.

```toml
[workspace]
allow_dirty = true # allow updating repositories with uncommitted changes
changelog_update = false # disable changelog updates
dependencies_update = true # update dependencies with `cargo update`
git_release_enable = false # disable GitHub/Gitea releases
pr_branch_prefix = "release-plz-" # PR branch prefix
pr_labels = ["release"] # add the `release` label to the release Pull Request
publish_allow_dirty = true # add `--allow-dirty` to `cargo publish`
semver_check = false # disable API breaking changes checks
publish_timeout = "10m" # set a timeout for `cargo publish`
release_commits = "^feat:" # prepare release only if at least one commit matches a regex

[[package]] # the double square brackets define a TOML table array
name = "package_a"
changelog_include = ["package_b"] # include commits from `package_b` in the changelog
changelog_path = "docs/CHANGELOG.md" # use a custom changelog path for `package_a`
changelog_update = true # enable changelog update for `package_a`
git_release_enable = true # enable GitHub/Gitea releases for `package_a`
publish = false # disable `cargo publish` for `package_a`

[[package]]
name = "package_b"
semver_check = true # enable semver_check for `package_b`
semver_check_features = [[], ["default"]] # check the API without features and with the default ones
publish_no_verify = true # add `--no-verify` to `cargo publish` for `package_b`
publish_features = ["a", "b"] # add `--features=a,b` to `cargo publish` for `package_b`
publish_all_features = true # add `--all-features` to `cargo publish` for `package_b`

[[package]]
name = "package_c"
release = false # don't process this package

[changelog]
protect_breaking_commits = true # always include commits with breaking changes in the changelog
```

## Reference

The configuration file is written in the [TOML](https://toml.io/) format and consists of
the following sections:

- [`[workspace]`](#the-workspace-section) — Configuration applied to all packages by default.
  - [`allow_dirty`](#the-allow_dirty-field) — Update dirty working directories.
  - [`changelog_config`](#the-changelog_config-field) — Path to the [git-cliff] configuration file.
  - [`changelog_path`](#the-changelog_path-field) — Changelog path.
  - [`changelog_update`](#the-changelog_update-field) — Update changelog.
  - [`dependencies_update`](#the-dependencies_update-field) — Update all dependencies.
  - [`custom_major_increment_regex`](#the-custom_major_increment_regex-field)
    — Custom regex for major version increments.
  - [`custom_minor_increment_regex`](#the-custom_minor_increment_regex-field)
    — Custom regex for minor version increments.
  - [`features_always_increment_minor`](#the-features_always_increment_minor-field)
    — Features increment minor in `0.x` versions.
  - [`git_release_enable`](#the-git_release_enable-field) — Enable git release.
  - [`git_release_name`](#the-git_release_name-field) — Customize git release name pattern.
  - [`git_release_body`](#the-git_release_body-field) — Customize git release body pattern.
  - [`git_release_type`](#the-git_release_type-field) — Publish mode for git release.
  - [`git_release_draft`](#the-git_release_draft-field) — Publish git release as draft.
  - [`git_release_latest`](#the-git_release_latest-field) — Publish git release as latest.
  - [`git_tag_enable`](#the-git_tag_enable-field) — Enable git tag.
  - [`git_tag_name`](#the-git_tag_name-field) — Customize git tag pattern.
  - [`git_release_generate_notes`](#the-git_release_generate_notes-field) — Generate release notes server-side.
  - [`git_only`](#the-git_only-field) — Use git tags instead of cargo registry.
  - [`pr_branch_prefix`](#the-pr_branch_prefix-field) — Release PR branch prefix.
  - [`pr_draft`](#the-pr_draft-field) — Open the release Pull Request as a draft.
  - [`pr_name`](#the-pr_name-field) — Customize the name of the release Pull Request.
  - [`pr_body`](#the-pr_body-field) — Customize the body of the release Pull Request.
  - [`pr_labels`](#the-pr_labels-field) — Add labels to the release Pull Request.
  - [`publish`](#the-publish-field) — Publish to cargo registry.
  - [`publish_allow_dirty`](#the-publish_allow_dirty-field) — Package dirty directories.
  - [`publish_no_verify`](#the-publish_no_verify-field) — Don't verify package build.
  - [`publish_features`](#the-publish_features-field) — List of features to pass to `cargo publish`.
  - [`publish_all_features`](#the-publish_all_features-field) — Pass `--all-features` to `cargo publish`.
  - [`publish_timeout`](#the-publish_timeout-field) — `cargo publish` timeout.
  - [`release`](#the-release-field) - Enable the processing of the packages.
  - [`release_always`](#the-release_always-field) - Release always or when you merge the release PR
    only.
  - [`release_commits`](#the-release_commits-field) - Customize which commits trigger a release.
  - [`max_analyze_commits`](#the-max_analyze_commits-field) - Limit commit analysis for unpublished
    packages.
  - [`repo_url`](#the-repo_url-field) — Repository URL.
  - [`semver_check`](#the-semver_check-field) — Run [cargo-semver-checks].
  - [`semver_check_features`](#the-semver_check_features-field) — Feature sets to check with
    [cargo-semver-checks].
- [`[[package]]`](#the-package-section) — Package-specific configurations.
  - [`name`](#the-name-field) — Package name. *(Required)*.
  - [`changelog_include`](#the-changelog_include-field) — Include commits from other packages.
  - [`changelog_path`](#the-changelog_path-field-package-section) — Changelog path.
  - [`changelog_update`](#the-changelog_update-field-package-section) — Update changelog.
  - [`custom_major_increment_regex`](#the-custom_major_increment_regex-field-package-section)
    — Custom regex for major version increments.
  - [`custom_minor_increment_regex`](#the-custom_minor_increment_regex-field-package-section)
    — Custom regex for minor version increments.
  - [`features_always_increment_minor`](#the-features_always_increment_minor-field-package-section)
    — Features increment minor in `0.x` versions.
  - [`git_release_enable`](#the-git_release_enable-field-package-section) — Enable git release.
  - [`git_release_name`](#the-git_release_name-field-package-section) — Customize git release name pattern.
  - [`git_release_body`](#the-git_release_body-field-package-section) — Customize git release body pattern.
  - [`git_release_type`](#the-git_release_type-field-package-section) — Git release type.
  - [`git_release_draft`](#the-git_release_draft-field-package-section) — Publish git release as draft.
  - [`git_release_latest`](#the-git_release_latest-field-package-section) — Publish git release as latest.
  - [`git_tag_enable`](#the-git_tag_enable-field-package-section) — Enable git tag.
  - [`git_tag_name`](#the-git_tag_name-field-package-section) — Customize git tag pattern.
  - [`git_release_generate_notes`](#the-git_release_generate_notes-field-package-section) — Generate
    release notes server-side.
  - [`git_only`](#the-git_only-field-package-section) — Use git tags instead of cargo registry.
  - [`publish`](#the-publish-field-package-section) — Publish to cargo registry.
  - [`publish_allow_dirty`](#the-publish_allow_dirty-field-package-section) — Package dirty directories.
  - [`publish_no_verify`](#the-publish_no_verify-field-package-section) — Don't verify package build.
  - [`publish_features`](#the-publish_features-field-package-section) — List of
    features to pass to `cargo publish`.
  - [`publish_all_features`](#the-publish_all_features-field-package-section)
    — Pass `--all-features` to `cargo publish`.
  - [`release`](#the-release-field-package-section) - Enable the processing of this package.
  - [`replacements`](#the-replacements-field) - Update the version in other files.
  - [`semver_check`](#the-semver_check-field-package-section) — Run [cargo-semver-checks].
  - [`semver_check_features`](#the-semver_check_features-field-package-section) — Feature sets
    to check with [cargo-semver-checks].
  - [`version_group`](#the-version_group-field) — Align eligible packages to a shared version.
- [`[changelog]`](#the-changelog-section) — Changelog configuration.
  - [`header`](#the-header-field) — Changelog header.
  - [`body`](#the-body-field) — Changelog body.
  - [`trim`](#the-trim-field) — Trim the changelog body.
  - [`protect_breaking_commits`](#the-protect_breaking_commits-field) — Never skip commits
    with breaking changes.
  - [`tag_pattern`](#the-tag_pattern-field) — Regex of tags to include in the changelog.
  - [`sort_commits`](#the-sort_commits-field) — How to sort commits.
  - [`commit_preprocessors`](#the-commit_preprocessors-field) — Manipulate commit messages.
  - [`link_parsers`](#the-link_parsers-field) — Parse links in commit messages.
  - [`commit_parsers`](#the-commit_parsers-field) — Organize commits into sections.

:::note
The release-plz-rendered template fields `git_release_name`, `git_release_body`,
`git_tag_name`, `pr_name`, and `pr_body` use Tera 2. Changelog templates configured
through `changelog` or `changelog_config` are rendered by git-cliff, which still uses Tera 1.
:::

### The `[workspace]` section

Defines the global configuration, applied to all packages by default.
This section is optional, as well as all its fields.

Here's an example configuration:

```toml
[workspace]
allow_dirty = true # allow updating repositories with uncommitted changes
changelog_config = "config/git-cliff.toml"
changelog_update = false
dependencies_update = true # update dependencies with `cargo update`
git_release_enable = true
pr_branch_prefix = "feat-pr-" # Release PR branch prefix
publish_allow_dirty = true
publish_no_verify = false
repo_url = "https://github.com/<owner>/<repo>"
semver_check = false
```

#### The `allow_dirty` field

- If `true`, allow release-plz to update dirty working directories.
  A directory is considered dirty if it contains uncommitted changes.
  The uncommitted changes will be part of the update.
- If `false`, release-plz returns an error if the repository contains uncommitted changes. *(Default)*.

:::caution
This field is different from the `allow-dirty` flag of the `release-plz release` command.
This field only affects the `release-plz update` and `release-plz release-pr` command.
:::

#### The `changelog_config` field

Path to the [git-cliff] configuration file.
If unspecified, release-plz uses the [keep a changelog](https://keepachangelog.com/en/1.1.0/) format.

:::warning
This field is deprecated.
Instead of specifying a `git-cliff` configuration file,
use the [changelog](#the-changelog-section) section instead.

> Why do you prefer having a `changelog` section in the `release-plz.toml` file,
> instead of having the changelog configuration in the `git-cliff.toml` file?

The `git-cliff.toml` contains many options that release-plz doesn't use.
To avoid confusion, release-plz has a `[changelog]` section,
containing only the options it uses.

Ideally, release-plz users shouldn't need to read the `git-cliff` documentation
to customize their changelog.
:::

#### The `changelog_path` field

By default, release-plz looks for the changelog in the `CHANGELOG.md` file
of the same directory of the `Cargo.toml` of the package:

```txt
.
├── src/
├── CHANGELOG.md
└── Cargo.toml
```

If the changelog is in a different location, you can specify it with this field.
For example, use it to [share a single changelog](./extra/single-changelog.md#all-packages)
between all packages.

This field is relative to the root `Cargo.toml` file.
In GitHub Actions, this is the root of the repository.

This field can be overridden in the [`[package]`](#the-package-section) section.

#### The `changelog_update` field

- If `true`, update the changelog of the crates. *(Default)*.
- If `false`, don't update changelogs.

This field can be overridden in the [`[package]`](#the-package-section) section.

#### The `dependencies_update` field

- If `true`, update all the dependencies in the `Cargo.lock` file by running `cargo update`.
- If `false`, only update the workspace packages by running `cargo update --workspace`. *(Default)*.

#### The `custom_major_increment_regex` field

Same as the [`custom_minor_increment_regex`](#the-custom_minor_increment_regex-field), but for major
version increments.

A matching commit triggers a major increment even for `0.x` versions (for example, `0.2.3` becomes
`1.0.0`).

#### The `custom_minor_increment_regex` field

A custom regex pattern to match commit types that should trigger a minor version increment.
This is useful when you use non-conventional commit prefixes (like emoji prefixes) and want to
control which commits bump the minor version.

- If the commit message is a conventional commit, the regex is matched against the commit type
  (the part before the `:` in a commit message).
- If the commit message is not a conventional commit, the regex is matched against the entire commit
  message.

Example:

```toml
[workspace]
custom_minor_increment_regex = "^minor|^enhancement|^🎉"
```

With this configuration, commits like `minor: add feature`, `enhancement: new capability`,
or `🎉: exciting change` will trigger a minor version bump instead of a patch bump.

This field can be overridden in the [`[package]`](#the-package-section) section.

#### The `features_always_increment_minor` field

- If `true`, feature commits will always bump the minor version, even in 0.x releases.
- If `false` (default), feature commits will only bump the minor version starting with 1.x releases.

:::warning
This option violates the Cargo SemVer
[rules](https://doc.rust-lang.org/cargo/reference/semver.html) because the transition from
`0.x` to `0.(x+1)` is used for breaking changes.
Instead, new features for `0.x` should bump the version from `0.x.y` to `0.x.(y+1)`.
:::

#### The `git_release_enable` field

- If `true`, release-plz creates a git release for the created tag. *(Default)*.
- If `false`, release-plz doesn't create a git release.

The supported git releases are:

- [GitHub](https://docs.github.com/en/repositories/releasing-projects-on-github/managing-releases-in-a-repository)
- [Gitea](https://docs.gitea.com/)
- [GitLab](https://docs.gitlab.com/ee/user/project/releases/)

#### The `git_release_name` field

[Tera template](https://keats.github.io/tera/#template) of the git release name that
release-plz creates.
Use this to customize the git release name pattern.

By default, it's:

- `"{{ package }}-v{{ version }}"` for workspaces containing more than one public package.
- `"v{{ version }}"` for projects containing a single crate or
  workspaces containing just one public package.

Where:

- `{{ package }}` is the name of the package.
- `{{ version }}` is the new version of the package.

#### The `git_release_body` field

[Tera template](https://keats.github.io/tera/#template) of the git release body that
release-plz creates.
Use this to customize the git release body pattern.

By default, it's `"{{ changelog }}"`.

In `git_release_body`, you can use the following variables:

- `{{ changelog }}`: the changelog body of the new release.
- `{{ package }}`: the name of the package.
- `{{ version }}`: the new version of the package.
- `{{ remote.contributors }}`: array of contributors.
  I.e. the username of the authors of the PRs present in the changelog.
  This means that your commit messages should contain the PR number, e.g. `(#123)`
  or `([#1421](https://github.com/me/proj/pull/1421))`.

:::tip
To list the contributors at the end of the release you can do the following:

```toml
git_release_body = """
{{ changelog }}
{% if remote.contributors %}
### Contributors
{% for contributor in remote.contributors %}
* @{{ contributor.username }}
{% endfor %}
{% endif %}
"""
```

:::

#### The `git_release_type` field

Define whether to label the release as production or non-production ready.
Supported values are:

- `"prod"`: will mark the release as ready for production. *(Default)*.
- `"pre"`: will mark the release as not ready for production (pre-release).
- `"auto"`:
  - if there's a SemVer pre-release in the version (e.g. `v1.0.0-rc1`), will mark the release as
    not ready for production (pre-release).
  - if there isn't a semver pre-release in the version (e.g. `v1.0.0`), will mark the release as
    ready for production.

*(GitHub, Gitea only)*.

#### The `git_release_draft` field

- If `true`, release-plz creates the git release as draft (unpublished).
- If `false`, release-plz publishes the created git release. *(Default)*.

*(GitHub, Gitea only)*.

#### The `git_release_latest` field

- If `true`, release-plz creates the git release as latest. *(Default)*.
- If `false`, release-plz doesn't set the git release it creates as latest.

*(GitHub only)*. Gitea and GitLab do not support this feature.

:::warning
Drafts and prereleases cannot be set as latest.
:::

#### The `git_tag_enable` field

- If `true`, release-plz creates a git tag for the new package version. *(Default)*.
- If `false`, release-plz doesn't create a git tag.
  Note: you can't create a git release without a git tag.

#### The `git_tag_name` field

[Tera template](https://keats.github.io/tera/#template) of the git tags that release-plz creates.
Use this to customize the git tags name pattern.

By default, it's:

- `"{{ package }}-v{{ version }}"` for workspaces containing more than one public package.
- `"v{{ version }}"` for projects containing a single crate or
  workspaces containing just one public package.

Where:

- `{{ package }}` is the name of the package.
- `{{ version }}` is the new version of the package.

#### The `git_release_generate_notes` field

- If `true`, release notes will be generated server-side.
- If `false`, the release body will only contain the
  [`git_release_body`](#the-git_release_body-field) without the generated notes. *(Default)*.

*(GitHub only)*. Gitea and GitLab do not support this feature.

GitHub appends its generated notes after the body supplied by release-plz, including any
[`git_release_body`](#the-git_release_body-field) template. Set `git_release_body = ""`
to use only the generated notes.

#### The `git_only` field

Enable git-only mode, which determines package versions from git tags instead of the cargo registry.

- If `true`, release-plz will look for existing git tags to determine the current
  version, rather than checking the cargo registry. This is useful for packages that are not
  published to crates.io but still need version management.
- If `false`, release-plz uses the cargo registry to determine the current version. *(Default)*.

When `git_only` is enabled:

- The package will not be published to any cargo registry (`cargo publish` is skipped).
- Version detection is based on git tags matching the
  [`git_tag_name`](#the-git_tag_name-field) pattern.
- If no matching tag is found, the package is treated as an initial release.
- Packages with `publish = false` in their `Cargo.toml` are also released (tagged), since
  they don't need a cargo registry.

:::warning
In git-only mode `cargo publish` is skipped, so `publish` doesn't need to be set.
Setting `publish = true` together with `git_only = true` is an error.
:::

Example:

```toml
[workspace]
git_only = true
```

This field can be overridden in the [`[package]`](#the-package-section) section.

#### The `pr_name` field

[Tera template](https://keats.github.io/tera/#template) of pull request's name that
release-plz creates.

By default, it's:

- `chore({{ package }}): release v{{ version }}` for releasing only one package from a workspace with
multiple publishable packages.
  This happens when only one package changed.
- `chore: release v{{ version }}` for releasing either:
  - the only package of the project
  - multiple packages with the same version
- `chore: release` for releasing multiple packages with different versions.

Where:

- `{{ package }}` is the name of the package.
- `{{ version }}` is the new version of the package(s).

When using a custom template:

- `{{ base_branch }}` is always available and names the base branch for the current release-plz run.
- `{{ package }}` is populated only when releasing a single package.
- `{{ version }}` is populated only when releasing a single package or multiple packages with the
  same version.

In a workspace with multiple public packages, use `{% if <variable> %}` to check whether
`package` and `version` are set before using them. If the template renders an unset variable,
release-plz will fail.

To distinguish release PRs for different branches, include `{{ base_branch }}` in the title.
For example, when releasing packages with different versions on `release/0.1`, this template
renders as `release for release/0.1`.

```toml
[workspace]
pr_name = "release{% if package and version %} {{ package }} v{{ version }}{% endif %} for {{ base_branch }}"
```

release-plz still uses [`pr_branch_prefix`](#the-pr_branch_prefix-field) to find existing PRs.

#### The `pr_body` field

[Tera template](https://keats.github.io/tera/#template) of pull request's body that
release-plz creates.

By default it contains the summary of package updates, the changelog for each package, a section
for breaking changes, and a footer with credits for release-plz. If the text is longer than
65536 characters, the changelog isn't included.
This limit is imposed by Github.

Here is an example of how you can customize the PR body template:

```toml
[workspace]
pr_body = """
Base branch: {{ base_branch }}
{%- for release in releases %}
{% if release.title %}
### {{release.title}}
{% endif %}
Package: {{release.package}} {{release.previous_version}} -> {{release.next_version}}
{% if release.changelog %}
Changes:
{{release.changelog}}
{% endif %}
{% endfor -%}
"""
```

Where:

:::warning
`{{ release.title }}` and `{{ release.changelog }}` may be unset if the changelog could
not be parsed or it's not available. Please use `{% if <variable> %}` structures
to check for their existence.
:::

- `{{ base_branch }}` - the name of the base branch for the current release-plz run.
- `{{ releases }}` - an array with the update information of each package.
- `{{ release.title }}` - the changelog title containing a link to the release tag diff.
  *(Optional)*.
- `{{ release.package }}` - the name of the package being updated.
- `{{ release.changelog }}` - the generated changelog. *(Optional)*.
- `{{ release.previous_version }}` - the previous version of the package.
- `{{ release.next_version }}` - the version of the package being released.
- `{{ release.semver_check }}` - the semver check outcome.
  One of: "compatible", "incompatible", "skipped".
- `{{ release.breaking_changes }}` - the summary of the breaking changes of the package being
  released. *(Optional)*.

The default PR body template is the following:

````toml
[workspace]
pr_body = """
{% set changes %}
{%- for release in releases %}
{%- if release.changelog %}{% if releases | length > 1 %}
## `{{ release.package }}`
{% endif %}
<blockquote>

{% if release.title %}## {{ release.title }}
{% endif %}
{{ release.changelog }}
</blockquote>{% endif %}
{% endfor %}
{% endset %}

## 🤖 New release
{% for release in releases %}
* `{{ release.package }}`: {% if release.previous_version and release.previous_version != release.next_version %}{{ release.previous_version }} -> {% endif %}{{ release.next_version }}{% if release.semver_check == "incompatible" %} (⚠ API breaking changes){% elif release.semver_check == "compatible" %} (✓ API compatible changes){% endif %}
{%- endfor %}
{%- for release in releases %}{% if release.breaking_changes %}

### ⚠ `{{ release.package }}` breaking changes

```text
{{ release.breaking_changes }}
```{% endif %}{% endfor %}
{% if changes | trim %}
<details><summary><i><b>Changelog</b></i></summary><p>
{{ changes }}
</p></details>
{% endif %}
---
This PR was generated with [release-plz](https://github.com/release-plz/release-plz/).
"""
````

#### The `pr_branch_prefix` field

Prefix for the release PR branch. By default, it's set to: `release-plz-`

release-plz only manages release PRs whose branch starts with this prefix.

:::warning
Before changing the prefix, close the old release PR:
release-plz won't detect it anymore and will open a new one.
:::

#### The `pr_draft` field

- If `true`, release-plz creates the release PR as a draft.
- If `false`, release-plz creates the release PR as ready for review. *(Default)*.

#### The `pr_labels` field

Add labels to the Pull Request opened by release-plz.

Example:

```toml
[workspace]
pr_labels = ["release"] # add the `release` label to the release Pull Request
```

By default, release-plz doesn't add any label.
I.e. the `pr_labels` array is empty.

#### The `publish` field

Publish to cargo registry.

- If `true`, `release-plz` runs `cargo publish`. *(Default)*.
- If `false`, `release-plz` doesn't run `cargo publish`.

With this option disabled, release-plz will continue creating git tags.
However, note that release-plz will still use the cargo registry to check what's the latest
release, so you still need to run `cargo publish` by yourself.

#### The `publish_allow_dirty` field

Allow dirty working directories to be packaged.

- If `true`, `release-plz` adds the `--allow-dirty` flag to `cargo publish`.
- If `false`, `cargo publish` fails if your repository contains uncommitted changes. *(Default)*.

#### The `publish_no_verify` field

Don't verify the contents by building them.

- If `true`, `release-plz` adds the `--no-verify` flag to `cargo publish`.
- If `false`, `cargo publish` fails if your repository doesn't build. *(Default)*.

#### The `publish_features` field

Pass a list of features to use for verification by `cargo publish`.

- If set to a list of features (e.g. `["a", "b"]`), `release-plz` adds `--features=a,b` flag to
  `cargo publish`.
- If not set or if it is empty, no list of features will be passed to `cargo publish`.

If `publish_features` is set to `["a", "b"]` and
[`publish_all_features`](#the-publish_all_features-field) isn't `true`,
[cargo-semver-checks] enables the default features plus `a` and `b`, like `cargo publish`.
Since [cargo-semver-checks] can only enable features of the package itself:

- `package_name/feature` and `package_name?/feature` become `feature`.
- `dependency/feature` becomes `dependency` if `dependency` is an optional dependency and the
  package has a feature named after it, because `cargo publish` enables that feature.
- Other features of dependencies, such as `dependency?/feature` and features of required
  dependencies, are ignored.

If `publish_features` is not set or is empty and `publish_all_features` isn't `true`,
[cargo-semver-checks] enables all features except the ones that look unstable or internal, such
as `unstable`, `nightly` or features starting with `_`.

To check other features with [cargo-semver-checks], set
[`semver_check_features`](#the-semver_check_features-field), which takes precedence over
`publish_features` and `publish_all_features`.

#### The `publish_all_features` field

Whether to pass the `--all-features` to `cargo publish` when verifying.

- If `true`, `release-plz` adds the `--all-features` flag to `cargo publish`.
- If `false`, `release-plz` doesn't add the `--all-features` flag to `cargo publish`.

If `true` and [`semver_check_features`](#the-semver_check_features-field) isn't set,
[cargo-semver-checks] checks the API with all features enabled,
regardless of [`publish_features`](#the-publish_features-field).

#### The `publish_timeout` field

The timeout used when:

- publishing a crate, i.e. `cargo publish`.
- checking if a crate is published.

It's a string in the format `<duration><unit>`. E.g.:

- `30s` — 30 seconds
- `10m` — 10 minutes
- `1h` — 1 hour

Example:

```toml
[workspace]
publish_timeout = "10m"
```

By default, this timeout is set to `30m`.

This timeout is useful when there are some problems regarding the cargo
registry or local configuration, allowing to:

- avoid CI job to run forever.
- have a more precise error message.

#### The `release` field

Process the packages for the `update`, `release-pr`, and `release` commands.

- If `true`, all packages will be processed. *(Default)*.
- If `false`, no packages will be processed.
  Release-plz doesn't update the package, and doesn't release it (i.e. cargo publish, git tag
  and github/gitea/gitlab release).
  Release-plz ignores all packages.

Setting `release` as `false` at the workspace level,
is useful in big workspaces, where you don't want release-plz to manage all crates.
You can set `release` as `true` only in the packages you want release-plz to handle, by overriding
this configuration at the [`[[package]]`](#the-package-section) level.

Example:

```toml
[workspace]
release = false
```

#### The `release_always` field

- If true, `release-plz release` will try to release your packages every time you run it
  (e.g. on every commit in the main branch). *(Default)*.

  :::warning
  In this case, every package is published as soon as you commit it.
  Also, if you merge your PRs with the
  [squash](https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/incorporating-changes-from-a-pull-request/about-pull-request-merges#squash-and-merge-your-commits)
  strategy, there could be a race condition if you merge a PR before `release-plz release`
  finished on the main branch. For more info about this issue, see
  [what commit is released](./usage/release.md#what-commit-is-released).
  :::

- If false, `release-plz release` will try to release your packages only when you merge the
  release PR.
  Use `release_always = false` if you want to commit your packages and publish them later,
  instead of publishing them as soon as you commit them.
  :::info
  To do this, release-plz checks if the latest commit is
  [associated](https://docs.github.com/en/rest/commits/commits?apiVersion=2022-11-28#list-pull-requests-associated-with-a-commit)
  to a release PR.
  To determine if a PR is a release-pr, release-plz will check if the branch of the PR starts with
  `release-plz-`. So if you want to create a PR that should trigger a release
  (e.g. when you fix the CI), use this branch name format (e.g. `release-plz-fix-ci`).
  :::
  :::info
  The release pr is opened only when a file of the package is updated.
  To verify your packaged files, run `cargo package --list`.
  :::

Example:

```toml
[workspace]
release_always = false
```

:::info
Supported on GitHub only.
Gitea should work when they implement the
`/repos/{owner}/{repo}/commits/{sha}/pull`
API (maybe in Gitea 1.22?).
:::

#### The `release_commits` field

In `release-plz update` and `release-plz release-pr`, `release-plz` bumps the version and updates
the changelog of the package only if at least one of the commits matches the `release_commits`
regex.

For packages in a [`version_group`](#the-version_group-field), a matching commit in any member
allows all packages in the group to update, even if their own commits do not match.

You can use this if you think it is too noisy to raise PRs on every commit.

Examples:

- With `release_commits = "^feat[(:]"`, release-plz will update the package only if there's a new feature.
  The regex matches strings starting with `feat:` or `feat(`.
- With `release_commits = "^(feat|docs)[(:]`, release-plz will update the package only if there's a
  new feature or a documentation change.

By default, release-plz updates the package on every commit.

:::warning
The filtered commits are still included in the changelog.
To exclude certain commits from the changelog, use the [commit_parsers](#the-commit_parsers-field) field.
:::

#### The `max_analyze_commits` field

Maximum number of commits to analyze when the package hasn't been published yet (i.e. there is no
release in the registry).

- Default: `1000`.
- This limit is ignored for packages that already have a release in the registry.

If your first release needs to scan a longer history, increase this value.

#### The `repo_url` field

GitHub/Gitea repository URL where your project is hosted.
It is used to generate the changelog release link and open the PR.
Normally, you don't need to set this field,
because release-plz defaults to the URL of the default git remote.

#### The `semver_check` field

With this field, you can tell release-plz to run [cargo-semver-checks] to check
API breaking changes of your package:

- If `true`, run it. *(Default)*.
- If `false`, don't run it.

:::info
[cargo-semver-checks] only works with packages containing a library.
:::

By default, the features to check depend on [`publish_features`](#the-publish_features-field).
To choose other features, see [`semver_check_features`](#the-semver_check_features-field).

This field can be overridden in the [`[package]`](#the-package-section) section.

#### The `semver_check_features` field

Sets of features to check with [cargo-semver-checks], instead of the
[publish features](#the-publish_features-field).
Release-plz runs [cargo-semver-checks] once per set, enabling only the features of the set, like
`cargo check --no-default-features --features=...`.
`default` enables the default features, if any.

Use this field to:

- Check APIs that exist only without some features, e.g. with `#[cfg(not(feature = "std"))]`.
- Check several combinations of features.
- Skip features that your CI can't build, e.g. because they need a toolkit that isn't installed.

Example:

```toml
[[package]]
name = "my_package"
# Check the API without features, with the default features,
# and with the `std` and `serde` features.
semver_check_features = [[], ["default"], ["std", "serde"]]
```

Release-plz reports API breaking changes if any set has them.
When checking more than one set, each report of breaking changes starts with the features of its
set, e.g. `Features: std, serde` or `Features: (none)` for the empty set.

Release-plz passes the feature names to [cargo-semver-checks] as they are, so each package
checked with this field must have the features of every set, except `default`.
In the `[workspace]` section, only use sets that every package supports, such as `[]` and
`["default"]`.

If not set, the features to check depend on [`publish_features`](#the-publish_features-field)
and [`publish_all_features`](#the-publish_all_features-field).
This field can't be an empty list: to disable the check, set
[`semver_check = false`](#the-semver_check-field).

This field can be overridden in the [`[package]`](#the-package-section) section.

### The `[[package]]` section

In this section, you can override some of the `workspace` fields for specific packages.

Here's an example configuration where we override the configuration of the `my_package` package:

```toml
[[package]]
name = "my_package"
changelog_path = "docs/CHANGELOG.md"
semver_check = false
changelog_update = false
git_release_enable = true
publish = true
publish_allow_dirty = true
publish_no_verify = true
```

#### The `name` field

Name of the package to which the configuration applies.
*(Required field)*.

#### The `changelog_include` field

By default, release-plz populates the changelog of a package with commits
containing changes in files of the package directory.
You can use the `changelog_include` field to include commits that belong to other packages.
For example, the changelog of the `release-plz` package of this repository
includes commits of the `release_plz_core` package, because they affect the
`release-plz` package, too.

The included commits release the package, but bump its version at most by a
patch (a prerelease increment for prerelease versions), as when a local
dependency of the package changes.

Example:

```toml
changelog_include = ["release_plz_core"]
```

#### The `changelog_path` field (`package` section)

Overrides the [`workspace.changelog_path`](#the-changelog_path-field) field.

#### The `changelog_update` field (`package` section)

- If `true`, update the changelog of this package. *(Default)*.
- If `false`, don't.

#### The `custom_major_increment_regex` field (`package` section)

Overrides the [`workspace.custom_major_increment_regex`](#the-custom_major_increment_regex-field)
field.

#### The `custom_minor_increment_regex` field (`package` section)

Overrides the [`workspace.custom_minor_increment_regex`](#the-custom_minor_increment_regex-field)
field.

#### The `features_always_increment_minor` field (`package` section)

Overrides the [`workspace.features_always_increment_minor`](#the-features_always_increment_minor-field)
field.

#### The `git_release_enable` field (`package` section)

Overrides the [`workspace.git_release_enable`](#the-git_release_enable-field) field.

#### The `git_release_name` field (`package` section)

Overrides the [`workspace.git_release_name`](#the-git_release_name-field) field.

#### The `git_release_body` field (`package` section)

Overrides the [`workspace.git_release_body`](#the-git_release_body-field) field.

#### The `git_release_type` field (`package` section)

Overrides the [`workspace.git_release_type`](#the-git_release_type-field) field.

#### The `git_release_draft` field (`package` section)

Overrides the [`workspace.git_release_draft`](#the-git_release_draft-field) field.

#### The `git_release_latest` field (`package` section)

Overrides the [`workspace.git_release_latest`](#the-git_release_latest-field) field.

#### The `git_tag_enable` field (`package` section)

Overrides the [`workspace.git_tag_enable`](#the-git_tag_enable-field) field.

#### The `git_tag_name` field (`package` section)

Overrides the [`workspace.git_tag_name`](#the-git_tag_name-field) field.

#### The `git_release_generate_notes` field (`package` section)

Overrides the [`workspace.git_release_generate_notes`](#the-git_release_generate_notes-field) field.

#### The `git_only` field (`package` section)

Overrides the [`workspace.git_only`](#the-git_only-field) field.

#### The `publish` field (`package` section)

Overrides the [`workspace.publish`](#the-publish-field) field.

#### The `publish_allow_dirty` field (`package` section)

Overrides the
[`workspace.publish_allow_dirty`](#the-publish_allow_dirty-field) field.

#### The `publish_no_verify` field (`package` section)

Overrides the [`workspace.publish_no_verify`](#the-publish_no_verify-field) field.

#### The `publish_features` field (`package` section)

Overrides the [`workspace.publish_features`](#the-publish_features-field) field.

#### The `publish_all_features` field (`package` section)

Overrides the [`workspace.publish_all_features`](#the-publish_all_features-field) field.

#### The `release` field (`package` section)

Overrides the [`workspace.release`](#the-release-field) field.

#### The `replacements` field

Search and replace text in files when release-plz changes the version of the package.
Use it to keep the version in files that release-plz doesn't know,
for example `CITATION.cff`, or the `package.json` file of a JavaScript package in a Rust workspace.

`replacements` is an array of tables, available in the `[[package]]` section only.
Each table has these fields:

- `file`: path of the file to edit, relative to the directory of the workspace `Cargo.toml` file.
  Use `/` as path separator.
  The path can contain `..`, but the file must be inside the git repository.
  This includes the target of a symbolic link.
- `search`: [regex](https://docs.rs/regex/latest/regex/#syntax) that matches the text to replace.
  `^` and `$` match at the start and at the end of each line, `\A` and `\z` of the file.
- `replace`: the new text. It is a [Tera](https://keats.github.io/tera/docs/) template.
  The available variables are:
  - `package`: name of the package.
  - `version`: new version of the package.
  - `previous_version`: version of the package before the update.
    If the version in the `Cargo.toml` file was already changed before you ran release-plz,
    it is the last released version.
  - `date`: date of the release, in the `YYYY-MM-DD` format.
    It is the current UTC date, or the value of the `--release-date` option.

  You can use the capture groups of `search` with the `${1}` or `${name}` syntax.
  A group that doesn't exist is replaced with an empty text.
  To write a literal `$`, write `$$`.
- `min` (optional, default: `1`): minimum number of matches of `search` in the file.
- `max` (optional, default: no maximum): maximum number of matches of `search` in the file.
- `exactly` (optional): exact number of matches of `search` in the file.
  It cannot be used together with `min` or `max`.

Example: update the version and the date of a `CITATION.cff` file:

```toml
[[package]]
name = "my_package"
replacements = [
  { file = "CITATION.cff", search = "^version: .*$", replace = "version: {{ version }}", exactly = 1 },
  { file = "CITATION.cff", search = "^date-released: .*$", replace = "date-released: {{ date }}", exactly = 1 },
]
```

Example: update the version of the JavaScript package `web`.
The `package-lock.json` file contains it two times, next to the versions of the dependencies:

```toml
[[package]]
name = "my_package"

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
```

The `release-plz update` and `release-plz release-pr` commands apply the replacements of each
package that they release. The replacements of one package run in the order of the configuration.

Release-plz can apply the replacements again while the package is not published.
Do not put the old version in `search`. Match any version instead.
If you or a merged release PR already changed the version, and the changelog contains it, release-plz
skips the replacements that use `date`. Without a changelog, `date` is always the date of the run.

Release-plz checks the replacements before it edits any file.
If a file doesn't exist or the number of matches is wrong, it stops with an error and edits no file.
A replacement in a `Cargo.toml` or changelog file is checked again after release-plz updates that file.
If this second check fails, the manifests and the changelogs are already updated.
The `release-plz release-pr` command doesn't see the untracked files that git ignores.

#### The `semver_check` field (`package` section)

- If `true`, run [cargo-semver-checks] for this package.
- If `false`, don't.

By default, release-plz runs [cargo-semver-checks] if the package is a library.

#### The `semver_check_features` field (`package` section)

Overrides the [`workspace.semver_check_features`](#the-semver_check_features-field) field.

[cargo-semver-checks]: https://github.com/obi1kenobi/cargo-semver-checks
[git-cliff]: https://git-cliff.org

#### The `version_group` field

The name of a group of packages that share a version. For packages eligible
for an update, release-plz uses the highest next version in the group. A package
without changes contributes its current version to that calculation and can
still be bumped to match the group. A package already at the selected version
does not need a version bump.

:::tip
Think of this as having a `Cargo.toml` workspace version shared among subgroups of packages
instead of the entire workspace.
:::

In this example, `release-plz update` and `release-plz release-pr` calculate a
shared version for `aaa` and `bbb`. Packages outside the group are not included
in its version calculation.

```toml
[[package]]
name = "aaa"
version_group = "group1"

[[package]]
name = "bbb"
version_group = "group1"
```

The table assumes the default version bump rules. Each package declares its
own version in `Cargo.toml`, and neither depends on the other.

| `aaa` before | `bbb` before (unchanged) | Change in `aaa` | `aaa` after | `bbb` after |
| --- | --- | --- | --- | --- |
| `0.1.0` | `0.2.0` | Fix | `0.2.0` | `0.2.0` (no bump) |
| `0.1.0` | `0.1.0` | Breaking change | `0.2.0` | `0.2.0` (bumped) |

For a package with `version.workspace = true`, the next workspace version takes
precedence over the group version. If only `aaa` inherits the workspace version
`0.1.0` in the first row, the fix bumps `aaa` to `0.1.1` and `bbb` stays at `0.2.0`.

Group membership does not enable releases for packages excluded from processing
by [`release`](#the-release-field-package-section). If you use
[`release_commits`](#the-release_commits-field), a matching commit in any member
makes the group eligible for the usual update checks.

### The `[changelog]` section

Here's an example configuration, more customization examples available in the
[Examples](./changelog/examples.md) section.

```toml
[changelog]
header = "# Changelog"
body = "Body"
trim = true
protect_breaking_commits = true
sort_commits = "newest"

commit_preprocessors = [
  # remove issue numbers from commits
  { pattern = '\((\w+\s)?#([0-9]+)\)', replace = "" },
]

commit_parsers = [
    { message = "^.*: add", group = "Added" },
    { message = "^.*: support", group = "Added" },
    { message = "^.*: remove", group = "Removed" },
    { message = "^.*: delete", group = "Removed" },
    { message = "^test", group = "Fixed" },
    { message = "^fix", group = "Fixed" },
    { message = "^.*: fix", group = "Fixed" },
    { message = "^.*", group = "Changed" },
]

postprocessors = [
    # Format the rendered changelog using `dprint`
    { pattern = ".*", replace = "dprint fmt --stdin md" }
]

link_parsers = [
    { pattern = "RFC(\\d+)", text = "ietf-rfc$1", href = "https://datatracker.ietf.org/doc/html/rfc$1"}
]
```

You can find the default configuration and some alternative templates in the
[changelog examples docs](./changelog/examples.md#release-plz-default).

#### The `header` field

Text at the beginning of the changelog.

Default:

```toml
[changelog]
header = """# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

"""
```

#### The `body` field

Template that represents a single release in the changelog.
It contains the commit messages.
Learn more about the template syntax in the changelog format [docs](./changelog/format.md).

Default:

```toml
[changelog]
body = """
## [{{ version }}]{%- if release_link -%}({{ release_link }}){% endif %} - {{ timestamp | date(format="%Y-%m-%d") }}
{% for group, commits in commits | group_by(attribute="group") %}
### {{ group | upper_first }}
{% for commit in commits %}
{%- if commit.scope -%}
- *({{commit.scope}})* {% if commit.breaking %}[**breaking**] {% endif %}{{ commit.message }}{%- if commit.links %} ({% for link in commit.links %}[{{link.text}}]({{link.href}}) {% endfor -%}){% endif %}
{% else -%}
- {% if commit.breaking %}[**breaking**] {% endif %}{{ commit.message }}
{% endif -%}
{% endfor -%}
{% endfor %}
"""
```

#### The `trim` field

If set to `true`, leading and trailing whitespace are removed from the [body](#the-body-field).

It is useful for adding indentation to the template for readability.

Default: `true`.

#### The `protect_breaking_commits` field

If `true`, [commit_parsers](#the-commit_parsers-field) won't skip any commits with breaking
changes, regardless of the filter.

Default: `false`.

#### The `tag_pattern` field

A regular expression for matching the git tags that release-plz should add to the changelog.
If a tag doesn't match the pattern, it won't be added to the changelog.

By default, all tags are included.

Example:

```toml
[changelog]
tag_pattern = "v[0-9].*"
```

#### The `sort_commits` field

Sort the commits inside sections by specified order.

Possible values:

- `oldest`
- `newest`

#### The `commit_preprocessors` field

You can use commit preprocessors to manipulate the commit messages before parsing/grouping them.
Specify a regex `pattern` to `replace` parts of the commit message/body.

Here are some examples:

```toml
commit_preprocessors = [
  # Replace `foo` with `bar`
  { pattern = "foo", replace = "bar" },

  # Replace `<REPO>` in the template body with the repository URL
  { pattern = '<REPO>', replace = "https://github.com/me/my-proj" },

  # Replace multiple spaces with a single space.
  { pattern = "  +", replace = " "}

  # Replace the issue number with the link. `\\(` is used to escape the `(` character.
  # ${1} contains the issue number.
  { pattern = "\\(#([0-9]+)\\)", replace = "([#${1}](https://github.com/me/my-proj/issues/${1}))"}

  # Replace the issue link with the number.
  { pattern = "https://github.com/[^ ]/issues/([0-9]+)", replace = "[Issue #${1}]"}

  # Remove prefix
  { pattern = 'Merged PR #[0-9]: (.*)', replace = "$1"}

  # Remove gitmoji from commit messages, both actual UTF emoji and :emoji:
  { pattern = ' *(:\w+:|[\p{Emoji_Presentation}\p{Extended_Pictographic}\u{200D}]) *', replace = "" },

  # Hyperlink PR references from merge commits.
  { pattern = "Merge pull request #([0-9]+) from [^ ]+", replace = "PR # [${1}](https://github.com/me/my-proj/pull/${1}):"}

  # Hyperlink commit links, with short commit hash as description.
  { pattern = "https://github.com/orhun/git-cliff/commit/([a-f0-9]{7})[a-f0-9]*", replace = "commit # [${1}](${0})"}

  # Hyperlink bare commit hashes like "abcd1234" in commit logs, with short commit hash as description.
  { pattern = "([ \\n])(([a-f0-9]{7})[a-f0-9]*)", replace = "${1}commit # [${3}](https://github.com/me/my-proj/commit/${2})"}
]
```

The default is the following, where the PR URL is set based on your `repo_url`:

```toml
commit_preprocessors = [
  # Replace the issue/PR number with the link.
  { pattern = "\\(#([0-9]+)\\)", replace = "([#${1}](https://github.com/me/my-proj/pull/${1}))"}
]
```

##### Using external commands

Custom OS commands can also be used to edit the commit messages.

For example, here's how you can use [pandoc](https://pandoc.org/) to convert all commit messages
to the [CommonMark](https://commonmark.org/) format:

- `{ pattern = ".*", replace_command = "pandoc -t commonmark"}`

The `$COMMIT_SHA` environment variable is set when executing the command.
For example, you can read the commit itself:

- `{ pattern = '.*', replace_command = 'git show -s --format=%B $COMMIT_SHA' }`

#### The `postprocessors` field

An array of postprocessors for manipulating the rendered changelog. It can be used, for example, to
enforce to run a formatter.

```toml
postprocessors = [
    # Format the rendered changelog using `dprint`
    { pattern = ".*", replace = "dprint fmt --stdin md" }
]
```

Postprocessors use the same syntax as commit preprocessors, so check the section above for examples.

#### The `commit_parsers` field

An array of parsers allowing to group and skip commits.

Setting `skip = true` excludes a commit from the changelog.
The commit can still trigger a version bump.
If all commits are skipped and the new version has no changelog entry,
the release PR still lists the version bump and the git release receives an empty
`{{ changelog }}` value.
Use [`release_commits`](#the-release_commits-field) to control which commits trigger an update.

Parsers are evaluated in order. By default, processing stops at the first matching parser.
Set `continue = true` on a parser to apply subsequent parsers to the same commit.
Later matching parsers can override fields set by earlier parsers; fields they don't set are preserved.
Omitting `continue` or setting it to `false` keeps the default behavior.

Default:

```toml
commit_parsers = [
    { message = "^feat", group = "added" },
    { message = "^changed", group = "changed" },
    { message = "^deprecated", group = "deprecated" },
    { message = "^fix", group = "fixed" },
    { message = "^security", group = "security" },
    { message = "^.*", group = "other" },
]
```

With the default configuration, a commit starting with `feat` will be grouped under
"Added" section in the changelog (e.g. `### Added`).

By default, groups are showed in alphabetical order in the changelog.
To customize the order, see
[changing the group order](./changelog/tips-and-tricks.md#changing-the-group-order).

Here are some examples of parsers:

- `{ body = ".*security", group = "Security" }`
  - Group the commit as "Security" if the commit body contains `security`.
- `{ footer = "^changelog: ?ignore", skip = true }`
  - Skip processing the commit if the commit footer contains `changelog: ignore`.
- `{ message = '^fix\((.*)\)', group = 'Fix (${1})' }`
  - Use the matched scope value from the commit message in the group name.
- `{ message = "^refactor\\(clippy\\)", skip = true }`
  - Skip commits starting with the message `refactor(clippy)`.
- `{ body = "$^", skip = true }`
  - Skip commits with an empty body.
- `{ message = "^doc", group = "Documentation", default_scope = "other" }`
  - If the commit starts with "doc", group the commit as "Documentation" and set the
    default scope to "other".
    E.g. `docs: xyz` will be processed as `docs(other): xyz`.
- `{ sha = "f6f2472bdf0bbb5f9fcaf2d72c1fa9f98f772bb2", skip = true }`
  - Skip a specific commit by using its SHA1.

For example, set a scope from a commit footer, then assign a group from the commit message:

```toml
[changelog]
commit_parsers = [
    { footer = "^Component: ?Billing$", scope = "billing", continue = true },
    { message = "^feat", group = "Features" },
    { message = "^fix", group = "Fixes" },
]
```

A `feat: add invoices` commit with a `Component: Billing` footer gets the `billing` scope
and the `Features` group. A parser with `skip = true` still skips a matching commit even if
`continue = true`, unless
[`protect_breaking_commits`](#the-protect_breaking_commits-field) protects it.

#### The `link_parsers` field

An array of link parsers for extracting external references, and turning them into URLs, using regex.

Examples:

```toml
link_parsers = [
    # Extract all GitLab issues and PRs and generate URLs linking to them.
    # The link text will be the matching pattern.
    { pattern = "#(\\d+)", href = "https://github.com/me/my-proj/issues/$1"}
    # Extract mentions of IETF RFCs and generate URLs linking to them.
    # It also rewrites the text as "ietf-rfc...".
    { pattern = "RFC(\\d+)", text = "ietf-rfc$1", href = "https://datatracker.ietf.org/doc/html/rfc$1"}
]
```

The extracted links can be used in the [body](#the-body-field) with the `commits.links` variable.
