use std::hash::{BuildHasher, RandomState};

use cargo_metadata::camino::Utf8Path;
use cargo_metadata::semver::Version;
use cargo_utils::CARGO_TOML;
use git_cmd::Repo;

use anyhow::Context;
use serde::Serialize;
use tracing::{debug, info, instrument};
use url::Url;
pub(crate) mod git;

use crate::git::forge::{
    ForgeType, GitClient, GitPr, PrEdit, contributors_from_commits, validate_labels,
};
use crate::git::{error::GitError, github_graphql};
use crate::pr::{DEFAULT_BRANCH_PREFIX, Pr};
use crate::{
    PackagesUpdate, copy_to_temp_dir, new_manifest_dir_path, new_project_root,
    publishable_packages_from_manifest, root_repo_path_from_manifest_dir, update,
};

use super::update_request::UpdateRequest;

#[derive(Debug)]
pub struct ReleasePrRequest {
    /// Tera template for the release pull request name.
    pr_name_template: Option<String>,
    /// Tera template for the release pull request body.
    pr_body_template: Option<String>,
    /// If `true`, the created release PR will be marked as a draft.
    draft: bool,
    /// Labels to add to the release PR.
    labels: Vec<String>,
    /// PR Branch Prefix
    branch_prefix: String,
    pub update_request: UpdateRequest,
}

impl ReleasePrRequest {
    pub fn new(update_request: UpdateRequest) -> Self {
        Self {
            pr_name_template: None,
            pr_body_template: None,
            draft: false,
            labels: vec![],
            branch_prefix: DEFAULT_BRANCH_PREFIX.to_string(),
            update_request,
        }
    }

    pub fn with_pr_name_template(mut self, pr_name_template: Option<String>) -> Self {
        self.pr_name_template = pr_name_template;
        self
    }

    pub fn with_pr_body_template(mut self, pr_body_template: Option<String>) -> Self {
        self.pr_body_template = pr_body_template;
        self
    }

    pub fn with_labels(mut self, labels: Vec<String>) -> Self {
        self.labels = labels;
        self
    }

    pub fn mark_as_draft(mut self, draft: bool) -> Self {
        self.draft = draft;
        self
    }

    pub fn with_branch_prefix(mut self, pr_branch_prefix: Option<String>) -> Self {
        if let Some(branch_prefix) = pr_branch_prefix {
            self.branch_prefix = branch_prefix;
        }
        self
    }
}

/// Release pull request that release-plz opened/updated.
#[derive(Serialize, Debug)]
pub struct ReleasePr {
    /// The name of the branch where the changes are implemented.
    pub head_branch: String,
    /// The name of the branch the changes are pulled into.
    /// It is the default branch of the repository. E.g. `main`.
    pub base_branch: String,
    /// Url. Users can open it in the browser to see an html representation of the PR.
    pub html_url: Url,
    /// Number
    pub number: u64,
    /// Releases of the packages that are going to be published.
    pub releases: Vec<PrPackageRelease>,
}

impl ReleasePr {
    pub fn new(git_pr: &GitPr, base_branch: String) -> Self {
        Self {
            head_branch: git_pr.branch().to_string(),
            base_branch,
            html_url: git_pr.html_url.clone(),
            number: git_pr.number,
            releases: vec![],
        }
    }
}

#[derive(Serialize, Debug)]
pub struct PrPackageRelease {
    /// The name of the package.
    package_name: String,
    /// The next version of the package.
    /// The PR updates the package to this version.
    version: Version,
}

