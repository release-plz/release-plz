# init

Run `release-plz init` to set up GitHub Actions interactively.
Add `--config` to also create a [configuration file](../config.md).

## Create a local configuration file

Your Rust project must be in a local Git repository.
Run the following command from the directory containing your `Cargo.toml`.

```sh
release-plz init --config --no-ci
```

This writes only the explicit `[workspace]` defaults to `release-plz.toml`.
Optional settings omitted from the file keep their built-in defaults.
With `--no-ci`, release-plz skips the GitHub prompts and doesn't require the GitHub CLI (`gh`).

With `--manifest-path path/to/Cargo.toml`, release-plz creates the file next to that manifest.
If `init` finds a [supported configuration file](../config.md) there
(`release-plz.toml`, `.release-plz.toml`, or `.config/release-plz.toml`),
it leaves the file in place and skips file creation.

Avoid creating or editing files at the other supported configuration paths while `init` runs.
`init` checks again just before creating `release-plz.toml`, but it can't check all three paths
and create the file atomically. A hidden config created during that gap could be ignored because
`release-plz.toml` takes precedence.

When running other commands outside the manifest directory, pass both `--manifest-path` and
`--config`. Use the config path printed by `init`. If you change directories, adjust both
relative paths or use absolute paths.

For example, if `init` finds `path/to/.release-plz.toml`, this command sets the version
of a single-package project to `1.2.3`.

```sh
release-plz set-version 1.2.3 --manifest-path path/to/Cargo.toml --config path/to/.release-plz.toml
```

By default, `init` checks the manifest for fields required by crates.io.
Use `--no-toml-check` to skip this check.

## Set up GitHub Actions

Install the [GitHub CLI](https://cli.github.com/) and run `release-plz init` from the root of
your GitHub repository. GitHub Actions setup uses the current directory even when you pass
`--manifest-path`.
Release-plz uses `gh` to store the necessary tokens in your GitHub repository secrets.
For a complete GitHub Actions setup guide, see the [Quickstart](../github/quickstart.md).
