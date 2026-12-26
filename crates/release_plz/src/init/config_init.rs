use std::{
    collections::BTreeMap,
    io::{ErrorKind, Write as _},
};

use anyhow::{Context as _, bail, ensure};

use crate::{args::DEFAULT_CONFIG_PATHS, config::Workspace};

fn find_config<'a>(paths: &[&'a str]) -> anyhow::Result<Option<&'a str>> {
    for &path in paths {
        match fs_err::symlink_metadata(path) {
            Ok(_) => return Ok(Some(path)),
            Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => (),
            Err(err) => return Err(err.into()),
        }
    }
    Ok(None)
}

fn report_existing_config(path: &str) -> anyhow::Result<()> {
    // Preserve symlinks, but don't report success if the target is missing.
    let metadata = fs_err::metadata(path)
        .with_context(|| format!("failed to resolve the existing config at {path}"))?;
    ensure!(metadata.is_file(), "{path} is not a regular file");
    println!("Config file already exists at {path}");
    Ok(())
}

/// Create the config in the working directory, where other commands look for it.
pub(super) fn create_default_config() -> anyhow::Result<()> {
    if let Some(path) = find_config(DEFAULT_CONFIG_PATHS)? {
        return report_existing_config(path);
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
    if let Some(existing) = find_config(DEFAULT_CONFIG_PATHS)? {
        return report_existing_config(existing);
    }
    if let Err(err) = file.persist_noclobber(path) {
        if err.error.kind() == ErrorKind::AlreadyExists {
            return report_existing_config(path);
        }
        return Err(err).with_context(|| format!("failed to create the config file at {path}"));
    }

    // A concurrent writer can still create an alternate config during installation.
    // Removing the starter by name could delete someone else's replacement.
    if let Some(other) = find_config(&DEFAULT_CONFIG_PATHS[1..])? {
        bail!(
            "Created {path}, but {other} appeared during initialization. \
             {path} takes precedence. Review both files before running release-plz."
        );
    }
    println!("Created default config file at {path}");
    Ok(())
}
