use std::path::{Path, PathBuf};

use super::manifest_command::ManifestCommand;

#[derive(clap::Parser, Debug)]
pub struct Init {
    /// Path to the Cargo.toml of the project you want to initialize.
    /// If not provided, release-plz will use the Cargo.toml of the current directory.
    /// Both Cargo workspaces and single packages are supported.
    #[arg(long)]
    manifest_path: Option<PathBuf>,
    /// Skip checks for fields required by crates.io, such as `description` and `license`.
    #[arg(long)]
    pub no_toml_check: bool,
    /// Create `release-plz.toml` in the current directory unless a configuration already exists there.
    #[arg(long)]
    pub config: bool,
    /// Skip GitHub Actions setup and create only the configuration file.
    #[arg(long, requires = "config")]
    pub no_ci: bool,
}

impl ManifestCommand for Init {
    fn optional_manifest(&self) -> Option<&Path> {
        self.manifest_path.as_deref()
    }
}
