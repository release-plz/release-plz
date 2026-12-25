use std::{process::Command, time::Duration};

use assert_cmd::assert::Assert;
use cargo_metadata::{
    Package,
    camino::{Utf8Path, Utf8PathBuf},
    semver::Version,
};
use cargo_utils::{CARGO_TOML, LocalManifest, cargo_registries_token_env_var_name};
use git_cmd::Repo;
use release_plz_core::{
    DEFAULT_BRANCH_PREFIX, GitClient, GitForge, GitPr, Gitea, PackageDownloader, Pr, RepoUrl,
    fs_utils::{Utf8TempDir, canonicalize_utf8},
};
use secrecy::SecretString;

use tracing::info;

use super::{
    TEST_REGISTRY, TEST_SPARSE_REGISTRY, fake_utils, gitea::GiteaContext, package::TestPackage,
};

const CRATES_DIR: &str = "crates";
const PR_BRANCH_PREFIX: &str = "PR_BRANCH_PREFIX";
const RELEASE_PLZ_LOG: &str = "RELEASE_PLZ_LOG";

/// It contains the universe in which release-plz runs.
pub struct TestContext {
    pub gitea: GiteaContext,
    test_dir: Utf8TempDir,
    /// Release-plz git client. It's here just for code reuse.
    git_client: GitClient,
    is_workspace: bool,
    pub repo: Repo,
}

impl TestContext {
    pub fn cargo_target_dir(&self) -> Utf8PathBuf {
        self.test_dir.path().join("target")
    }

    async fn init_context(is_workspace: bool) -> Self {
        test_logs::init();
        let repo_name = fake_utils::fake_id();
        let gitea = GiteaContext::new(repo_name).await;
        let test_dir = Utf8TempDir::new().unwrap();
        info!("test directory: {:?}", test_dir.path());
        let repo_url = gitea.repo_clone_url();
        git_clone(test_dir.path(), &repo_url);

        let git_client = git_client(&repo_url, &gitea.token);

        let repo_dir = test_dir.path().join(&gitea.repo);
        let repo = configure_repo(&repo_dir, &gitea);
        Self {
            gitea,
            test_dir,
            git_client,
            is_workspace,
            repo,
        }
    }

    pub fn package_path(&self, package_name: &str) -> Utf8PathBuf {
        if self.is_workspace {
            self.repo_dir().join(CRATES_DIR).join(package_name)
        } else {
            // If it's not a workspace, the package is at the root of the repo.
            self.repo_dir()
        }
    }

    pub fn set_package_version(&self, package_name: &str, version: &Version) {
        let mut manifest =
            LocalManifest::try_new(&self.package_path(package_name).join(CARGO_TOML)).unwrap();
        manifest.set_package_version(version);
        manifest.write().unwrap();
    }

    pub fn push_all_changes(&self, commit_message: &str) {
        self.repo.add_all_and_commit(commit_message).unwrap();
        self.repo.git(&["push"]).unwrap();
    }

    pub async fn push_to_pr(&self, commit_message: &str, branch: &str) {
        self.repo.git(&["checkout", "-b", branch]).unwrap();
        self.repo.add_all_and_commit(commit_message).unwrap();
        self.repo.git(&["push", "origin", branch]).unwrap();
        let pr = Pr {
            base_branch: "main".to_string(),
            branch: branch.to_string(),
            title: commit_message.to_string(),
            body: "This is my pull request".to_string(),
            draft: false,
            labels: vec![],
        };
        self.git_client.open_pr(&pr).await.unwrap();
        // go back to main
        self.repo.git(&["checkout", "-"]).unwrap();
    }

    pub async fn new() -> Self {
        let context = Self::init_context(false).await;
        let package = TestPackage::new(&context.gitea.repo);
        package.cargo_init(context.repo.directory());
        context.run_cargo_check();
        context.push_all_changes("cargo init");
        context
    }

    pub async fn new_workspace(crates: &[&str]) -> Self {
        let packages: Vec<TestPackage> = crates.iter().map(TestPackage::new).collect();
        Self::new_workspace_with_packages(&packages).await
    }

    pub async fn new_workspace_with_packages(crates: &[TestPackage]) -> Self {
        let context = Self::init_context(true).await;
        let root_cargo_toml = {
            let quoted_crates: Vec<String> = crates
                .iter()
                .map(|c| format!("\"{CRATES_DIR}/{}\"", c.name))
                .collect();
            let crates_list = quoted_crates.join(",");
            format!("[workspace]\nresolver = \"3\"\nmembers = [{crates_list}]\n")
        };
        fs_err::write(context.repo.directory().join("Cargo.toml"), root_cargo_toml).unwrap();

        for package in crates {
            let crate_dir = context.package_path(&package.name);
            fs_err::create_dir_all(&crate_dir).unwrap();
            package.cargo_init(&crate_dir);
        }

        // add dependencies after all writing all Cargo.toml files
        for package in crates {
            let crate_dir = context.package_path(&package.name);
            package.write_dependencies(&crate_dir);
        }

        context.run_cargo_check();
        context.push_all_changes("cargo init");
        context
    }

