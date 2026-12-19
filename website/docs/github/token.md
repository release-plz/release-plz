# GitHub token

The [quickstart](./quickstart.md) uses the default `GITHUB_TOKEN` to open release PRs,
push tags and create GitHub releases. GitHub
[limits which workflows these events can trigger](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/trigger-a-workflow#triggering-a-workflow-from-a-workflow).

To run other workflows automatically, use a [GitHub App](#use-a-github-app)
or a [personal access token](#use-a-personal-access-token).

:::tip
To perform actions in the same workflow after release-plz runs, use the
[outputs of the release-plz action](./output.md).
:::

## Why you might need further workflow runs

### CI checks

When release-plz uses the default `GITHUB_TOKEN`:

- `pull_request` workflows for the `opened`, `synchronize` and `reopened` events
  wait for [manual approval](#trigger-workflow-manually).
- `push` workflows don't run when release-plz pushes to the release PR branch.

### Actions after release

For example, you might want to [attach binaries](../extra/releasing-binaries.md) to a
GitHub release. The default `GITHUB_TOKEN` doesn't trigger workflows that run:

- When a GitHub release is published:

  ```yaml
  on:
    release:
      types: [published]
  ```

- When a git tag is pushed:

  ```yaml
  on:
    push:
      tags:
        - "*"
  ```

## How to trigger further workflow runs

To trigger further workflow runs from release-plz, use one of the following methods.

### Trigger workflow manually

If you have write access to the repository, select **Approve workflows to run**
on the release PR to start the pending `pull_request` workflows.

### Use a Personal Access Token

Use a [Personal Access Token (PAT)](https://docs.github.com/en/github/authenticating-to-github/creating-a-personal-access-token)
created on an account with write access to the repository.

:::info
The account that owns the PAT will be the author of the release pull
request and the commit itself.
If you don't want release-plz to open release pull requests and commit with
your account, consider creating a
[machine user](https://docs.github.com/en/get-started/learning-about-github/types-of-github-accounts#user-accounts).
If your machine user needs a cool avatar, you can use the release-plz [logo](https://release-plz.dev/img/robot_head.jpeg).
:::

Create the PAT, choosing one of the two types:

- [Fine-grained](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/creating-a-personal-access-token#fine-grained-personal-access-tokens):
  more secure because you can select the repositories where the PAT can be used.
  Follow [these](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens#creating-a-fine-grained-personal-access-token)
  instructions, giving the PAT the following permissions:
  - Select the repositories where you want to use the PAT, to give release-plz write access:
    ![pat repository access](../assets/repository-access.png)
  - Under "Repository permissions", assign "Contents" and "Pull requests" read and write permissions:
    ![pat fine permissions](../assets/pat-overview.png)
- [Classic](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/creating-a-personal-access-token#personal-access-tokens-classic):
  less secure because you can't scope it to a single repository.
  Follow [these](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens#creating-a-personal-access-token-classic)
  instructions, giving the PAT `repo` permissions:
  ![pat classic permissions](../assets/pat-classic.png)

Save your token as a [repository secret](https://docs.github.com/en/actions/security-guides/encrypted-secrets)
named `RELEASE_PLZ_TOKEN` and pass it to the release-plz action in each job.
Keep your [registry authentication](./quickstart.md) separate. For crates.io trusted publishing,
omit `CARGO_REGISTRY_TOKEN` entirely. Even an empty value disables trusted publishing.

```yaml
steps:
  - name: Checkout repository
    uses: actions/checkout@v6
    with:
      fetch-depth: 0
      persist-credentials: false
  - name: Install Rust toolchain
    uses: dtolnay/rust-toolchain@stable
  - name: Run release-plz
    uses: release-plz/action@v0.5
    env:
      # highlight-next-line
      GITHUB_TOKEN: ${{ secrets.RELEASE_PLZ_TOKEN }} # <-- PAT secret name
    with:
      ...
```

:::caution
If you configured git to sign the tags or you run `git push` in your workflow,
your checkout step needs to look like this:

```yaml
steps:
  - name: Checkout repository
    uses: actions/checkout@v6
    with:
      fetch-depth: 0
      # Let the git CLI use the RELEASE_PLZ_TOKEN, so that it can push the signed tags.
# highlight-next-line
      persist-credentials: true
# highlight-next-line
      token: ${{ secrets.RELEASE_PLZ_TOKEN }}
```

For more information, see [Persist credentials](./persist-credentials.md).
:::

### Use a GitHub App

A GitHub App opens the release PR under its own bot account, e.g. `release-plz[bot]`.
Each job generates a short-lived installation access token for the release-plz action.

1. [Register a GitHub App](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/registering-a-github-app).
   Disable the webhook and grant **Read and write** access to **Contents** and **Pull requests**.
2. Install the app only on the repositories where you run release-plz.
3. Save the app's **Client ID** as a
   [repository variable](https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/use-variables#defining-configuration-variables-for-multiple-workflows)
   named `APP_CLIENT_ID`. The numeric App ID won't work with OIDC.

#### Authenticate with OpenID Connect (OIDC)

We recommend [workload federation](https://docs.github.com/en/actions/how-tos/secure-your-work/security-harden-deployments/workload-federation-in-github-apps)
to avoid storing the app's private key. During the public preview, the app must be private
(**Only on this account**) and owned by the same organization as the workflow repository.
For other apps, [use a private key](#authenticate-with-a-private-key).

Ask an organization owner or app manager to
[create a workload federation policy](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/creating-a-workload-federation-policy-for-a-github-app)
for your repository. For the example below, trust only `push` events on `main` for
`.github/workflows/release-plz.yml`. Leave the environment claim out of the app policy
so both jobs can authenticate.

Grant both jobs `id-token: write` and use
[actions/create-github-app-token](https://github.com/actions/create-github-app-token)
v3.5.0 or later without the `private-key` input. Only `release-pr` needs write access
to pull requests.

The `permission-*` inputs limit the token issued by that step. A workflow that matches
the policy can request all the app's permissions across every repository in the installation.
Protect the trusted branch. The example uses tags for readability. In production, pin actions
to reviewed commit SHAs.

If you're migrating from a private key, replace `app-id` with `client-id` and remove
`private-key` from both steps. Delete the private key secret only after verifying that
all workflows using it have switched to OIDC.

:::caution
This example also uses [crates.io trusted publishing](https://crates.io/docs/trusted-publishing).
Require the `release-plz` environment in each crate's trusted publisher settings and use it
only in the `release` job. Otherwise, the `release-pr` job could also obtain a publishing token.

If crates.io already trusts this workflow without an environment, first deploy
`environment: release-plz` on the existing release job and wait for older runs to finish.
Replace each unrestricted publisher with one that requires this environment before granting
`id-token: write` to the PR job.
:::

```yaml
name: Release-plz

on:
  push:
    branches: [main]

jobs:
  release-plz-release:
    runs-on: ubuntu-latest
    environment: release-plz
    permissions:
      contents: read
      id-token: write
    steps:
      - &checkout
        uses: actions/checkout@v6
        with:
          fetch-depth: 0
          persist-credentials: false
      - &install-rust
        uses: dtolnay/rust-toolchain@stable
      - uses: actions/create-github-app-token@v3.5.0
        id: app-token
        with:
          client-id: ${{ vars.APP_CLIENT_ID }}
          permission-contents: write
          permission-pull-requests: read
      - uses: release-plz/action@v0.5
        with:
          command: release
        env:
          GITHUB_TOKEN: ${{ steps.app-token.outputs.token }}

  release-plz-pr:
    runs-on: ubuntu-latest
    permissions:
      contents: read
      id-token: write
    concurrency:
      group: release-plz-${{ github.ref }}
      cancel-in-progress: false
    steps:
      - *checkout
      - *install-rust
      - uses: actions/create-github-app-token@v3.5.0
        id: app-token
        with:
          client-id: ${{ vars.APP_CLIENT_ID }}
          permission-contents: write
          permission-pull-requests: write
      - uses: release-plz/action@v0.5
        with:
          command: release-pr
        env:
          GITHUB_TOKEN: ${{ steps.app-token.outputs.token }}
```

If you use a [Cargo registry token](./quickstart.md), pass it to the release-plz action
as `CARGO_REGISTRY_TOKEN` for crates.io or `CARGO_REGISTRIES_<NAME>_TOKEN` for a named registry.
For example, `my-registry` uses `CARGO_REGISTRIES_MY_REGISTRY_TOKEN`.
Both jobs still need `id-token: write` for the GitHub App.

If you [sign tags or run `git push`](./persist-credentials.md), move the `app-token`
step before checkout in both jobs. Set `persist-credentials: true` and
`token: ${{ steps.app-token.outputs.token }}` on the shared checkout step.

#### Authenticate with a private key

If your app can't use OIDC, skip the federation policy.
[Generate a private key](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/managing-private-keys-for-github-apps)
and store the PEM file contents as a repository secret named `APP_PRIVATE_KEY`.
Add this input under `with` in both `actions/create-github-app-token` steps above:

```yaml
private-key: ${{ secrets.APP_PRIVATE_KEY }}
```

Remove `id-token: write` from both jobs unless you use crates.io trusted publishing,
in which case only the `release` job needs it.
