use clap::ValueEnum;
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

pub(super) struct GitCredentials {
    token: SecretString,
    gitlab_token_type: Option<GitLabTokenType>,
}

impl GitCredentials {
    pub(super) fn from_args(
        git_token: Option<String>,
        token_type: Option<GitTokenTypeArg>,
        forge: Option<GitForgeKind>,
    ) -> anyhow::Result<Option<Self>> {
        Self::resolve(
            git_token.map(SecretString::from),
            token_type.map(Into::into),
            forge,
            |name| std::env::var(name).ok().filter(|value| !value.is_empty()),
        )
    }

    // Reading `CI_JOB_TOKEN` only when `GITLAB_CI=true` matches the `glab` CLI's CI auto-login behavior.
    fn resolve(
        git_token: Option<SecretString>,
        token_type: Option<GitLabTokenType>,
        forge: Option<GitForgeKind>,
        env: impl Fn(&str) -> Option<String>,
    ) -> anyhow::Result<Option<Self>> {
        let in_gitlab_ci =
            forge == Some(GitForgeKind::Gitlab) && env("GITLAB_CI").as_deref() == Some("true");
        let (token, only_ci_job_token) = match git_token {
            Some(token) => (token, false),
            None => match env("CI_JOB_TOKEN").filter(|_| in_gitlab_ci) {
                Some(token) => (SecretString::from(token), true),
                None => return Ok(None),
            },
        };

        let gitlab_token_type = match token_type {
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

        Ok(Some(Self {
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
    credentials: GitCredentials,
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

    let GitCredentials {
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

    fn credentials(token: &str) -> GitCredentials {
        GitCredentials {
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
        let credentials = GitCredentials {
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
        token_type: Option<GitLabTokenType>,
        forge: Option<GitForgeKind>,
        vars: &[(&str, &str)],
    ) -> anyhow::Result<Option<(String, Option<GitLabTokenType>)>> {
        Ok(GitCredentials::resolve(
            git_token.map(SecretString::from),
            token_type,
            forge,
            mock_env_with(vars),
        )?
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
        let actual = resolved(None, Some(GitLabTokenType::Job), GITLAB, &IN_CI).unwrap();
        assert_eq!(
            actual,
            Some(("job".to_string(), Some(GitLabTokenType::Job)))
        );
    }

    #[test]
    fn explicit_job_type_keeps_explicit_git_token() {
        let actual = resolved(Some("tok"), Some(GitLabTokenType::Job), GITLAB, &IN_CI).unwrap();
        assert_eq!(
            actual,
            Some(("tok".to_string(), Some(GitLabTokenType::Job)))
        );
    }

    #[test]
    fn explicit_personal_access_type_without_git_token_ignores_ci_job_token_and_errors() {
        let result = resolved(None, Some(GitLabTokenType::PersonalAccess), GITLAB, &IN_CI);
        assert!(result.is_err());
    }

    #[test]
    fn no_tokens_resolves_to_none() {
        assert_eq!(resolved(None, None, GITLAB, &[]).unwrap(), None);
    }
}
