use std::collections::{HashMap, HashSet};

use cargo_metadata::{Dependency, DependencyKind, Package, camino::Utf8Path};
use cargo_utils::LocalManifest;
use tracing::debug;

/// Return packages in an order they can be released.
/// Order versioned dev-dependencies first when possible. Only cycles made up of
/// normal and build dependencies prevent us from determining a release order.
pub fn release_order<'a>(
    packages: &'a [&Package],
    workspace_manifest: &Utf8Path,
) -> anyhow::Result<Vec<&'a Package>> {
    if packages.len() <= 1 {
        return Ok(packages.to_vec());
    }
    let (mut dependencies, dev_groups) = release_dependencies(packages, workspace_manifest)?;
    let mut order = topological_order(packages, &dependencies)?;
    // Prioritize dev-dependencies referenced in features, since a published
    // version may satisfy the requirement but lack the requested feature.
    for mut dev_dependencies in dev_groups {
        if dev_dependencies.is_empty() {
            continue;
        }
        // Work backwards through the current order. An earlier package
        // can still only reach earlier dependencies, so we keep every dev edge
        // already satisfied by this order. When adding an edge would create a
        // cycle, let Cargo resolve the dev-dependency against the registry.
        for pkg in order.iter().rev() {
            let name = pkg.name.as_str();
            let Some(mut candidates) = dev_dependencies.remove(name) else {
                continue;
            };
            candidates.retain(|&(_, dep)| !depends_on(&dependencies, dep, name));
            let deps = dependencies.get_mut(name).unwrap();
            deps.extend(candidates);
            // Preserve metadata order across dependency kinds.
            deps.sort_unstable_by_key(|&(index, _)| index);
        }
        order = topological_order(packages, &dependencies)?;
    }
    debug!(
        "Release order: {:?}",
        order.iter().map(|p| &p.name).collect::<Vec<_>>()
    );
    Ok(order)
}

type Dependencies<'a> = HashMap<&'a str, Vec<(usize, &'a Package)>>;

fn release_dependencies<'a>(
    packages: &[&'a Package],
    workspace_manifest: &Utf8Path,
) -> anyhow::Result<(Dependencies<'a>, [Dependencies<'a>; 2])> {
    let mut packages_by_name = HashMap::with_capacity(packages.len());
    for &package in packages {
        packages_by_name
            .entry(package.name.as_str())
            .or_insert(package);
    }

    let mut dependencies = Dependencies::with_capacity(packages.len());
    let mut feature_dependencies = Dependencies::new();
    let mut dev_dependencies = Dependencies::new();
    let mut manifests = HashMap::new();
    for &pkg in packages {
        let name = pkg.name.as_str();
        let required = dependencies.entry(name).or_default();
        for (index, d) in pkg.dependencies.iter().enumerate() {
            let Some(&dep) = packages_by_name.get(d.name.as_str()) else {
                continue;
            };
            if dep.name == pkg.name || !matches_package(d, dep) {
                continue;
            }
            match d.kind {
                DependencyKind::Normal | DependencyKind::Build => required.push((index, dep)),
                DependencyKind::Development
                    if d.path.is_some()
                        && has_version(
                            d,
                            &pkg.manifest_path,
                            workspace_manifest,
                            &mut manifests,
                        )? =>
                {
                    let group = if is_dep_in_features(pkg, d) {
                        &mut feature_dependencies
                    } else {
                        &mut dev_dependencies
                    };
                    group.entry(name).or_default().push((index, dep));
                }
                _ => {}
            }
        }
    }
    Ok((dependencies, [feature_dependencies, dev_dependencies]))
}

fn is_dep_in_features(pkg: &Package, dep: &Dependency) -> bool {
    let name = dep.rename.as_deref().unwrap_or(&dep.name);
    pkg.features
        .values()
        .flatten()
        .any(|feature| feature.split_once('/').is_some_and(|(key, _)| key == name))
}

fn matches_package(dep: &Dependency, package: &Package) -> bool {
    match dep.path.as_deref() {
        Some(path) => package.manifest_path.parent() == Some(path),
        // A registry dependency may resolve to the workspace member via a patch.
        None => dep.req.matches(&package.version),
    }
}

