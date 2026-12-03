/// Upgrade an existing requirement to a new version.
///
/// Returns `None` if `req` doesn't need to change.
pub fn upgrade_requirement(req: &str, version: &semver::Version) -> anyhow::Result<Option<String>> {
    let raw_req =
        semver::VersionReq::parse(req).expect("semver to generate valid version requirements");
    if raw_req.comparators.is_empty() {
        // Empty matches everything, no-change.
        Ok(None)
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
    match pred.op {
        semver::Op::Wildcard => {
            pred.major = version.major;
            if pred.minor.is_some() {
                pred.minor = Some(version.minor);
            }
            if pred.patch.is_some() {
                pred.patch = Some(version.patch);
            }
            Ok(pred)
        }
        semver::Op::Exact | semver::Op::Tilde | semver::Op::Caret => {
            Ok(assign_partial_req(version, pred))
        }
        _ => {
            let user_pred = pred.to_string();
            Err(unsupported_version_req(&user_pred))
        }
    }
}

fn assign_partial_req(
    version: &semver::Version,
    mut pred: semver::Comparator,
) -> semver::Comparator {
    // A pre-release needs all three components: semver prints the pre-release tag only
    // when minor and patch are set, and Cargo matches a pre-release only against a
    // pre-release requirement on the same major.minor.patch.
    // Trade-offs: every later release rewrites the full requirement (`2.0.0` -> `2.0.1`)
    // and releases the dependent, and the range can narrow: `~1` -> `~2.0.0-alpha.1`
    // excludes `2.1.0`. Range operators would keep the bounds, but `set_comparator`
    // rejects them.
    let is_prerelease = !version.pre.is_empty();
    pred.major = version.major;
    pred.minor = (is_prerelease || pred.minor.is_some()).then_some(version.minor);
    pred.patch = (is_prerelease || pred.patch.is_some()).then_some(version.patch);
    pred.pre = version.pre.clone();
    pred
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
        let version = semver::Version::parse("1.2.3").unwrap();
        assert_eq!(upgrade_requirement("1.2", &version).unwrap(), None);
    }
}
