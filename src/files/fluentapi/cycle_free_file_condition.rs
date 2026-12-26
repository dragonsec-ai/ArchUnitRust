use std::collections::BTreeSet;

use crate::checkable::{execute_logged_check, finish_dependency_check};
use crate::common::fluentapi::{RuleRationale, list_phrase, subject_phrase};
use crate::{
    checkable::{CheckResult, Checkable},
    common::{
        ArchUnitError, CheckOptions, Edge, Filter, Graph, ImportKind, PatternError, ProjectLocator,
        ProjectedEdge, RuleDescription, UserError, extract_graph_with_options, locate_project_from,
        per_internal_edge, project_edges, project_shortest_cycles,
    },
    files::{MatchPatternFileConditionBuilder, gather_cycle_violations},
};

use super::file_rule_support::{empty_selection_violation, selected_nodes};

/// Executable positive rule requiring the selected file graph to be acyclic.
///
/// Its violations are the shortest cycle through each selected file that is part of a cycle, as
/// returned by [`crate::project_shortest_cycles`], rather than every elementary cycle.
///
/// By default, `mod` declarations and `pub use` re-exports do not count: a parent that declares
/// `mod child;` and re-exports the child's API while the child uses the parent's types is how
/// Rust modules are built, not a dependency cycle. [`Self::including_dependency_kinds`] counts
/// them again.
#[derive(Debug, Clone)]
#[must_use = "an architecture rule has no effect until it is checked"]
pub struct CycleFreeFileCondition {
    condition: MatchPatternFileConditionBuilder,
    excluded_dependency_kinds: Vec<ImportKind>,
    rationale: RuleRationale,
}

impl CycleFreeFileCondition {
    pub(super) fn new(condition: MatchPatternFileConditionBuilder) -> Self {
        Self {
            condition,
            excluded_dependency_kinds: DEFAULT_EXCLUDED_DEPENDENCY_KINDS.to_vec(),
            rationale: RuleRationale::new(),
        }
    }

    /// Records why this rule exists. The reason is printed with every failure of this rule.
    ///
    /// The reason is trimmed; a blank reason makes the check fail with a user error.
    pub fn because(mut self, reason: impl Into<String>) -> Self {
        self.rationale = RuleRationale::because(reason);
        self
    }

    /// Excludes Rust dependency syntax kinds from this cycle rule, in addition to `mod`
    /// declarations and `pub use` re-exports, which are excluded by default.
    ///
    /// When one source-target pair has both excluded and retained kinds, the dependency remains in
    /// the cycle graph with only its retained evidence.
    pub fn excluding_dependency_kinds(
        mut self,
        kinds: impl IntoIterator<Item = ImportKind>,
    ) -> Self {
        self.excluded_dependency_kinds.extend(kinds);
        self.excluded_dependency_kinds.sort_unstable();
        self.excluded_dependency_kinds.dedup();
        self
    }

    /// Counts dependency syntax kinds that this cycle rule would ignore, such as the `mod`
    /// declarations and `pub use` re-exports it ignores by default.
    ///
    /// `including_dependency_kinds([ImportKind::Mod, ImportKind::PubUse])` reports a parent
    /// module that declares or re-exports a child that uses the parent, as releases before 1.0
    /// did.
    pub fn including_dependency_kinds(
        mut self,
        kinds: impl IntoIterator<Item = ImportKind>,
    ) -> Self {
        let included = kinds.into_iter().collect::<Vec<_>>();
        self.excluded_dependency_kinds
            .retain(|kind| !included.contains(kind));
        self
    }

    /// Returns where Cargo project discovery begins.
    #[must_use]
    pub const fn project_locator(&self) -> &ProjectLocator {
        self.condition.project_locator()
    }

    /// Returns the selected file-scope filters in chain order.
    #[must_use]
    pub fn filters(&self) -> &[Filter] {
        self.condition.filters()
    }

    /// Returns the first invalid selector retained by the fluent scope.
    #[must_use]
    pub const fn selector_error(&self) -> Option<&PatternError> {
        self.condition.selector_error()
    }

    /// Returns excluded syntax kinds in stable declaration order.
    #[must_use]
    pub fn excluded_dependency_kinds(&self) -> &[ImportKind] {
        &self.excluded_dependency_kinds
    }
}

