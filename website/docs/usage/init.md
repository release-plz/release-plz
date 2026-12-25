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
If any of the [supported configuration files](../config.md) already exists there,
release-plz leaves it in place and skips file creation.
When running other commands from another directory, pass `--config path/to/release-plz.toml`
to use the file.

By default, `init` checks the manifest for fields required by crates.io.
Use `--no-toml-check` to skip this check.

## Set up GitHub Actions

Install the [GitHub CLI](https://cli.github.com/) and run `release-plz init` from the root of
your GitHub repository. GitHub Actions setup uses the current directory even when you pass
`--manifest-path`.
Release-plz uses `gh` to store the necessary tokens in your GitHub repository secrets.
For a complete GitHub Actions setup guide, see the [Quickstart](../github/quickstart.md).
