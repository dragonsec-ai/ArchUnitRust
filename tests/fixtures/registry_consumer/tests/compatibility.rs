use std::path::{Path, PathBuf};

use archunit::{
    ArchUnitError, CheckOptions, CheckResult, Checkable, ColorChoice, FileInfo, Pattern,
    ResultFactory, TestResultOptions, TypeInfo, UserError, ViolationKind, assert_passes,
    dependency_graph_in, files_in, layers_in, metrics_in, project_files_in, project_graph_in,
    project_layers_in, project_slices_in,
};
use serde_json::Value;

fn project_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/compatibility_project")
}

struct ConsumerRule;

impl Checkable for ConsumerRule {
    fn check_with(&self, options: &CheckOptions) -> CheckResult {
        if options.allows_empty_tests() {
            return Err(UserError::new("consumer rule requires a strict subject").into());
        }
        Ok(Vec::new())
    }
}

#[test]
fn native_assertion_accepts_a_downstream_object_safe_rule() {
    let rule: &dyn Checkable = &ConsumerRule;
    assert_passes!(rule);
    assert_passes!(rule, CheckOptions::new());

    let error = rule
        .check_with(&CheckOptions::new().with_allow_empty_tests(true))
        .expect_err("the downstream rule receives its options");
    assert!(matches!(error, ArchUnitError::User(_)));
    let test_result = ResultFactory::from_error_with_options(
        &error,
        &TestResultOptions::new().with_color(ColorChoice::Never),
    );
    assert!(!test_result.passed);
    assert!(
        test_result
            .message
            .contains("consumer rule requires a strict subject")
    );
}

#[test]
fn paths_patterns_and_empty_selections_follow_the_native_contract() {
    let source = Pattern::glob(r"src\api\*.rs").expect("valid portable glob");
    assert!(source.matches("src/api/mod.rs"));
    assert!(!source.matches("src/api/child/mod.rs"));
    assert!(!source.matches("src/API/mod.rs"));

    let rule = project_files_in(project_root())
        .in_path("src/does-not-exist/**")
        .should()
        .have_no_cycles();
    let errors = rule.check().expect("an empty scope produces a violation");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].kind().as_str(), "empty-test");
    assert!(errors[0].as_empty_test().is_some());
    assert_passes!(rule, CheckOptions::new().with_allow_empty_tests(true));

    let invalid = project_files_in(project_root())
        .in_path("[")
        .should()
        .have_no_cycles();
    assert!(matches!(invalid.check(), Err(ArchUnitError::User(_))));
}

#[test]
fn documented_file_and_layer_aliases_preserve_typed_evidence() {
    for files in [project_files_in(project_root()), files_in(project_root())] {
        let failures = files
            .in_path("src/api/**")
            .should_not()
            .depend_on_files()
            .in_path("src/persistence/**")
            .check()
            .expect("a dependency reaches the forbidden target");
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].kind(), ViolationKind::FileDependency);
        let finding = failures[0]
            .as_file_dependency()
            .expect("typed file evidence");
        assert_eq!(finding.dependency.source_label, "src/api/mod.rs");
        assert_eq!(finding.dependency.target_label, "src/persistence/mod.rs");
    }

    for layers in [project_layers_in(project_root()), layers_in(project_root())] {
        let failures = layers
            .layer("api")
            .defined_by("src/api/**")
            .layer("persistence")
            .defined_by("src/persistence/**")
            .where_layer("api")
            .may_not_depend_on_layers(&["persistence"])
            .check()
            .expect("the named boundary is checked");
        assert_eq!(failures.len(), 1);
        assert!(failures[0].as_layer_dependency().is_some());
    }
}

#[test]
fn file_and_metric_callbacks_and_slice_rules_are_accessible_to_consumers() {
    let file_rule = project_files_in(project_root())
        .in_file("src/api/mod.rs")
        .should()
        .adhere_to(
            |file: &FileInfo| file.non_blank_line_count > 0,
            "have content",
        );
    assert_passes!(file_rule);

    let metric_rule = metrics_in(project_root())
        .in_path("src/api/**")
        .custom_metric("methods", "method count", |item: &TypeInfo| {
            item.methods().len() as f64
        })
        .should_satisfy(|value, _item| value == 1.0);
    assert_passes!(metric_rule);

    let slice_rule = project_slices_in(project_root())
        .defined_by("src/(**)/")
        .should_not()
        .contain_dependency("api", "persistence");
    let failures = slice_rule
        .check()
        .expect("the forbidden slice edge is checked");
    assert_eq!(failures.len(), 1);
    assert!(failures[0].as_slice_dependency().is_some());
}

#[test]
fn json_and_csv_graphs_agree_on_documented_fields() {
    let report = project_graph_in(project_root());
    let json = report.to_json().expect("JSON graph");
    assert_eq!(
        json,
        dependency_graph_in(project_root())
            .to_json()
            .expect("JSON through alias")
    );
    let graph: Value = serde_json::from_str(&json).expect("valid graph JSON");
    assert!(graph["title"].is_string());
    let nodes = graph["nodes"].as_array().expect("nodes array");
    let node_id = |label: &str| {
        nodes
            .iter()
            .find(|node| node["label"] == label)
            .and_then(|node| node["id"].as_str())
            .expect("ID for the normalized path")
    };
    let source = "src/api/mod.rs";
    let target = "src/persistence/mod.rs";
    assert_ne!(node_id(source), node_id(target));
    let edges = graph["edges"].as_array().expect("edges array");
    let edge = edges
        .iter()
        .find(|edge| edge["source"] == source && edge["target"] == target)
        .expect("edge between the two files");
    assert_eq!(edge["count"], 1);
    assert_eq!(edge["external"], false);
    assert_eq!(edge["import_kinds"], serde_json::json!(["path_reference"]));
    assert_eq!(graph["summary"]["edge_count"], edges.len());

    let csv = report.to_csv().expect("CSV graph");
    assert_eq!(
        csv.lines().next(),
        Some("source,target,count,external,import_kinds")
    );
    let expected_row = format!("{source},{target},1,false,path_reference");
    assert!(csv.lines().any(|row| row == expected_row));
}
