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

// Reading `CI_JOB_TOKEN` only when `GITLAB_CI=true` matches the `glab` CLI's CI auto-login behavior.
pub(super) fn resolve_gitlab_token(
    git_token: Option<String>,
    token_type: Option<GitLabTokenType>,
    env: impl Fn(&str) -> Option<String>,
) -> anyhow::Result<Option<(SecretString, GitLabTokenType)>> {
    let (token, only_ci_job_token) = match git_token {
        Some(token) => (token, false),
        None if env("GITLAB_CI").as_deref() == Some("true") => match env("CI_JOB_TOKEN") {
            Some(token) => (token, true),
            None => return Ok(None),
        },
        None => return Ok(None),
    };

    let token_type = match token_type {
        Some(token_type) if only_ci_job_token && token_type != GitLabTokenType::Job => {
            anyhow::bail!(
                "`--git-token-type` is not `job`, but no git token is set and only `CI_JOB_TOKEN` is available. \
                 Set `--git-token`, or use `--git-token-type job` to authenticate with the CI job token."
            );
        }
        Some(token_type) => token_type,
        None if only_ci_job_token => GitLabTokenType::Job,
        None => GitLabTokenType::PersonalAccess,
    };

    Ok(Some((SecretString::from(token), token_type)))
}

pub(super) fn git_forge(
    repo: RepoUrl,
    git_token: Option<String>,
    token_type: Option<GitTokenTypeArg>,
    forge: Option<GitForgeKind>,
    operation: &str,
) -> anyhow::Result<Option<GitForge>> {
    let forge = match forge {
        Some(forge) => forge,
        None if repo.is_on_github_dot_com() => GitForgeKind::Github,
        None => anyhow::bail!(
            "Can't {operation}: the repository host isn't recognized as GitHub.com. Select a forge with `--forge`; GitHub Enterprise Server requires `--forge github`."
        ),
    };

    if forge == GitForgeKind::Gitlab {
        let env = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let Some((token, token_type)) =
            resolve_gitlab_token(git_token, token_type.map(Into::into), env)?
        else {
            return Ok(None);
        };
        let gitlab = GitLab::new(repo, token)?.with_token_type(token_type);
        return Ok(Some(GitForge::Gitlab(gitlab)));
    }

    anyhow::ensure!(
        token_type.is_none(),
        "`--git-token-type` is only supported for GitLab"
    );
    let Some(token) = git_token else {
        return Ok(None);
    };
    let token = SecretString::from(token);
    Ok(Some(match forge {
        GitForgeKind::Github => GitForge::Github(GitHub::from_repo_url(repo, token)?),
        GitForgeKind::Gitea => GitForge::Gitea(Gitea::new(repo, token)?),
        GitForgeKind::Gitlab => unreachable!("handled above"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn implicit_github_forge_rejects_unknown_host() {
        let repo = RepoUrl::new("https://git.company.example/owner/repo").unwrap();

        let error =
            git_forge(repo, Some("token".to_string()), None, None, "create PR").unwrap_err();

        assert!(error.to_string().contains("Can't create PR"));
        assert!(error.to_string().contains("--forge github"));
    }

    #[test]
    fn explicit_github_forge_accepts_enterprise_host() {
        let repo = RepoUrl::new("https://git.company.example/owner/repo").unwrap();

        assert!(matches!(
            git_forge(
                repo,
                Some("token".to_string()),
                None,
                Some(GitForgeKind::Github),
                "create release"
            )
            .unwrap(),
            Some(GitForge::Github(_))
        ));
    }

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        }
    }

    fn resolved(
        git_token: Option<&str>,
        token_type: Option<GitLabTokenType>,
        vars: &[(&str, &str)],
    ) -> anyhow::Result<Option<(String, GitLabTokenType)>> {
        use secrecy::ExposeSecret as _;

        Ok(
            resolve_gitlab_token(git_token.map(str::to_string), token_type, env(vars))?
                .map(|(token, kind)| (token.expose_secret().to_string(), kind)),
        )
    }

    const IN_CI: [(&str, &str); 2] = [("GITLAB_CI", "true"), ("CI_JOB_TOKEN", "job")];

    #[test]
    fn explicit_git_token_defaults_to_personal_access() {
        let actual = resolved(Some("pat"), None, &IN_CI).unwrap();
        assert_eq!(
            actual,
            Some(("pat".to_string(), GitLabTokenType::PersonalAccess))
        );
    }

    #[test]
    fn ci_job_token_is_used_as_job_token_when_nothing_else_is_set() {
        let actual = resolved(None, None, &IN_CI).unwrap();
        assert_eq!(actual, Some(("job".to_string(), GitLabTokenType::Job)));
    }

    #[test]
    fn ci_job_token_is_ignored_outside_gitlab_ci() {
        let actual = resolved(None, None, &[("CI_JOB_TOKEN", "job")]).unwrap();
        assert_eq!(actual, None);
    }

    #[test]
    fn explicit_job_type_uses_ci_job_token_when_no_git_token_is_set() {
        let actual = resolved(None, Some(GitLabTokenType::Job), &IN_CI).unwrap();
        assert_eq!(actual, Some(("job".to_string(), GitLabTokenType::Job)));
    }

    #[test]
    fn explicit_job_type_keeps_explicit_git_token() {
        let actual = resolved(Some("tok"), Some(GitLabTokenType::Job), &IN_CI).unwrap();
        assert_eq!(actual, Some(("tok".to_string(), GitLabTokenType::Job)));
    }

    #[test]
    fn explicit_personal_access_type_without_git_token_ignores_ci_job_token_and_errors() {
        let result = resolved(None, Some(GitLabTokenType::PersonalAccess), &IN_CI);
        assert!(result.is_err());
    }

    #[test]
    fn no_tokens_resolves_to_none() {
        assert_eq!(resolved(None, None, &[]).unwrap(), None);
    }
}
