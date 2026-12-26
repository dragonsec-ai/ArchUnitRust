use crate::{
    common::{Edge, EmptyTarget, EmptyTestViolation, Filter},
    files::{
        CustomFileViolation, CycleViolation, ExternalModuleDependencyViolation,
        FileDependencyViolation, FilePatternViolation,
    },
    layers::{LayerDependencyRule, LayerDependencyViolation},
    metrics::{
        CustomMetricViolation, MetricPredicateViolation, MetricSubject, MetricThresholdViolation,
        MetricZoneViolation,
    },
    slices::{SliceDependencyRule, SliceDependencyViolation},
    testing::TestViolation,
    violation::Violation,
};

const EMPTY_TEST_OPT_OUT: &str = "If the selection is meant to be empty, or you have another clear reason, you can turn this check off with CheckOptions::new().with_allow_empty_tests(true).";

/// The sole mapping from structured violation data to human-readable prose.
#[derive(Debug, Clone, Copy, Default)]
pub struct ViolationFactory;

impl ViolationFactory {
    /// Formats one built-in violation without applying terminal color or numbering.
    #[must_use]
    pub fn from_violation(violation: &Violation) -> TestViolation {
        match violation {
            Violation::EmptyTest(violation) => format_empty_test(violation),
            Violation::Cycle(violation) => format_cycle(violation),
            Violation::FilePattern(violation) => format_file_pattern(violation),
            Violation::FileDependency(violation) => format_file_dependency(violation),
            Violation::ExternalModuleDependency(violation) => {
                format_external_module_dependency(violation)
            }
            Violation::CustomFile(violation) => format_custom_file(violation),
            Violation::LayerDependency(violation) => format_layer_dependency(violation),
            Violation::SliceDependency(violation) => format_slice_dependency(violation),
            Violation::MetricZone(violation) => format_metric_zone(violation),
            Violation::CustomMetric(violation) => format_custom_metric(violation),
            Violation::MetricThreshold(violation) => format_metric_threshold(violation),
            Violation::MetricPredicate(violation) => format_metric_predicate(violation),
        }
    }
}

fn format_empty_test(violation: &EmptyTestViolation) -> TestViolation {
    if let Some(target) = &violation.target {
        return format_empty_target(violation, target);
    }
    let (singular, plural) = if violation.subject.ends_with("types") {
        ("type", "types")
    } else {
        ("file", "files")
    };
    let message = if violation.selectors.is_empty() {
        format!("Empty test: this rule found no {plural} to check, so it checks nothing.")
    } else {
        let conjunction = if violation.alternative_selectors {
            " or "
        } else {
            " and "
        };
        let patterns = violation
            .selectors
            .iter()
            .map(selector_patterns)
            .collect::<Vec<_>>()
            .join(conjunction);
        format!(
            "Empty test: no {singular} matches {patterns} (the {plural} this rule checks), so it checks nothing."
        )
    };
    let details = [
        format!(
            "This check is deliberate: a rule that selects no {plural} always passes and protects nothing."
        ),
        format!("Usually the pattern has a typo, or the {plural} were moved or renamed."),
        EMPTY_TEST_OPT_OUT.to_owned(),
    ];

    TestViolation::new(message, details.join("\n"))
}

