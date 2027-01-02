use std::collections::BTreeMap;

use anyhow::Context as _;
use cargo_metadata::{
    camino::{Utf8Component, Utf8Path, Utf8PathBuf},
    semver::Version,
};
use chrono::{NaiveDate, Utc};
use regex::{Regex, RegexBuilder};
use tracing::debug;

use crate::{
    PackagesUpdate, fs_utils, root_repo_path_from_manifest_dir,
    tera::{DATE_VAR, PREVIOUS_VERSION_VAR, render_template, tera_context},
};

use super::update_request::UpdateRequest;

/// Search and replace in a file, applied when the version of a package changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    /// File to edit.
    /// It must be a relative path.
    /// It is relative to the directory of the workspace `Cargo.toml`.
    /// It can contain `..`, but the file must be inside the git repository.
    pub file: Utf8PathBuf,
    /// Regex that matches the text to replace.
    /// `^` and `$` match at the start and at the end of each line.
    pub search: String,
    /// Tera template of the new text.
    /// Capture groups of `search` can be used, e.g. `${1}`.
    pub replace: String,
    /// Minimum number of matches.
    pub min: usize,
    /// Maximum number of matches. `None` means no maximum.
    pub max: Option<usize>,
}

impl Replacement {
    /// Check that the replacement is valid. It doesn't read the file.
    pub fn validate(&self) -> anyhow::Result<()> {
        self.prepare().map(drop)
    }

    /// Check the replacement and return the compiled `search` regex.
    fn prepare(&self) -> anyhow::Result<Regex> {
        self.check().with_context(|| {
            format!(
                "invalid replacement in file `{}` with pattern `{}`",
                self.file, self.search
            )
        })
    }

    fn check(&self) -> anyhow::Result<Regex> {
        anyhow::ensure!(!self.file.as_str().is_empty(), "the file is empty");
        anyhow::ensure!(
            self.file
                .components()
                .all(|c| !matches!(c, Utf8Component::Prefix(_) | Utf8Component::RootDir)),
            "the file must be a relative path"
        );
        anyhow::ensure!(
            self.max.is_none_or(|max| self.min <= max),
            "`min` ({}) is greater than `max` ({})",
            self.min,
            self.max.unwrap_or_default()
        );
        // Render the template with dummy values to find syntax errors early.
        let dummy = Version::new(0, 0, 0);
        self.render("package", &dummy, &dummy, NaiveDate::default())
            .context("the replace text is not a valid template")?;
        RegexBuilder::new(&self.search)
            .multi_line(true)
            .crlf(true)
            .build()
            .context("the search pattern is not a valid regex")
    }

    /// Render the `replace` template for a package version update.
    fn render(
        &self,
        package_name: &str,
        version: &Version,
        previous_version: &Version,
        date: NaiveDate,
    ) -> anyhow::Result<String> {
        let mut context = tera_context(package_name, &version.to_string());
        context.insert(PREVIOUS_VERSION_VAR, &previous_version.to_string());
        context.insert(DATE_VAR, &date.format("%Y-%m-%d").to_string());
        render_template(&self.replace, &context, "replacement")
    }

    /// Replace the matches of `regex`, the compiled `search`, in `content` with `replace`,
    /// the already rendered replacement text.
    ///
    /// Return an error if the number of matches isn't in the range allowed by `min` and `max`.
    fn replace_in(&self, regex: &Regex, content: &str, replace: &str) -> anyhow::Result<String> {
        let matches = regex.find_iter(content).count();
        anyhow::ensure!(
            matches >= self.min && self.max.is_none_or(|max| matches <= max),
            "the pattern `{}` matched {matches} time(s) in file `{}`, but expected {}",
            self.search,
            self.file,
            self.expected_matches()
        );
        Ok(regex.replace_all(content, replace).into_owned())
    }

    fn expected_matches(&self) -> String {
        let min = self.min;
        match self.max {
            Some(max) if max == min => format!("exactly {min}"),
            Some(max) => format!("between {min} and {max}"),
            None => format!("at least {min}"),
        }
    }
}

