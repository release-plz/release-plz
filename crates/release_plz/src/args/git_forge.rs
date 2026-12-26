use clap::{ValueEnum, builder::NonEmptyStringValueParser};
use release_plz_core::{ForgeType, GitForge, GitHub, GitLab, GitLabTokenType, Gitea, RepoUrl};
use secrecy::SecretString;

#[derive(ValueEnum, Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum GitForgeKind {
    #[value(name = "github")]
    Github,
    #[value(name = "gitea")]
    Gitea,
    #[value(name = "gitlab")]
    Gitlab,
}

impl From<GitForgeKind> for ForgeType {
    fn from(kind: GitForgeKind) -> Self {
        match kind {
            GitForgeKind::Github => Self::Github,
            GitForgeKind::Gitea => Self::Gitea,
            GitForgeKind::Gitlab => Self::Gitlab,
        }
    }
}

#[derive(ValueEnum, Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum GitTokenTypeArg {
    #[value(name = "personal-access", alias = "pat")]
    PersonalAccess,
    #[value(name = "job")]
    Job,
}

impl From<GitTokenTypeArg> for GitLabTokenType {
    fn from(arg: GitTokenTypeArg) -> Self {
        match arg {
            GitTokenTypeArg::PersonalAccess => Self::PersonalAccess,
            GitTokenTypeArg::Job => Self::Job,
        }
    }
}

#[derive(clap::Args, Debug)]
struct RawGitCredentials {
    /// Git token used to create the pull request or release.
    #[arg(long, value_parser = NonEmptyStringValueParser::new(), visible_alias = "github-token", env, hide_env_values = true)]
    git_token: Option<String>,

    /// How `--git-token` authenticates with GitLab.
    /// Defaults to `personal-access`.
    /// If no git token is set and `GITLAB_CI=true`, `CI_JOB_TOKEN` is used with `job`.
    #[arg(long, value_enum, env = "RELEASE_PLZ_GIT_TOKEN_TYPE")]
    git_token_type: Option<GitTokenTypeArg>,
}

/// Git credentials as given by the CLI arguments and the environment.
/// Call [`GitCredentials::resolve`] to select the credentials to use for a forge.
#[derive(Clone, Debug, Default)]
pub(super) struct GitCredentials {
    git_token: Option<SecretString>,
    token_type: Option<GitLabTokenType>,
    gitlab_ci_job_token: Option<SecretString>,
}

pub(super) struct ResolvedGitCredentials {
    token: SecretString,
    gitlab_token_type: Option<GitLabTokenType>,
}

impl clap::Args for GitCredentials {
    fn augment_args(cmd: clap::Command) -> clap::Command {
        RawGitCredentials::augment_args(cmd)
    }

    fn augment_args_for_update(cmd: clap::Command) -> clap::Command {
        RawGitCredentials::augment_args_for_update(cmd)
    }
}

impl clap::FromArgMatches for GitCredentials {
    fn from_arg_matches(matches: &clap::ArgMatches) -> Result<Self, clap::Error> {
        let raw = RawGitCredentials::from_arg_matches(matches)?;
        Ok(Self::from_raw(raw, process_env))
    }

    fn update_from_arg_matches(&mut self, matches: &clap::ArgMatches) -> Result<(), clap::Error> {
        *self = Self::from_arg_matches(matches)?;
        Ok(())
    }
}

fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

impl GitCredentials {
    // Reading `CI_JOB_TOKEN` only when `GITLAB_CI=true` matches the `glab` CLI's CI auto-login behavior.
    fn from_raw(raw: RawGitCredentials, env: impl Fn(&str) -> Option<String>) -> Self {
        let in_gitlab_ci = env("GITLAB_CI").as_deref() == Some("true");
        Self {
            git_token: raw.git_token.map(SecretString::from),
            token_type: raw.git_token_type.map(Into::into),
            gitlab_ci_job_token: env("CI_JOB_TOKEN")
                .filter(|_| in_gitlab_ci)
                .map(SecretString::from),
        }
    }

    pub(super) fn resolve(
        self,
        forge: Option<GitForgeKind>,
    ) -> anyhow::Result<Option<ResolvedGitCredentials>> {
        let ci_job_token = self
            .gitlab_ci_job_token
            .filter(|_| forge == Some(GitForgeKind::Gitlab));
        let (token, only_ci_job_token) = match (self.git_token, ci_job_token) {
            (Some(token), _) => (token, false),
            (None, Some(token)) => (token, true),
            (None, None) => return Ok(None),
        };

        let gitlab_token_type = match self.token_type {
            Some(token_type) if only_ci_job_token && token_type != GitLabTokenType::Job => {
                anyhow::bail!(
                    "`--git-token-type` is not `job`, but no git token is set and only `CI_JOB_TOKEN` is available. \
                     Set `--git-token`, or use `--git-token-type job` to authenticate with the CI job token."
                );
            }
            Some(token_type) => Some(token_type),
            None if only_ci_job_token => Some(GitLabTokenType::Job),
            None => None,
        };

        Ok(Some(ResolvedGitCredentials {
            token,
            gitlab_token_type,
        }))
    }
}

fn reject_gitlab_token_type(token_type: Option<GitLabTokenType>) -> anyhow::Result<()> {
    anyhow::ensure!(
        token_type.is_none(),
        "`--git-token-type` is only supported for GitLab"
    );
    Ok(())
}

