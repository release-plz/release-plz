use super::{PackagesUpdate, UpdateRequest};
use crate::{changelog_parser, fs_utils};
use anyhow::{Context, ensure};
use cargo_metadata::{
    Package,
    camino::{Utf8Path, Utf8PathBuf},
};
use std::fmt::Write as _;

/// Prepare the summary before changing any manifest or package changelog.
pub(super) fn prepare(
    request: &UpdateRequest,
    packages: &[Package],
    updates: &PackagesUpdate,
) -> anyhow::Result<Option<(Utf8PathBuf, String)>> {
    let Some(relative) = request.workspace_changelog_path() else {
        return Ok(None);
    };
    let mut entries = Vec::new();
    for (package, update) in updates.updates() {
        let Some(entry) = update.new_changelog_entry.as_deref() else {
            continue;
        };
        // Parse just this entry. The full file can start with an older release
        // or with another package's notes when a path is shared.
        let notes = if entry.trim_start().starts_with("## ") {
            changelog_parser::last_changes_from_str(entry)
                .ok()
                .flatten()
                .unwrap_or_else(|| entry.to_owned())
        } else {
            entry.to_owned()
        };
        if !notes.trim().is_empty() {
            entries.push((&package.name, &update.version, notes));
        }
    }
    let Some(&(_, first_version, _)) = entries.first() else {
        return Ok(None);
    };
    let root = request.local_manifest_dir()?;
    ensure!(
        relative.is_relative(),
        "workspace_changelog must be relative to the workspace"
    );
    let path = destination(&root.join(relative))?;
    ensure!(
        path.starts_with(fs_utils::canonicalize_utf8(root)?),
        "workspace_changelog must be inside the workspace"
    );
    for package in packages {
        let other = request.changelog_path(package);
        if other.parent().is_some_and(|dir| !dir.exists()) {
            continue;
        }
        ensure!(
            path != destination(&other)?,
            "workspace_changelog conflicts with the changelog of {}",
            package.name
        );
    }
    let existing = match fs_err::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let header = changelog_parser::parse_header(&existing);
    let (intro, history) = existing.split_at(header.as_ref().map_or_else(
        || existing.find("\n## ").unwrap_or(existing.len()),
        String::len,
    ));
    let mut result = if intro.trim().is_empty() {
        String::from("# Changelog\n\n")
    } else {
        format!("{}\n\n", intro.trim_end())
    };
    let date = request
        .changelog_req()
        .release_date
        .unwrap_or_else(|| chrono::Utc::now().date_naive());
    if entries
        .iter()
        .all(|(_, version, _)| *version == first_version)
    {
        writeln!(result, "## v{first_version} - {date}\n")?;
    } else {
        writeln!(result, "## {date}\n")?;
    }
    entries.sort_unstable_by_key(|(name, _, _)| *name);
    for (name, version, notes) in entries {
        writeln!(result, "### {name} v{version}\n")?;
        for line in notes.trim().lines() {
            if line.starts_with("### ") {
                result.push('#');
            }
            writeln!(result, "{line}")?;
        }
        result.push('\n');
    }
    result.push_str(history.trim_start());
    Ok(Some((path, result)))
}

/// Resolve aliases even when the file is about to be created for the first time.
fn destination(path: &Utf8Path) -> anyhow::Result<Utf8PathBuf> {
    if path.try_exists()? {
        return fs_utils::canonicalize_utf8(path);
    }
    let name = path.file_name().context("missing changelog file name")?;
    let parent = path.parent().context("missing changelog directory")?;
    Ok(fs_utils::canonicalize_utf8(parent)?.join(name))
}
