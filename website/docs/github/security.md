# Security

In the following, we'll discuss some security considerations when using the release-plz GitHub
action and how to mitigate them.

## Using a moving tag

The [quickstart](quickstart.md) uses the `v0.5` tag of the release-plz GitHub Action:

```yaml
- uses: release-plz/action@v0.5
```

The [updater](https://github.com/release-plz/action/blob/main/updater/src/release.rs)
moves this tag to the latest `0.5.x` release of the action.
By default, your next workflow run picks up the new version automatically.

### ⚠️ Risk: publishing malicious code to crates.io

If an attacker moves the tag to a malicious commit, your release workflow could
publish compromised packages to crates.io without any changes to your repository.

### ✅ Solution: pin the action version

Use a [GitHub Actions workflow dependency lockfile][lockfile] to pin the actions
in your workflow, including the actions that `release-plz/action` calls, to specific commits.
The lockfile doesn't verify binaries downloaded at runtime, such as the release-plz CLI.

Before locking the quickstart workflow, replace the `dtolnay/rust-toolchain@stable` step
with the following step. The maintainer [rebuilds the `stable` branch][rust-toolchain],
and GitHub rejects a locked commit once it's no longer reachable from that branch.

```yaml
      - &install-rust
        name: Install Rust toolchain
        uses: dtolnay/rust-toolchain@master
        with:
          toolchain: stable
```

Then run these commands from your repository root with the [GitHub CLI](https://cli.github.com/).
If you chose a different workflow filename in the quickstart, replace `release-plz.yml` with it.

```sh
gh extension install github/gh-actions-lock
gh actions-lock .github/workflows/release-plz.yml
```

The extension may expand `v0.5` to a full version tag in your workflow.
Review the resolved commits and any workflow changes, then commit
`.github/workflows/actions.lock` together with the workflow.

Rerun the second command when you change the workflow's `uses` references.
If you [configure Dependabot](update.md), its action version updates include
the corresponding lockfile changes.

If you can't use a lockfile, replace `v0.5` in each `uses: release-plz/action@v0.5`
with the full commit SHA of an [action release](https://github.com/release-plz/action/releases)
you've reviewed.

[lockfile]: https://docs.github.com/en/actions/how-tos/secure-your-work/lock-workflow-dependencies
[rust-toolchain]: https://github.com/dtolnay/rust-toolchain#choice-of-full-length-commit-sha

## Pass environment variables

When using release-plz locally, you might need to pass environment
variables such as `GITHUB_TOKEN` or other sensitive data.

### ⚠️ Risk: the environment variable is stolen

If you pass the environment variable directly in the command line, it can be
stolen by an attacker who gets access to your terminal history.

### ✅ Solution: Use a password manager

Store the token in a password manager and retrieve it when needed.
For example, [here's](https://developer.1password.com/docs/cli/secrets-environment-variables/)
how to do it with 1password.

An alternative is storing the token in a `.env` file and adding this file to the `.gitignore`.
To export the variables, `source` this file or use an external tool like
[dotenvx](https://github.com/dotenvx/dotenvx), which also supports encryption, so that an
attacker who has access to the `.env` file cannot read the token easily.