    pub async fn merge_all_prs(&self) {
        let opened_prs = self.opened_prs("").await;
        for pr in opened_prs {
            self.gitea.merge_pr_retrying(pr.number).await;
        }
        self.repo.git(&["pull"]).unwrap();
    }

    pub async fn merge_release_pr(&self) {
        let opened_prs = self.opened_release_prs().await;
        assert_eq!(opened_prs.len(), 1);
        self.gitea.merge_pr_retrying(opened_prs[0].number).await;
        self.repo.git(&["pull"]).unwrap();
    }

    /// Running this will create the Cargo.lock file if missing.
    pub fn run_cargo_check(&self) {
        super::cmd::cargo_cmd()
            .current_dir(self.repo.directory())
            .arg("check")
            .assert()
            .success();
    }

    pub fn run_cargo_publish(&self, package_name: &str) {
        self.cargo_publish_command(package_name).assert().success();
    }

    pub fn cargo_publish_command(&self, package_name: &str) -> assert_cmd::Command {
        let token_env_var = cargo_registries_token_env_var_name(TEST_REGISTRY).unwrap();
        let mut command = super::cmd::cargo_cmd();
        command
            .current_dir(self.repo.directory())
            .env("CARGO_TARGET_DIR", self.cargo_target_dir())
            .env(token_env_var, format!("Bearer {}", self.gitea.token))
            .arg("publish")
            .arg("-p")
            .arg(package_name)
            .arg("--registry")
            .arg(TEST_REGISTRY);
        command
    }

    pub fn run_update(&self) -> Assert {
        self.update_command().assert()
    }

    pub fn update_command(&self) -> assert_cmd::Command {
        let mut command = super::cmd::release_plz_cmd(&self.cargo_target_dir());
        command
            .current_dir(self.repo_dir())
            .env(RELEASE_PLZ_LOG, log_level())
            .arg("update")
            .arg("--verbose")
            .arg("--registry")
            .arg(TEST_REGISTRY);
        command
    }

    pub fn run_release_pr(&self) -> Assert {
        self.release_pr_command(&self.gitea.token).assert()
    }

    pub fn run_release_pr_with_log(&self, log: &str) -> Assert {
        self.release_pr_command(&self.gitea.token)
            .env(RELEASE_PLZ_LOG, log)
            .assert()
    }

    pub fn release_pr_command(&self, git_token: &str) -> assert_cmd::Command {
        let mut command = super::cmd::release_plz_cmd(&self.cargo_target_dir());
        command
            .current_dir(self.repo_dir())
            .env(RELEASE_PLZ_LOG, log_level())
            .arg("release-pr")
            .arg("--verbose")
            .arg("--git-token")
            .arg(git_token)
            .arg("--forge")
            .arg("gitea")
            .arg("--registry")
            .arg(TEST_REGISTRY)
            .arg("--output")
            .arg("json")
            .timeout(Duration::from_secs(300));
        command
    }

    pub fn run_release_pr_with_prefix(&self, pr_branch_prefix: &str) -> Assert {
        super::cmd::release_plz_cmd(&self.cargo_target_dir())
            .current_dir(self.repo_dir())
            .env(RELEASE_PLZ_LOG, log_level())
            .env(PR_BRANCH_PREFIX, pr_branch_prefix)
            .arg("release-pr")
            .arg("--verbose")
            .arg("--git-token")
            .arg(&self.gitea.token)
            .arg("--forge")
            .arg("gitea")
            .arg("--registry")
            .arg(TEST_REGISTRY)
            .arg("--output")
            .arg("json")
            .timeout(Duration::from_secs(300))
            .assert()
    }

    pub fn run_release(&self) -> Assert {
        self.release_command().assert()
    }

    pub fn release_command(&self) -> assert_cmd::Command {
        let mut command = self.release_command_without_registry();
        command.arg("--registry").arg(TEST_REGISTRY);
        command
    }

    /// `release` command without `--registry`, so packages are published
    /// to the registries of their `publish` field.
    pub fn release_command_without_registry(&self) -> assert_cmd::Command {
        let token_env_var = cargo_registries_token_env_var_name(TEST_REGISTRY).unwrap();
        let mut command = super::cmd::release_plz_cmd(&self.cargo_target_dir());
        command
            .current_dir(self.repo_dir())
            .env(RELEASE_PLZ_LOG, log_level())
            .env(token_env_var, format!("Bearer {}", self.gitea.token))
            .arg("release")
            .arg("--verbose")
            .arg("--git-token")
            .arg(&self.gitea.token)
            .arg("--forge")
            .arg("gitea")
            .arg("--output")
            .arg("json")
            .timeout(Duration::from_secs(300));
        command
    }

