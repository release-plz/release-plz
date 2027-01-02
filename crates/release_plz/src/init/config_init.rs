use std::{collections::BTreeMap, path::Path};

use anyhow::Context as _;

use crate::{args::DEFAULT_CONFIG_PATHS, config::Workspace};

/// Create the config in the working directory, where other commands look for it.
pub(super) fn create_default_config() -> anyhow::Result<()> {
    if let Some(path) = DEFAULT_CONFIG_PATHS
        .iter()
        .find(|path| Path::new(path).exists())
    {
        println!("Config file already exists at {path}");
        return Ok(());
    }

    // Only emit the workspace. An empty `package = []` would prevent adding [[package]] tables.
    let config = BTreeMap::from([("workspace", Workspace::default())]);
    let contents = toml::to_string(&config).context("failed to serialize the default config")?;
    let path = DEFAULT_CONFIG_PATHS[0];
    fs_err::write(path, contents)?;
    println!("Created default config file at {path}");
    Ok(())
}