impl Checkable for CycleFreeFileCondition {
    fn check_with(&self, options: &CheckOptions) -> CheckResult {
        execute_logged_check("files.no-cycles", options, |logger| {
            self.rationale.validate()?;
            if let Some(error) = self.selector_error() {
                return Err(ArchUnitError::from(UserError::with_source(
                    "the file scope contains an invalid selector",
                    error.clone(),
                )));
            }

            logger.log_progress("extracting project graph")?;
            let project = locate_project_from(self.project_locator())?;
            let extraction = extract_graph_with_options(&project, options)?;
            let selected = selected_nodes(extraction.graph(), self.filters());
            logger.log_progress(format!("selected files={}", selected.len()))?;
            logger.log_subjects("selected file", selected.iter().map(|node| &node.label))?;
            if let Some(violation) = empty_selection_violation(
                &selected,
                self.filters(),
                self.condition.is_negated(),
                options,
            ) {
                return Ok(vec![violation]);
            }

            let labels = selected
                .into_iter()
                .map(|node| node.label)
                .collect::<BTreeSet<_>>();
            let cycles = cycles_within(
                extraction.graph(),
                &labels,
                self.excluded_dependency_kinds(),
            );
            logger.log_progress(format!("cycles={}", cycles.len()))?;
            finish_dependency_check(&extraction, gather_cycle_violations(cycles), |source| {
                labels.contains(source)
            })
        })
    }

    fn rule_description(&self) -> Option<RuleDescription> {
        let subject = subject_phrase("files", self.filters());
        let mut sentence = format!("{subject} should have no cycles");
        if !self.excluded_dependency_kinds.is_empty() {
            let kinds = self
                .excluded_dependency_kinds
                .iter()
                .map(|kind| syntax_phrase(*kind).to_owned())
                .collect::<Vec<_>>();
            sentence.push_str(", ignoring ");
            sentence.push_str(&list_phrase(&kinds, "and"));
        }
        let description = RuleDescription::new(sentence)
            .with_filters(self.filters())
            .with_reason(self.rationale.reason());
        Some(description)
    }
}

/// The dependency kinds that a cycle rule ignores unless it is told to count them, in the order
/// of [`ImportKind`].
const DEFAULT_EXCLUDED_DEPENDENCY_KINDS: [ImportKind; 2] = [ImportKind::PubUse, ImportKind::Mod];

/// Names the syntax that produces a dependency kind, such as "`pub use` re-exports".
const fn syntax_phrase(kind: ImportKind) -> &'static str {
    match kind {
        ImportKind::Use => "`use` imports",
        ImportKind::PubUse => "`pub use` re-exports",
        ImportKind::ExternCrate => "`extern crate` declarations",
        ImportKind::Mod => "`mod` declarations",
        ImportKind::PathReference => "qualified paths",
        ImportKind::MacroReference => "macro paths",
    }
}

fn cycles_within(
    graph: &Graph,
    selected: &BTreeSet<String>,
    excluded_dependency_kinds: &[ImportKind],
) -> crate::common::ProjectedCycles {
    let edges = project_edges(graph, per_internal_edge())
        .into_iter()
        .filter(|edge| {
            selected.contains(&edge.source_label) && selected.contains(&edge.target_label)
        })
        .filter_map(|edge| without_dependency_kinds(edge, excluded_dependency_kinds))
        .collect::<Vec<_>>();
    project_shortest_cycles(&edges)
}

