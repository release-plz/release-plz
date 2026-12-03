/// Upgrade an existing requirement to a new version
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
    pred.major = version.major;
    // Pre-release tags require major.minor.patch to be formatted by semver and matched by Cargo.
    if pred.minor.is_some() || !version.pre.is_empty() {
        pred.minor = Some(version.minor);
    }
    if pred.patch.is_some() || !version.pre.is_empty() {
        pred.patch = Some(version.patch);
    }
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
    fn upgrade_partial_requirement_to_prerelease_preserves_prerelease_tag() {
        let cases = [
            ("1.2", "2.0.0-alpha.1", Some("2.0.0-alpha.1")),
            ("1", "2.0.0-alpha.1", Some("2.0.0-alpha.1")),
            ("0.4", "0.5.0-rc.1", Some("0.5.0-rc.1")),
            ("1.2", "1.2.0-alpha.1", Some("1.2.0-alpha.1")),
            ("1.2", "1.2.3-beta.2", Some("1.2.3-beta.2")),
            ("^1.2", "2.0.0-alpha.1", Some("^2.0.0-alpha.1")),
            ("^1", "2.0.0-alpha.1", Some("^2.0.0-alpha.1")),
            ("~1.2", "2.0.0-alpha.1", Some("~2.0.0-alpha.1")),
            ("~1", "2.0.0-alpha.1", Some("~2.0.0-alpha.1")),
            ("=1.2", "2.0.0-alpha.1", Some("=2.0.0-alpha.1")),
            ("=1", "2.0.0-alpha.1", Some("=2.0.0-alpha.1")),
        ];

        for (req, version_str, expected) in cases {
            let version = semver::Version::parse(version_str).unwrap();
            let actual = upgrade_requirement(req, &version).unwrap();
            assert_eq!(
                actual.as_deref(),
                expected,
                "failed for req={req:?}, version={version_str:?}"
            );
            if let Some(new_req) = actual {
                let parsed = semver::VersionReq::parse(&new_req).unwrap();
                assert!(
                    parsed.matches(&version),
                    "upgraded req {new_req:?} must match {version_str:?}"
                );
            }
        }
    }

    #[test]
    fn upgrade_partial_requirement_to_stable_preserves_partial_precision() {
        let cases = [
            ("1.2", "2.0.0", Some("2.0")),
            ("1", "2.0.0", Some("2")),
            ("^1.2", "2.0.0", Some("^2.0")),
            ("~1.2", "2.0.0", Some("~2.0")),
            ("=1.2", "2.0.0", Some("=2.0")),
            ("1.2.0-alpha.1", "1.2.0", Some("1.2.0")),
            ("1.2", "1.2.3", None),
        ];

        for (req, version_str, expected) in cases {
            let version = semver::Version::parse(version_str).unwrap();
            let actual = upgrade_requirement(req, &version).unwrap();
            assert_eq!(
                actual.as_deref(),
                expected,
                "failed for req={req:?}, version={version_str:?}"
            );
        }
    }
}
