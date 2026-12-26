mod gh;

use std::io::Write;

use anyhow::Context;
use cargo_metadata::camino::{Utf8Path, Utf8PathBuf};
use release_plz_core::{Project, ReleaseMetadata, ReleaseMetadataBuilder};
use std::collections::HashSet;

const CARGO_REGISTRY_TOKEN: &str = "CARGO_REGISTRY_TOKEN";

#[derive(Clone, Copy, PartialEq, Eq)]
enum GitHubToken {
    Default,
    Pat,
    App,
}

pub fn init(
    manifest_path: &Utf8Path,
    toml_check: bool,
    github_app_oidc: bool,
) -> anyhow::Result<()> {
    ensure_gh_is_installed()?;

    // Create a Project instance to check mandatory fields
    let metadata = cargo_utils::get_manifest_metadata(manifest_path)?;
    let project = Project::new(
        manifest_path,
        None,
        &HashSet::new(),
        &metadata,
        &NoopReleaseMetadataBuilder,
    )?;

    if toml_check {
        project.check_mandatory_fields()?;
    }

    // get the repo url early to verify that the github repository is configured correctly
    let repo_url = gh::repo_url()?;
    let branch = gh::default_branch()?;

    greet();
    if github_app_oidc {
        configure_github_app(&repo_url, &branch)?;
    }
    let trusted_publishing = should_use_trusted_publishing()?;
    if trusted_publishing {
        print_settings_urls(&project, github_app_oidc)?;
    } else {
        store_cargo_token()?;
    }

    let persist_credentials = !should_disable_persist_credentials()?;

    let github_token = if github_app_oidc {
        GitHubToken::App
    } else {
        enable_pr_permissions(&repo_url)?;
        store_github_token()?
    };
    write_actions_yaml(
        &branch,
        github_token,
        trusted_publishing,
        persist_credentials,
    )?;

    let secrets_stored = !trusted_publishing || github_token == GitHubToken::Pat;
    print_recap(&repo_url, secrets_stored);
    Ok(())
}

fn actions_file_parent() -> Utf8PathBuf {
    Utf8Path::new(".github").join("workflows")
}

fn actions_file() -> Utf8PathBuf {
    actions_file_parent().join("release-plz.yml")
}

fn should_use_trusted_publishing() -> anyhow::Result<bool> {
    ask_confirmation(
        "👉 Do you want to use trusted publishing? (Recommended). Learn more at https://crates.io/docs/trusted-publishing.",
    )
}

fn should_disable_persist_credentials() -> anyhow::Result<bool> {
    ask_confirmation(
        "👉 Do you want to set `persist-credentials: false` in CI? If yes, you can't use tag signing. (Recommended). Learn more at https://release-plz.dev/docs/github/persist-credentials.",
    )
}

fn print_settings_urls(project: &Project, github_app_oidc: bool) -> anyhow::Result<()> {
    let environment = if github_app_oidc {
        "Already using trusted publishing without an environment? First deploy `environment: release-plz` on the release job only and wait for older runs to finish.
- Switching from another required environment? Pause releases until the workflow and crates.io settings match.
- Require the `release-plz` environment for every crate. Remove any unrestricted publisher for this workflow before deploying the generated workflow.
- Keep the environment on the release job if you roll back."
    } else {
        "If you use an environment, edit the final workflow file."
    };
    println!(
        "Enable trusted publishing for your crates. Note:
- The default workflow name is `release-plz.yml`.
- {environment}

Settings URLs:"
    );

    let publishable_packages = &project.publishable_packages();
    let settings_urls = publishable_packages.iter().map(|package| {
        let package_name = &package.name;
        format!("https://crates.io/crates/{package_name}/settings/new-trusted-publisher")
    });

    for url in settings_urls {
        println!("* {url}");
    }
    println!("\nType Enter when done.");

    read_stdin()?;

    Ok(())
}

fn greet() {
    println!(
        "👋 This process will guide you in setting up release-plz in your GitHub repository using `gh` (the GitHub CLI)."
    );
}

fn configure_github_app(repo_url: &str, branch: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        gh::is_in_organization()?,
        "--github-app-oidc requires an organization-owned repository. Run `release-plz init` without this flag for a personal repository."
    );
    println!(
        "👉 Set up a private GitHub App owned by the repository's organization.
1. Install it on {repo_url} with read and write access to Contents and Pull requests.
2. Create a workload federation policy for this repository. Trust only pushes to `{branch}` running `.github/workflows/release-plz.yml`.
   Omit the environment claim so both jobs can authenticate.
3. Save the app's client ID as the repository variable APP_CLIENT_ID at {repo_url}/settings/variables/actions.

Learn more at https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/creating-a-workload-federation-policy-for-a-github-app
Type Enter when done."
    );
    read_stdin()?;
    Ok(())
}

