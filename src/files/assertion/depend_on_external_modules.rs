use std::collections::BTreeSet;

use crate::{
    common::{Filter, ProjectedEdge},
    violation::Violation,
};

use super::ExternalModuleDependencyViolation;

/// Judges external dependencies from selected files against an allowlist or denylist of external
/// modules.
///
/// Subject filters use AND semantics. Repeated external-module filters use OR semantics: matching
/// any configured pattern places a reference in the allowlist or denylist. Each reference is
/// judged by the path it names in its crate, such as `std::fs::read_to_string`, or by the crate
/// name when it has none. A filter whose pattern contains `::` matches the reference when it
/// matches that path or a module on it, from the crate name on, such as `std::fs`. A pattern
/// without `::` names a crate, as in 1.0, and matches the crate name only, so `*serde*` matches
/// the references into `serde_json`, but not those into `chrono::serde`. The same holds for each
/// exclusion, which removes the references it matches. So a filter built for crate names, such as
/// `RegexFactory::default().path_matcher("std")`, still matches every reference into `std`, and an
/// exclusion for a crate name still removes every reference into it. A violation keeps only the
/// references that fail the rule.
#[must_use]
pub fn gather_external_module_dependency_violations(
    edges: &[ProjectedEdge],
    subject_filters: &[Filter],
    module_filters: &[Filter],
    is_negated: bool,
) -> Vec<Violation> {
    edges
        .iter()
        .filter(|edge| matches_all(&edge.source_label, subject_filters))
        .filter_map(|edge| failing_references(edge, module_filters, is_negated))
        .map(Violation::from)
        .collect()
}

fn matches_all(identifier: &str, filters: &[Filter]) -> bool {
    filters.iter().all(|filter| filter.matches(identifier))
}

/// Returns the violation for the references of one dependency that fail the rule, if any do.
fn failing_references(
    edge: &ProjectedEdge,
    filters: &[Filter],
    is_negated: bool,
) -> Option<ExternalModuleDependencyViolation> {
    let mut forbidden_modules = BTreeSet::new();
    let mut fails = |path: &str| match matched_module(path, filters) {
        Some(module) if is_negated => {
            forbidden_modules.insert(module);
            true
        }
        Some(_) => false,
        None => !is_negated,
    };
    let mut cumulated_edges = Vec::new();
    for raw in &edge.cumulated_edges {
        if raw.locations.is_empty() {
            if fails(&raw.target) {
                cumulated_edges.push(raw.clone());
            }
            continue;
        }
        let locations = raw
            .locations
            .iter()
            .filter(|location| fails(location.external_path.as_deref().unwrap_or(&raw.target)))
            .cloned()
            .collect::<Vec<_>>();
        if !locations.is_empty() {
            let mut failing = raw.clone();
            failing.locations = locations;
            cumulated_edges.push(failing);
        }
    }
    if cumulated_edges.is_empty() {
        return None;
    }

    let dependency = ProjectedEdge::new(
        edge.source_label.clone(),
        edge.target_label.clone(),
        cumulated_edges,
    );
    Some(
        ExternalModuleDependencyViolation::new(dependency, is_negated)
            .with_forbidden_modules(forbidden_modules),
    )
}

/// Returns the shortest part of a path into a crate, from the crate name on, that a filter
/// selects, such as `std::fs` for `std::fs::read_to_string` and the pattern `std::fs`, or `None`
/// when no filter selects the path.
fn matched_module(path: &str, filters: &[Filter]) -> Option<String> {
    let segments = path.split("::").collect::<Vec<_>>();
    let modules = (1..=segments.len())
        .map(|length| segments[..length].join("::"))
        .collect::<Vec<_>>();
    modules
        .iter()
        .find(|module| {
            filters
                .iter()
                .any(|filter| selects(filter, module, &modules))
        })
        .cloned()
}