/// A replacement ready to run for a package whose version changes.
#[derive(Debug)]
struct Step {
    package: String,
    replacement: Replacement,
    regex: Regex,
    /// Rendered `replace` template.
    replace: String,
    /// Canonical path of the file to edit.
    path: Utf8PathBuf,
}

/// The replacements of the packages that release-plz releases.
#[derive(Debug)]
pub(super) struct ReplacementPlan {
    steps: Vec<Step>,
}

impl ReplacementPlan {
    /// Validate the replacements and try them on the current files, without editing any file.
    /// Run it before release-plz edits any file, so a wrong replacement leaves the project
    /// untouched.
    pub(super) fn new(
        update_request: &UpdateRequest,
        packages_update: &PackagesUpdate,
    ) -> anyhow::Result<Self> {
        let packages_with_replacements: Vec<_> = packages_update
            .updates()
            .iter()
            .map(|(package, update)| {
                let replacements = update_request
                    .get_package_config(&package.name)
                    .replacements;
                (package, update, replacements)
            })
            .filter(|(_, _, replacements)| !replacements.is_empty())
            .collect();
        if packages_with_replacements.is_empty() {
            return Ok(Self { steps: vec![] });
        }
        let manifest_dir = update_request.local_manifest_dir()?;
        let repo_root =
            fs_utils::canonicalize_utf8(&root_repo_path_from_manifest_dir(manifest_dir)?)?;
        // The changelog uses the same default.
        let date = update_request
            .changelog_req()
            .release_date
            .unwrap_or_else(|| Utc::now().date_naive());
        let mut steps = vec![];
        for (package, update, replacements) in packages_with_replacements {
            // If the version was already bumped, the previous version is the released one.
            let previous_version = update.registry_version.as_ref().unwrap_or(&package.version);
            // The changelog already has the entry of this version, with its own date.
            // This can happen when a release PR was merged but the package isn't published yet.
            // Without a changelog configuration, `new_changelog_entry` is always `None`.
            let is_in_changelog = update_request.changelog_req().changelog_config.is_some()
                && update.version == package.version
                && update.changelog.is_some()
                && update.new_changelog_entry.is_none();
            for replacement in replacements {
                let regex = replacement.prepare()?;
                let render = |date| {
                    replacement
                        .render(&package.name, &update.version, previous_version, date)
                        .with_context(|| {
                            format!(
                                "package `{}`: can't render the replacement text `{}`",
                                package.name, replacement.replace
                            )
                        })
                };
                let replace = render(date)?;
                if is_in_changelog && replace != render(NaiveDate::default())? {
                    // Keep the date of the release.
                    continue;
                }
                let path = resolve_path(manifest_dir, &repo_root, &replacement)
                    .with_context(|| format!("package `{}`: replacement failed", package.name))?;
                steps.push(Step {
                    package: package.name.to_string(),
                    replacement,
                    regex,
                    replace,
                    path,
                });
            }
        }
        let plan = Self { steps };
        plan.new_contents()?;
        Ok(plan)
    }

    /// Edit the files, only if all the replacements succeed.
    /// The replacements run on the current content of the files, so they keep the changes
    /// that release-plz made after [`ReplacementPlan::new`].
    pub(super) fn apply(&self) -> anyhow::Result<()> {
        for (path, content) in self.new_contents()? {
            debug!("updating {path}");
            fs_err::write(&path, content).with_context(|| format!("can't write file `{path}`"))?;
        }
        Ok(())
    }

    /// New content of the edited files, computed in memory.
    /// If many replacements target the same file, each one sees the result of the previous one.
    fn new_contents(&self) -> anyhow::Result<BTreeMap<Utf8PathBuf, String>> {
        let mut contents: BTreeMap<Utf8PathBuf, String> = BTreeMap::new();
        for step in &self.steps {
            let content = match contents.remove(&step.path) {
                Some(content) => content,
                None => fs_err::read_to_string(&step.path).with_context(|| {
                    format!(
                        "package `{}`: can't read file `{}` for the replacement of pattern `{}`",
                        step.package, step.replacement.file, step.replacement.search
                    )
                })?,
            };
            let new_content = step
                .replacement
                .replace_in(&step.regex, &content, &step.replace)
                .with_context(|| format!("package `{}`: replacement failed", step.package))?;
            contents.insert(step.path.clone(), new_content);
        }
        Ok(contents)
    }
}