fn without_dependency_kinds(
    edge: ProjectedEdge,
    excluded_dependency_kinds: &[ImportKind],
) -> Option<ProjectedEdge> {
    let evidence = edge.cumulated_edges.into_iter().filter_map(|raw| {
        let retained = raw
            .import_kinds
            .iter()
            .filter(|kind| !excluded_dependency_kinds.contains(kind))
            .collect::<Vec<_>>();
        (!retained.is_empty()).then(|| {
            let locations = raw
                .locations
                .into_iter()
                .filter(|location| !excluded_dependency_kinds.contains(&location.kind));
            Edge::new(raw.source, raw.target, raw.external, retained).with_locations(locations)
        })
    });
    let filtered = ProjectedEdge::new(edge.source_label, edge.target_label, evidence);
    (!filtered.cumulated_edges.is_empty()).then_some(filtered)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use crate::checkable::Checkable;
    use crate::common::{DependencyLocation, Edge, Graph, ImportKind};
    use crate::files::project_files_in;

    use super::cycles_within;

    fn cyclic_graph() -> Graph {
        Graph::from_edges([
            Edge::self_edge("src/api.rs"),
            Edge::self_edge("src/domain.rs"),
            Edge::self_edge("src/isolated.rs"),
            Edge::new("src/api.rs", "src/domain.rs", false, [ImportKind::Use]),
            Edge::new("src/domain.rs", "src/api.rs", false, [ImportKind::Use]),
        ])
    }

    #[test]
    fn detects_only_cycles_wholly_inside_the_selected_scope() {
        let graph = cyclic_graph();
        let all = BTreeSet::from([
            "src/api.rs".to_owned(),
            "src/domain.rs".to_owned(),
            "src/isolated.rs".to_owned(),
        ]);
        let isolated = BTreeSet::from(["src/isolated.rs".to_owned()]);

        assert_eq!(cycles_within(&graph, &all, &[]).len(), 1);
        assert!(cycles_within(&graph, &isolated, &[]).is_empty());
    }

    #[test]
    fn exclusions_remove_only_the_selected_syntax_evidence() {
        let graph = Graph::from_edges([
            Edge::new(
                "src/parent.rs",
                "src/child.rs",
                false,
                [ImportKind::Mod, ImportKind::PubUse],
            ),
            Edge::new("src/child.rs", "src/parent.rs", false, [ImportKind::Use]),
        ]);
        let selected = BTreeSet::from(["src/child.rs".to_owned(), "src/parent.rs".to_owned()]);

        assert_eq!(cycles_within(&graph, &selected, &[]).len(), 1);
        assert!(
            cycles_within(&graph, &selected, &[ImportKind::Mod, ImportKind::PubUse]).is_empty()
        );

        let graph_with_executable_evidence = Graph::from_edges([
            Edge::new(
                "src/parent.rs",
                "src/child.rs",
                false,
                [ImportKind::Mod, ImportKind::Use],
            ),
            Edge::new("src/child.rs", "src/parent.rs", false, [ImportKind::Use]),
        ]);
        let cycles = cycles_within(
            &graph_with_executable_evidence,
            &selected,
            &[ImportKind::Mod],
        );
        assert_eq!(cycles.len(), 1);
        assert!(cycles[0].iter().all(|edge| {
            edge.cumulated_edges.iter().all(|raw| {
                raw.import_kinds.contains(ImportKind::Use)
                    && !raw.import_kinds.contains(ImportKind::Mod)
            })
        }));
    }

    #[test]
    fn exclusions_also_remove_the_locations_of_excluded_syntax() {
        let declaration = DependencyLocation::new(1, 1, ImportKind::Mod, "mod child");
        let import = DependencyLocation::new(2, 1, ImportKind::Use, "use crate::child::Value");
        let graph = Graph::from_edges([
            Edge::new(
                "src/parent.rs",
                "src/child.rs",
                false,
                [ImportKind::Mod, ImportKind::Use],
            )
            .with_locations([declaration, import.clone()]),
            Edge::new("src/child.rs", "src/parent.rs", false, [ImportKind::Use]),
        ]);
        let selected = BTreeSet::from(["src/child.rs".to_owned(), "src/parent.rs".to_owned()]);

        let cycles = cycles_within(&graph, &selected, &[ImportKind::Mod]);

        let parent_edge = cycles[0]
            .iter()
            .flat_map(|edge| &edge.cumulated_edges)
            .find(|raw| raw.source == "src/parent.rs")
            .expect("the parent edge remains in the cycle");
        assert_eq!(parent_edge.locations, [import]);
    }

    #[test]
    fn dependency_kind_exclusions_are_consuming_sorted_and_branchable() {
        let base = project_files_in("fixture").should().have_no_cycles();
        let without_macros = base.clone().excluding_dependency_kinds([
            ImportKind::MacroReference,
            ImportKind::Mod,
            ImportKind::Mod,
        ]);
        let with_modules = base
            .clone()
            .including_dependency_kinds([ImportKind::Mod, ImportKind::Use]);
        let everything = with_modules
            .clone()
            .including_dependency_kinds([ImportKind::PubUse]);

        assert_eq!(
            base.excluded_dependency_kinds(),
            &[ImportKind::PubUse, ImportKind::Mod]
        );
        assert_eq!(
            without_macros.excluded_dependency_kinds(),
            &[
                ImportKind::PubUse,
                ImportKind::Mod,
                ImportKind::MacroReference
            ]
        );
        assert_eq!(
            with_modules.excluded_dependency_kinds(),
            &[ImportKind::PubUse]
        );
        assert!(everything.excluded_dependency_kinds().is_empty());
        assert_eq!(
            everything
                .rule_description()
                .map(|description| description.sentence().to_owned())
                .as_deref(),
            Some("files should have no cycles")
        );
    }

    #[test]
    fn the_rule_names_ignored_dependency_kinds_by_their_syntax() {
        let rule = project_files_in("fixture")
            .should()
            .have_no_cycles()
            .excluding_dependency_kinds([
                ImportKind::MacroReference,
                ImportKind::Mod,
                ImportKind::PubUse,
            ]);

        let sentence = rule
            .rule_description()
            .map(|description| description.sentence().to_owned());

        let expected = "files should have no cycles, ignoring `pub use` re-exports, `mod` declarations and macro paths";
        assert_eq!(sentence.as_deref(), Some(expected));
    }
}
