# init

Run `release-plz init` to set up GitHub Actions interactively.
Add `--config` to also create a [configuration file](../config.md).

## Create a local configuration file

Your Rust project must be in a local Git repository.
If your `Cargo.toml` is in the current directory, run the following command.

```sh
release-plz init --config --no-ci
```

`init` creates `release-plz.toml` in the current directory with the explicit `[workspace]` defaults.
Optional settings omitted from the file keep their built-in defaults.
With `--no-ci`, release-plz skips the GitHub prompts and doesn't require the GitHub CLI (`gh`).

If `init` finds a [supported configuration file](../config.md) in the current directory
(`release-plz.toml`, `.release-plz.toml`, or `.config/release-plz.toml`),
it prints the path and leaves the file in place.

Avoid creating or editing files at the other supported configuration paths while `init` runs.
`init` checks again just before creating `release-plz.toml`, but it can't check all three paths
and create the file atomically. A hidden config created during that gap could be ignored because
`release-plz.toml` takes precedence.

If your `Cargo.toml` is elsewhere, use `--manifest-path` to select the Rust project.
For example, if you run these commands from the repository root, `init` creates
`release-plz.toml` at the root and `update` uses it for the project in `rust/`.

```sh
release-plz init --config --no-ci --manifest-path rust/Cargo.toml
release-plz update --manifest-path rust/Cargo.toml
```

By default, `init` checks the manifest for fields required by crates.io.
Use `--no-toml-check` to skip this check.

## Set up GitHub Actions

Install the [GitHub CLI](https://cli.github.com/) and run `release-plz init` from the root of
your GitHub repository. GitHub Actions setup uses the current directory even when you pass
`--manifest-path`.
Release-plz uses `gh` to store the necessary tokens in your GitHub repository secrets.
For a complete GitHub Actions setup guide, see the [Quickstart](../github/quickstart.md).
