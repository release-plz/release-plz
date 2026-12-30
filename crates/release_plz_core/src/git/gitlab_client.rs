use anyhow::Context;
use reqwest::header::{HeaderMap, HeaderValue};
use secrecy::{ExposeSecret, SecretString};
use tracing::debug;

use crate::{RepoUrl, git::forge::Remote};

// `release-plz` could optionally support OAuth2 tokens in the future.
// They are sent as `Authorization: Bearer <token>` instead of `PRIVATE-TOKEN: <token>`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GitLabTokenType {
    #[default]
    PersonalAccess,
    Job,
}

#[derive(Debug, Clone)]
pub struct GitLab {
    pub remote: Remote,
    pub token_type: GitLabTokenType,
}

impl GitLab {
    pub fn new(url: RepoUrl, token: SecretString) -> anyhow::Result<Self> {
        let base_url = url
            .gitlab_api_url()
            .parse()
            .context("invalid GitLab API URL")?;

        debug!("GitLab API URL: {base_url}");

        Ok(Self {
            remote: Remote {
                base_url,
                owner: url.owner,
                repo: url.name,
                token,
            },
            token_type: GitLabTokenType::default(),
        })
    }

    #[must_use]
    pub fn with_token_type(mut self, token_type: GitLabTokenType) -> Self {
        self.token_type = token_type;
        self
    }

    pub fn default_headers(&self) -> anyhow::Result<HeaderMap> {
        let mut headers = HeaderMap::new();
        headers.insert(
            reqwest::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );

        let mut token: HeaderValue = self
            .remote
            .token
            .expose_secret()
            .parse()
            .context("Invalid Gitlab token")?;
        token.set_sensitive(true);
        let header_name = match self.token_type {
            GitLabTokenType::PersonalAccess => "PRIVATE-TOKEN",
            GitLabTokenType::Job => "JOB-TOKEN",
        };
        headers.insert(header_name, token);

        Ok(headers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gitlab(token_type: GitLabTokenType) -> GitLab {
        let url = RepoUrl::new("https://gitlab.example.com/group/repo").unwrap();
        GitLab::new(url, SecretString::from("secret"))
            .unwrap()
            .with_token_type(token_type)
    }

    #[test]
    fn personal_access_token_type_sends_private_token_header() {
        let headers = gitlab(GitLabTokenType::PersonalAccess)
            .default_headers()
            .unwrap();
        assert_eq!(headers["PRIVATE-TOKEN"], "secret");
        assert!(!headers.contains_key("JOB-TOKEN"));
    }

    #[test]
    fn job_token_type_sends_job_token_header() {
        let headers = gitlab(GitLabTokenType::Job).default_headers().unwrap();
        assert_eq!(headers["JOB-TOKEN"], "secret");
        assert!(!headers.contains_key("PRIVATE-TOKEN"));
    }
}