/// Canonical path of the file of the replacement.
/// Fail if the file doesn't exist or if its canonical path, which follows the symbolic links,
/// is outside of the git repository.
fn resolve_path(
    manifest_dir: &Utf8Path,
    repo_root: &Utf8Path,
    replacement: &Replacement,
) -> anyhow::Result<Utf8PathBuf> {
    let path =
        fs_utils::canonicalize_utf8(&manifest_dir.join(&replacement.file)).with_context(|| {
            format!(
                "can't find file `{}` for the replacement of pattern `{}`",
                replacement.file, replacement.search
            )
        })?;
    anyhow::ensure!(
        path.starts_with(repo_root),
        "the file `{}` of the replacement of pattern `{}` is outside of the git repository `{repo_root}`",
        replacement.file,
        replacement.search
    );
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replacement(search: &str, min: usize, max: Option<usize>) -> Replacement {
        Replacement {
            file: "web/package.json".into(),
            search: search.to_string(),
            replace: String::new(),
            min,
            max,
        }
    }

    fn replace(r: &Replacement, content: &str, replace: &str) -> anyhow::Result<String> {
        r.replace_in(&r.prepare().unwrap(), content, replace)
    }

    #[test]
    fn anchors_match_at_each_line() {
        let r = replacement("^version = .*$", 2, Some(2));
        let content = "version = 1\nname = a\r\nversion = 2\r\n";
        let new = replace(&r, content, "version = 3").unwrap();
        assert_eq!(new, "version = 3\nname = a\r\nversion = 3\r\n");
    }

    #[test]
    fn the_number_of_matches_must_be_allowed() {
        // (min, max, content, expected message)
        let cases = [
            (1, None, "xyz", Some("expected at least 1")),
            (2, Some(2), "aaa", Some("matched 3 time(s)")),
            (2, Some(2), "aaa", Some("expected exactly 2")),
            (1, Some(3), "aaaa", Some("expected between 1 and 3")),
            (1, Some(3), "aa", None),
            (0, None, "xyz", None),
        ];
        for (min, max, content, error) in cases {
            let r = replacement("a|abc", min, max);
            let result = replace(&r, content, "b");
            match error {
                Some(error) => {
                    let result = result.unwrap_err().to_string();
                    assert!(result.contains(error), "{content}: {result}");
                    assert!(result.contains("web/package.json"), "{result}");
                }
                None => assert!(result.is_ok(), "{content}"),
            }
        }
    }

    #[test]
    fn invalid_replacements_are_rejected() {
        // (file, search, replace, min, max, expected error)
        let cases = [
            ("a", "(", "b", 1, None, Some("not a valid regex")),
            (
                "a",
                "a",
                "{{ version",
                1,
                None,
                Some("not a valid template"),
            ),
            ("a", "a", "{{ x }}", 1, None, Some("not a valid template")),
            ("a", "a", "{% if %}", 1, None, Some("not a valid template")),
            ("a", "a", "b", 3, Some(2), Some("`min` (3) is greater than")),
            ("", "a", "b", 1, None, Some("the file is empty")),
            ("/a", "a", "b", 1, None, Some("must be a relative path")),
            ("a", "a", "b", 1, None, None),
            ("../a", "a", "b", 1, None, None),
        ];
        for (file, search, replace, min, max, expected) in cases {
            let r = Replacement {
                file: file.into(),
                replace: replace.to_string(),
                ..replacement(search, min, max)
            };
            match (r.validate(), expected) {
                (Ok(()), None) => {}
                (Err(err), Some(expected)) => {
                    let err = format!("{err:#}");
                    assert!(err.contains(expected), "{search}: {err}");
                    assert!(err.contains(&format!("pattern `{search}`")), "{err}");
                }
                (result, expected) => panic!("{file:?} {search:?}: {result:?}, {expected:?}"),
            }
        }
    }
}
