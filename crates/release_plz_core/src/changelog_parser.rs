use anyhow::Context;
use cargo_metadata::{camino::Utf8Path, semver::Version};
use regex::Regex;
use std::{ops::Range, sync::LazyLock};

/// Parse the header from a changelog.
/// The changelog header is a string at the begin of the changelog that:
/// - Starts with `# Changelog`, `# CHANGELOG`, or `# changelog`
/// - ends with `## Unreleased`, `## [Unreleased]` or `## ..anything..`
///   (in the ..anything.. case, `## ..anything..` is not included in the header)
pub fn parse_header(changelog: &str) -> Option<String> {
    static FIRST_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?s)^(# Changelog|# CHANGELOG|# changelog)(.*)(## Unreleased|## \[Unreleased\]|## unreleased|## \[unreleased\])(.*?)(\n)").unwrap()
    });
    static SECOND_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?s)^(# Changelog|# CHANGELOG|# changelog)(.*?)(\n## )").unwrap()
    });

    if let Some(header) = FIRST_RE.find(changelog) {
        return Some(header.as_str().to_string());
    }

    if let Some(header) = SECOND_RE.find(changelog) {
        return Some(changelog[..header.end() - "\n## ".len()].to_string());
    }

    parse_header_fallback_strategy(changelog)
}

/// Fallback: be tolerant with formatting (e.g., no blank line after `# Changelog`).
/// Strategy:
/// - Ensure file starts with a Changelog H1 (case-insensitive).
/// - If an Unreleased H2 exists, include it (line inclusive) in the header.
/// - Otherwise, include everything up to (but not including) the first H2.
fn parse_header_fallback_strategy(changelog: &str) -> Option<String> {
    static START_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^#\s*changelog").unwrap());
    static H2_UNRELEASED_RE: LazyLock<Regex> = LazyLock::new(|| {
        // Multiline: match an H2 whose title is (case-insensitive) [Unreleased] or Unreleased
        Regex::new(r"(?mi)^##\s*(?:\[?unreleased\]?)(?:\s*)$").unwrap()
    });
    static H2_ANY_RE: LazyLock<Regex> = LazyLock::new(|| {
        // First H2 of any kind
        Regex::new(r"(?m)^##\s+").unwrap()
    });

    if !START_RE.is_match(changelog) {
        return None;
    }

    if let Some(m) = H2_UNRELEASED_RE.find(changelog) {
        // Include the entire Unreleased line plus a trailing newline if present
        let end = match changelog[m.end()..].find('\n') {
            Some(_) => m.end() + 1, // include exactly one trailing "\n"
            None => m.end(),        // no trailing newline
        };
        return Some(changelog[..end].to_string());
    }

    if let Some(m) = H2_ANY_RE.find(changelog) {
        // Header is everything up to (but not including) the first H2
        return Some(changelog[..m.start()].to_string());
    }

    None
}

pub fn changes_for_version(
    changelog: &Utf8Path,
    version: &Version,
) -> anyhow::Result<Option<String>> {
    let changelog = fs_err::read_to_string(changelog).context("can't read changelog file")?;
    Ok(release_for_version(&changelog, version)?.map(|release| release.notes))
}

/// A version bump can leave the changelog unchanged if all commits were skipped.
pub fn release_for_version(
    changelog: &str,
    version: &Version,
) -> anyhow::Result<Option<ChangelogRelease>> {
    let releases = parse_changelog::parse(changelog).context("can't parse changelog")?;
    Ok(releases
        .get(version.to_string().as_str())
        .map(ChangelogRelease::from_release))
}

pub fn last_version_from_str(changelog: &str) -> anyhow::Result<Option<String>> {
    map_last_release(changelog, |release| release.version.to_string())
}

pub fn last_release_from_str(changelog: &str) -> anyhow::Result<Option<ChangelogRelease>> {
    map_last_release(changelog, ChangelogRelease::from_release)
}

/// Last release of `package`, skipping the "Unreleased" section.
///
/// To let several packages share a changelog, the release title can start with the
/// package name, optionally in backticks, e.g.
/// `` ## `my-package` - [1.2.3](https://...) - 2024-05-17 ``
/// or `## my-package - [1.2.3] - 2024-05-17`.
/// Titles starting with the name of another package are ignored.
pub fn last_package_release<'a>(changelog: &'a str, package: &str) -> Option<PackageRelease<'a>> {
    // The default prefix format of `parse_changelog`, preceded by the package name.
    let prefix_format = format!(
        r"^(?:`?{}`?\s+(?:-\s+)?)?(?:v|Version |Release )?",
        regex::escape(package)
    );
    let mut parser = parse_changelog::Parser::new();
    parser
        .prefix_format(&prefix_format)
        .expect("package names are escaped");
    let release = parser
        .parse_iter(changelog)
        .find(|release| !release.version.to_lowercase().contains("unreleased"))?;
    // `parse_changelog` borrows the title from the changelog, so its address locates it,
    // even if the same text is also part of another title.
    let title_start = release.title.as_ptr().addr() - changelog.as_ptr().addr();
    Some(PackageRelease {
        version: release.version,
        title: release.title,
        title_range: title_start..title_start + release.title.len(),
    })
}

