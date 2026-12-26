use std::{
    collections::BTreeMap,
    io::{ErrorKind, Write as _},
};

use anyhow::Context as _;

use crate::{args::DEFAULT_CONFIG_PATHS, config::Workspace};

fn report_existing_config() -> anyhow::Result<bool> {
    for path in DEFAULT_CONFIG_PATHS {
        match fs_err::symlink_metadata(path) {
            Ok(_) => {
                println!("Config file already exists at {path}");
                return Ok(true);
            }
            Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => (),
            Err(err) => return Err(err.into()),
        }
    }
    Ok(false)
}

/// Create the config in the working directory, where other commands look for it.
pub(super) fn create_default_config() -> anyhow::Result<()> {
    if report_existing_config()? {
        return Ok(());
    }

    // Only emit the workspace. An empty `package = []` would prevent adding [[package]] tables.
    let config = BTreeMap::from([("workspace", Workspace::default())]);
    let contents = toml::to_string(&config).context("failed to serialize the default config")?;
    let path = DEFAULT_CONFIG_PATHS[0];
    // Use normal file creation permissions so the config respects the user's umask.
    let mut file = tempfile::Builder::new()
        .make_in(".", |temp_path| fs_err::File::create_new(temp_path))
        .with_context(|| format!("failed to create a temporary file for {path}"))?;
    file.write_all(contents.as_bytes())
        .with_context(|| format!("failed to write the default config for {path}"))?;

    // persist_noclobber only protects the destination. An alternate config may have
    // appeared while we prepared the file.
    if report_existing_config()? {
        return Ok(());
    }
    file.persist_noclobber(path)
        .with_context(|| format!("failed to create the config file at {path}"))?;
    println!("Created default config file at {path}");
    Ok(())
}
