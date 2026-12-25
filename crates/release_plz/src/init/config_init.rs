use std::{
    collections::BTreeMap,
    io::{ErrorKind, Write as _},
};

use anyhow::Context as _;
use cargo_metadata::camino::Utf8Path;

use crate::{args::DEFAULT_CONFIG_PATHS, config::Workspace};

/// Create the preferred config file without replacing or shadowing an existing one.
pub(super) fn create_default_config(directory: &Utf8Path) -> anyhow::Result<()> {
    for name in DEFAULT_CONFIG_PATHS {
        let path = directory.join(name);
        match fs_err::symlink_metadata(&path) {
            Ok(_) => {
                println!("Config file already exists at {path}");
                return Ok(());
            }
            Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => (),
            Err(err) => return Err(err.into()),
        }
    }

    // Only emit the workspace. An empty `package = []` would prevent adding [[package]] tables.
    let config = BTreeMap::from([("workspace", Workspace::default())]);
    let contents = toml::to_string(&config).context("failed to serialize the default config")?;
    let path = directory.join(DEFAULT_CONFIG_PATHS[0]);
    // Use normal file creation permissions so the config respects the user's umask.
    let mut file = tempfile::Builder::new()
        .make_in(directory, |temp_path| fs_err::File::create_new(temp_path))
        .with_context(|| format!("failed to create a temporary file for {path}"))?;
    file.write_all(contents.as_bytes())
        .with_context(|| format!("failed to write the default config for {path}"))?;
    file.persist_noclobber(&path)
        .with_context(|| format!("failed to create the config file at {path}"))?;
    println!("Created default config file at {path}");
    Ok(())
}
