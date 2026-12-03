use anyhow::Context as _;

/// Upgrade an existing requirement to a new version.
///
/// Returns `None` if `req` doesn't need to change.
pub fn upgrade_requirement(req: &str, version: &semver::Version) -> anyhow::Result<Option<String>> {
    let raw_req = semver::VersionReq::parse(req)
        .with_context(|| format!("invalid version requirement `{req}`"))?;
    if raw_req.comparators.is_empty() {
        // `*` matches every version except pre-releases, which need the full version,
        // with the trade-offs described in `set_comparator`: `*` -> `2.0.0-alpha.1`
        // excludes `3.0.0`.
        let semver::Version {
            major,
            minor,
            patch,
            pre,
            ..
        } = version;
        Ok((!pre.is_empty()).then(|| format!("{major}.{minor}.{patch}-{pre}")))
    } else {
        let comparators: anyhow::Result<Vec<_>> = raw_req
            .comparators
            .into_iter()
            .map(|p| set_comparator(p, version))
            .collect();
        let comparators = comparators?;
        let new_req = semver::VersionReq { comparators };
        let mut new_req_text = new_req.to_string();
        if new_req_text.starts_with('^') && !req.starts_with('^') {
            new_req_text.remove(0);
        }
        if new_req_text == req {
            Ok(None)
        } else {
            Ok(Some(new_req_text))
        }
    }
}

fn set_comparator(
    mut pred: semver::Comparator,
    version: &semver::Version,
) -> anyhow::Result<semver::Comparator> {
    use semver::Op::{Caret, Exact, Tilde, Wildcard};

    if !matches!(pred.op, Wildcard | Exact | Tilde | Caret) {
        return Err(unsupported_version_req(&pred.to_string()));
    }
    // A pre-release needs all three components: semver prints the pre-release tag only
    // when minor and patch are set, and Cargo matches a pre-release only against a
    // pre-release requirement on the same major.minor.patch. A wildcard can't carry a
    // pre-release, so `1.*` uses the caret operator and `1.2.*` the tilde one: with
    // `1.2.3-rc.1`, they become `1.2.3-rc.1` and `~1.2.3-rc.1`.
    // Trade-offs: every later release rewrites the full requirement (`2.0.0` -> `2.0.1`)
    // and releases the dependent, and the range can narrow: `~1` -> `~2.0.0-alpha.1` and
    // `0.*` -> `^0.5.0-rc.1` exclude the next minor. Range operators would keep the
    // bounds, but they're rejected above.
    let is_prerelease = !version.pre.is_empty();
    if is_prerelease && pred.op == Wildcard {
        pred.op = if pred.minor.is_some() { Tilde } else { Caret };
    }
    pred.major = version.major;
    pred.minor = (is_prerelease || pred.minor.is_some()).then_some(version.minor);
    pred.patch = (is_prerelease || pred.patch.is_some()).then_some(version.patch);
    pred.pre = version.pre.clone();
    Ok(pred)
}

fn unsupported_version_req(req: &str) -> anyhow::Error {
    anyhow::anyhow!("Support for modifying {req} is currently unsupported")
}

#[cfg(test)]
mod tests {
    use super::upgrade_requirement;

    #[test]
    fn upgrade_requirement_to_new_version() {
        let cases = [
            // Stable versions keep the precision of the requirement.
            ("1.2", "2.0.0", "2.0"),
            ("1", "2.0.0", "2"),
            ("^1.2", "2.0.0", "^2.0"),
            ("~1.2", "2.0.0", "~2.0"),
            ("=1.2", "2.0.0", "=2.0"),
            ("1.*", "2.0.0", "2.*"),
            ("1.2.*", "2.0.0", "2.0.*"),
            ("1.2.0-alpha.1", "1.2.0", "1.2.0"),
            // Pre-release versions need a full requirement to keep the pre-release tag.
            ("1.2", "2.0.0-alpha.1", "2.0.0-alpha.1"),
            ("1", "2.0.0-alpha.1", "2.0.0-alpha.1"),
            ("0.4", "0.5.0-rc.1", "0.5.0-rc.1"),
            ("1.2", "1.2.0-alpha.1", "1.2.0-alpha.1"),
            ("1.2", "1.2.3-beta.2", "1.2.3-beta.2"),
            ("^1.2", "2.0.0-alpha.1", "^2.0.0-alpha.1"),
            ("^1", "2.0.0-alpha.1", "^2.0.0-alpha.1"),
            ("~1.2", "2.0.0-alpha.1", "~2.0.0-alpha.1"),
            ("~1", "2.0.0-alpha.1", "~2.0.0-alpha.1"),
            ("=1.2", "2.0.0-alpha.1", "=2.0.0-alpha.1"),
            ("=1", "2.0.0-alpha.1", "=2.0.0-alpha.1"),
            // Wildcards can't carry a pre-release, so they become a caret or tilde requirement.
            ("0.*", "2.0.0-alpha.1", "2.0.0-alpha.1"),
            ("1.x", "2.0.0-alpha.1", "2.0.0-alpha.1"),
            ("1.*", "1.3.0-alpha.1", "1.3.0-alpha.1"),
            ("0.1.*", "2.0.0-alpha.1", "~2.0.0-alpha.1"),
            ("1.2.*", "1.2.0-alpha.1", "~1.2.0-alpha.1"),
            ("*", "2.0.0-alpha.1", "2.0.0-alpha.1"),
            ("*", "2.0.0-alpha.1+build.5", "2.0.0-alpha.1"),
        ];
        for (req, version, expected) in cases {
            let version = semver::Version::parse(version).unwrap();
            let actual = upgrade_requirement(req, &version).unwrap();
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "upgrade {req} to {version}"
            );
            let expected_req = semver::VersionReq::parse(expected).unwrap();
            assert!(
                expected_req.matches(&version),
                "{expected} must match {version}"
            );
        }
        for (req, version) in [("1.2", "1.2.3"), ("1.2.*", "1.2.3"), ("*", "2.0.0")] {
            let version = semver::Version::parse(version).unwrap();
            let actual = upgrade_requirement(req, &version).unwrap();
            assert_eq!(actual, None, "upgrade {req} to {version}");
            let original_req = semver::VersionReq::parse(req).unwrap();
            assert!(original_req.matches(&version), "{req} must match {version}");
        }
    }
}