/// Open a pull request with the next packages versions of a local rust project
/// Returns:
/// - [`ReleasePr`] if release-plz opened or updated a PR.
/// - [`None`] if release-plz didn't open any pr. This happens when all packages
///   are up-to-date.
#[instrument(skip_all)]
pub async fn release_pr(input: &ReleasePrRequest) -> anyhow::Result<Option<ReleasePr>> {
    let manifest_dir = input.update_request.local_manifest_dir()?;
    let original_project_root = root_repo_path_from_manifest_dir(manifest_dir)?;
    anyhow::ensure!(
        !Repo::new(&original_project_root)?.is_head_detached()?,
        "release-pr requires a branch. Check out the target branch instead of a detached HEAD"
    );
    let tmp_project_root_parent = copy_to_temp_dir(&original_project_root)?;
    let tmp_project_manifest_dir = new_manifest_dir_path(
        &original_project_root,
        manifest_dir,
        tmp_project_root_parent.path(),
    )?;

    validate_labels(&input.labels)?;
    let tmp_project_root =
        new_project_root(&original_project_root, tmp_project_root_parent.path())?;

    // NOTE: I was planning on using worktrees here too, but a bunch of the tests started failing
    // so I went back to using full copies.
    let local_manifest = tmp_project_manifest_dir.join(CARGO_TOML);
    let new_update_request = input
        .update_request
        .clone()
        .set_local_manifest(&local_manifest)
        .context("can't find temporary project")?;
    let (packages_to_update, _temp_repository) = update(&new_update_request)
        .await
        .context("failed to update packages")?;
    let git_client = input
        .update_request
        .git_client()?
        .context("can't find git client")?;

    if !packages_to_update.updates().is_empty() {
        let unreleased_package_worktree_repo =
            Repo::new(&tmp_project_root).context("create new repo")?;
        let there_are_commits_to_push = unreleased_package_worktree_repo.is_clean().is_err();
        if there_are_commits_to_push {
            let pr = open_or_update_release_pr(
                &local_manifest,
                &packages_to_update,
                &git_client,
                &unreleased_package_worktree_repo,
                ReleasePrOptions {
                    draft: input.draft,
                    pr_name: input.pr_name_template.clone(),
                    pr_body: input.pr_body_template.clone(),
                    pr_labels: input.labels.clone(),
                    pr_branch_prefix: input.branch_prefix.clone(),
                },
            )
            .await?;
            return Ok(Some(pr));
        }
    }

    Ok(None)
}

struct ReleasePrOptions {
    draft: bool,
    pr_name: Option<String>,
    pr_body: Option<String>,
    pr_labels: Vec<String>,
    pr_branch_prefix: String,
}

async fn open_or_update_release_pr(
    local_manifest: &Utf8Path,
    packages_to_update: &PackagesUpdate,
    git_client: &GitClient,
    repo: &Repo,
    release_pr_options: ReleasePrOptions,
) -> anyhow::Result<ReleasePr> {
    let opened_release_prs = git_client
        .opened_prs(&release_pr_options.pr_branch_prefix)
        .await
        .context("cannot get opened release-plz prs")?;

    // Close all release-plz prs, except one.
    let old_release_prs = opened_release_prs.iter().skip(1);
    for pr in old_release_prs {
        git_client
            .close_pr(pr.number)
            .await
            .context("cannot close old release-plz prs")?;
    }

    let new_pr = {
        let project_contains_multiple_pub_packages =
            publishable_packages_from_manifest(local_manifest)?.len() > 1;
        Pr::new(
            repo.original_branch(),
            packages_to_update,
            project_contains_multiple_pub_packages,
            &release_pr_options.pr_branch_prefix,
            release_pr_options.pr_name,
            release_pr_options.pr_body.as_deref(),
        )?
        .mark_as_draft(release_pr_options.draft)
        .with_labels(release_pr_options.pr_labels)
    };
    let release_pr = match opened_release_prs.first() {
        Some(opened_pr) => {
            handle_opened_pr(
                git_client,
                opened_pr,
                repo,
                &new_pr,
                &release_pr_options.pr_branch_prefix,
            )
            .await
        }
        None => create_pr(git_client, repo, &new_pr).await,
    }?;
    let release_pr = ReleasePr {
        releases: packages_to_update
            .updates()
            .iter()
            .map(|(package, update)| PrPackageRelease {
                package_name: package.name.to_string(),
                version: update.version.clone(),
            })
            .collect(),
        ..release_pr
    };
    Ok(release_pr)
}

