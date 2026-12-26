use crate::{
    common::{Filter, ProjectedEdge},
    violation::Violation,
};

use super::FileDependencyViolation;

/// Judges internal dependencies from selected subject files to an object-file allowlist or denylist.
///
/// A positive rule treats the object filters as an allowlist and reports subject dependencies whose
/// targets match none of the object filters. A negated rule treats them as a denylist and reports
/// dependencies whose targets match any one of them. Subject filters narrow one another (AND),
/// while object filters are alternatives (OR).
#[must_use]
pub fn gather_file_dependency_violations(
    edges: &[ProjectedEdge],
    subject_filters: &[Filter],
    object_filters: &[Filter],
    is_negated: bool,
) -> Vec<Violation> {
    edges
        .iter()
        .filter(|edge| matches_all(&edge.source_label, subject_filters))
        .filter(|edge| {
            let target_matches = matches_any(&edge.target_label, object_filters);
            target_matches == is_negated
        })
        .cloned()
        .map(|edge| FileDependencyViolation::new(edge, is_negated))
        .map(Violation::from)
        .collect()
}

fn matches_all(identifier: &str, filters: &[Filter]) -> bool {
    filters.iter().all(|filter| filter.matches(identifier))
}

fn matches_any(identifier: &str, filters: &[Filter]) -> bool {
    filters.iter().any(|filter| filter.matches(identifier))
}

#[cfg(test)]
mod tests {
    use crate::{
        common::{Edge, ImportKind, PatternTarget, ProjectedEdge, RegexFactory},
        violation::ViolationKind,
    };

    use super::gather_file_dependency_violations;

    fn dependency(source: &str, target: &str) -> ProjectedEdge {
        ProjectedEdge::new(
            source,
            target,
            [Edge::new(source, target, false, [ImportKind::Use])],
        )
    }

    fn edges() -> Vec<ProjectedEdge> {
        vec![
            dependency("src/controller.rs", "src/service/order_service.rs"),
            dependency("src/controller.rs", "src/shared/logger.rs"),
            dependency("src/other.rs", "src/service/order_service.rs"),
        ]
    }

    fn subject_filters() -> Vec<crate::common::Filter> {
        vec![
            RegexFactory::default()
                .filename_matcher("controller.rs")
                .expect("fixture pattern should compile"),
        ]
    }

    fn service_filters() -> Vec<crate::common::Filter> {
        vec![
            RegexFactory::default()
                .folder_matcher("src/service")
                .expect("fixture pattern should compile"),
            RegexFactory::default()
                .filename_matcher("*_service.rs")
                .expect("fixture pattern should compile"),
        ]
    }

    #[test]
    fn positive_mood_reports_subject_dependencies_outside_the_allowlist() {
        let violations = gather_file_dependency_violations(
            &edges(),
            &subject_filters(),
            &service_filters(),
            false,
        );
        let data = violations
            .iter()
            .filter_map(crate::violation::Violation::as_file_dependency)
            .collect::<Vec<_>>();

        assert_eq!(data.len(), 1);
        assert_eq!(data[0].dependency.source_label, "src/controller.rs");
        assert_eq!(data[0].dependency.target_label, "src/shared/logger.rs");
        assert!(!data[0].is_negated);
        assert_eq!(violations[0].kind(), ViolationKind::FileDependency);
    }

    #[test]
    fn negated_mood_reports_only_subject_dependencies_matching_the_denylist() {
        let violations = gather_file_dependency_violations(
            &edges(),
            &subject_filters(),
            &service_filters(),
            true,
        );
        let data = violations
            .iter()
            .filter_map(crate::violation::Violation::as_file_dependency)
            .collect::<Vec<_>>();

        assert_eq!(data.len(), 1);
        assert_eq!(
            data[0].dependency.target_label,
            "src/service/order_service.rs"
        );
        assert!(data[0].is_negated);
    }

    #[test]
    fn object_filters_are_alternatives() {
        let factory = RegexFactory::default();
        let targets = [
            factory
                .path_matcher("src/service/**")
                .expect("fixture pattern should compile"),
            factory
                .filename_matcher("logger.rs")
                .expect("fixture pattern should compile"),
        ];
        let target_labels = |violations: Vec<crate::violation::Violation>| {
            violations
                .iter()
                .filter_map(crate::violation::Violation::as_file_dependency)
                .map(|violation| violation.dependency.target_label.clone())
                .collect::<Vec<_>>()
        };

        let forbidden =
            gather_file_dependency_violations(&edges(), &subject_filters(), &targets, true);
        let allowed =
            gather_file_dependency_violations(&edges(), &subject_filters(), &targets, false);

        assert_eq!(
            target_labels(forbidden),
            ["src/service/order_service.rs", "src/shared/logger.rs"]
        );
        assert!(allowed.is_empty());
        assert_eq!(targets[0].target(), PatternTarget::Path);
        assert_eq!(targets[1].target(), PatternTarget::Filename);
    }

    #[test]
    fn empty_subject_filters_select_all_sources_and_empty_objects_match_none() {
        let positive = gather_file_dependency_violations(&edges(), &[], &[], false);
        let negated = gather_file_dependency_violations(&edges(), &[], &[], true);

        assert_eq!(positive.len(), 3);
        assert!(negated.is_empty());
    }
}
