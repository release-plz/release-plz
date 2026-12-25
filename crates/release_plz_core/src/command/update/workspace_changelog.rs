use super::{PackagesUpdate, UpdateRequest};
use crate::fs_utils;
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
        // The package heading replaces the entry's release title, even for custom templates.
        let entry = entry.trim();
        let notes = if entry.starts_with("## ") {
            entry.split_once('\n').map_or("", |(_, notes)| notes.trim())
        } else {
            entry
        };
        if !notes.is_empty() {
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
    let path =
        destination(&root.join(relative)).context("cannot resolve workspace_changelog path")?;
    ensure!(
        path.starts_with(fs_utils::canonicalize_utf8(root)?),
        "workspace_changelog must be inside the workspace"
    );
    let path_exists = path.try_exists()?;
    for package in packages {
        let other = request.changelog_path(package);
        if other.parent().is_some_and(|dir| !dir.exists()) {
            continue;
        }
        let other = destination(&other)?;
        let conflict = if path_exists && other.try_exists()? {
            same_file::is_same_file(&path, &other)?
        } else {
            // Before creation, names differing only in case may refer to the same file
            // on a case-insensitive filesystem.
            path.as_str().eq_ignore_ascii_case(other.as_str())
        };
        ensure!(
            !conflict,
            "workspace_changelog conflicts with the changelog of {}",
            package.name
        );
    }
    let existing = match fs_err::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let (intro, history) = split_history(&existing);
    let mut result = if existing.trim().is_empty() {
        String::from("# Changelog\n\n")
    } else if intro.trim().is_empty() {
        String::new()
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
        for line in notes.lines() {
            if line.starts_with("## ") {
                result.push_str("##");
            } else if line.starts_with("### ") {
                result.push('#');
            }
            writeln!(result, "{line}")?;
        }
        result.push('\n');
    }
    if !history.is_empty() {
        result.push_str("---\n\n");
        result.push_str(history);
    }
    Ok(Some((path, result)))
}

/// Keep the entire Unreleased section, including manual notes, above new releases.
fn split_history(changelog: &str) -> (&str, &str) {
    let mut offset = 0;
    for line in changelog.split_inclusive('\n') {
        if let Some(title) = line.strip_prefix("## ") {
            let label = title
                .trim()
                .trim_start_matches('[')
                .split([' ', '\t', ']'])
                .next()
                .unwrap_or_default();
            if !label.eq_ignore_ascii_case("unreleased") {
                break;
            }
        }
        offset += line.len();
    }
    changelog.split_at(offset)
}

/// Resolve aliases even when the file is about to be created for the first time.
fn destination(path: &Utf8Path) -> anyhow::Result<Utf8PathBuf> {
    if path.try_exists()? || path.is_symlink() {
        return fs_utils::canonicalize_utf8(path);
    }
    let name = path.file_name().context("missing changelog file name")?;
    let parent = path.parent().context("missing changelog directory")?;
    Ok(fs_utils::canonicalize_utf8(parent)?.join(name))
}
