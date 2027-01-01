use std::collections::BTreeSet;

use crate::checkable::{execute_logged_check, finish_dependency_check};
use crate::common::fluentapi::{RuleRationale, list_phrase, subject_phrase};
use crate::{
    checkable::{CheckResult, Checkable},
    common::{
        ArchUnitError, CheckOptions, DependencyLocation, Edge, Filter, Graph, ImportKind,
        PatternError, ProjectLocator, ProjectedEdge, RuleDescription, UserError,
        extract_graph_with_options, extraction::ModuleFacades, locate_project_from,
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
/// Every dependency counts, including `mod` declarations and `pub use` re-exports, so a parent
/// that declares and re-exports a child which uses the parent's types forms a cycle with it.
/// [`Self::ignoring_module_facades`] leaves out such declarations and re-exports of a module's own
/// submodules, and [`Self::excluding_dependency_kinds`] leaves out whole syntax kinds.
#[derive(Debug, Clone)]
#[must_use = "an architecture rule has no effect until it is checked"]
pub struct CycleFreeFileCondition {
    condition: MatchPatternFileConditionBuilder,
    excluded_dependency_kinds: Vec<ImportKind>,
    ignore_module_facades: bool,
    rationale: RuleRationale,
}

impl CycleFreeFileCondition {
    pub(super) const fn new(condition: MatchPatternFileConditionBuilder) -> Self {
        Self {
            condition,
            excluded_dependency_kinds: Vec::new(),
            ignore_module_facades: false,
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

    /// Excludes Rust dependency syntax kinds from this cycle rule.
    ///
    /// When one source-target pair has both excluded and retained kinds, the dependency remains in
    /// the cycle graph with only its retained evidence. This is useful for separating structural
    /// `mod` and `pub use` ownership from executable `use` and path dependencies. To leave out
    /// only the declarations and re-exports of a module's own submodules, use
    /// [`Self::ignoring_module_facades`].
    pub fn excluding_dependency_kinds(
        mut self,
        kinds: impl IntoIterator<Item = ImportKind>,
    ) -> Self {
        self.excluded_dependency_kinds.extend(kinds);
        self.excluded_dependency_kinds.sort_unstable();
        self.excluded_dependency_kinds.dedup();
        self
    }

    /// Ignores the facades of modules: every `mod` declaration, and every `pub use` re-export of
    /// a name from a module below the re-exporting one, such as `pub use order::Order;` after
    /// `mod order;` or `pub use crate::infra::db::Database;` in the crate root.
    ///
    /// A parent that declares and re-exports a child which uses the parent's types then forms no
    /// cycle with it. A re-export from a sibling, a parent or another crate still counts:
    /// `pub use crate::engine::Engine;` in `config.rs` still forms a cycle with an `engine.rs`
    /// that uses `crate::config::Config`. So does every other dependency between the same files,
    /// such as a `use` import. Re-exports with a restricted visibility, such as
    /// `pub(crate) use order::Order;`, are `pub use` re-exports too.
    pub const fn ignoring_module_facades(mut self) -> Self {
        self.ignore_module_facades = true;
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

    /// Returns whether this rule ignores the facades of modules, as
    /// [`Self::ignoring_module_facades`] describes.
    #[must_use]
    pub const fn ignores_module_facades(&self) -> bool {
        self.ignore_module_facades
    }

    /// Names the syntax this rule ignores, in the order of [`ImportKind`].
    fn ignored_syntax(&self) -> Vec<String> {
        let mut ignored = self
            .excluded_dependency_kinds
            .iter()
            .map(|kind| (*kind, syntax_phrase(*kind)))
            .collect::<Vec<_>>();
        if self.ignore_module_facades {
            for (kind, phrase) in [
                (ImportKind::PubUse, "`pub use` re-exports from submodules"),
                (ImportKind::Mod, syntax_phrase(ImportKind::Mod)),
            ] {
                if !self.excluded_dependency_kinds.contains(&kind) {
                    ignored.push((kind, phrase));
                }
            }
            ignored.sort_unstable();
        }
        ignored
            .into_iter()
            .map(|(_, phrase)| phrase.to_owned())
            .collect()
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
                self.ignore_module_facades
                    .then(|| extraction.module_facades()),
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
        let ignored = self.ignored_syntax();
        if !ignored.is_empty() {
            sentence.push_str(", ignoring ");
            sentence.push_str(&list_phrase(&ignored, "and"));
        }
        let description = RuleDescription::new(sentence)
            .with_filters(self.filters())
            .with_reason(self.rationale.reason());
        Some(description)
    }
}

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
    module_facades: Option<&ModuleFacades>,
) -> crate::common::ProjectedCycles {
    let edges = project_edges(graph, per_internal_edge())
        .into_iter()
        .filter(|edge| {
            selected.contains(&edge.source_label) && selected.contains(&edge.target_label)
        })
        .filter_map(|edge| {
            without_ignored_evidence(edge, excluded_dependency_kinds, module_facades)
        })
        .collect::<Vec<_>>();
    project_shortest_cycles(&edges)
}

/// Returns the edge with only the evidence that the rule counts, or `None` when nothing is left.
fn without_ignored_evidence(
    edge: ProjectedEdge,
    excluded_dependency_kinds: &[ImportKind],
    module_facades: Option<&ModuleFacades>,
) -> Option<ProjectedEdge> {
    let evidence = edge.cumulated_edges.into_iter().filter_map(|raw| {
        let counts = |location: &DependencyLocation| {
            !excluded_dependency_kinds.contains(&location.kind)
                && !module_facades
                    .is_some_and(|facades| facades.contains(&raw.source, &raw.target, location))
        };
        let locations = raw
            .locations
            .iter()
            .filter(|location| counts(location))
            .cloned()
            .collect::<Vec<_>>();
        // Facades are known by their locations, so a kind of a located edge stays only while a
        // location of that kind counts.
        let by_location = module_facades.is_some() && !raw.locations.is_empty();
        let retained = raw
            .import_kinds
            .iter()
            .filter(|kind| !excluded_dependency_kinds.contains(kind))
            .filter(|kind| !by_location || locations.iter().any(|location| location.kind == *kind))
            .collect::<Vec<_>>();
        (!retained.is_empty()).then(|| {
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
    use crate::common::{DependencyLocation, Edge, Graph, ImportKind, extraction::ModuleFacades};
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

        assert_eq!(cycles_within(&graph, &all, &[], None).len(), 1);
        assert!(cycles_within(&graph, &isolated, &[], None).is_empty());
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

        assert_eq!(cycles_within(&graph, &selected, &[], None).len(), 1);
        assert!(
            cycles_within(
                &graph,
                &selected,
                &[ImportKind::Mod, ImportKind::PubUse],
                None
            )
            .is_empty()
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
            None,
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

        let cycles = cycles_within(&graph, &selected, &[ImportKind::Mod], None);

        let parent_edge = cycles[0]
            .iter()
            .flat_map(|edge| &edge.cumulated_edges)
            .find(|raw| raw.source == "src/parent.rs")
            .expect("the parent edge remains in the cycle");
        assert_eq!(parent_edge.locations, [import]);
    }

    #[test]
    fn facade_locations_leave_the_cycle_while_other_evidence_between_the_files_stays() {
        let declaration = DependencyLocation::new(1, 1, ImportKind::Mod, "mod child");
        let facade = DependencyLocation::new(2, 1, ImportKind::PubUse, "pub use child::Value");
        let import = DependencyLocation::new(3, 1, ImportKind::Use, "use crate::child::helper");
        let parent_to_child = Edge::new(
            "src/parent.rs",
            "src/child.rs",
            false,
            [ImportKind::Mod, ImportKind::PubUse],
        )
        .with_locations([declaration.clone(), facade.clone()]);
        let child_to_parent =
            Edge::new("src/child.rs", "src/parent.rs", false, [ImportKind::Use]).with_locations([
                DependencyLocation::new(1, 1, ImportKind::Use, "use super::Error"),
            ]);
        let mut facades = ModuleFacades::default();
        facades.insert(&parent_to_child, declaration);
        facades.insert(&parent_to_child, facade);
        let selected = BTreeSet::from(["src/child.rs".to_owned(), "src/parent.rs".to_owned()]);

        let graph = Graph::from_edges([parent_to_child.clone(), child_to_parent.clone()]);
        assert_eq!(cycles_within(&graph, &selected, &[], None).len(), 1);
        assert!(cycles_within(&graph, &selected, &[], Some(&facades)).is_empty());

        let with_import = Graph::from_edges([
            parent_to_child,
            Edge::new("src/parent.rs", "src/child.rs", false, [ImportKind::Use])
                .with_locations([import.clone()]),
            child_to_parent,
        ]);
        let cycles = cycles_within(&with_import, &selected, &[], Some(&facades));
        let parent_edge = cycles[0]
            .iter()
            .flat_map(|edge| &edge.cumulated_edges)
            .find(|raw| raw.source == "src/parent.rs")
            .expect("the import keeps the parent edge in the cycle");
        assert_eq!(parent_edge.locations, [import]);
        assert_eq!(
            parent_edge.import_kinds.iter().collect::<Vec<_>>(),
            [ImportKind::Use]
        );
    }

    #[test]
    fn dependency_kind_exclusions_are_consuming_sorted_and_branchable() {
        let base = project_files_in("fixture").should().have_no_cycles();
        let executable_cycles = base.clone().excluding_dependency_kinds([
            ImportKind::PubUse,
            ImportKind::Mod,
            ImportKind::Mod,
        ]);
        let without_facades = base.clone().ignoring_module_facades();

        assert!(base.excluded_dependency_kinds().is_empty());
        assert!(!base.ignores_module_facades());
        assert_eq!(
            executable_cycles.excluded_dependency_kinds(),
            &[ImportKind::PubUse, ImportKind::Mod]
        );
        assert!(!executable_cycles.ignores_module_facades());
        assert!(without_facades.ignores_module_facades());
        assert!(without_facades.excluded_dependency_kinds().is_empty());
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

    #[test]
    fn the_rule_names_ignored_module_facades_once() {
        let sentence = |rule: super::CycleFreeFileCondition| {
            rule.rule_description()
                .map(|description| description.sentence().to_owned())
                .unwrap_or_default()
        };
        let base = project_files_in("fixture").should().have_no_cycles();

        assert_eq!(sentence(base.clone()), "files should have no cycles");
        assert_eq!(
            sentence(base.clone().ignoring_module_facades()),
            "files should have no cycles, ignoring `pub use` re-exports from submodules and `mod` declarations"
        );
        assert_eq!(
            sentence(
                base.clone()
                    .ignoring_module_facades()
                    .excluding_dependency_kinds([ImportKind::MacroReference, ImportKind::Mod])
            ),
            "files should have no cycles, ignoring `pub use` re-exports from submodules, `mod` declarations and macro paths"
        );
        assert_eq!(
            sentence(
                base.excluding_dependency_kinds([ImportKind::PubUse])
                    .ignoring_module_facades()
            ),
            "files should have no cycles, ignoring `pub use` re-exports and `mod` declarations"
        );
    }
}
