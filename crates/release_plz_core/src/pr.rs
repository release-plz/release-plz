use crate::{
    PackagesUpdate, ReleaseInfo,
    tera::{BASE_BRANCH_VAR, PACKAGE_VAR, RELEASES_VAR, VERSION_VAR, render_template},
};
use chrono::SecondsFormat;

pub const DEFAULT_BRANCH_PREFIX: &str = "release-plz-";
pub const DEFAULT_PR_BODY_TEMPLATE: &str = r#"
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
This PR was generated with [release-plz](https://github.com/release-plz/release-plz/)."#;

#[derive(Debug)]
pub struct Pr {
    pub base_branch: String,
    pub branch: String,
    pub title: String,
    pub body: String,
    pub draft: bool,
    pub labels: Vec<String>,
}

impl Pr {
    /// Git push options that create or update the merge request of this PR on GitLab.
    ///
    /// Job tokens can't call the merge request API,
    /// but a push with these options creates or updates the merge request.
    #[must_use]
    pub fn gitlab_push_options(&self) -> Vec<String> {
        let mut options = vec![
            "merge_request.create".to_string(),
            format!("merge_request.target={}", self.base_branch),
            format!("merge_request.title={}", self.title),
            format!(
                "merge_request.description={}",
                self.body.replace("\r\n", "\n").replace('\n', "\\n")
            ),
        ];
        if self.draft {
            options.push("merge_request.draft".to_string());
        }
        options.extend(
            self.labels
                .iter()
                .map(|label| format!("merge_request.label={label}")),
        );
        options
    }

    pub fn new(
        base_branch: &str,
        packages_to_update: &PackagesUpdate,
        project_contains_multiple_pub_packages: bool,
        branch_prefix: &str,
        title_template: Option<String>,
        body_template: Option<&str>,
    ) -> anyhow::Result<Self> {
        let pr = Self {
            branch: release_branch(branch_prefix),
            base_branch: base_branch.to_string(),
            title: pr_title(
                packages_to_update,
                project_contains_multiple_pub_packages,
                base_branch,
                title_template,
            )?,
            body: pr_body(packages_to_update, base_branch, body_template)?,
            draft: false,
            labels: vec![],
        };
        Ok(pr)
    }

    #[must_use]
    pub fn mark_as_draft(mut self, draft: bool) -> Self {
        self.draft = draft;
        self
    }

    #[must_use]
    pub fn with_labels(mut self, labels: Vec<String>) -> Self {
        self.labels = labels;
        self
    }
}

fn release_branch(prefix: &str) -> String {
    let now = chrono::offset::Utc::now();
    // Convert to a string of format "2018-01-26T18:30:09Z".
    let now = now.to_rfc3339_opts(SecondsFormat::Secs, true);
    // ':' is not a valid character for a branch name.
    let now = now.replace(':', "-");
    format!("{prefix}{now}")
}

fn pr_context(base_branch: &str) -> tera::Context {
    let mut context = tera::Context::new();
    context.insert(BASE_BRANCH_VAR, base_branch);
    context
}

fn pr_title(
    packages_to_update: &PackagesUpdate,
    project_contains_multiple_pub_packages: bool,
    base_branch: &str,
    title_template: Option<String>,
) -> anyhow::Result<String> {
    let updates = packages_to_update.updates();
    let first_version = &updates[0].1.version;

    let are_all_versions_equal = || {
        updates
            .iter()
            .all(|(_, update)| &update.version == first_version)
    };

    let title = if let Some(title_template) = title_template {
        let mut context = pr_context(base_branch);

        if updates.len() == 1 {
            let (package, _) = &updates[0];
            context.insert(PACKAGE_VAR, &package.name);
        }

        if are_all_versions_equal() {
            context.insert(VERSION_VAR, first_version.to_string().as_str());
        }

        render_template(&title_template, &context, "pr_name")?
    } else if updates.len() == 1 && project_contains_multiple_pub_packages {
        let (package, _) = &updates[0];
        // The project is a workspace with multiple public packages and we are only updating one of them.
        // Specify which package is being updated in the PR title.
        format!("chore({}): release v{}", package.name, first_version)
    } else if updates.len() > 1 && !are_all_versions_equal() {
        // We are updating multiple packages with different versions, so we don't specify the version in the PR title.
        "chore: release".to_string()
    } else {
        // We are updating either:
        // - a single package without other public packages
        // - multiple packages with the same version.
        // In both cases, we can specify the version in the PR title.
        format!("chore: release v{first_version}")
    };
    Ok(title)
}

/// The Github API allows a max of 65536 characters in the body field when trying to create a new PR
const MAX_BODY_LEN: usize = 65536;

fn pr_body(
    packages_to_update: &PackagesUpdate,
    base_branch: &str,
    body_template: Option<&str>,
) -> anyhow::Result<String> {
    let body_template = body_template.unwrap_or(DEFAULT_PR_BODY_TEMPLATE);

    let mut releases = packages_to_update.releases();
    let first_render = render_pr_body(&releases, base_branch, body_template)?;

    if first_render.chars().count() > MAX_BODY_LEN {
        tracing::info!(
            "PR body is longer than {MAX_BODY_LEN} characters. Omitting full changelog."
        );

        for release in &mut releases {
            release.changelog = None;
            release.title = None;
        }

        render_pr_body(&releases, base_branch, body_template)
    } else {
        Ok(first_render)
    }
}

fn render_pr_body(
    releases: &[ReleaseInfo],
    base_branch: &str,
    body_template: &str,
) -> anyhow::Result<String> {
    let mut context = pr_context(base_branch);
    context.insert(RELEASES_VAR, releases);

    let rendered_body = render_template(body_template, &context, "pr_body")?;
    Ok(trim_pr_body(rendered_body))
}

fn trim_pr_body(body: String) -> String {
    // Make extra sure the body is short enough.
    // If it's not, give up trying to fail gracefully by truncating it to the nearest valid UTF-8 boundary.
    // A grapheme cluster may be cut in half in the process.

    if body.chars().count() > MAX_BODY_LEN {
        tracing::warn!("PR body is still longer than {MAX_BODY_LEN} characters. Truncating as is.");
        body.chars().take(MAX_BODY_LEN).collect()
    } else {
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_pr_body_template_renders() {
        let releases = serde_json::json!([{
            "package": "my-package",
            "title": "[0.1.1] - 2026-06-27",
            "changelog": "### Other\n\n- fixed a bug",
            "previous_version": "0.1.0",
            "next_version": "0.1.1",
            "breaking_changes": null,
            "semver_check": "compatible",
        }]);
        let mut context = tera::Context::new();
        context.insert(RELEASES_VAR, &releases);

        let body = render_template(DEFAULT_PR_BODY_TEMPLATE, &context, "pr_body").unwrap();

        assert!(body.contains("## 🤖 New release"));
        assert!(body.contains("* `my-package`: 0.1.0 -> 0.1.1 (✓ API compatible changes)"));
        assert!(body.contains("- fixed a bug"));
    }

    fn test_pr() -> Pr {
        Pr {
            base_branch: "main".to_string(),
            branch: "release-plz-2025".to_string(),
            title: "chore: release v1.0.0".to_string(),
            body: "first line\nsecond line".to_string(),
            draft: false,
            labels: vec!["release".to_string(), "bot".to_string()],
        }
    }

    #[test]
    fn gitlab_push_options_create_or_update_the_merge_request() {
        assert_eq!(
            test_pr().gitlab_push_options(),
            [
                "merge_request.create",
                "merge_request.target=main",
                "merge_request.title=chore: release v1.0.0",
                "merge_request.description=first line\\nsecond line",
                "merge_request.label=release",
                "merge_request.label=bot",
            ]
        );
    }

    #[test]
    fn gitlab_push_options_mark_draft_merge_requests() {
        let pr = Pr {
            draft: true,
            ..test_pr()
        };
        assert!(
            pr.gitlab_push_options()
                .contains(&"merge_request.draft".to_string())
        );
    }
}