/// Returns whether `filter` selects a path as a path into `module`, one of the `modules` on the
/// path from the crate name to the whole path. A pattern without `::` names a crate, as in 1.0, so
/// it is matched against the crate name only; a pattern with `::` is matched against every module
/// on the path. An exclusion that matches one of the modules it is matched against removes the
/// path. A filter that selects what its pattern does not match selects a path when the pattern
/// matches none of those modules, and names the crate.
fn selects(filter: &Filter, module: &str, modules: &[String]) -> bool {
    let reach = |pattern: &Filter| {
        if pattern.pattern().source().contains("::") {
            modules
        } else {
            &modules[..modules.len().min(1)]
        }
    };
    if filter.exclusions().iter().any(|exclusion| {
        reach(exclusion)
            .iter()
            .any(|candidate| exclusion.matches(candidate))
    }) {
        return false;
    }
    if !reach(filter).iter().any(|candidate| candidate == module) {
        return false;
    }
    if filter.is_matching() {
        filter.matches(module)
    } else {
        modules
            .first()
            .is_some_and(|crate_name| crate_name == module)
            && reach(filter).iter().all(|module| filter.matches(module))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        common::{DependencyLocation, Edge, ImportKind, ProjectedEdge, RegexFactory},
        violation::ViolationKind,
    };

    use super::gather_external_module_dependency_violations;

    fn dependency(source: &str, target: &str) -> ProjectedEdge {
        ProjectedEdge::new(
            source,
            target,
            [Edge::new(source, target, true, [ImportKind::PathReference])],
        )
    }

    fn edges() -> Vec<ProjectedEdge> {
        vec![
            dependency("src/api.rs", "std"),
            dependency("src/api.rs", "tokio"),
            dependency("src/api.rs", "wire_format"),
            dependency("src/other.rs", "tokio"),
        ]
    }

    fn subject_filters() -> Vec<crate::common::Filter> {
        vec![
            RegexFactory::default()
                .filename_matcher("api.rs")
                .expect("fixture pattern should compile"),
        ]
    }

    fn allowed_modules() -> Vec<crate::common::Filter> {
        vec![
            RegexFactory::default()
                .module_path_matcher("std")
                .expect("fixture pattern should compile"),
            RegexFactory::default()
                .module_path_matcher("wire_*")
                .expect("fixture pattern should compile"),
        ]
    }

    fn modules(patterns: &[&str]) -> Vec<crate::common::Filter> {
        patterns
            .iter()
            .map(|pattern| {
                RegexFactory::default()
                    .module_path_matcher(*pattern)
                    .expect("fixture pattern should compile")
            })
            .collect()
    }

    /// One file's dependency on `std` through `use std::fs;` at line 1, `fs::read_to_string` at
    /// line 4 and `std::collections::HashMap` at line 6.
    fn std_dependency() -> ProjectedEdge {
        let location = |line, written: &str, path: &str| {
            DependencyLocation::new(line, 5, ImportKind::PathReference, written)
                .with_external_path(path)
        };
        let raw = Edge::new("src/domain.rs", "std", true, [ImportKind::PathReference])
            .with_locations([
                location(1, "use std::fs", "std::fs"),
                location(4, "fs::read_to_string", "std::fs::read_to_string"),
                location(6, "std::collections::HashMap", "std::collections::HashMap"),
            ]);
        ProjectedEdge::new("src/domain.rs", "std", [raw])
    }

    fn reported_lines(violations: &[crate::violation::Violation]) -> Vec<usize> {
        violations
            .iter()
            .filter_map(crate::violation::Violation::as_external_module_dependency)
            .flat_map(|data| &data.dependency.cumulated_edges)
            .flat_map(|edge| &edge.locations)
            .map(|location| location.line)
            .collect()
    }

    #[test]
    fn a_denied_module_below_the_crate_reports_only_the_references_into_it() {
        let violations = gather_external_module_dependency_violations(
            &[std_dependency()],
            &[],
            &modules(&["std::fs"]),
            true,
        );

        assert_eq!(reported_lines(&violations), [1, 4]);
        let data = violations[0]
            .as_external_module_dependency()
            .expect("an external module violation");
        assert_eq!(data.forbidden_modules, ["std::fs"]);
        assert_eq!(data.dependency.target_label, "std");
    }

    #[test]
    fn an_allowed_module_below_the_crate_reports_the_other_references() {
        let violations = gather_external_module_dependency_violations(
            &[std_dependency()],
            &[],
            &modules(&["std::collections"]),
            false,
        );

        assert_eq!(reported_lines(&violations), [1, 4]);
        assert!(
            violations[0]
                .as_external_module_dependency()
                .is_some_and(|data| data.forbidden_modules.is_empty())
        );
    }

    #[test]
    fn a_crate_pattern_matches_every_path_into_the_crate_and_exclusions_apply_below_it() {
        let whole_crate = gather_external_module_dependency_violations(
            &[std_dependency()],
            &[],
            &modules(&["std"]),
            true,
        );
        let excluded = gather_external_module_dependency_violations(
            &[std_dependency()],
            &[],
            &[RegexFactory::default()
                .module_path_matcher(crate::common::pattern("std").except("std::collections"))
                .expect("fixture pattern should compile")],
            true,
        );
        let glob = gather_external_module_dependency_violations(
            &[std_dependency()],
            &[],
            &modules(&["std::*"]),
            true,
        );

        assert_eq!(reported_lines(&whole_crate), [1, 4, 6]);
        assert_eq!(
            whole_crate[0]
                .as_external_module_dependency()
                .map(|data| data.forbidden_modules.clone()),
            Some(vec!["std".to_owned()])
        );
        assert_eq!(reported_lines(&excluded), [1, 4]);
        assert_eq!(reported_lines(&glob), [1, 4, 6]);
        assert_eq!(
            glob[0]
                .as_external_module_dependency()
                .map(|data| data.forbidden_modules.clone()),
            Some(vec!["std::collections".to_owned(), "std::fs".to_owned()])
        );
    }

    #[test]
    fn a_filter_for_crate_names_matches_every_path_into_the_crate() {
        // Callers of 1.0 built filters for crate names, such as `path_matcher("std")`, which
        // match the crate name exactly and none of the paths below it.
        let factory = RegexFactory::default();
        let crate_names = |pattern: &str| {
            vec![
                factory
                    .path_matcher(pattern)
                    .expect("fixture pattern should compile"),
            ]
        };

        let denied = gather_external_module_dependency_violations(
            &[std_dependency()],
            &[],
            &crate_names("std"),
            true,
        );
        let allowed = gather_external_module_dependency_violations(
            &[std_dependency()],
            &[],
            &crate_names("std"),
            false,
        );
        let other_crate = gather_external_module_dependency_violations(
            &[std_dependency()],
            &[],
            &crate_names("tokio"),
            false,
        );
        let not_std = gather_external_module_dependency_violations(
            &[std_dependency()],
            &[],
            &[factory
                .path_matcher("std")
                .expect("fixture pattern should compile")
                .not_matching()],
            true,
        );

        assert_eq!(reported_lines(&denied), [1, 4, 6]);
        assert_eq!(
            denied[0]
                .as_external_module_dependency()
                .map(|data| data.forbidden_modules.clone()),
            Some(vec!["std".to_owned()])
        );
        assert!(allowed.is_empty());
        assert_eq!(reported_lines(&other_crate), [1, 4, 6]);
        assert!(not_std.is_empty());
    }

    #[test]
    fn an_exclusion_for_a_crate_name_removes_every_path_into_the_crate() {
        // `*` matches the crate name and every path below it, since paths have no `/`. In 1.0 the
        // exclusion removed the crate `std`, so it still removes every reference into it.
        let factory = RegexFactory::default();
        let everything_but_std = factory
            .path_matcher("*")
            .expect("fixture pattern should compile")
            .with_exclusions([factory
                .path_matcher("std")
                .expect("fixture pattern should compile")]);

        let denied = gather_external_module_dependency_violations(
            &[std_dependency()],
            &[],
            std::slice::from_ref(&everything_but_std),
            true,
        );
        let allowed = gather_external_module_dependency_violations(
            &[std_dependency()],
            &[],
            &[everything_but_std],
            false,
        );

        assert!(denied.is_empty());
        assert_eq!(reported_lines(&allowed), [1, 4, 6]);
    }

    /// One file's dependency on `nix` through `use nix::sys::signal::kill;` at line 2.
    fn nix_dependency() -> ProjectedEdge {
        let raw = Edge::new("src/platform.rs", "nix", true, [ImportKind::Use]).with_locations([
            DependencyLocation::new(2, 1, ImportKind::Use, "use nix::sys::signal::kill")
                .with_external_path("nix::sys::signal::kill"),
        ]);
        ProjectedEdge::new("src/platform.rs", "nix", [raw])
    }

    #[test]
    fn a_pattern_without_a_path_separator_is_matched_against_the_crate_name_only() {
        // As in 1.0, a pattern without `::` names a crate: `*sys` and `*fs` match module names
        // here, but no crate name, so they select nothing, for filters built for crate names as
        // for filters built for paths into a crate. A pattern with `::` still selects modules.
        let factory = RegexFactory::default();
        for pattern in ["*sys", "*signal*"] {
            for filter in [
                factory.path_matcher(pattern),
                factory.module_path_matcher(pattern),
            ] {
                let filter = filter.expect("fixture pattern should compile");
                let denied = gather_external_module_dependency_violations(
                    &[nix_dependency()],
                    &[],
                    std::slice::from_ref(&filter),
                    true,
                );
                let allowed = gather_external_module_dependency_violations(
                    &[nix_dependency()],
                    &[],
                    &[filter],
                    false,
                );
                assert!(denied.is_empty(), "{pattern}");
                assert_eq!(reported_lines(&allowed), [2], "{pattern}");
            }
        }
        for filter in [
            factory.path_matcher("*fs"),
            factory.module_path_matcher("*fs"),
        ] {
            let denied = gather_external_module_dependency_violations(
                &[std_dependency()],
                &[],
                &[filter.expect("fixture pattern should compile")],
                true,
            );
            assert!(denied.is_empty());
        }
        let below = gather_external_module_dependency_violations(
            &[nix_dependency()],
            &[],
            &modules(&["*::sys"]),
            true,
        );
        assert_eq!(reported_lines(&below), [2]);
        assert_eq!(
            below[0]
                .as_external_module_dependency()
                .map(|data| data.forbidden_modules.clone()),
            Some(vec!["nix::sys".to_owned()])
        );
    }

    #[test]
    fn an_exclusion_without_a_path_separator_removes_crates_by_name_only() {
        // `*sys` names no crate here, so it does not remove `nix::sys::signal::kill`, while the
        // exclusion `nix::sys` does.
        let factory = RegexFactory::default();
        let except_sys = factory
            .module_path_matcher(crate::common::pattern("*").except("*sys"))
            .expect("fixture pattern should compile");
        let except_nix_sys = factory
            .module_path_matcher(crate::common::pattern("*").except("nix::sys"))
            .expect("fixture pattern should compile");

        let denied_despite_exclusion = gather_external_module_dependency_violations(
            &[nix_dependency()],
            &[],
            &[except_sys],
            true,
        );
        let excluded = gather_external_module_dependency_violations(
            &[nix_dependency()],
            &[],
            &[except_nix_sys],
            true,
        );

        assert_eq!(reported_lines(&denied_despite_exclusion), [2]);
        assert!(excluded.is_empty());
    }

    #[test]
    fn leading_and_trailing_path_separators_are_dropped() {
        for pattern in ["::std::fs", "std::fs::"] {
            let violations = gather_external_module_dependency_violations(
                &[std_dependency()],
                &[],
                &modules(&[pattern]),
                true,
            );
            assert_eq!(reported_lines(&violations), [1, 4], "{pattern}");
        }
    }

    #[test]
    fn positive_mood_reports_subject_dependencies_outside_the_allowlist() {
        let violations = gather_external_module_dependency_violations(
            &edges(),
            &subject_filters(),
            &allowed_modules(),
            false,
        );
        let data = violations
            .iter()
            .filter_map(crate::violation::Violation::as_external_module_dependency)
            .collect::<Vec<_>>();

        assert_eq!(data.len(), 1);
        assert_eq!(data[0].dependency.source_label, "src/api.rs");
        assert_eq!(data[0].dependency.target_label, "tokio");
        assert!(!data[0].is_negated);
        assert_eq!(
            violations[0].kind(),
            ViolationKind::ExternalModuleDependency
        );
    }

    #[test]
    fn negated_mood_reports_every_subject_dependency_matching_any_denied_module() {
        let violations = gather_external_module_dependency_violations(
            &edges(),
            &subject_filters(),
            &allowed_modules(),
            true,
        );
        let targets = violations
            .iter()
            .filter_map(crate::violation::Violation::as_external_module_dependency)
            .map(|violation| violation.dependency.target_label.as_str())
            .collect::<Vec<_>>();

        assert_eq!(targets, ["std", "wire_format"]);
        assert!(violations.iter().all(|violation| {
            violation
                .as_external_module_dependency()
                .is_some_and(|data| data.is_negated)
        }));
    }

    #[test]
    fn module_filters_are_combined_with_or_semantics() {
        let filters = allowed_modules();
        let std_only = gather_external_module_dependency_violations(
            &edges(),
            &subject_filters(),
            &filters[..1],
            true,
        );
        let std_or_wire = gather_external_module_dependency_violations(
            &edges(),
            &subject_filters(),
            &filters,
            true,
        );

        assert_eq!(std_only.len(), 1);
        assert_eq!(std_or_wire.len(), 2);
    }

    #[test]
    fn empty_subject_filters_select_all_sources_and_empty_modules_match_none() {
        let positive = gather_external_module_dependency_violations(&edges(), &[], &[], false);
        let negated = gather_external_module_dependency_violations(&edges(), &[], &[], true);

        assert_eq!(positive.len(), 4);
        assert!(negated.is_empty());
    }
}