#[derive(Debug)]
pub struct PackageRelease<'a> {
    /// E.g. `1.2.3`.
    pub version: &'a str,
    /// E.g. `` `my-package` - [1.2.3](https://...) - 2024-05-17 ``.
    pub title: &'a str,
    /// Byte range of the title in the changelog.
    pub title_range: Range<usize>,
}

/// Parse the changelog and map its last release, skipping the "Unreleased" section.
fn map_last_release<T>(
    changelog: &str,
    f: impl FnOnce(&parse_changelog::Release<'_>) -> T,
) -> anyhow::Result<Option<T>> {
    let changelog = parse_changelog::parse(changelog).context("can't parse changelog")?;
    let mut releases = changelog.values();
    let last_release = match releases.next() {
        Some(release) if release.version.to_lowercase().contains("unreleased") => releases.next(),
        release => release,
    };
    Ok(last_release.map(f))
}

#[derive(Debug)]
pub struct ChangelogRelease {
    title: String,
    notes: String,
}

impl ChangelogRelease {
    fn from_release(release: &parse_changelog::Release) -> Self {
        Self {
            title: release.title.to_string(),
            notes: release.notes.to_string(),
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn notes(&self) -> &str {
        &self.notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_matches_the_exact_version_in_a_shared_changelog() {
        let changelog = "\
## [Unreleased]
Pending

## Release 1.2.30
Other package

## [v1.2.3-rc.1+build.2](https://example.com) - 2026-01-01
Current

## [1.2.3-rc.1]

## Version 1.2.2
Old
";
        let find =
            |version: &str| release_for_version(changelog, &version.parse().unwrap()).unwrap();
        let release = find("1.2.3-rc.1+build.2").unwrap();
        assert_eq!(
            release.title(),
            "[v1.2.3-rc.1+build.2](https://example.com) - 2026-01-01"
        );
        assert_eq!(release.notes(), "Current");
        assert_eq!(find("1.2.30").unwrap().notes(), "Other package");
        assert_eq!(find("1.2.3-rc.1").unwrap().notes(), "");
        assert_eq!(find("1.2.2").unwrap().notes(), "Old");
        for missing in ["1.2.3", "1.2.3-rc", "1.2.3-rc.1+build.1"] {
            assert!(find(missing).is_none(), "{missing}");
        }
    }

    #[test]
    fn changelog_header_is_parsed() {
        let changelog = "\
# Changelog

My custom changelog header

## [Unreleased]
";
        let header = parse_header(changelog).unwrap();
        let expected_header = "\
# Changelog

My custom changelog header

## [Unreleased]
";
        assert_eq!(header, expected_header);
    }

    #[test]
    fn changelog_header_with_crlf_parsed_will_contain_crlf() {
        let changelog = "# Changelog\r\n\r\nMy custom changelog header\r\n\r\n## [Unreleased]\r\n";
        let header = parse_header(changelog).unwrap_or_default();
        assert_eq!(header, changelog);
    }

    #[test]
    fn changelog_header_without_unreleased_is_parsed() {
        let changelog = "\
# Changelog

My custom changelog header

## [0.2.5] - 2022-12-16

";
        let header = parse_header(changelog).unwrap();
        let expected_header = "\
# Changelog

My custom changelog header
";
        assert_eq!(header, expected_header);
    }

    #[test]
    fn changelog_header_without_unreleased_and_two_previous_versions_is_parsed() {
        let changelog = "\
# Changelog

My custom changelog header

## [0.2.5] - 2022-12-16

### Added

- Incredible feature

## [0.2.5] - 2022-12-16

### Fixed

- Incredible bug
";
        let header = parse_header(changelog).unwrap();
        let expected_header = "\
# Changelog

My custom changelog header
";
        assert_eq!(header, expected_header);
    }

    #[test]
    fn changelog_header_with_versions_is_parsed() {
        let changelog = "\
# Changelog

My custom changelog header

## [Unreleased]

## [0.2.5] - 2022-12-16
";
        let header = parse_header(changelog).unwrap();
        let expected_header = "\
# Changelog

My custom changelog header

## [Unreleased]
";
        assert_eq!(header, expected_header);
    }

    #[test]
    fn changelog_header_isnt_recognized() {
        // A two-level header similar to `## [Unreleased]` is missing
        let changelog = "\
# Changelog

My custom changelog header
";
        let header = parse_header(changelog);
        assert_eq!(header, None);
    }

    #[test]
    fn changelog_with_unreleased_section_is_parsed() {
        let changelog = "\
# Changelog
All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.5] - 2022-12-16

### Added

- Add function to retrieve default branch (#372)

## [0.2.4] - 2022-12-12

### Changed

- improved error message
";
        let changes = last_release_from_str(changelog).unwrap().unwrap();
        let expected_changes = "\
### Added

- Add function to retrieve default branch (#372)";
        assert_eq!(changes.notes(), expected_changes);
    }

    #[test]
    fn changelog_without_unreleased_section_is_parsed() {
        let changelog = "\
# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.5](https://github.com/release-plz/release-plz/compare/git_cmd-v0.2.4...git_cmd-v0.2.5) - 2022-12-16

### Added

- Add function to retrieve default branch (#372)

## [0.2.4] - 2022-12-12

### Changed

- improved error message
";
        let changes = last_release_from_str(changelog).unwrap().unwrap();
        let expected_changes = "\
### Added

- Add function to retrieve default branch (#372)";
        assert_eq!(changes.notes(), expected_changes);
    }
}
