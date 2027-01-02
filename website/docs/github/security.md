# Security

In the following, we'll discuss some security considerations when using the release-plz GitHub
action and how to mitigate them.

## Using latest version

The examples provided in the documentation use the latest version of the release-plz GitHub action.

For example, the following snippet uses the `v0.5` version of the release-plz GitHub action:

```yaml
jobs:
  release-plz:
    name: Release-plz
    runs-on: ubuntu-latest
    steps:
      - ...
      - name: Run release-plz
        uses: release-plz/action@v0.5
```

The [updater](https://github.com/release-plz/action/blob/main/updater/src/release.rs)
updates this tag to whatever the latest `0.5.x` version is.
This means that if the latest version of release-plz is 0.5.34, with `v0.5` you will use that version.
If tomorrow, release-plz 0.5.35 is released, you will use that version without the
need to update your workflow file.

While this is great for new features and bug fixes, it can also be a security risk.

### ⚠️ Risk: malicious code published on your crates.io crate

An attacker who manages to push and tag malicious code to the GitHub action
[repository](https://github.com/release-plz/action)
could use your cargo registry token to push malicious code to
your crate on crates.io.
This means you or your users could download and run the malicious code.

### ✅ Solution: pin the action version

To mitigate this risk, you can use a specific version of the release-plz GitHub action.
By specifying a commit hash, the action won't be updated automatically.

For example:

```yaml
jobs:
  release-plz:
    name: Release-plz
    runs-on: ubuntu-latest
    steps:
      - ...
      - name: Run release-plz
# highlight-next-line
        uses: release-plz/action@9e6a522cd311cdbedafbbb111a9aa82d2f97f90b # v0.5.149

```

This is the same approach used in the crates.io
[repository](https://github.com/rust-lang/crates.io/blob/7e52e11c5ddeb33db70f0000bbcdfb01e9b43b0d/.github/workflows/ci.yml#L30C32-L31C1).

:::tip

Keep the version comment after the commit hash in your GitHub Actions workflow.
Configure [Renovate](https://docs.renovatebot.com/modules/manager/github-actions/#digest-pinning-and-updating)
or [Dependabot](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/secure-your-dependencies/auto-update-actions)
to open pull requests when new versions are available. Review the changes before merging.

:::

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
