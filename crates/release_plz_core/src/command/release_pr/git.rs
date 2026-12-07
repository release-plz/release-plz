use anyhow::Context;
use cargo_metadata::semver::Version;
use git2::{Oid, Repository, Worktree, WorktreePruneOptions};
use regex::Regex;
use std::path::Path;
use tempfile::TempDir;
use tracing::{debug, error, instrument, warn};

use crate::fs_utils::to_utf8_path;

pub struct GitRepo {
    repo: Repository,
}

impl GitRepo {
    pub fn open(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let path_ref = path.as_ref();
        debug!("Opening git repo at {path_ref:?}");
        let repo = Repository::open(path_ref)
            .with_context(|| format!("failed to open repository at {}", path_ref.display()))?;
        Ok(Self { repo })
    }

    /// Create a worktree at a random path in a temporary directory
    pub fn temp_worktree(
        &mut self,
        path_suffix: Option<&str>,
        name: &str,
    ) -> anyhow::Result<GitWorkTree> {
        // Use tempfile::Builder to generate a unique path (prevents timestamp collisions)
        let suffix = path_suffix.unwrap_or("worktree");
        let prefix = format!("release-plz-{suffix}-");

        let temp_dir = tempfile::Builder::new()
            .prefix(&prefix)
            .tempdir()
            .context("create temporary directory for worktree")?;
        let random_suffix = temp_dir
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .context("get temporary worktree directory name")?;
        let unique_name = format!("{name}-{random_suffix}");

        // Append "worktree" to get a path that doesn't exist yet (git worktree will create it)
        let temp_base = to_utf8_path(temp_dir.path())?;
        let path = temp_base.join("worktree");
        let path_std = path.as_std_path();

        debug!("Creating worktree called {unique_name} at {path}");
        let wt = self
            .repo
            .worktree(&unique_name, path_std, None)
            .with_context(|| format!("create worktree at {path}"))?;
        Ok(GitWorkTree {
            worktree: wt,
            _tmp_dir_handle: temp_dir,
        })
    }

    pub fn get_tags(&self) -> anyhow::Result<Vec<String>> {
        let tags: Vec<String> = self
            .repo
            .tag_names(None)
            .context("get tags for repo")?
            .iter()
            .filter_map(|x| x.ok().flatten().map(ToString::to_string))
            .collect();
        Ok(tags)
    }

    /// Get the commit and version from within the tag message.
    /// NOTE: This version isn't actually used for anything, we extract the package version from
    /// the Cargo.toml for packages, so if tag "v0.1.5" points to a commit where the Cargo.toml
    /// within that tree that has version 0.1.4, we use 0.1.4 for the package version
    ///
    /// Tags above `max_version`, the package's current version, are ignored: a release can't be
    /// newer than the code it was made from. This keeps apart packages that share a tag template.
    #[instrument(skip(release_tag_regex, self))]
    pub fn get_release_tag(
        &self,
        release_tag_regex: &Regex,
        package_name: &str,
        max_version: &Version,
    ) -> anyhow::Result<Option<(String, Version)>> {
        // get the tags for this repo
        let tags = self
            .get_tags()
            .with_context(|| format!("get tags for package {package_name}"))?;
        debug!("Found {} total tags: {tags:?}", tags.len());

        // Find the most recent release tags
        let tag_results: Vec<(String, Result<Version, _>)> = tags
            .iter()
            .filter_map(|tag| {
                release_tag_regex.captures(tag).map(|captures| {
                    let version_str = captures
                        .get(1)
                        .expect("capture group 1 must exist in our regex")
                        .as_str();
                    debug!("Tag `{tag}` matches pattern, version string: {version_str}");
                    (tag.clone(), Version::parse(version_str))
                })
            })
            .collect();
        debug!("{} tags matched pattern", tag_results.len());

        // Separate valid and invalid tags, logging any parsing errors
        let mut release_tags: Vec<(String, Version)> = Vec::new();
        for (tag, version_result) in tag_results {
            match version_result {
                Ok(version) => release_tags.push((tag, version)),
                Err(e) => {
                    warn!("Tag `{tag}` matched pattern but failed to parse version: {e}");
                }
            }
        }

        // Sort by version (descending) and take the highest.
        // Another possible criteria is getting the latest tag, but we mimic the sorting logic of a
        // cargo registry.
        release_tags.sort_by(|a, b| b.1.cmp(&a.1));

        Ok(release_tags
            .into_iter()
            .find(|(_, version)| version.cmp_precedence(max_version).is_le()))
    }

    /// Get the commit associated with the tag (either an annotated tag, or a lightweight tag)
    /// We purposefully don't return option here because a tag MUST be associated with a commit,
    /// either through reference in an annotated tag object or just pointing to a commit
    /// (lightweight)
    pub fn get_tag_commit(&self, tag_name: &str) -> anyhow::Result<String> {
        let tag_ref_name = format!("refs/tags/{tag_name}");

        let reference = self.repo.find_reference(&tag_ref_name).with_context(|| {
            format!(
                "No tag found with name '{tag_name}'. \
                Please create a tag with 'git tag {tag_name}' (lightweight) \
                or 'git tag -a {tag_name}' (annotated)."
            )
        })?;

        let object = reference
            .peel(git2::ObjectType::Commit)
            .with_context(|| format!("tag '{tag_name}' does not point to a commit"))?;

        let commit_id = object.id();
        debug!("Found tag '{tag_name}' pointing to {commit_id}");

        Ok(commit_id.to_string())
    }