pub(super) fn git_forge(
    repo: RepoUrl,
    credentials: ResolvedGitCredentials,
    forge: Option<GitForgeKind>,
    operation: &str,
) -> anyhow::Result<GitForge> {
    let forge = match forge {
        Some(forge) => forge,
        None if repo.is_on_github_dot_com() => GitForgeKind::Github,
        None => anyhow::bail!(
            "Can't {operation}: the repository host isn't recognized as GitHub.com. Select a forge with `--forge`; GitHub Enterprise Server requires `--forge github`."
        ),
    };

    let ResolvedGitCredentials {
        token,
        gitlab_token_type,
    } = credentials;
    Ok(match forge {
        GitForgeKind::Github => {
            reject_gitlab_token_type(gitlab_token_type)?;
            GitForge::Github(GitHub::from_repo_url(repo, token)?)
        }
        GitForgeKind::Gitea => {
            reject_gitlab_token_type(gitlab_token_type)?;
            GitForge::Gitea(Gitea::new(repo, token)?)
        }
        GitForgeKind::Gitlab => GitForge::Gitlab(
            GitLab::new(repo, token)?.with_token_type(gitlab_token_type.unwrap_or_default()),
        ),
    })
}

#[cfg(test)]
mod tests {
    use secrecy::ExposeSecret as _;

    use super::*;

    fn credentials(token: &str) -> ResolvedGitCredentials {
        ResolvedGitCredentials {
            token: SecretString::from(token),
            gitlab_token_type: None,
        }
    }

    #[test]
    fn implicit_github_forge_rejects_unknown_host() {
        let repo = RepoUrl::new("https://git.company.example/owner/repo").unwrap();

        let error = git_forge(repo, credentials("token"), None, "create PR").unwrap_err();

        assert!(error.to_string().contains("Can't create PR"));
        assert!(error.to_string().contains("--forge github"));
    }

    #[test]
    fn explicit_github_forge_accepts_enterprise_host() {
        let repo = RepoUrl::new("https://git.company.example/owner/repo").unwrap();

        assert!(matches!(
            git_forge(
                repo,
                credentials("token"),
                Some(GitForgeKind::Github),
                "create release"
            )
            .unwrap(),
            GitForge::Github(_)
        ));
    }

    #[test]
    fn git_token_type_is_rejected_for_non_gitlab_forges() {
        let repo = RepoUrl::new("https://git.company.example/owner/repo").unwrap();
        let credentials = ResolvedGitCredentials {
            token: SecretString::from("token"),
            gitlab_token_type: Some(GitLabTokenType::Job),
        };

        let error = git_forge(
            repo,
            credentials,
            Some(GitForgeKind::Github),
            "create release",
        )
        .unwrap_err();

        assert!(error.to_string().contains("only supported for GitLab"));
    }

    fn mock_env_with<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        }
    }

    fn resolved(
        git_token: Option<&str>,
        token_type: Option<GitTokenTypeArg>,
        forge: Option<GitForgeKind>,
        vars: &[(&str, &str)],
    ) -> anyhow::Result<Option<(String, Option<GitLabTokenType>)>> {
        let raw = RawGitCredentials {
            git_token: git_token.map(String::from),
            git_token_type: token_type,
        };
        Ok(GitCredentials::from_raw(raw, mock_env_with(vars))
            .resolve(forge)?
            .map(|credentials| {
                (
                    credentials.token.expose_secret().to_string(),
                    credentials.gitlab_token_type,
                )
            }))
    }

    const GITLAB: Option<GitForgeKind> = Some(GitForgeKind::Gitlab);
    const IN_CI: [(&str, &str); 2] = [("GITLAB_CI", "true"), ("CI_JOB_TOKEN", "job")];

    #[test]
    fn explicit_git_token_has_no_default_gitlab_token_type() {
        let actual = resolved(Some("pat"), None, GITLAB, &IN_CI).unwrap();
        assert_eq!(actual, Some(("pat".to_string(), None)));
    }

    #[test]
    fn ci_job_token_is_used_as_job_token_when_nothing_else_is_set() {
        let actual = resolved(None, None, GITLAB, &IN_CI).unwrap();
        assert_eq!(
            actual,
            Some(("job".to_string(), Some(GitLabTokenType::Job)))
        );
    }

    #[test]
    fn ci_job_token_is_ignored_outside_gitlab_ci() {
        let actual = resolved(None, None, GITLAB, &[("CI_JOB_TOKEN", "job")]).unwrap();
        assert_eq!(actual, None);
    }

    #[test]
    fn ci_job_token_is_ignored_for_other_forges() {
        assert_eq!(resolved(None, None, None, &IN_CI).unwrap(), None);
        assert_eq!(
            resolved(None, None, Some(GitForgeKind::Github), &IN_CI).unwrap(),
            None
        );
    }

    #[test]
    fn explicit_job_type_uses_ci_job_token_when_no_git_token_is_set() {
        let actual = resolved(None, Some(GitTokenTypeArg::Job), GITLAB, &IN_CI).unwrap();
        assert_eq!(
            actual,
            Some(("job".to_string(), Some(GitLabTokenType::Job)))
        );
    }

    #[test]
    fn explicit_job_type_keeps_explicit_git_token() {
        let actual = resolved(Some("tok"), Some(GitTokenTypeArg::Job), GITLAB, &IN_CI).unwrap();
        assert_eq!(
            actual,
            Some(("tok".to_string(), Some(GitLabTokenType::Job)))
        );
    }

    #[test]
    fn explicit_personal_access_type_without_git_token_ignores_ci_job_token_and_errors() {
        let result = resolved(None, Some(GitTokenTypeArg::PersonalAccess), GITLAB, &IN_CI);
        assert!(result.is_err());
    }

    #[test]
    fn no_tokens_resolves_to_none() {
        assert_eq!(resolved(None, None, GITLAB, &[]).unwrap(), None);
    }
}