async fn handle_opened_pr(
    git_client: &GitClient,
    opened_pr: &GitPr,
    repo: &Repo,
    new_pr: &Pr,
    branch_prefix: &str,
) -> Result<ReleasePr, anyhow::Error> {
    let pr_commits = git_client
        .pr_commits(opened_pr.number)
        .await
        .context("cannot get commits of release-plz pr")?;
    let pr_contributors = contributors_from_commits(&pr_commits, git_client.forge);
    Ok(if pr_contributors.is_empty() {
        // There are no contributors, so we can force-push
        // in this PR, because we don't care about the git history.
        match push_pr_branch(
            git_client,
            opened_pr,
            pr_commits.len(),
            repo,
            new_pr,
            branch_prefix,
        )
        .await
        {
            Ok(()) => {
                // The branch is up to date. A metadata error must not trigger a replacement.
                update_pr_metadata(git_client, opened_pr, new_pr)
                    .await
                    .with_context(|| {
                        format!(
                            "cannot update metadata for release pr {}, leaving it open",
                            opened_pr.number
                        )
                    })?;
                info!("updated pr {}", opened_pr.html_url);
                ReleasePr::new(opened_pr, new_pr.base_branch.clone())
            }
            Err(e @ GitError::Authorization(_)) => {
                // Keep the existing PR when a write is denied, rather than
                // risk losing it if creating a replacement is denied too.
                return Err(e).with_context(|| {
                    format!(
                        "cannot update release pr {}; leaving it open because authorization failed",
                        opened_pr.number
                    )
                });
            }
            Err(e) => {
                tracing::error!(
                    "cannot update release pr {}: {:?}. I'm closing the old release pr and opening a new one",
                    opened_pr.number,
                    e
                );
                git_client
                    .close_pr(opened_pr.number)
                    .await
                    .context("cannot close old release-plz prs")?;
                create_pr(git_client, repo, new_pr).await?
            }
        }
    } else {
        // There's a contributor, so we don't want to force-push in this PR.
        // We close it because we want to save the contributor's work.
        // TODO improvement: check how many lines the commit added, if no lines (for example a merge to update the branch),
        //      then don't count it as a contributor.
        info!("closing pr {} to preserve git history", opened_pr.html_url);
        git_client
            .close_pr(opened_pr.number)
            .await
            .context("cannot close old release-plz prs")?;
        create_pr(git_client, repo, new_pr).await?
    })
}

async fn create_pr(git_client: &GitClient, repo: &Repo, pr: &Pr) -> anyhow::Result<ReleasePr> {
    repo.checkout_new_branch(&pr.branch)?;
    if git_client.forge == ForgeType::Github {
        github_create_release_branch(git_client, repo, &pr.branch, &pr.title).await?;
    } else {
        create_release_branch(repo, &pr.branch, &pr.title)?;
    }
    debug!("changes committed to release branch {}", pr.branch);

    let git_pr = git_client.open_pr(pr).await.context("Failed to open PR")?;
    Ok(ReleasePr::new(&git_pr, pr.base_branch.clone()))
}

async fn push_pr_branch(
    git_client: &GitClient,
    opened_pr: &GitPr,
    commits_number: usize,
    repository: &Repo,
    new_pr: &Pr,
    branch_prefix: &str,
) -> Result<(), GitError> {
    // sanity check to avoid doing bad things on non-release-plz branches
    if !(opened_pr.branch().starts_with(branch_prefix)
        || opened_pr.branch().starts_with(DEFAULT_BRANCH_PREFIX))
    {
        return Err(anyhow::anyhow!("wrong branch name").into());
    }

    // The commit message comes from the new PR, while the branch comes from the opened one:
    // `opened_pr.title` still contains the version calculated by the previous release-plz run,
    // which we replace after the push.
    if git_client.forge == ForgeType::Github {
        // The temporary repository already contains the release changes on the
        // checked-out base commit. Rebuild the PR from there using the API;
        // fetching the old PR branch would require separate git credentials.
        // See https://github.com/release-plz/release-plz/issues/2957
        github_force_push(git_client, opened_pr.branch(), &new_pr.title, repository).await?;
    } else {
        update_pr_branch(commits_number, opened_pr, repository).with_context(|| {
            format!(
                "failed to update pr branch with changes from `{}` branch",
                repository.original_branch()
            )
        })?;
        force_push(opened_pr.branch(), &new_pr.title, repository)?;
    }
    Ok(())
}