    /// Checkout a particular commit
    pub fn checkout_commit(&mut self, commit_sha: &str) -> anyhow::Result<()> {
        // first we convert the string to an Oid
        let id = Oid::from_str(commit_sha).context("convert commit sha to oid")?;

        // Actually checkout the files to update the working directory
        let obj = self.repo.find_object(id, None).context("find object")?;
        let mut checkout_builder = git2::build::CheckoutBuilder::new();
        checkout_builder.force(); // Force checkout to overwrite working directory
        self.repo
            .checkout_tree(&obj, Some(&mut checkout_builder))
            .context("checkout tree to update working directory")?;

        // Set HEAD after checkout
        self.repo
            .set_head_detached(id)
            .context("set head to detached commit")?;

        debug!("Checked out commit {commit_sha}");
        Ok(())
    }

    /// Delete a local branch
    pub fn delete_branch(&mut self, branch_name: &str) -> anyhow::Result<()> {
        let mut branch = self
            .repo
            .find_branch(branch_name, git2::BranchType::Local)
            .context("find local branch")?;
        branch.delete().context("delete branch")?;
        Ok(())
    }
}

/// We maintain a handle to the temp dir so it doesn't delete itself before the worktree is cleaned
/// up
/// NOTE: As stated in the destructor docs: "The fields of a struct are dropped in declaration order."
/// <https://doc.rust-lang.org/reference/destructors.html>
pub struct GitWorkTree {
    worktree: Worktree,
    _tmp_dir_handle: TempDir,
}

// NOTE: We attempt to clean up resources on drop just so we don't forget to do so. Failing to
// clean the resources just logs things, although if things fail it may cause problems the next
// time you run (but shouldn't because we use random temp dirs anyways)
impl Drop for GitWorkTree {
    fn drop(&mut self) {
        debug!(
            "cleaning up worktree {:?}",
            self.path().to_str().unwrap_or_default()
        );

        // open a repo so we can delete the branch, would be better to hold a reference back to the
        // original repo to do it for us (similar to RefCell), but this will suffice for now
        let mut repo = match GitRepo::open(self.path()) {
            Ok(r) => r,
            Err(e) => {
                error!("Error creating repo to drop branch: {e:?}");
                return;
            }
        };

        // change to head so we can delete this branch
        let head_target = match repo.repo.head() {
            Ok(head) => {
                if let Some(target) = head.target() {
                    target
                } else {
                    warn!("Head has no target, cannot detach head for worktree cleanup");
                    return;
                }
            }
            Err(e) => {
                warn!("Error getting head for worktree cleanup: {e:?}");
                return;
            }
        };
        if let Err(e) = repo.repo.set_head_detached(head_target) {
            warn!("Error setting head detached for worktree cleanup: {e:?}");
            return;
        }

        // go ahead and delete the branch now
        match self.worktree.name() {
            Ok(Some(branch_name)) => {
                if let Err(e) = repo.delete_branch(branch_name) {
                    error!("Error deleting branch: {e:?}");
                }
            }
            Ok(None) => warn!("Worktree has no valid UTF-8 name, cannot delete branch"),
            Err(e) => warn!("Error getting worktree name for cleanup: {e:?}"),
        }

        // death to the trees!
        if let Err(e) = self.worktree.prune(Some(
            WorktreePruneOptions::new().working_tree(true).valid(true),
        )) {
            warn!("Couldn't prune worktree: {e:?}");
        }
    }
}

impl GitWorkTree {
    pub fn path(&self) -> &Path {
        self.worktree.path()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_utils::Utf8TempDir;
    use crate::release_regex::get_release_regex;

    #[test]
    fn packages_sharing_a_tag_template_find_their_own_release_tag() {
        let dir = Utf8TempDir::new().unwrap();
        let repo = git_cmd::Repo::init(dir.path());
        for tag in ["schema-v1.36.0", "schema-v2.0.0-beta.4", "schema-v2.0.0"] {
            repo.tag_lightweight(tag).unwrap();
        }
        let repo = GitRepo::open(dir.path()).unwrap();
        let regex = get_release_regex("schema-v{{ version }}", "ignored").unwrap();
        let latest = |version: &str| {
            let version = Version::parse(version).unwrap();
            let (tag, _) = repo
                .get_release_tag(&regex, "ignored", &version)
                .unwrap()
                .unwrap();
            tag
        };

        assert_eq!(latest("1.36.0"), "schema-v1.36.0");
        assert_eq!(latest("2.0.0-beta.4"), "schema-v2.0.0-beta.4");
    }
}