/// Formats a target of a rule that matched nothing, such as a misspelt dependency target.
fn format_empty_target(violation: &EmptyTestViolation, target: &EmptyTarget) -> TestViolation {
    let patterns = violation
        .selectors
        .iter()
        .map(selector_patterns)
        .collect::<Vec<_>>()
        .join(" or ");
    let message = match target {
        EmptyTarget::Files => format!(
            "Empty target: no file matches {patterns} (a dependency target of this rule), so the rule never sees a dependency on it."
        ),
        EmptyTarget::Layer(name) => format!(
            "Empty target: no file matches {patterns} (the files of layer '{name}'), so the rule never sees a dependency on this layer."
        ),
        EmptyTarget::Slice { name, existing } => {
            let existing = existing
                .iter()
                .map(|slice| format!("'{slice}'"))
                .collect::<Vec<_>>();
            let found = match existing.as_slice() {
                [] => "it finds no slices".to_owned(),
                [single] => format!("the only slice is {single}"),
                [init @ .., last] => format!("the slices are {} and {last}", init.join(", ")),
            };
            format!(
                "Empty slice: this rule names the slice '{name}', but no file belongs to it ({found}), so the rule never sees a dependency from or to it."
            )
        }
        EmptyTarget::ExternalCrate { .. } => format!(
            "Empty target: no external crate matches {patterns} (an external module target of this rule), so the rule never sees a dependency on it."
        ),
    };
    let mut details = Vec::new();
    if let EmptyTarget::ExternalCrate { workspace_crates } = target {
        for name in workspace_crates {
            details.push(format!(
                "'{name}' is a crate of this workspace, so a dependency on it is a dependency on its files: name them with depend_on_files() instead."
            ));
        }
    }
    details.push("This check is deliberate: a target that matches nothing never matches a dependency, so a rule that forbids it passes without checking anything, and a rule that allows it allows nothing.".to_owned());
    details.push(match target {
        EmptyTarget::ExternalCrate { .. } => "Usually the crate name has a typo, or the crate is no dependency in Cargo.toml. A pattern starts with the name the code uses for the crate, after renames.".to_owned(),
        _ => "Usually the pattern or name has a typo, or the files were moved or renamed.".to_owned(),
    });
    details.push(EMPTY_TEST_OPT_OUT.replace("If the selection is meant", "If the target is meant"));

    TestViolation::new(message, details.join("\n"))
}

/// Quotes a selector's pattern and its exclusions as written.
fn selector_patterns(selector: &Filter) -> String {
    let mut patterns = format!("'{}'", selector.pattern().source());
    for exclusion in selector.exclusions() {
        patterns.push_str(" except ");
        patterns.push_str(&selector_patterns(exclusion));
    }
    patterns
}

fn format_file_pattern(violation: &FilePatternViolation) -> TestViolation {
    let relationship = if violation.is_negated {
        "matches the forbidden"
    } else {
        "does not match the required"
    };
    let requirement = format!(
        "{} pattern \"{}\"",
        violation.check_filter.target(),
        violation.check_filter.pattern().source()
    );

    TestViolation::new(
        format!(
            "File '{}' {relationship} {requirement}.",
            violation.projected_node.label
        ),
        "",
    )
}

fn format_file_dependency(violation: &FileDependencyViolation) -> TestViolation {
    let edge = &violation.dependency;
    let relationship = if violation.is_negated {
        format!(
            "File '{}' depends on forbidden file '{}'.",
            edge.source_label, edge.target_label
        )
    } else {
        format!(
            "File '{}' depends on '{}', which is outside the allowed file target set.",
            edge.source_label, edge.target_label
        )
    };

    TestViolation::new(relationship, reference_lines(&edge.cumulated_edges))
}

fn format_external_module_dependency(
    violation: &ExternalModuleDependencyViolation,
) -> TestViolation {
    let edge = &violation.dependency;
    let relationship = if violation.is_negated {
        let modules = if violation.forbidden_modules.is_empty() {
            vec![format!("'{}'", edge.target_label)]
        } else {
            violation
                .forbidden_modules
                .iter()
                .map(|module| format!("'{module}'"))
                .collect()
        };
        let modules = match modules.as_slice() {
            [single] => format!("module {single}"),
            [init @ .., last] => format!("modules {} and {last}", init.join(", ")),
            [] => String::new(),
        };
        format!(
            "File '{}' depends on forbidden external {modules}.",
            edge.source_label
        )
    } else {
        format!(
            "File '{}' depends on external module '{}', which is outside the allowlist.",
            edge.source_label, edge.target_label
        )
    };

    TestViolation::new(relationship, reference_lines(&edge.cumulated_edges))
}

fn format_cycle(violation: &CycleViolation) -> TestViolation {
    let edges = violation
        .cycle
        .iter()
        .flat_map(|edge| edge.cumulated_edges.iter());

    TestViolation::new(
        format!("Cycle: {}.", violation.path.join(" -> ")),
        reference_lines(edges),
    )
}