async fn update_pr_metadata(
    git_client: &GitClient,
    opened_pr: &GitPr,
    new_pr: &Pr,
) -> Result<(), GitError> {
    let pr_edit = {
        let mut pr_edit = PrEdit::new();
        if opened_pr.title != new_pr.title {
            pr_edit = pr_edit.with_title(new_pr.title.clone());
        }
        if opened_pr.body.as_ref() != Some(&new_pr.body) {
            pr_edit = pr_edit.with_body(new_pr.body.clone());
        }
        pr_edit
    };
    if pr_edit.contains_edit() {
        git_client
            .edit_pr(opened_pr.number, pr_edit)
            .await
            .map_err(|error| error.context(format!("cannot edit pr {}", opened_pr.number)))?;
    }
    let existing_labels = opened_pr.label_names();
    if new_pr
        .labels
        .iter()
        .any(|label| !existing_labels.contains(&label.as_str()))
    {
        git_client
            .add_labels(&new_pr.labels, opened_pr.number)
            .await?;
    }
    Ok(())
}

/// Update the PR branch with the latest changes from the
/// original branch where release-plz was run (by default it's the default branch, e.g. `main`).
fn update_pr_branch(
    commits_number: usize,
    opened_pr: &GitPr,
    repository: &Repo,
) -> anyhow::Result<()> {
    // save local work
    repository.git(&["stash", "--include-untracked"])?;

    reset_branch(opened_pr, commits_number, repository).inspect_err(|_e| {
        // restore local work
        if let Err(e) = repository.stash_pop() {
            tracing::error!("cannot restore local work: {:?}", e);
        }
    })?;
    repository.stash_pop()?;
    Ok(())
}

fn reset_branch(pr: &GitPr, commits_number: usize, repository: &Repo) -> anyhow::Result<()> {
    if repository.checkout(pr.branch()).is_err() {
        repository.git(&["pull"])?;
        repository.checkout(pr.branch())?;
    };

    let head = format!("HEAD~{commits_number}");
    repository.git(&["reset", "--hard", &head])?;

    repository.fetch(repository.original_branch())?;

    // Update PR branch with latest changes from the default branch.
    if let Err(e) = repository.git(&["rebase", repository.original_branch()]) {
        // Get back to the state before "git rebase" to clean the merge conflict.
        repository.git(&["rebase ", "--abort"])?;
        return Err(e.context("cannot rebase from default branch"));
    }

    Ok(())
}

fn force_push(branch: &str, commit_message: &str, repository: &Repo) -> anyhow::Result<()> {
    add_changes_and_commit(repository, commit_message)?;
    repository.force_push(branch)?;
    Ok(())
}

async fn github_force_push(
    client: &GitClient,
    branch: &str,
    commit_message: &str,
    repository: &Repo,
) -> Result<(), GitError> {
    // Use a randomized suffix to avoid collisions with existing remote branches.
    let suffix = RandomState::new().hash_one(branch);
    let tmp_release_branch = format!("{branch}-tmp-{suffix}");
    let base_sha = repository.current_commit_hash()?;
    client
        .create_branch(&tmp_release_branch, &base_sha)
        .await
        .map_err(|error| {
            error.context(format!("failed to create branch `{tmp_release_branch}`"))
        })?;

    // Push the "Verified" commit in the temporary branch using
    // the GitHub API.
    // We push the release-plz changes to the temporary branch instead of the release PR branch because:
    // - You can't force-push with the GitHub API, so we can't commit to the release PR branch
    //   directly if we want a "Verified" commit.
    // - If we revert the last commit of the release PR branch, GitHub will close the release PR
    //   because the branch is the same as the default branch. So we can't revert the latest release-plz commit and push the new one.
    // To learn more, see https://github.com/release-plz/release-plz/issues/1487
    let force_push_result: Result<(), GitError> = async {
        let sha =
            github_commit_changes(client, repository, &tmp_release_branch, commit_message).await?;
        client
            .patch_github_ref(&format!("heads/{branch}"), &sha)
            .await
            .map_err(|error| error.context("failed to force push PR branch"))
    }
    .await;
    // Delete the temporary branch even if the commit or the force push failed.
    if let Err(e) = client.delete_branch(&tmp_release_branch).await {
        tracing::error!("cannot delete branch {tmp_release_branch}: {e:?}");
    }

    force_push_result
}

fn create_release_branch(
    repository: &Repo,
    release_branch: &str,
    commit_message: &str,
) -> anyhow::Result<()> {
    add_changes_and_commit(repository, commit_message)?;
    repository.push(release_branch)?;
    Ok(())
}

