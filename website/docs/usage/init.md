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

When running other commands outside the manifest directory, pass the path printed by `init`
to `--config`.
For example, if `init` finds `path/to/.release-plz.toml`, use `--config path/to/.release-plz.toml`.
If you change directories after running `init`, adjust the relative path or use an absolute path.

By default, `init` checks the manifest for fields required by crates.io.
Use `--no-toml-check` to skip this check.

## Set up GitHub Actions

Install the [GitHub CLI](https://cli.github.com/) and run `release-plz init` from the root of
your GitHub repository. GitHub Actions setup uses the current directory even when you pass
`--manifest-path`.
Release-plz uses `gh` to store the necessary tokens in your GitHub repository secrets.
For a complete GitHub Actions setup guide, see the [Quickstart](../github/quickstart.md).
