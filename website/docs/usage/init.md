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
If the path is a broken symlink, `init` leaves the link in place and reports an error.

`init` doesn't support concurrent changes to configuration files. After creating
`release-plz.toml`, it checks each alternate path once more. If it finds another config,
it reports an error and keeps both files. It can miss a file created after it checks that path.

After a conflict or interruption, check which configuration will apply before releasing.
By default, `release-plz.toml` takes precedence over both hidden files, even if you rerun `init`.

If your `Cargo.toml` is elsewhere, use `--manifest-path` to select the Rust project.
For example, run this command from the repository root for a project in `rust/`.

```sh
release-plz init --config --no-ci --manifest-path rust/Cargo.toml
```

If `init` created `release-plz.toml` at the root, review and commit it before running
`update`. By default, `update` requires a clean working tree.

```sh
git add release-plz.toml
git commit -m "Add release-plz configuration" -- release-plz.toml
```

Run `update` from the same directory to use the configuration automatically.

```sh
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