    pub fn repo_dir(&self) -> Utf8PathBuf {
        canonicalize_utf8(self.repo.directory()).unwrap()
    }

    pub async fn opened_release_prs(&self) -> Vec<GitPr> {
        self.opened_prs(DEFAULT_BRANCH_PREFIX).await
    }

    pub async fn opened_prs(&self, branch_prefix: &str) -> Vec<GitPr> {
        self.git_client.opened_prs(branch_prefix).await.unwrap()
    }

    pub async fn opened_prs_with_prefix(&self, prefix: &str) -> Vec<GitPr> {
        self.git_client.opened_prs(prefix).await.unwrap()
    }

    pub fn write_release_plz_toml(&self, content: &str) {
        let release_plz_toml_path = self.repo_dir().join("release-plz.toml");
        fs_err::write(release_plz_toml_path, content).unwrap();
        self.push_all_changes("add config file");
    }

    pub fn append_cargo_config(&self, content: &str) {
        let config_path = self.repo_dir().join(".cargo/config.toml");
        let mut config = fs_err::read_to_string(&config_path).unwrap();
        config.push_str(content);
        fs_err::write(config_path, config).unwrap();
    }

    pub fn write_changelog(&self, content: &str) {
        let changelog_path = self.repo_dir().join("CHANGELOG.md");
        fs_err::write(changelog_path, content).unwrap();
        self.push_all_changes("edit changelog");
    }

    pub fn read_changelog(&self) -> String {
        let changelog_path = self.repo_dir().join("CHANGELOG.md");
        fs_err::read_to_string(changelog_path).unwrap()
    }

    pub fn package_downloader(
        &self,
        packages: impl IntoIterator<Item = impl Into<String>>,
        dest_dir: &Utf8Path,
    ) -> PackageDownloader {
        PackageDownloader::new(packages, dest_dir.as_str())
            .with_registry(TEST_REGISTRY.to_string())
            .with_cargo_cwd(self.repo_dir())
    }

    pub async fn download_package(&self, dest_dir: &Utf8Path) -> Vec<Package> {
        self.package_downloader([&self.gitea.repo], dest_dir)
            .download()
            .await
            .unwrap()
    }
}

pub fn run_set_version(directory: &Utf8Path, args: &str) {
    let args: Vec<_> = args.split(' ').collect();
    let target_dir = Utf8PathBuf::from("target");
    super::cmd::release_plz_cmd(&target_dir)
        .current_dir(directory)
        .env(RELEASE_PLZ_LOG, log_level())
        .arg("set-version")
        .args(&args)
        .assert()
        .success();
}

fn log_level() -> String {
    if std::env::var("ENABLE_LOGS").is_ok() {
        std::env::var(RELEASE_PLZ_LOG).unwrap_or("DEBUG,hyper=INFO".to_string())
    } else {
        "ERROR".to_string()
    }
}

fn configure_repo(repo_dir: &Utf8Path, gitea: &GiteaContext) -> Repo {
    let username = gitea.user.username();
    let repo = Repo::new(repo_dir).unwrap();
    // config local user
    repo.git(&["config", "user.name", username]).unwrap();
    // set email
    repo.git(&["config", "user.email", &gitea.user.email()])
        .unwrap();
    repo.disable_gpg_signing().unwrap();

    create_cargo_config(repo_dir, gitea);

    repo
}

fn create_cargo_config(repo_dir: &Utf8Path, gitea: &GiteaContext) {
    let config_dir = repo_dir.join(".cargo");
    fs_err::create_dir(&config_dir).unwrap();
    let config_file = config_dir.join("config.toml");
    let cargo_config = cargo_config(&gitea.cargo_index_url(), &gitea.cargo_sparse_index_url());
    fs_err::write(config_file, cargo_config).unwrap();
}

fn cargo_config(index_url: &str, sparse_index_url: &str) -> String {
    // matches the docker compose file
    format!(
        r#"[registry]
default = "{TEST_REGISTRY}"

[registries.{TEST_REGISTRY}]
index = "{index_url}"

[registries.{TEST_SPARSE_REGISTRY}]
index = "{sparse_index_url}"

[net]
git-fetch-with-cli = true
"#
    )
}

fn git_client(repo_url: &str, token: &str) -> GitClient {
    let git_forge = GitForge::Gitea(
        Gitea::new(
            RepoUrl::new(repo_url).unwrap(),
            SecretString::from(token.to_string()),
        )
        .unwrap(),
    );
    GitClient::new(git_forge).unwrap()
}

fn git_clone(path: &Utf8Path, repo_url: &str) {
    let result = Command::new("git")
        .current_dir(path)
        .arg("clone")
        .arg(repo_url)
        .spawn()
        .unwrap()
        .wait()
        .unwrap();
    assert!(result.success());
}
