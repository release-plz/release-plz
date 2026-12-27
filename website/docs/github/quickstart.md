# Quickstart

This guide shows how to run the release-plz
[GitHub Action](https://github.com/marketplace/actions/release-plz)
every time you merge a commit to the main branch.
The workflow will have two jobs, running the following commands:

- [`release-plz release-pr`](../usage/release-pr.md): creates the release pr.
- [`release-plz release`](../usage/release.md): publishes the unpublished packages.

Follow the steps below to set up the GitHub Action.

## 1. Change GitHub Actions permissions

1. Go to the GitHub Actions settings:

   ![actions settings](../assets/actions_settings.png)

2. Change "Workflow permissions" to allow GitHub Actions to create and approve
   pull requests (needed to create and update the PR).

   ![workflow permission](../assets/workflow_permissions.png)

<!-- Preserve links from the CLI's empty-token error. -->
<div
  id="2-set-the-cargo_registry_token-secret"
  style={{ scrollMarginTop: "var(--ifm-navbar-height)" }}
/>

## 2. Choose how to authenticate with the registry

Choose one method. Both jobs still need `GITHUB_TOKEN` to access GitHub.

### Trusted publishing on crates.io

With [trusted publishing](https://crates.io/docs/trusted-publishing), release-plz obtains
a short-lived token automatically. You don't need a registry secret or the
[`rust-lang/crates-io-auth-action`](https://github.com/rust-lang/crates-io-auth-action) action.

1. Publish the first version of each new crate manually with `cargo publish`.
   Trusted publishing is available for subsequent versions.
2. In each crate's settings on crates.io, add a trusted publisher for GitHub Actions.
   Enter the repository owner, repository name and workflow filename (e.g. `release-plz.yml`).
   If you specify a GitHub environment, set the same `environment` on the
   `release-plz-release` job alongside `runs-on`.
3. In the workflow below, uncomment `id-token: write` under `permissions` in
   `release-plz-release` only.
4. Delete the entire `CARGO_REGISTRY_TOKEN` line from the `env` block in **both jobs**.
   Deleting only the GitHub secret leaves the variable set to an empty string,
   which prevents trusted publishing.

### Registry token

1. [Get a registry token](https://doc.rust-lang.org/cargo/reference/publishing.html#before-your-first-publish).
2. Add it as a
   [repository secret](https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/use-secrets#creating-secrets-for-a-repository)
   named `CARGO_REGISTRY_TOKEN`.

As specified in the `cargo publish`
[options](https://doc.rust-lang.org/cargo/commands/cargo-publish.html#publish-options):

- For [crates.io](https://crates.io/), set `CARGO_REGISTRY_TOKEN` in the `release-plz-release` job.
  You can omit it from `release-plz-pr`.
- For other registries, use `CARGO_REGISTRIES_NAME_TOKEN` as the environment variable,
  replacing `NAME` with the uppercase registry name and hyphens with underscores.
  For private registries, set this variable in both jobs.

If you are creating a new crates.io token, specify the scopes `publish-new` and `publish-update`:

![token scope](../assets/token_scope.png)

## 3. Setup the workflow

Create the release-plz workflow file under the `.github/workflows` directory
(for example `.github/workflows/release-plz.yml`)
and copy the following workflow:

```yaml
name: Release-plz

on:
  push:
    branches:
      - main

jobs:

  # Release unpublished packages.
  release-plz-release:
    name: Release-plz release
    runs-on: ubuntu-latest
    permissions:
      contents: write
      pull-requests: read
      # For trusted publishing, uncomment the next line.
      # id-token: write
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
          # For trusted publishing, delete the next line even if the secret is unset.
          CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}

  # Create a PR with the new versions and changelog, preparing the next release.
  release-plz-pr:
    name: Release-plz PR
    runs-on: ubuntu-latest
    permissions:
      contents: write
      pull-requests: write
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
          # For trusted publishing, delete the next line even if the secret is unset.
          CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}
```

:::tip
To avoid release-plz failing in forks, add the following `if` statement to each job:

```yaml
    if: ${{ github.repository_owner == 'YOUR_ORG' }}
```

For example:

```yaml
jobs:
  release-plz-release:
    name: Release-plz release
    runs-on: ubuntu-latest
# highlight-start
    if: ${{ github.repository_owner == 'marco' }}
# highlight-end
```

:::

<details>
<summary>Workflow explanation</summary>

This optional section adds comments to the above workflow,
to explain it in detail.

```yaml
# Name of the workflow: you can change it.
name: Release-plz

# The action runs on every push to the main branch.
on:
  push:
    branches:
      - main

jobs:

  # Release unpublished packages.
  # If you want release-plz to only update your packages,
  # and you want to handle `cargo publish` and git tag push by yourself,
  # remove this job.
  release-plz-release:
    name: Release-plz release
    runs-on: ubuntu-latest
    permissions:
      # Push tags, and create releases.
      contents: write
      # Detect the release PR and its commits.
      pull-requests: read
      # For trusted publishing, uncomment the next line.
      # id-token: write
    steps:
      - &checkout
        name: Checkout repository
        uses: actions/checkout@v6
        with:
          # `fetch-depth: 0` is needed to clone all the git history, which is necessary to
          # release from the latest commit of the release PR.
          fetch-depth: 0
          persist-credentials: false
      # Use your favorite way to install the Rust toolchain.
      # The action I'm using here is a popular choice.
      - &install-rust
        name: Install Rust toolchain
        uses: dtolnay/rust-toolchain@stable
      - name: Run release-plz
        uses: release-plz/action@v0.5
        with:
          # Run `release-plz release` command.
          command: release
        env:
          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
          # For trusted publishing, delete the next line even if the secret is unset.
          CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}

  # Create a PR with the new versions and changelog, preparing the next release.
  # If you want release-plz to only release your packages
  # and you want to update `Cargo.toml` versions and changelogs by yourself,
  # remove this job.
  release-plz-pr:
    name: Release-plz PR
    runs-on: ubuntu-latest
    permissions:
      # Push to the pull request branch.
      contents: write
      # Create and update pull requests.
      pull-requests: write

    # The concurrency block is explained below (after the code block).
    concurrency:
      group: release-plz-${{ github.ref }}
      cancel-in-progress: false
    steps:
      # Reuse previous steps via YAML anchors.
      - *checkout
      - *install-rust
      - name: Run release-plz
        uses: release-plz/action@v0.5
        with:
          # Run `release-plz release-pr` command.
          command: release-pr
        env:
          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
          # For trusted publishing, delete the next line even if the secret is unset.
          CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}
```

### Concurrency

The `concurrency` block guarantees that if a new commit is pushed while
the job of the previous commit was still running, the new job will
wait for the previous one to finish.
In this way, only one instance of `release-plz release-pr` will run in the
repository at the same time for # the same branch, ensuring that there are
no conflicts.
See the GitHub [docs](https://docs.github.com/en/actions/writing-workflows/workflow-syntax-for-github-actions#jobsjob_idconcurrency)
to learn more.

We can't use the same `concurrency` block in the `release-plz-release` job
because the `concurrency` block cancels the pending job if a new commit is
pushed — we can't risk to skip a release.
This is an example commit sequence where the release would be skipped:

- Commit 1: an initial commit is pushed to the main branch. `release-plz release` runs.
- Commit 2: a second commit is pushed to the main branch. The job of this commit is pending,
  waiting for Release-plz to finish on Commit 1.
- Commit 3: a third commit is pushed to the main branch. The job of commit 2 is canceled,
  and the job of commit 3 is pending, waiting for Release-plz to finish on Commit 1.

</details>
