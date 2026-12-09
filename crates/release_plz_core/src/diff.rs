use cargo_metadata::semver::Version;
use git_cliff_core::{commit::Signature, contributor::RemoteContributor};
use regex::Regex;

use crate::semver_check::SemverCheck;

/// Difference between local and registry package (i.e. the last released version)
#[derive(Debug, Clone)]
pub(crate) struct Diff {
    /// List of commits from last released version to last local changes.
    pub commits: Vec<Commit>,
    /// Commits of the packages in `changelog_include` that aren't in `commits`.
    /// Like a local dependency update, they bump the version at most by a patch.
    pub included_commits: Vec<Commit>,
    /// Whether the package name exists in the registry or not.
    pub registry_package_exists: bool,
    /// Whether the current local version is published to the registry.
    /// If the current version is still unpublished, the package will not be processed.
    pub is_version_published: bool,
    /// Semver incompatible changes.
    pub semver_check: SemverCheck,
    /// The last released/published version from the registry.
    /// This is set when the local version is already bumped (higher than registry version).
    /// Used to generate correct version transitions in PR body (e.g., "0.1.0 -> 0.2.0")
    /// and correct compare URLs in changelogs.
    pub registry_version: Option<Version>,
}

#[derive(Debug, PartialEq, Eq, Clone, Default)]
pub struct Commit {
    pub id: String,
    pub message: String,
    pub author: Signature,
    pub committer: Signature,
    pub remote: RemoteContributor,
}

impl Commit {
    pub fn new(id: String, message: String) -> Self {
        Self {
            id,
            message,
            ..Self::default()
        }
    }

    pub fn is_conventional(&self) -> bool {
        git_conventional::Commit::parse(&self.message).is_ok()
    }

    pub fn to_cliff_commit(&self) -> git_cliff_core::commit::Commit<'_> {
        let has_remote_info = self.remote.username.is_some() || self.remote.pr_number.is_some();
        let remote = has_remote_info.then(|| self.remote.clone());
        git_cliff_core::commit::Commit {
            id: self.id.clone(),
            message: self.message.clone(),
            author: self.author.clone(),
            committer: self.committer.clone(),
            remote,
            ..Default::default()
        }
    }
}

impl Diff {
    pub fn new(registry_package_exists: bool) -> Self {
        Self {
            commits: vec![],
            included_commits: vec![],
            registry_package_exists,
            is_version_published: true,
            semver_check: SemverCheck::Skipped,
            registry_version: None,
        }
    }

    pub fn should_update_version(&self) -> bool {
        // `is_version_published = true`` means the current local version equals the registry version
        // (e.g., local is 0.1.0, registry is 0.1.0).
        // In this case, if there are new commits, we should bump the version to create a new release.
        //
        // If `is_version_published = false`, it means the local version is already bumped,
        // so we only need to update the changelog, if necessary.
        self.registry_package_exists && self.has_commits() && self.is_version_published
    }

    pub fn has_commits(&self) -> bool {
        !self.commits.is_empty() || !self.included_commits.is_empty()
    }

    /// The package commits, followed by the included ones.
    pub fn all_commits(&self) -> impl Iterator<Item = &Commit> {
        self.commits.iter().chain(&self.included_commits)
    }

    /// Mark that the local version is already bumped (not yet published to registry).
    /// `registry_version` is the last published version, used to generate correct
    /// version transitions and compare URLs.
    pub fn set_version_unpublished(&mut self, registry_version: Version) {
        self.is_version_published = false;
        self.registry_version = Some(registry_version);
    }

    /// Record the last published version, used to generate correct version
    /// transitions and compare URLs, without marking the local version as
    /// unpublished.
    pub fn set_registry_version(&mut self, registry_version: Version) {
        self.registry_version = Some(registry_version);
    }

    pub fn set_semver_check(&mut self, semver_check: SemverCheck) {
        self.semver_check = semver_check;
    }

    pub fn include_commits(&mut self, commits: &[Commit]) {
        for c in commits {
            if !self.all_commits().any(|commit| commit == c) {
                self.included_commits.push(c.clone());
            }
        }
    }

    /// Return `true` if any commit message matches the given pattern.
    pub fn any_commit_matches(&self, pattern: &Regex) -> bool {
        self.all_commits()
            .any(|commit| pattern.is_match(&commit.message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn create_diff() -> Diff {
        let mut diff = Diff::new(false);
        diff.commits.push(Commit::new(
            "1e6903d".to_string(),
            "feature release".to_string(),
        ));
        diff
    }

    #[test]
    fn conventional_commit_check_uses_the_message() {
        for (message, expected) in [
            ("feat: add feature", true),
            ("fix(scope): correct behavior", true),
            ("feat!: change behavior", true),
            ("feat: add feature\n\nBREAKING CHANGE: new API", true),
            ("update readme", false),
            ("", false),
            ("update readme\n\nfeat: this is only the body", false),
        ] {
            let commit = Commit::new("1e6903d".to_string(), message.to_string());
            assert_eq!(commit.is_conventional(), expected, "{message:?}");
        }
    }

    #[test]
    fn test_is_commit_message_matched() {
        let diff = create_diff();
        let pattern = Regex::new(r"^feat").unwrap();
        let present = diff.any_commit_matches(&pattern);
        assert!(present);
    }

    #[test]
    fn remote_is_omitted_from_cliff_commit_without_remote_info() {
        let commit = Commit::new("1e6903d".to_string(), "feat: something".to_string());
        assert_eq!(commit.to_cliff_commit().remote, None);
    }

    #[test]
    fn remote_pr_number_is_kept_in_cliff_commit_without_username() {
        let mut commit = Commit::new("1e6903d".to_string(), "feat: something".to_string());
        commit.remote = RemoteContributor {
            username: None,
            pr_number: Some(42),
            ..RemoteContributor::default()
        };
        let remote = commit.to_cliff_commit().remote.unwrap();
        assert_eq!(remote.username, None);
        assert_eq!(remote.pr_number, Some(42));
    }

    #[test]
    fn test_is_commit_message_not_matched() {
        let diff = create_diff();
        let pattern = Regex::new(r"mismatch").unwrap();
        let present = diff.any_commit_matches(&pattern);
        assert!(!present);
    }
}