fn format_custom_file(violation: &CustomFileViolation) -> TestViolation {
    let relationship = if violation.is_negated {
        "matched the forbidden custom predicate"
    } else {
        "failed the required custom predicate"
    };
    let file = &violation.file_info;
    let line_word = if file.non_blank_line_count == 1 {
        "line"
    } else {
        "lines"
    };

    TestViolation::new(
        format!(
            "File '{}' {relationship} '{}'.",
            file.path, violation.message
        ),
        format!(
            "Source facts: name '{}', extension '{}', directory '{}', {} non-blank {line_word}.",
            file.name, file.extension, file.directory, file.non_blank_line_count
        ),
    )
}

fn format_layer_dependency(violation: &LayerDependencyViolation) -> TestViolation {
    let relationship = match violation.rule {
        LayerDependencyRule::MayOnlyDependOnLayers => format!(
            "Layer '{}' depends on layer '{}', which is outside its allowed layer set.",
            violation.source_layer, violation.target_layer
        ),
        LayerDependencyRule::MayNotDependOnLayers => format!(
            "Layer '{}' depends on forbidden layer '{}'.",
            violation.source_layer, violation.target_layer
        ),
    };

    TestViolation::new(
        relationship,
        reference_lines(&violation.dependency.cumulated_edges),
    )
}

fn format_slice_dependency(violation: &SliceDependencyViolation) -> TestViolation {
    let relationship = match violation.rule {
        SliceDependencyRule::ContainDependency if violation.is_negated => format!(
            "Slice '{}' depends on forbidden slice '{}'.",
            violation.source_slice, violation.target_slice
        ),
        SliceDependencyRule::ContainDependency => format!(
            "Slice '{}' does not contain the required dependency on slice '{}'.",
            violation.source_slice, violation.target_slice
        ),
        SliceDependencyRule::AdhereToDiagram => format!(
            "Slice '{}' depends on slice '{}', which is not allowed by the architecture diagram.",
            violation.source_slice, violation.target_slice
        ),
    };

    TestViolation::new(
        relationship,
        reference_lines(&violation.dependency.cumulated_edges),
    )
}

fn format_metric_zone(violation: &MetricZoneViolation) -> TestViolation {
    TestViolation::new(
        format!(
            "File '{}' is in the zone of {} (abstractness {:.3}, instability {:.3}).",
            violation.distance_info.identifier(),
            violation.zone,
            violation.abstractness,
            violation.instability
        ),
        "",
    )
}

fn format_custom_metric(violation: &CustomMetricViolation) -> TestViolation {
    TestViolation::new(
        format!(
            "Type '{}' in {} failed custom metric '{}': {} (value {}).",
            violation.type_info.name(),
            violation.type_info.file_path(),
            violation.metric_name,
            violation.description,
            violation.value
        ),
        "",
    )
}

fn format_metric_threshold(violation: &MetricThresholdViolation) -> TestViolation {
    TestViolation::new(
        format!(
            "Metric '{}' for {} was {}; expected {} {}.",
            violation.metric_name,
            metric_subject(&violation.subject),
            violation.value,
            violation.comparison,
            violation.threshold
        ),
        "",
    )
}

fn format_metric_predicate(violation: &MetricPredicateViolation) -> TestViolation {
    TestViolation::new(
        format!(
            "Metric '{}' for {} with value {} did not satisfy the custom predicate.",
            violation.metric_name,
            metric_subject(&violation.subject),
            violation.value
        ),
        "",
    )
}

/// Names a measured subject; types also name the file that declares them.
fn metric_subject(subject: &MetricSubject) -> String {
    match subject {
        MetricSubject::Type(type_info) => {
            format!("'{}' in {}", type_info.name(), type_info.file_path())
        }
        MetricSubject::File(_) | MetricSubject::Distance(_) => {
            format!("'{}'", subject.identifier())
        }
    }
}