async fn github_create_release_branch(
    client: &GitClient,
    repository: &Repo,
    release_branch: &str,
    commit_message: &str,
) -> anyhow::Result<String> {
    let sha = repository.current_commit_hash()?;
    client
        .create_branch(release_branch, &sha)
        .await
        .with_context(|| format!("failed to create branch `{release_branch}`"))?;
    Ok(github_commit_changes(client, repository, release_branch, commit_message).await?)
}

/// Commit the changes of the repository on `branch` using the GitHub API.
/// Returns the SHA of the new commit.
async fn github_commit_changes(
    client: &GitClient,
    repository: &Repo,
    branch: &str,
    commit_message: &str,
) -> Result<String, GitError> {
    let sha = github_graphql::commit_changes(client, repository, commit_message, branch)
        .await
        .map_err(|error| {
            error.context(format!(
                "failed to create commit via graphql on branch `{branch}`"
            ))
        })?;
    tracing::debug!("committed changes on branch `{branch}` via graphql");
    Ok(sha)
}

fn add_changes_and_commit(repository: &Repo, commit_message: &str) -> anyhow::Result<()> {
    let changes_expect_typechanges = repository.changes_except_typechanges()?;
    repository.add(&changes_expect_typechanges)?;
    repository.commit_signed(commit_message)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use base64::prelude::*;
    use secrecy::SecretString;
    use serde_json::json;
    use tempfile::tempdir;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{body_json, body_partial_json, header, method, path, path_regex},
    };

    use super::*;
    use crate::git::{
        forge::{Author, Commit, GitForge},
        github_client::GitHub,
    };

    fn github_client(server: &MockServer) -> GitClient {
        let github = GitHub::new("owner".into(), "repo".into(), SecretString::from("token"))
            .with_base_url(server.uri().parse().unwrap());
        GitClient::new(GitForge::Github(github)).unwrap()
    }

    fn graphql_commit_created() -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(json!({
            "data": {"createCommitOnBranch": {"commit": {"oid": "new-release-sha"}}}
        }))
    }

    /// Mock the GitHub API calls made by `github_force_push`.
    /// The PR branch is only patched when the GraphQL commit succeeds, so
    /// `patch_status` is `None` when `graphql_response` is an error.
    async fn mock_github_push(
        server: &MockServer,
        base_sha: &str,
        graphql_response: ResponseTemplate,
        patch_status: Option<u16>,
    ) {
        Mock::given(method("POST"))
            .and(path("/repos/owner/repo/git/refs"))
            .and(header("authorization", "Bearer token"))
            .and(body_partial_json(json!({"sha": base_sha})))
            .respond_with(ResponseTemplate::new(201))
            .expect(1)
            .mount(server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/graphql"))
            .and(header("authorization", "Bearer token"))
            .and(body_partial_json(json!({"variables": {"input": {
                "expectedHeadOid": base_sha,
                "message": {"headline": "chore: release v0.2.0"},
                "fileChanges": {
                    "additions": [
                        {"path": "README.md", "contents": BASE64_STANDARD.encode("updated release")},
                        {"path": "CHANGELOG.md", "contents": BASE64_STANDARD.encode("new release notes")}
                    ],
                    "deletions": []
                }
            }}})))
            .respond_with(graphql_response)
            .expect(1)
            .mount(server)
            .await;
        let patch_ref = Mock::given(method("PATCH"))
            .and(path("/repos/owner/repo/git/refs/heads/release-plz-test"));
        match patch_status {
            Some(status) => patch_ref
                .and(header("authorization", "Bearer token"))
                .and(body_json(json!({"sha": "new-release-sha", "force": true})))
                .respond_with(ResponseTemplate::new(status))
                .expect(1),
            None => patch_ref.respond_with(ResponseTemplate::new(500)).expect(0),
        }
        .mount(server)
        .await;
        Mock::given(method("DELETE"))
            .and(path_regex(
                r"^/repos/owner/repo/git/refs/heads/release-plz-test-tmp-\d+$",
            ))
            .and(header("authorization", "Bearer token"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(server)
            .await;
    }

    fn prepare_release_changes(repo: &Repo) {
        fs_err::write(repo.directory().join("README.md"), "updated release").unwrap();
        fs_err::write(repo.directory().join("CHANGELOG.md"), "new release notes").unwrap();
    }

    /// Release PR opened by a previous release-plz run, with `branch` as head.
    fn opened_pr(branch: &str) -> GitPr {
        GitPr {
            user: Author {
                id: 1,
                login: "release-plz[bot]".into(),
            },
            number: 42,
            html_url: "https://github.com/owner/repo/pull/42".parse().unwrap(),
            head: Commit {
                ref_field: branch.into(),
                sha: "old-release-sha".into(),
            },
            title: "chore: release v0.1.0".into(),
            body: Some("release notes".into()),
            labels: vec![],
        }
    }

    /// Release PR calculated by the current release-plz run.
    fn new_pr(repo: &Repo) -> Pr {
        Pr {
            base_branch: repo.original_branch().to_string(),
            branch: "release-plz-new".into(),
            title: "chore: release v0.2.0".into(),
            body: "release notes".into(),
            draft: false,
            labels: vec![],
        }
    }

    #[tokio::test]
    async fn release_pr_rejects_detached_head_before_accessing_forge() {
        test_logs::init();
        let temporary = tempdir().unwrap();
        let repo = Repo::init(temporary.path());
        crate::test_utils::write_package(repo.directory(), "test-package", "0.1.0", "");
        let manifest = repo.directory().join(CARGO_TOML);
        let metadata = cargo_utils::get_manifest_metadata(&manifest).unwrap();
        repo.add_all_and_commit("feat: initial package").unwrap();
        repo.git(&["checkout", "--detach"]).unwrap();
        let original_head = repo.current_commit_hash().unwrap();
        let original_refs = repo.git(&["show-ref"]).unwrap();

        let server = MockServer::start().await;
        let github = GitHub::new("owner".into(), "repo".into(), SecretString::from("token"))
            .with_base_url(server.uri().parse().unwrap());
        let update_request = UpdateRequest::new(metadata)
            .unwrap()
            .with_default_package_config(crate::UpdateConfig {
                git_only: Some(true),
                ..Default::default()
            })
            .with_git_client(GitForge::Github(github));
        let request = ReleasePrRequest::new(update_request);

        let error = release_pr(&request).await.unwrap_err();

        assert!(
            error.to_string().contains("release-pr requires a branch"),
            "{error:#}"
        );
        assert!(server.received_requests().await.unwrap().is_empty());
        assert_eq!(repo.current_commit_hash().unwrap(), original_head);
        assert!(repo.is_head_detached().unwrap());
        assert_eq!(repo.git(&["show-ref"]).unwrap(), original_refs);
        repo.is_clean().unwrap();
    }

    #[tokio::test]
    async fn github_updates_existing_pr_without_git_remote_access() {
        test_logs::init();
        let temporary = tempdir().unwrap();
        let repo = Repo::init(temporary.path());
        // No remote is configured, so any git fetch or pull would fail.
        fs_err::write(repo.directory().join("feature.txt"), "new feature").unwrap();
        repo.add_all_and_commit("feat: new feature").unwrap();
        let base_sha = repo.current_commit_hash().unwrap();
        prepare_release_changes(&repo);

        let server = MockServer::start().await;
        mock_github_push(&server, &base_sha, graphql_commit_created(), Some(200)).await;
        Mock::given(method("GET"))
            .and(path("/repos/owner/repo/pulls/42/commits"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"sha": "old-release-sha", "author": {"id": 1, "login": "release-plz[bot]"}}
            ])))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path("/repos/owner/repo/pulls/42"))
            .and(body_partial_json(json!({"title": "chore: release v0.2.0"})))
            .respond_with(ResponseTemplate::new(200))
            .expect(1)
            .mount(&server)
            .await;
        // The existing PR must be updated in place, not closed and reopened.
        Mock::given(method("PATCH"))
            .and(path("/repos/owner/repo/pulls/42"))
            .and(body_partial_json(json!({"state": "closed"})))
            .respond_with(ResponseTemplate::new(200))
            .expect(0)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/repos/owner/repo/pulls"))
            .respond_with(ResponseTemplate::new(201))
            .expect(0)
            .mount(&server)
            .await;
        // Extra labels on the PR should not cause the configured label to be added again.
        Mock::given(method("POST"))
            .and(path("/repos/owner/repo/issues/42/labels"))
            .respond_with(ResponseTemplate::new(200))
            .expect(0)
            .mount(&server)
            .await;
        let mut opened_pr = opened_pr("release-plz-test");
        opened_pr.labels = serde_json::from_value(json!([
            {"name": "release"}, {"name": "user-label"}
        ]))
        .unwrap();
        let new_pr = new_pr(&repo).with_labels(vec!["release".into()]);
        let updated = handle_opened_pr(
            &github_client(&server),
            &opened_pr,
            &repo,
            &new_pr,
            DEFAULT_BRANCH_PREFIX,
        )
        .await
        .unwrap();

        assert_eq!(updated.number, opened_pr.number);
        assert_eq!(updated.head_branch, opened_pr.branch());
        assert_eq!(updated.base_branch, repo.original_branch());
        assert_eq!(repo.current_commit_hash().unwrap(), base_sha);
        // The GitHub update path must not touch the local checkout, e.g. by checking out a temporary branch.
        assert_eq!(
            repo.git(&["branch", "--show-current"]).unwrap().trim(),
            repo.original_branch()
        );
        assert_eq!(
            fs_err::read_to_string(repo.directory().join("feature.txt")).unwrap(),
            "new feature"
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn github_keeps_existing_pr_when_authorization_or_metadata_update_fails() {
        test_logs::init();
        #[derive(PartialEq)]
        enum Operation {
            CreateBranch,
            GraphqlCommit,
            ForcePush,
            EditPr,
            AddLabels,
        }
        for (status, operation) in [
            (401, Operation::CreateBranch),
            (403, Operation::CreateBranch),
            (401, Operation::GraphqlCommit),
            (403, Operation::GraphqlCommit),
            (403, Operation::ForcePush),
            (401, Operation::EditPr),
            (403, Operation::EditPr),
            (422, Operation::EditPr),
            (403, Operation::AddLabels),
            (422, Operation::AddLabels),
        ] {
            let temporary = tempdir().unwrap();
            let repo = Repo::init(temporary.path());
            let base_sha = repo.current_commit_hash().unwrap();
            prepare_release_changes(&repo);
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/repos/owner/repo/pulls/42/commits"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                    {"sha": "old-release-sha", "author": {"id": 1, "login": "release-plz[bot]"}}
                ])))
                .expect(1)
                .mount(&server)
                .await;
            let message = if status == 422 {
                "Validation Failed"
            } else {
                "Resource not accessible by integration"
            };
            let failure =
                || ResponseTemplate::new(status).set_body_json(json!({"message": message}));
            let mut new_pr = new_pr(&repo);
            if matches!(operation, Operation::EditPr | Operation::AddLabels) {
                let response = if operation == Operation::EditPr {
                    failure()
                } else {
                    ResponseTemplate::new(200)
                };
                Mock::given(method("PATCH"))
                    .and(path("/repos/owner/repo/pulls/42"))
                    .and(body_json(json!({"title": new_pr.title})))
                    .respond_with(response)
                    .expect(1)
                    .mount(&server)
                    .await;
            }
            if operation == Operation::AddLabels {
                new_pr.labels = vec!["release".into()];
                Mock::given(method("POST"))
                    .and(path("/repos/owner/repo/issues/42/labels"))
                    .and(body_json(json!({"labels": ["release"]})))
                    .respond_with(failure())
                    .expect(1)
                    .mount(&server)
                    .await;
            }
            if operation == Operation::CreateBranch {
                Mock::given(method("POST"))
                    .and(path("/repos/owner/repo/git/refs"))
                    .and(body_partial_json(json!({"sha": base_sha})))
                    .respond_with(failure())
                    .expect(1)
                    .mount(&server)
                    .await;
            } else if operation == Operation::GraphqlCommit {
                mock_github_push(&server, &base_sha, failure(), None).await;
            } else {
                let patch_status = if operation == Operation::ForcePush {
                    status
                } else {
                    200
                };
                mock_github_push(
                    &server,
                    &base_sha,
                    graphql_commit_created(),
                    Some(patch_status),
                )
                .await;
            }
            // None of these failures should close the PR or attempt a replacement.
            Mock::given(method("PATCH"))
                .and(path("/repos/owner/repo/pulls/42"))
                .and(body_partial_json(json!({"state": "closed"})))
                .respond_with(ResponseTemplate::new(200))
                .expect(0)
                .mount(&server)
                .await;
            Mock::given(method("POST"))
                .and(path("/repos/owner/repo/pulls"))
                .respond_with(ResponseTemplate::new(201))
                .expect(0)
                .mount(&server)
                .await;

            let error = handle_opened_pr(
                &github_client(&server),
                &opened_pr("release-plz-test"),
                &repo,
                &new_pr,
                DEFAULT_BRANCH_PREFIX,
            )
            .await
            .unwrap_err();

            let error = format!("{error:#}");
            assert!(error.contains(&format!("({status} ")), "{error}");
            assert!(error.contains("leaving it open"), "{error}");
            if operation == Operation::GraphqlCommit {
                assert!(
                    error.contains("failed to create commit via graphql"),
                    "{error}"
                );
            }
            if operation != Operation::ForcePush {
                assert!(error.contains(message), "{error}");
            }
            if status == 422 {
                assert!(!error.contains("authorization failed"), "{error}");
            }
            if status == 403 && operation == Operation::CreateBranch {
                assert!(error.contains(".github/workflows"), "{error}");
            }
            assert_eq!(repo.current_commit_hash().unwrap(), base_sha);
            server.verify().await;
        }
    }

    #[tokio::test]
    async fn github_cleans_up_temporary_branch_when_force_push_fails() {
        test_logs::init();
        let temporary = tempdir().unwrap();
        let repo = Repo::init(temporary.path());
        let base_sha = repo.current_commit_hash().unwrap();
        prepare_release_changes(&repo);
        let server = MockServer::start().await;
        mock_github_push(&server, &base_sha, graphql_commit_created(), Some(403)).await;

        let error = github_force_push(
            &github_client(&server),
            "release-plz-test",
            "chore: release v0.2.0",
            &repo,
        )
        .await
        .unwrap_err();
        assert!(matches!(error, GitError::Authorization(_)), "{error:#}");
        let error = format!("{error:#}");
        assert!(error.contains("failed to force push PR branch"), "{error}");
        assert!(
            error.contains("failed to update ref heads/release-plz-test with sha new-release-sha"),
            "{error}"
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn github_cleans_up_temporary_branch_when_graphql_commit_fails() {
        test_logs::init();
        let temporary = tempdir().unwrap();
        let repo = Repo::init(temporary.path());
        let base_sha = repo.current_commit_hash().unwrap();
        prepare_release_changes(&repo);
        let server = MockServer::start().await;
        let graphql_error = ResponseTemplate::new(200).set_body_json(json!({
            "errors": [{"message": "expectedHeadOid does not match"}]
        }));
        mock_github_push(&server, &base_sha, graphql_error, None).await;

        let error = github_force_push(
            &github_client(&server),
            "release-plz-test",
            "chore: release v0.2.0",
            &repo,
        )
        .await
        .unwrap_err();
        assert!(matches!(error, GitError::Other(_)), "{error:#}");
        let error = format!("{error:#}");
        assert!(
            error.contains("failed to create commit via graphql"),
            "{error}"
        );
        assert!(
            error.contains("createCommitOnBranch returned errors"),
            "{error}"
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn github_refuses_to_update_pr_on_non_release_branch() {
        test_logs::init();
        let temporary = tempdir().unwrap();
        let repo = Repo::init(temporary.path());
        let server = MockServer::start().await;
        let opened_pr = opened_pr("main");
        let new_pr = new_pr(&repo);

        let error = push_pr_branch(
            &github_client(&server),
            &opened_pr,
            1,
            &repo,
            &new_pr,
            DEFAULT_BRANCH_PREFIX,
        )
        .await
        .unwrap_err();

        let error = format!("{error:#}");
        assert!(error.contains("wrong branch name"), "{error}");
        // The guard must fire before any API call: the force ref update is
        // destructive, so a non-release branch must never be touched.
        assert!(server.received_requests().await.unwrap().is_empty());
    }
}