/// Cargo strips path-only dev-dependencies but keeps an explicit `version = "*"`.
/// Metadata reports both as `*`, so consult the manifests only in that case.
fn has_version<'a>(
    dep: &Dependency,
    package: &'a Utf8Path,
    workspace: &'a Utf8Path,
    manifests: &mut HashMap<&'a Utf8Path, LocalManifest>,
) -> anyhow::Result<bool> {
    if !dep.req.comparators.is_empty() {
        return Ok(true);
    }
    let name = dep.rename.as_deref().unwrap_or(&dep.name);
    let root = manifest(manifests, package)?.data.as_item();
    let targets = root
        .get("target")
        .and_then(toml_edit::Item::as_table_like)
        .into_iter()
        .flat_map(|table| table.iter().map(|(_, item)| item));
    let mut inherited = false;
    for table in std::iter::once(root).chain(targets) {
        // Cargo accepts the legacy spelling before edition 2024 if the modern one is absent.
        if let Some(entry) = table
            .get("dev-dependencies")
            .or_else(|| table.get("dev_dependencies"))
            .and_then(|deps| deps.get(name))
        {
            if entry.get("version").is_some() {
                return Ok(true);
            }
            inherited |= entry.get("workspace").is_some();
        }
    }
    Ok(inherited
        && manifest(manifests, workspace)?
            .get_workspace_dependency_table()
            .and_then(|table| table.get(name))
            .and_then(|entry| entry.get("version"))
            .is_some())
}

fn manifest<'a, 'p>(
    manifests: &'a mut HashMap<&'p Utf8Path, LocalManifest>,
    path: &'p Utf8Path,
) -> anyhow::Result<&'a LocalManifest> {
    use std::collections::hash_map::Entry;
    Ok(match manifests.entry(path) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => entry.insert(LocalManifest::try_new(path)?),
    })
}

fn depends_on(dependencies: &Dependencies<'_>, package: &Package, target: &str) -> bool {
    let mut pending = vec![package];
    let mut visited = HashSet::new();
    while let Some(pkg) = pending.pop() {
        let name = pkg.name.as_str();
        if name == target {
            return true;
        }
        if visited.insert(name) {
            pending.extend(dependencies[name].iter().map(|&(_, dep)| dep));
        }
    }
    false
}

fn topological_order<'a>(
    packages: &[&'a Package],
    dependencies: &Dependencies<'a>,
) -> anyhow::Result<Vec<&'a Package>> {
    let mut order = vec![];
    let mut visited = HashSet::new();
    let mut visiting = HashSet::new();
    for p in packages {
        release_order_inner(dependencies, p, &mut order, &mut visited, &mut visiting)?;
    }
    Ok(order)
}

fn release_order_inner<'a>(
    dependencies: &Dependencies<'a>,
    pkg: &'a Package,
    order: &mut Vec<&'a Package>,
    visited: &mut HashSet<&'a str>,
    visiting: &mut HashSet<&'a str>,
) -> anyhow::Result<()> {
    let name = pkg.name.as_str();
    if !visited.insert(name) {
        return Ok(());
    }
    visiting.insert(name);
    for &(_, dep) in &dependencies[name] {
        anyhow::ensure!(
            !visiting.contains(dep.name.as_str()),
            "Circular dependency detected: {} -> {}",
            dep.name,
            pkg.name,
        );
        release_order_inner(dependencies, dep, order, visited, visiting)?;
    }
    visiting.remove(name);
    order.push(pkg);
    Ok(())
}

#[cfg(test)]
mod tests {
    use fake_package::{FakeDependency, FakePackage};

    use super::*;
    use crate::publishable_packages_from_manifest;