fn store_cargo_token() -> anyhow::Result<()> {
    println!("👉 Paste your cargo registry token to store it in the GitHub actions repository secrets.
💡 You can create a crates.io token on https://crates.io/settings/tokens/new, specifying the following scopes: \"publish-new\" and \"publish-update\".");
    gh::store_secret(CARGO_REGISTRY_TOKEN)?;
    Ok(())
}

fn enable_pr_permissions(repo_url: &str) -> anyhow::Result<()> {
    println!("
👉 Go to {} and enable the option \"Allow GitHub Actions to create and approve pull requests\". Type Enter when done.", actions_settings_url(repo_url));
    read_stdin()?;
    Ok(())
}

fn store_github_token() -> anyhow::Result<GitHubToken> {
    let should_create_token = ask_confirmation(
        "👉 Do you want release-plz to use a GitHub Personal Access Token (PAT)? This lets CI run automatically on release PRs and tags.",
    )?;

    if should_create_token {
        println!("
👉 Paste your GitHub PAT.
💡 Create a GitHub PAT following these instructions:

   1. Go to https://github.com/settings/personal-access-tokens/new.
   2. Under \"Only selected repositories\", select the repositories where you want to use the PAT, to give release-plz write access.
   3. Under \"Repository permissions\", assign \"Contents\" and \"Pull requests\" read and write permissions.

   If you have doubts, check the documentation: https://release-plz.dev/docs/github/token#use-a-personal-access-token.");

        gh::store_secret("RELEASE_PLZ_TOKEN")?;
        Ok(GitHubToken::Pat)
    } else {
        Ok(GitHubToken::Default)
    }
}

fn print_recap(repo_url: &str, secrets_stored: bool) {
    println!(
        "All done 🎉
- GitHub action file written to {}",
        actions_file()
    );

    if secrets_stored {
        println!(
            "- GitHub action secrets stored. Review them at {}",
            actions_secret_url(repo_url)
        );
    }

    println!("Enjoy automated releases 🤖");
}

fn read_stdin() -> anyhow::Result<String> {
    let mut input = String::new();
    std::io::stdin()
        .read_line(&mut input)
        .context("error while reading user input")?;
    Ok(input)
}

fn ask_confirmation(question: &str) -> anyhow::Result<bool> {
    print!("{question} (Y/n) ");
    std::io::stdout().flush().unwrap();
    let input = read_stdin()?;
    let input = input.trim().to_lowercase();
    Ok(input != "n")
}

fn write_actions_yaml(
    branch: &str,
    github_token: GitHubToken,
    trusted_publishing: bool,
    persist_credentials: bool,
) -> anyhow::Result<()> {
    let owner = gh::repo_owner()?;
    let action_yaml = action_yaml(
        branch,
        github_token,
        &owner,
        trusted_publishing,
        persist_credentials,
    );
    fs_err::create_dir_all(actions_file_parent())
        .context("failed to create GitHub actions workflows directory")?;
    fs_err::write(actions_file(), action_yaml).context("error while writing GitHub action file")?;
    Ok(())
}

fn app_token_step(pull_requests: &str) -> String {
    format!(
        "
      - name: Generate GitHub App token
        uses: actions/create-github-app-token@v3.5.0
        id: app-token
        with:
          client-id: ${{{{ vars.APP_CLIENT_ID }}}}
          permission-contents: write
          permission-pull-requests: {pull_requests}"
    )
}

fn action_yaml(
    branch: &str,
    github_token: GitHubToken,
    owner: &str,
    trusted_publishing: bool,
    persist_credentials: bool,
) -> String {
    let token = match github_token {
        GitHubToken::Default => "${{ secrets.GITHUB_TOKEN }}",
        GitHubToken::Pat => "${{ secrets.RELEASE_PLZ_TOKEN }}",
        GitHubToken::App => "${{ steps.app-token.outputs.token }}",
    };
    let checkout_token_line = if persist_credentials && github_token != GitHubToken::Default {
        format!("\n          token: {token}")
    } else {
        String::new()
    };

    let cargo_registry_token_env = if trusted_publishing {
        // release-plz generates the token during the release process if needed,
        // and public crates don't need it in the PR workflow.
        // Trusted publishing also works for private crates: if that's your case,
        // add the token to the PR workflow manually.
        String::new()
    } else {
        // The crate might be private, so the PR workflow gets the token too.
        // If the crate is public, it won't hurt having it there. You can also remove it if you want.
        format!(
            "
          CARGO_REGISTRY_TOKEN: ${{{{ secrets.{CARGO_REGISTRY_TOKEN} }}}}"
        )
    };

    let use_app = github_token == GitHubToken::App;
    let (release_permissions, pr_permissions) = if use_app {
        let permissions = "contents: read\n      id-token: write";
        (permissions, permissions)
    } else {
        let release = if trusted_publishing {
            "contents: write\n      id-token: write"
        } else {
            "contents: write"
        };
        (release, "pull-requests: write\n      contents: write")
    };
    // Issue the token before checkout so it can also be used for signed tags.
    let (release_token_step, pr_token_step) = if use_app {
        (app_token_step("read"), app_token_step("write"))
    } else {
        (String::new(), String::new())
    };
    // Both jobs can request OIDC tokens. Only the release job should match the
    // trusted publisher's environment on crates.io.
    let release_environment = if use_app && trusted_publishing {
        "\n    environment: release-plz"
    } else {
        ""
    };

    format!(
        "name: Release-plz

on:
  push:
    branches:
      - {branch}

jobs:
  release-plz-release:
    name: Release-plz release
    runs-on: ubuntu-latest
    if: ${{{{ github.repository_owner == '{owner}' }}}}
    permissions:
      {release_permissions}{release_environment}
    steps:{release_token_step}
      - &checkout
        name: Checkout repository
        uses: actions/checkout@v6
        with:
          fetch-depth: 0
          persist-credentials: {persist_credentials}{checkout_token_line}
      - &install-rust
        name: Install Rust toolchain
        uses: dtolnay/rust-toolchain@stable
      - name: Run release-plz
        uses: release-plz/action@v0.5
        with:
          command: release
        env:
          GITHUB_TOKEN: {token}{cargo_registry_token_env}

  release-plz-pr:
    name: Release-plz PR
    runs-on: ubuntu-latest
    if: ${{{{ github.repository_owner == '{owner}' }}}}
    permissions:
      {pr_permissions}
    concurrency:
      group: release-plz-${{{{ github.ref }}}}
      cancel-in-progress: false
    steps:{pr_token_step}
      - *checkout
      - *install-rust
      - name: Run release-plz
        uses: release-plz/action@v0.5
        with:
          command: release-pr
        env:
          GITHUB_TOKEN: {token}{cargo_registry_token_env}
"
    )
}

fn ensure_gh_is_installed() -> anyhow::Result<()> {
    anyhow::ensure!(
        gh::is_gh_installed(),
        "❌ gh cli is not installed. I need it to read the GitHub repository settings. Please install it from https://docs.github.com/en/github-cli/github-cli/quickstart."
    );
    Ok(())
}

fn actions_settings_url(repo_url: &str) -> String {
    format!("{}/actions", repo_settings_url(repo_url))
}

fn actions_secret_url(repo_url: &str) -> String {
    format!("{}/secrets/actions", repo_settings_url(repo_url))
}

fn repo_settings_url(repo_url: &str) -> String {
    format!("{repo_url}/settings")
}

struct NoopReleaseMetadataBuilder;

impl ReleaseMetadataBuilder for NoopReleaseMetadataBuilder {
    fn get_release_metadata(&self, _package_name: &str) -> Option<ReleaseMetadata> {
        // This needs to be `Some`, otherwise release-plz doesn't find any public packages.
        Some(ReleaseMetadata {
            release_name_template: None,
            tag_name_template: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_yaml_string_is_correct() {
        expect_test::expect![[r"
            name: Release-plz

            on:
              push:
                branches:
                  - main

            jobs:
              release-plz-release:
                name: Release-plz release
                runs-on: ubuntu-latest
                if: ${{ github.repository_owner == 'owner' }}
                permissions:
                  contents: write
                steps:
                  - &checkout
                    name: Checkout repository
                    uses: actions/checkout@v6
                    with:
                      fetch-depth: 0
                      persist-credentials: false
                  - &install-rust
                    name: Install Rust toolchain
                    uses: dtolnay/rust-toolchain@stable
                  - name: Run release-plz
                    uses: release-plz/action@v0.5
                    with:
                      command: release
                    env:
                      GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
                      CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}

              release-plz-pr:
                name: Release-plz PR
                runs-on: ubuntu-latest
                if: ${{ github.repository_owner == 'owner' }}
                permissions:
                  pull-requests: write
                  contents: write
                concurrency:
                  group: release-plz-${{ github.ref }}
                  cancel-in-progress: false
                steps:
                  - *checkout
                  - *install-rust
                  - name: Run release-plz
                    uses: release-plz/action@v0.5
                    with:
                      command: release-pr
                    env:
                      GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
                      CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}
        "]]
        .assert_eq(&action_yaml(
            "main",
            GitHubToken::Default,
            "owner",
            false,
            false,
        ));
    }

    #[test]
    fn actions_yaml_string_with_custom_token_is_correct() {
        expect_test::expect![[r"
            name: Release-plz

            on:
              push:
                branches:
                  - main

            jobs:
              release-plz-release:
                name: Release-plz release
                runs-on: ubuntu-latest
                if: ${{ github.repository_owner == 'owner' }}
                permissions:
                  contents: write
                steps:
                  - &checkout
                    name: Checkout repository
                    uses: actions/checkout@v6
                    with:
                      fetch-depth: 0
                      persist-credentials: false
                  - &install-rust
                    name: Install Rust toolchain
                    uses: dtolnay/rust-toolchain@stable
                  - name: Run release-plz
                    uses: release-plz/action@v0.5
                    with:
                      command: release
                    env:
                      GITHUB_TOKEN: ${{ secrets.RELEASE_PLZ_TOKEN }}
                      CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}

              release-plz-pr:
                name: Release-plz PR
                runs-on: ubuntu-latest
                if: ${{ github.repository_owner == 'owner' }}
                permissions:
                  pull-requests: write
                  contents: write
                concurrency:
                  group: release-plz-${{ github.ref }}
                  cancel-in-progress: false
                steps:
                  - *checkout
                  - *install-rust
                  - name: Run release-plz
                    uses: release-plz/action@v0.5
                    with:
                      command: release-pr
                    env:
                      GITHUB_TOKEN: ${{ secrets.RELEASE_PLZ_TOKEN }}
                      CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}
        "]]
        .assert_eq(&action_yaml(
            "main",
            GitHubToken::Pat,
            "owner",
            false,
            false,
        ));
    }

    #[test]
    fn actions_yaml_string_with_trusted_publishing_is_correct() {
        expect_test::expect![[r"
            name: Release-plz

            on:
              push:
                branches:
                  - main

            jobs:
              release-plz-release:
                name: Release-plz release
                runs-on: ubuntu-latest
                if: ${{ github.repository_owner == 'owner' }}
                permissions:
                  contents: write
                  id-token: write
                steps:
                  - &checkout
                    name: Checkout repository
                    uses: actions/checkout@v6
                    with:
                      fetch-depth: 0
                      persist-credentials: false
                  - &install-rust
                    name: Install Rust toolchain
                    uses: dtolnay/rust-toolchain@stable
                  - name: Run release-plz
                    uses: release-plz/action@v0.5
                    with:
                      command: release
                    env:
                      GITHUB_TOKEN: ${{ secrets.RELEASE_PLZ_TOKEN }}

              release-plz-pr:
                name: Release-plz PR
                runs-on: ubuntu-latest
                if: ${{ github.repository_owner == 'owner' }}
                permissions:
                  pull-requests: write
                  contents: write
                concurrency:
                  group: release-plz-${{ github.ref }}
                  cancel-in-progress: false
                steps:
                  - *checkout
                  - *install-rust
                  - name: Run release-plz
                    uses: release-plz/action@v0.5
                    with:
                      command: release-pr
                    env:
                      GITHUB_TOKEN: ${{ secrets.RELEASE_PLZ_TOKEN }}
        "]]
        .assert_eq(&action_yaml("main", GitHubToken::Pat, "owner", true, false));
    }

    #[test]
    fn actions_yaml_string_with_persist_credentials_is_correct() {
        expect_test::expect![[r"
            name: Release-plz

            on:
              push:
                branches:
                  - main

            jobs:
              release-plz-release:
                name: Release-plz release
                runs-on: ubuntu-latest
                if: ${{ github.repository_owner == 'owner' }}
                permissions:
                  contents: write
                steps:
                  - &checkout
                    name: Checkout repository
                    uses: actions/checkout@v6
                    with:
                      fetch-depth: 0
                      persist-credentials: true
                      token: ${{ secrets.RELEASE_PLZ_TOKEN }}
                  - &install-rust
                    name: Install Rust toolchain
                    uses: dtolnay/rust-toolchain@stable
                  - name: Run release-plz
                    uses: release-plz/action@v0.5
                    with:
                      command: release
                    env:
                      GITHUB_TOKEN: ${{ secrets.RELEASE_PLZ_TOKEN }}
                      CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}

              release-plz-pr:
                name: Release-plz PR
                runs-on: ubuntu-latest
                if: ${{ github.repository_owner == 'owner' }}
                permissions:
                  pull-requests: write
                  contents: write
                concurrency:
                  group: release-plz-${{ github.ref }}
                  cancel-in-progress: false
                steps:
                  - *checkout
                  - *install-rust
                  - name: Run release-plz
                    uses: release-plz/action@v0.5
                    with:
                      command: release-pr
                    env:
                      GITHUB_TOKEN: ${{ secrets.RELEASE_PLZ_TOKEN }}
                      CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}
        "]]
        .assert_eq(&action_yaml("main", GitHubToken::Pat, "owner", false, true));
    }
}