/// Lists one line per written reference: `path:line:column -> target   reference`.
///
/// Edges without source positions are listed once as `source -> target`.
fn reference_lines<'a>(edges: impl IntoIterator<Item = &'a Edge>) -> String {
    let mut lines = Vec::new();
    for edge in edges {
        if edge.locations.is_empty() {
            lines.push(format!("{} -> {}", edge.source, edge.target));
        }
        for location in &edge.locations {
            lines.push(format!(
                "{}:{}:{} -> {}   {}",
                edge.source, location.line, location.column, edge.target, location.written
            ));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::{
        common::{
            DependencyLocation, Edge, EmptyTarget, EmptyTestViolation, Graph, ImportKind,
            ProjectedEdge, RegexFactory, pattern, project_to_nodes,
        },
        files::{
            CustomFileViolation, CycleViolation, ExternalModuleDependencyViolation,
            FileDependencyViolation, FileInfo, FilePatternViolation,
        },
        layers::{LayerDependencyRule, LayerDependencyViolation},
        metrics::{
            ArchitecturalZone, MetricZoneViolation, ProjectMetricsInfo, build_distance_infos,
            extract_file_metrics,
        },
        slices::{SliceDependencyRule, SliceDependencyViolation},
        violation::Violation,
    };

    use super::ViolationFactory;
    use crate::testing::TestViolation;

    fn projected(source: &str, target: &str, external: bool) -> ProjectedEdge {
        ProjectedEdge::new(
            source,
            target,
            [Edge::new(
                source,
                target,
                external,
                [ImportKind::Use, ImportKind::PathReference],
            )],
        )
    }

    fn located(source: &str, target: &str, locations: &[(usize, usize, ImportKind, &str)]) -> Edge {
        let kinds = locations.iter().map(|location| location.2);
        let locations = locations.iter().map(|(line, column, kind, path)| {
            DependencyLocation::new(*line, *column, *kind, *path)
        });
        Edge::new(source, target, false, kinds).with_locations(locations)
    }

    #[test]
    fn formats_empty_scope_with_patterns_as_written_and_the_opt_out() {
        let factory = RegexFactory::default();
        let folder = factory
            .folder_matcher(pattern("src/uii/**").except("src/uii/legacy.rs"))
            .expect("fixture selector should compile");
        let name = factory
            .filename_matcher("*.rs")
            .expect("fixture selector should compile");
        let violation = Violation::from(EmptyTestViolation::new_with_mood(
            "files",
            [folder, name],
            true,
        ));

        let formatted = ViolationFactory::from_violation(&violation);

        assert_eq!(
            formatted.message,
            "Empty test: no file matches 'src/uii/**' except 'src/uii/legacy.rs' and '*.rs' (the files this rule checks), so it checks nothing."
        );
        assert_eq!(
            formatted.details,
            "This check is deliberate: a rule that selects no files always passes and protects nothing.\nUsually the pattern has a typo, or the files were moved or renamed.\nIf the selection is meant to be empty, or you have another clear reason, you can turn this check off with CheckOptions::new().with_allow_empty_tests(true)."
        );
    }

    #[test]
    fn joins_the_alternative_patterns_of_a_layer_with_or() {
        let factory = RegexFactory::default();
        let path = factory
            .path_matcher("src/apii/**")
            .expect("fixture selector should compile");
        let folder = factory
            .folder_matcher("src/rest")
            .expect("fixture selector should compile");
        let empty = EmptyTestViolation::new("layer 'api'", [path, folder]);
        let violation = Violation::from(empty.with_alternative_selectors());

        assert_eq!(
            ViolationFactory::from_violation(&violation).message,
            "Empty test: no file matches 'src/apii/**' or 'src/rest' (the files this rule checks), so it checks nothing."
        );
    }

    #[test]
    fn formats_empty_scope_without_selectors_and_for_types() {
        let unselected = Violation::from(EmptyTestViolation::new("slices", []));
        let selector = RegexFactory::default()
            .type_name_matcher("*Service")
            .expect("fixture selector should compile");
        let types = Violation::from(EmptyTestViolation::new("metric types", [selector]));

        let unselected = ViolationFactory::from_violation(&unselected);
        let types = ViolationFactory::from_violation(&types);

        assert_eq!(
            unselected.message,
            "Empty test: this rule found no files to check, so it checks nothing."
        );
        assert_eq!(
            types.message,
            "Empty test: no type matches '*Service' (the types this rule checks), so it checks nothing."
        );
        let type_details = "This check is deliberate: a rule that selects no types always passes and protects nothing.\nUsually the pattern has a typo, or the types were moved or renamed.\n";
        assert!(types.details.starts_with(type_details));
    }

    #[test]
    fn formats_each_kind_of_empty_target() {
        let factory = RegexFactory::default();
        let files = EmptyTestViolation::for_target(
            EmptyTarget::Files,
            [factory
                .path_matcher("src/dbb/**")
                .expect("fixture selector should compile")],
            true,
        );
        let layer = EmptyTestViolation::for_target(
            EmptyTarget::Layer("db".to_owned()),
            [factory
                .path_matcher("src/databse/**")
                .expect("fixture selector should compile")],
            true,
        );
        let slice = EmptyTestViolation::for_target(
            EmptyTarget::Slice {
                name: "aplication".to_owned(),
                existing: vec!["api".to_owned(), "application".to_owned()],
            },
            [],
            true,
        );

        let [files, layer, slice] = [files, layer, slice]
            .map(|violation| ViolationFactory::from_violation(&Violation::from(violation)));

        assert_eq!(
            files.message,
            "Empty target: no file matches 'src/dbb/**' (a dependency target of this rule), so the rule never sees a dependency on it."
        );
        assert_eq!(
            layer.message,
            "Empty target: no file matches 'src/databse/**' (the files of layer 'db'), so the rule never sees a dependency on this layer."
        );
        assert_eq!(
            slice.message,
            "Empty slice: this rule names the slice 'aplication', but no file belongs to it (the slices are 'api' and 'application'), so the rule never sees a dependency from or to it."
        );
        assert_eq!(
            files.details,
            "This check is deliberate: a target that matches nothing never matches a dependency, so a rule that forbids it passes without checking anything, and a rule that allows it allows nothing.\nUsually the pattern or name has a typo, or the files were moved or renamed.\nIf the target is meant to be empty, or you have another clear reason, you can turn this check off with CheckOptions::new().with_allow_empty_tests(true)."
        );
    }

    #[test]
    fn formats_an_external_crate_that_matches_nothing_with_a_workspace_crate_hint() {
        let module = |pattern: &str| {
            RegexFactory::default()
                .module_path_matcher(pattern)
                .expect("fixture selector should compile")
        };
        let typo = EmptyTestViolation::for_target(
            EmptyTarget::ExternalCrate {
                workspace_crates: Vec::new(),
            },
            [module("reqwset")],
            true,
        );
        let workspace = EmptyTestViolation::for_target(
            EmptyTarget::ExternalCrate {
                workspace_crates: vec!["kernel".to_owned()],
            },
            [module("kernel::telemetry")],
            true,
        );

        let [typo, workspace] = [typo, workspace]
            .map(|violation| ViolationFactory::from_violation(&Violation::from(violation)));

        assert_eq!(
            typo.message,
            "Empty target: no external crate matches 'reqwset' (an external module target of this rule), so the rule never sees a dependency on it."
        );
        assert_eq!(
            typo.details,
            "This check is deliberate: a target that matches nothing never matches a dependency, so a rule that forbids it passes without checking anything, and a rule that allows it allows nothing.\nUsually the crate name has a typo, or the crate is no dependency in Cargo.toml. A pattern starts with the name the code uses for the crate, after renames.\nIf the target is meant to be empty, or you have another clear reason, you can turn this check off with CheckOptions::new().with_allow_empty_tests(true)."
        );
        assert!(workspace.details.starts_with(
            "'kernel' is a crate of this workspace, so a dependency on it is a dependency on its files: name them with depend_on_files() instead.\nThis check is deliberate"
        ));
    }

    #[test]
    fn formats_both_file_pattern_moods_from_typed_filter_data() {
        let filter = RegexFactory::default()
            .filename_matcher("*_service.rs")
            .expect("fixture selector should compile");
        let node = project_to_nodes(&Graph::from_edges([Edge::self_edge("src/api.rs")]))
            .into_iter()
            .next()
            .expect("fixture graph should project one node");
        let positive = Violation::from(FilePatternViolation::new(
            filter.clone(),
            node.clone(),
            false,
        ));
        let negated = Violation::from(FilePatternViolation::new(filter, node, true));

        assert_eq!(
            ViolationFactory::from_violation(&positive),
            TestViolation::new(
                "File 'src/api.rs' does not match the required filename pattern \"*_service.rs\".",
                "",
            )
        );
        assert_eq!(
            ViolationFactory::from_violation(&negated).message,
            "File 'src/api.rs' matches the forbidden filename pattern \"*_service.rs\"."
        );
    }

    #[test]
    fn formats_internal_and_external_dependencies_with_one_line_per_reference() {
        let internal_edge = located(
            "src/api.rs",
            "src/db.rs",
            &[
                (3, 5, ImportKind::Use, "use crate::db::query"),
                (9, 13, ImportKind::PathReference, "crate::db::Pool"),
            ],
        );
        let internal = Violation::from(FileDependencyViolation::new(
            ProjectedEdge::new("src/api.rs", "src/db.rs", [internal_edge]),
            true,
        ));
        let external = Violation::from(ExternalModuleDependencyViolation::new(
            projected("src/api.rs", "tokio", true),
            false,
        ));

        assert_eq!(
            ViolationFactory::from_violation(&internal),
            TestViolation::new(
                "File 'src/api.rs' depends on forbidden file 'src/db.rs'.",
                "src/api.rs:3:5 -> src/db.rs   use crate::db::query\nsrc/api.rs:9:13 -> src/db.rs   crate::db::Pool",
            )
        );
        assert_eq!(
            ViolationFactory::from_violation(&external),
            TestViolation::new(
                "File 'src/api.rs' depends on external module 'tokio', which is outside the allowlist.",
                "src/api.rs -> tokio",
            )
        );
    }

    #[test]
    fn prints_each_reference_as_it_is_written_in_source() {
        let edge = located(
            "src/lib.rs",
            "src/db.rs",
            &[
                (1, 1, ImportKind::Mod, "pub(crate) mod db"),
                (2, 1, ImportKind::PubUse, "pub(crate) use crate::db::*"),
                (3, 1, ImportKind::ExternCrate, "extern crate self as shop"),
                (4, 5, ImportKind::MacroReference, "$crate::db::query"),
            ],
        );
        let violation = Violation::from(FileDependencyViolation::new(
            ProjectedEdge::new("src/lib.rs", "src/db.rs", [edge]),
            false,
        ));

        assert_eq!(
            ViolationFactory::from_violation(&violation).details,
            "src/lib.rs:1:1 -> src/db.rs   pub(crate) mod db\nsrc/lib.rs:2:1 -> src/db.rs   pub(crate) use crate::db::*\nsrc/lib.rs:3:1 -> src/db.rs   extern crate self as shop\nsrc/lib.rs:4:5 -> src/db.rs   $crate::db::query"
        );
    }

    #[test]
    fn formats_cycle_path_and_every_reference_of_every_edge() {
        let first = ProjectedEdge::new(
            "src/api.rs",
            "src/domain.rs",
            [located(
                "src/api.rs",
                "src/domain.rs",
                &[(1, 1, ImportKind::Use, "use crate::domain::Order")],
            )],
        );
        let second = projected("src/domain.rs", "src/api.rs", false);
        let violation = Violation::from(CycleViolation::new([first, second]));

        let formatted = ViolationFactory::from_violation(&violation);

        assert_eq!(
            formatted.message,
            "Cycle: src/api.rs -> src/domain.rs -> src/api.rs."
        );
        assert_eq!(
            formatted.details,
            "src/api.rs:1:1 -> src/domain.rs   use crate::domain::Order\nsrc/domain.rs -> src/api.rs"
        );
    }

    #[test]
    fn formats_custom_requirement_mood_and_portable_source_facts() {
        let info = FileInfo::new("src/api.rs", "pub fn api() {}\n\n");
        let violation = Violation::from(CustomFileViolation::new(
            info,
            "contain no public functions",
            true,
        ));

        let formatted = ViolationFactory::from_violation(&violation);

        assert_eq!(
            formatted.message,
            "File 'src/api.rs' matched the forbidden custom predicate 'contain no public functions'."
        );
        assert_eq!(
            formatted.details,
            "Source facts: name 'api', extension '.rs', directory 'src', 1 non-blank line."
        );
    }

    #[test]
    fn formats_layer_policy_and_concrete_file_evidence() {
        let dependency = projected("src/api.rs", "src/db.rs", false);
        let allowed = Violation::from(LayerDependencyViolation::new(
            dependency.clone(),
            "api",
            "database",
            LayerDependencyRule::MayOnlyDependOnLayers,
        ));
        let forbidden = Violation::from(LayerDependencyViolation::new(
            dependency,
            "api",
            "database",
            LayerDependencyRule::MayNotDependOnLayers,
        ));

        assert_eq!(
            ViolationFactory::from_violation(&allowed),
            TestViolation::new(
                "Layer 'api' depends on layer 'database', which is outside its allowed layer set.",
                "src/api.rs -> src/db.rs",
            )
        );
        assert_eq!(
            ViolationFactory::from_violation(&forbidden).message,
            "Layer 'api' depends on forbidden layer 'database'."
        );
    }

    #[test]
    fn formats_forbidden_slice_dependency_with_concrete_rust_evidence() {
        let dependency = projected("src/api.rs", "src/db.rs", false);
        let violation = Violation::from(SliceDependencyViolation::new(
            dependency,
            "api",
            "database",
            SliceDependencyRule::ContainDependency,
            true,
        ));

        assert_eq!(
            ViolationFactory::from_violation(&violation),
            TestViolation::new(
                "Slice 'api' depends on forbidden slice 'database'.",
                "src/api.rs -> src/db.rs",
            )
        );
    }

    #[test]
    fn formats_metric_zone_with_file_and_coordinates() {
        let metrics = ProjectMetricsInfo::from_files(
            PathBuf::from("fixture"),
            vec![
                extract_file_metrics("src/stable.rs", "struct Stable;")
                    .expect("fixture should parse"),
            ],
        );
        let info = build_distance_infos(
            &metrics,
            &Graph::from_edges([Edge::self_edge("src/stable.rs")]),
        )
        .into_iter()
        .next()
        .expect("fixture should produce one component");
        let violation = Violation::from(MetricZoneViolation::new(info, ArchitecturalZone::Pain));

        let formatted = ViolationFactory::from_violation(&violation);

        assert_eq!(
            formatted.message,
            "File 'src/stable.rs' is in the zone of pain (abstractness 0.000, instability 0.000)."
        );
        assert!(formatted.details.is_empty());
    }

    #[test]
    fn formats_custom_metric_with_type_definition_and_value() {
        let type_info = extract_file_metrics("src/service.rs", "struct Service { port: usize }")
            .expect("fixture should parse")
            .types()
            .first()
            .expect("fixture should have one type")
            .clone();
        let violation = Violation::from(crate::metrics::CustomMetricViolation::new(
            type_info,
            "field_count",
            "must have no more than zero fields",
            1.0,
        ));

        let formatted = ViolationFactory::from_violation(&violation);

        assert_eq!(
            formatted.message,
            "Type 'Service' in src/service.rs failed custom metric 'field_count': must have no more than zero fields (value 1)."
        );
    }

    #[test]
    fn formats_metric_threshold_with_exact_comparison_evidence() {
        let type_info = extract_file_metrics("src/service.rs", "struct Service;")
            .expect("fixture should parse")
            .types()
            .first()
            .expect("fixture should contain one type")
            .clone();
        let violation = Violation::from(crate::metrics::MetricThresholdViolation::new(
            crate::metrics::MetricSubject::Type(type_info),
            "method_count",
            4.0,
            4.0,
            crate::metrics::MetricComparison::Below,
        ));

        let formatted = ViolationFactory::from_violation(&violation);

        assert_eq!(
            formatted.message,
            "Metric 'method_count' for 'Service' in src/service.rs was 4; expected below 4."
        );
    }

    #[test]
    fn formats_metric_predicate_without_inventing_callback_prose() {
        let type_info = extract_file_metrics("src/service.rs", "struct Service;")
            .expect("fixture should parse")
            .types()
            .first()
            .expect("fixture should contain one type")
            .clone();
        let violation = Violation::from(crate::metrics::MetricPredicateViolation::new(
            crate::metrics::MetricSubject::Type(type_info),
            "method_count",
            4.0,
        ));

        let formatted = ViolationFactory::from_violation(&violation);

        assert_eq!(
            formatted.message,
            "Metric 'method_count' for 'Service' in src/service.rs with value 4 did not satisfy the custom predicate."
        );
    }
}