    fn release_order<'a>(pkgs: &'a [&Package]) -> anyhow::Result<Vec<&'a Package>> {
        let manifest = cargo_utils::canonical_local_manifest("../../Cargo.toml".as_ref()).unwrap();
        super::release_order(pkgs, &manifest)
    }

    // Test the package release order in the release-plz workspace itself.
    #[test]
    fn workspace_release_order_is_correct() {
        let public_packages = publishable_packages_from_manifest("../../Cargo.toml").unwrap();
        let pkgs = &public_packages.iter().collect::<Vec<_>>();
        assert_eq!(
            order(pkgs),
            [
                "cargo_utils",
                "git_cmd",
                "test_logs",
                "next_version",
                "release_plz_core",
                "release-plz"
            ]
        );
    }

    /// Package
    fn pkg(name: &str, deps: &[FakeDependency]) -> Package {
        FakePackage::new(name)
            .with_dependencies(deps.to_vec())
            .into()
    }

    /// Dependency
    fn dep(name: &str) -> FakeDependency {
        FakeDependency::new(name)
    }

    /// Development dependency
    fn dev_dep(name: &str) -> FakeDependency {
        FakeDependency::new(name).dev()
    }

    fn order<'a>(pkgs: &'a [&'a Package]) -> Vec<&'a str> {
        release_order(pkgs)
            .unwrap()
            .iter()
            .map(|p| p.name.as_str())
            .collect()
    }

    // Diagrams created with https://asciiflow.com/

    /// A─►B
    #[test]
    fn single_package_is_returned() {
        let pkgs = [&pkg("a", &[dep("b")])];
        assert_eq!(order(&pkgs), ["a"]);
    }

    /// ┌──┐
    /// │  ▼
    /// A  B
    /// ▲  │
    /// └──┘
    #[test]
    fn two_packages_cycle_is_detected() {
        let pkgs = [&pkg("a", &[dep("b")]), &pkg("b", &[dep("a")])];
        expect_test::expect!["Circular dependency detected: a -> b"]
            .assert_eq(&release_order(&pkgs).unwrap_err().to_string());
    }

    /// ┌──┐
    /// │  ▼
    /// A  B (dev dependency)
    /// ▲  │
    /// └──┘
    #[test]
    fn two_packages_dev_cycle_is_ok() {
        let a = pkg("a", &[dev_dep("b")]);
        let b = pkg("b", &[dep("a")]);
        assert_eq!(order(&[&a, &b]), ["a", "b"]);
        assert_eq!(order(&[&b, &a]), ["a", "b"]);
    }

    #[test]
    fn dev_cycle_preserves_build_and_other_dev_dependencies() {
        let a = pkg("a", &[dev_dep("b"), dev_dep("c")]);
        let mut b = pkg("b", &[dep("a")]);
        b.dependencies[0].kind = DependencyKind::Build;
        let c = pkg("c", &[]);
        assert_eq!(order(&[&a, &b, &c]), ["c", "a", "b"]);
    }

    #[test]
    fn overlapping_cycles_keep_the_feasible_dev_dependency() {
        let pkgs = [
            &pkg("core", &[dev_dep("derive")]),
            &pkg("codec", &[dev_dep("core")]),
            &pkg("derive", &[dep("codec"), dep("core")]),
        ];
        assert_eq!(order(&pkgs), ["core", "codec", "derive"]);
    }

    #[test]
    fn mutual_dev_dependencies_preserve_member_order() {
        let a = pkg("a", &[dev_dep("b")]);
        let b = pkg("b", &[dev_dep("a")]);
        assert_eq!(order(&[&a, &b]), ["a", "b"]);
        assert_eq!(order(&[&b, &a]), ["b", "a"]);
    }

    #[test]
    fn mutual_dev_dependencies_prioritize_feature_references() {
        let mut a = pkg("a", &[dev_dep("b")]);
        a.dependencies[0].rename = Some("alias".into());
        a.features.insert("testing".into(), vec!["alias/x".into()]);
        let b = pkg("b", &[dev_dep("a")]);
        assert_eq!(order(&[&a, &b]), ["b", "a"]);
        assert_eq!(order(&[&b, &a]), ["b", "a"]);
    }

    #[test]
    fn feature_and_build_dependencies_break_dev_cycle_ties_in_metadata_order() {
        let mut app = pkg("app", &[dev_dep("runtime"), dep("macros")]);
        app.features
            .insert("testing".into(), vec!["runtime/x".into()]);
        app.dependencies[1].kind = DependencyKind::Build;
        let macros = pkg("macros", &[dev_dep("runtime")]);
        let runtime = pkg("runtime", &[dev_dep("macros")]);
        assert_eq!(
            order(&[&app, &macros, &runtime]),
            ["runtime", "macros", "app"]
        );
    }

    #[test]
    fn mutual_dev_dependencies_preserve_normal_dependency_order() {
        let pkgs = [
            &pkg("app", &[dep("runtime")]),
            &pkg("macros", &[dev_dep("runtime")]),
            &pkg("runtime", &[dev_dep("macros")]),
        ];
        assert_eq!(order(&pkgs), ["runtime", "app", "macros"]);
    }

    #[test]
    fn unrelated_external_dependency_does_not_override_a_local_dev_dependency() {
        let mut a = pkg("a", &[dep("b")]);
        let mut b = pkg("b", &[dev_dep("a")]);
        b.version = "2.0.0".parse().unwrap();
        for kind in [DependencyKind::Normal, DependencyKind::Build] {
            a.dependencies[0].kind = kind;
            a.dependencies[0].path = None;
            a.dependencies[0].req = "1".parse().unwrap();
            assert_eq!(order(&[&b, &a]), ["a", "b"]);

            a.dependencies[0].req = "2".parse().unwrap();
            assert_eq!(order(&[&a, &b]), ["b", "a"]);

            a.dependencies[0].path = Some("elsewhere/b".into());
            assert_eq!(order(&[&b, &a]), ["a", "b"]);
        }
    }

    #[test]
    fn completed_sibling_does_not_hide_an_ancestor_in_a_cycle() {
        let pkgs = [
            &pkg("a", &[dep("leaf"), dep("b")]),
            &pkg("leaf", &[]),
            &pkg("b", &[dep("a")]),
        ];
        expect_test::expect!["Circular dependency detected: a -> b"]
            .assert_eq(&release_order(&pkgs).unwrap_err().to_string());
    }

    #[test]
    fn dev_dependency_outside_a_cycle_does_not_break_it() {
        let pkgs = [
            &pkg("a", &[dev_dep("b")]),
            &pkg("b", &[dep("c")]),
            &pkg("c", &[dep("b")]),
        ];
        expect_test::expect!["Circular dependency detected: b -> c"]
            .assert_eq(&release_order(&pkgs).unwrap_err().to_string());
    }

    /// ┌─────┐
    /// ▼     │
    /// A────►B
    /// │     ▲
    /// └─►C──┘
    #[test]
    fn three_packages_cycle_is_detected() {
        let pkgs = [
            &pkg("a", &[dep("b")]),
            &pkg("a", &[dep("c")]),
            &pkg("b", &[dep("a")]),
            &pkg("c", &[dep("b")]),
        ];
        expect_test::expect!["Circular dependency detected: a -> b"]
            .assert_eq(&release_order(&pkgs).unwrap_err().to_string());
    }

    /// A────►C
    /// │     ▲
    /// └─►B──┘
    #[test]
    fn three_packages_are_ordered() {
        let pkgs = [
            &pkg("a", &[dep("b")]),
            &pkg("b", &[dep("c")]),
            &pkg("c", &[]),
        ];
        assert_eq!(order(&pkgs), ["c", "b", "a"]);
    }

    /// Shared dependencies are emitted once, preserving traversal order.
    #[test]
    fn shared_dependency_is_released_once() {
        let pkgs = [
            &pkg("a", &[dep("b"), dep("c")]),
            &pkg("b", &[dep("d")]),
            &pkg("c", &[dep("d")]),
            &pkg("d", &[]),
        ];
        assert_eq!(order(&pkgs), ["d", "b", "c", "a"]);
    }

    #[test]
    fn external_dev_dependency_with_a_workspace_package_name_does_not_affect_order() {
        let mut a = pkg("a", &[dev_dep("b")]);
        for path in [None, Some("elsewhere/b".into())] {
            a.dependencies[0].path = path;
            assert_eq!(order(&[&a, &pkg("b", &[])]), ["a", "b"]);
        }
    }

    /// A (versioned dev-dep on B) ──► B (no deps)
    /// `cargo package` validates versioned dev-deps against the registry,
    /// so B must be published before A.
    #[test]
    fn versioned_dev_dep_is_released_before_dependent() {
        let pkgs = [&pkg("a", &[dev_dep("b")]), &pkg("b", &[])];
        assert_eq!(order(&pkgs), ["b", "a"]);
    }
}
