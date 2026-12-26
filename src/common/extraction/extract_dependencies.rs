use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::{
    CargoProject, DependencyExtraction, DependencyReference, DependencyTarget,
    ExtractionDiagnostic, ExtractionDiagnosticKind, ImportKind, SourceFile, SourceOptions,
    cargo_project::CargoDependencyTarget,
    dependency::{InternalResolution, LogicalModule, RawReference, ReferenceOrigin},
    enumerate_source_files,
    module_tree::extract_raw_dependencies,
};
use crate::common::ArchUnitError;

/// Parses selected Cargo targets and extracts Rust dependency references.
///
/// Internal module prefixes and renamed workspace dependencies resolve to workspace-relative files.
/// Sysroot and declared third-party dependencies resolve to their Cargo-visible crate names. Parse,
/// ambiguity, and unknown-name limitations are returned as diagnostics instead of aborting files.
pub fn extract_dependencies(
    project: &CargoProject,
    options: SourceOptions,
) -> Result<DependencyExtraction, ArchUnitError> {
    let sources = enumerate_source_files(project, options)?;
    Ok(extract_dependencies_from_sources(project, options, &sources).dependencies)
}

/// The dependencies of the selected sources, with what else the graph needs to know about them.
pub(crate) struct SourceDependencies {
    pub dependencies: DependencyExtraction,
    pub path_blockers: BlockingDiagnosticsBySource,
    /// The files that production targets compile only for tests, which are left out.
    pub test_files: BTreeSet<String>,
}

pub(crate) fn extract_dependencies_from_sources(
    project: &CargoProject,
    options: SourceOptions,
    sources: &[SourceFile],
) -> SourceDependencies {
    let raw = extract_raw_dependencies(project, options, sources);
    let roots = crate_roots(&raw.index);
    let cargo_aliases = collect_cargo_aliases(&raw.references, project, &raw.index, &roots);
    let aliases = collect_aliases(&raw.references, &raw.index, cargo_aliases);
    let mut diagnostics = raw.diagnostics;
    let mut references = Vec::new();
    let mut path_blockers = BlockingDiagnosticsBySource::new();

    for reference in &raw.references {
        if reference.ignored {
            continue;
        }
        let workspace = Workspace {
            project,
            index: &raw.index,
            roots: &roots,
        };
        let mut candidates =
            classification_candidates(reference, &workspace, &aliases, |resolution| {
                if raw.unparsed_modules.is_empty() {
                    return;
                }
                if let Some(diagnostic) = raw.unparsed_modules.get(&resolution.module) {
                    path_blockers
                        .entry(reference.source.clone())
                        .or_default()
                        .insert(diagnostic.clone());
                }
            });
        if !candidates.is_empty() {
            candidates.retain(|candidate| {
                candidate.is_external() || !project.excludes_source(candidate.as_str())
            });
            if candidates.is_empty() {
                continue;
            }
        }
        let target = match candidates.len() {
            // A transcriber path that names nothing of the defining crate resolves where the
            // macro is called, so it is no dependency of the file that defines the macro.
            0 if reference.origin == ReferenceOrigin::MacroTemplate => continue,
            0 => {
                if reference.kind != ImportKind::Mod {
                    diagnostics.push(ExtractionDiagnostic::new(
                        reference.source.clone(),
                        Some(reference.line),
                        ExtractionDiagnosticKind::UnknownReference,
                        Some(reference.rendered_path()),
                        Vec::new(),
                        reference.segments.first().map(|segment| {
                            format!(
                                "{segment} is not visible in Cargo package {}",
                                reference.module.package
                            )
                        }),
                    ));
                }
                None
            }
            1 => candidates.into_iter().next(),
            _ => {
                diagnostics.push(ExtractionDiagnostic::new(
                    reference.source.clone(),
                    Some(reference.line),
                    ExtractionDiagnosticKind::AmbiguousReference,
                    Some(reference.rendered_path()),
                    candidates
                        .into_iter()
                        .map(|candidate| candidate.as_str().to_owned())
                        .collect(),
                    None,
                ));
                None
            }
        };
        references.push(
            DependencyReference::new(
                reference.source.clone(),
                reference.rendered_path(),
                target,
                reference.kind,
                reference.line,
                reference.column,
            )
            .with_written(reference.written.clone()),
        );
    }

    SourceDependencies {
        dependencies: DependencyExtraction::new(references, diagnostics),
        path_blockers,
        test_files: raw.test_files,
    }
}

pub(crate) type BlockingDiagnosticsBySource = BTreeMap<String, BTreeSet<ExtractionDiagnostic>>;
type AliasKey = (LogicalModule, String);
type AliasMap = BTreeMap<AliasKey, BTreeSet<AliasTarget>>;
type CargoAliasMap = BTreeMap<AliasKey, BTreeSet<AliasTarget>>;
/// The root module of each crate that was read, by the file of the root.
type CrateRoots = BTreeMap<String, LogicalModule>;

/// What a path is resolved against.
struct Workspace<'a> {
    project: &'a CargoProject,
    index: &'a BTreeMap<LogicalModule, String>,
    roots: &'a CrateRoots,
}

/// Returns the root module of each crate that was read, by the file of the root.
fn crate_roots(index: &BTreeMap<LogicalModule, String>) -> CrateRoots {
    let mut roots = CrateRoots::new();
    for (module, source) in index {
        if module.segments.is_empty() {
            roots
                .entry(source.clone())
                .or_insert_with(|| module.clone());
        }
    }
    roots
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum AliasTarget {
    Internal(InternalResolution),
    Cargo(DependencyTarget),
}

impl AliasTarget {
    fn follow(&self, reference: &RawReference, index: &BTreeMap<LogicalModule, String>) -> Self {
        match self {
            Self::Internal(target) => Self::Internal(resolve_from_alias(reference, target, index)),
            Self::Cargo(target) => Self::Cargo(target.clone()),
        }
    }
}

fn collect_cargo_aliases(
    references: &[RawReference],
    project: &CargoProject,
    index: &BTreeMap<LogicalModule, String>,
    roots: &CrateRoots,
) -> CargoAliasMap {
    let workspace = Workspace {
        project,
        index,
        roots,
    };
    let mut aliases = CargoAliasMap::new();
    for reference in references {
        if !matches!(reference.kind, ImportKind::Use | ImportKind::PubUse) {
            continue;
        }
        let Some(binding) = &reference.binding else {
            continue;
        };
        let targets = direct_cargo_targets(reference, &workspace);
        if !targets.is_empty() {
            aliases
                .entry((reference.module.clone(), binding.clone()))
                .or_default()
                .extend(targets);
        }
    }
    aliases
}

fn classification_candidates(
    reference: &RawReference,
    workspace: &Workspace<'_>,
    aliases: &AliasMap,
    mut observe_unresolved_tail: impl FnMut(&InternalResolution),
) -> BTreeSet<DependencyTarget> {
    let index = workspace.index;
    let alias_candidates =
        classified_alias_candidates(reference, index, aliases, &mut observe_unresolved_tail);
    if !alias_candidates.is_empty() {
        return alias_candidates;
    }

    let mut candidates = BTreeSet::new();
    for resolution in direct_internal_matches(reference, index) {
        candidates.insert(internal_target(
            resolution,
            index,
            aliases,
            &mut observe_unresolved_tail,
        ));
    }
    for target in direct_cargo_targets(reference, workspace) {
        candidates.insert(match target {
            AliasTarget::Internal(resolution) => {
                internal_target(resolution, index, aliases, &mut observe_unresolved_tail)
            }
            AliasTarget::Cargo(target) => target,
        });
    }

    candidates
}

/// Returns the file that defines what `resolution` leads to, after following re-exports.
fn internal_target(
    resolution: InternalResolution,
    index: &BTreeMap<LogicalModule, String>,
    aliases: &AliasMap,
    observe_unresolved_tail: &mut impl FnMut(&InternalResolution),
) -> DependencyTarget {
    let resolution = follow_reexports(resolution, index, aliases);
    if resolution.has_tail() {
        observe_unresolved_tail(&resolution);
    }
    DependencyTarget::Internal(resolution.source)
}

fn classified_alias_candidates(
    reference: &RawReference,
    index: &BTreeMap<LogicalModule, String>,
    aliases: &AliasMap,
    mut observe_unresolved_tail: impl FnMut(&InternalResolution),
) -> BTreeSet<DependencyTarget> {
    referenced_alias(reference)
        .and_then(|key| aliases.get(&key))
        .into_iter()
        .flatten()
        .map(|target| match target {
            AliasTarget::Internal(target) => internal_target(
                resolve_from_alias(reference, target, index),
                index,
                aliases,
                &mut observe_unresolved_tail,
            ),
            AliasTarget::Cargo(target) => target.clone(),
        })
        .collect()
}

/// Resolves a path whose first segment names a Cargo dependency. A path into another crate of the
/// workspace leads to the module it names there, as `kernel::telemetry::emit` leads to the file
/// of `kernel::telemetry`.
fn direct_cargo_targets(
    reference: &RawReference,
    workspace: &Workspace<'_>,
) -> BTreeSet<AliasTarget> {
    if starts_with_explicit_root(&reference.segments) {
        return BTreeSet::new();
    }
    let Some(first_segment) = reference.segments.first() else {
        return BTreeSet::new();
    };

    workspace
        .project
        .dependency_targets(
            &reference.module.package,
            reference.module.dependency_scope,
            first_segment,
        )
        .into_iter()
        .map(|target| match target {
            CargoDependencyTarget::Internal(root) => match workspace.roots.get(&root) {
                Some(root_module) => {
                    let base = InternalResolution {
                        source: root,
                        module: root_module.clone(),
                        tail: Vec::new(),
                    };
                    AliasTarget::Internal(resolve_in_module(
                        workspace.index,
                        &base,
                        reference.segments[1..].to_vec(),
                    ))
                }
                None => AliasTarget::Cargo(DependencyTarget::Internal(root)),
            },
            CargoDependencyTarget::External(target) => {
                AliasTarget::Cargo(DependencyTarget::External(target))
            }
        })
        .collect()
}

fn collect_aliases(
    references: &[RawReference],
    index: &BTreeMap<LogicalModule, String>,
    cargo_aliases: CargoAliasMap,
) -> AliasMap {
    let mut pending = VecDeque::new();
    for (binding, targets) in cargo_aliases {
        for target in targets {
            pending.push_back((binding.clone(), target));
        }
    }

    let local_bindings = references
        .iter()
        .filter_map(|reference| {
            let binding = reference.binding.as_ref()?;
            Some((reference.module.clone(), binding.clone()))
        })
        .collect::<BTreeSet<_>>();
    let mut dependent_imports = BTreeMap::<_, Vec<_>>::new();
    for reference in references {
        let self_crate_alias =
            reference.kind == ImportKind::ExternCrate && reference.segments == ["self"];
        let is_import = matches!(reference.kind, ImportKind::Use | ImportKind::PubUse);
        if !self_crate_alias && !is_import && reference.kind != ImportKind::Mod {
            continue;
        }
        let Some(binding) = &reference.binding else {
            continue;
        };
        let binding = (reference.module.clone(), binding.clone());
        let mut matches = direct_internal_matches(reference, index).into_iter();
        match (matches.next(), matches.next()) {
            (Some(target), None) => {
                if self_crate_alias && reference.module.segments.is_empty() {
                    for key in extern_prelude_keys(&binding, index, &local_bindings) {
                        pending.push_back((key, AliasTarget::Internal(target.clone())));
                    }
                }
                pending.push_back((binding, AliasTarget::Internal(target)));
            }
            (None, _) if is_import => {
                if let Some(prefix) = referenced_alias(reference) {
                    dependent_imports
                        .entry(prefix)
                        .or_default()
                        .push((reference, binding));
                }
            }
            _ => {}
        }
    }

    let mut aliases = AliasMap::new();
    while let Some((binding, target)) = pending.pop_front() {
        // Propagate each binding and target pair once, including through cyclic imports.
        if !aliases
            .entry(binding.clone())
            .or_default()
            .insert(target.clone())
        {
            continue;
        }
        if let Some(imports) = dependent_imports.get(&binding) {
            for (reference, dependent) in imports {
                pending.push_back((dependent.clone(), target.follow(reference, index)));
            }
        }
    }
    aliases
}

/// Returns the bindings that a crate-root `extern crate self as name;` adds to other modules.
///
/// The crate root puts such a name into the extern prelude, so every module of the same Cargo
/// target can use it unless a local binding of the same name shadows it.
fn extern_prelude_keys(
    root_binding: &AliasKey,
    index: &BTreeMap<LogicalModule, String>,
    local_bindings: &BTreeSet<AliasKey>,
) -> Vec<AliasKey> {
    let (root, name) = root_binding;
    index
        .keys()
        .filter(|module| {
            !module.segments.is_empty()
                && module.package == root.package
                && module.dependency_scope == root.dependency_scope
                && module.target == root.target
        })
        .map(|module| (module.clone(), name.clone()))
        .filter(|key| !local_bindings.contains(key))
        .collect()
}

fn referenced_alias(reference: &RawReference) -> Option<AliasKey> {
    // The imports of the defining module are not in scope where a macro is called.
    if reference.leading_colon
        || reference.origin == ReferenceOrigin::MacroTemplate
        || starts_with_explicit_root(&reference.segments)
    {
        return None;
    }
    reference
        .segments
        .first()
        .map(|name| (reference.module.clone(), name.clone()))
}

#[cfg(test)]
fn resolve_reference(
    reference: &RawReference,
    index: &BTreeMap<LogicalModule, String>,
    aliases: &AliasMap,
) -> ResolutionOutcome {
    if let Some(targets) = referenced_alias(reference).and_then(|key| aliases.get(&key)) {
        let candidates =
            targets
                .iter()
                .filter_map(|target| match target.follow(reference, index) {
                    AliasTarget::Internal(target) => Some(follow_reexports(target, index, aliases)),
                    AliasTarget::Cargo(_) => None,
                });
        return outcome_from_candidates(candidates.collect());
    }

    outcome_from_candidates(
        direct_internal_matches(reference, index)
            .into_iter()
            .map(|resolution| follow_reexports(resolution, index, aliases))
            .collect(),
    )
}

fn direct_internal_matches(
    reference: &RawReference,
    index: &BTreeMap<LogicalModule, String>,
) -> BTreeSet<InternalResolution> {
    if reference.leading_colon || reference.segments.is_empty() {
        return BTreeSet::new();
    }

    let mut candidates = BTreeSet::new();
    let mut add = |matched: Option<InternalResolution>| {
        if let Some(resolution) = matched {
            candidates.insert(resolution);
        }
    };
    match reference.segments[0].as_str() {
        "crate" => {
            add(longest_prefix(
                index,
                &reference.module,
                &reference.segments[1..],
                0,
            ));
        }
        // Unlike a `self::` path, `extern crate self` names this target's crate root.
        "self" if reference.kind == ImportKind::ExternCrate => {
            add(longest_prefix(index, &reference.module, &[], 0));
        }
        // A transcriber's `self::` and `super::` paths start at the module that calls the macro.
        "self" | "super" if reference.origin == ReferenceOrigin::MacroTemplate => {}
        "self" => {
            let mut path = reference.module.segments.clone();
            path.extend_from_slice(&reference.segments[1..]);
            add(longest_prefix(
                index,
                &reference.module,
                &path,
                reference.module.segments.len(),
            ));
        }
        "super" => {
            let super_count = reference
                .segments
                .iter()
                .take_while(|segment| segment.as_str() == "super")
                .count();
            if super_count <= reference.module.segments.len() {
                let base_len = reference.module.segments.len() - super_count;
                let mut path = reference.module.segments[..base_len].to_vec();
                path.extend_from_slice(&reference.segments[super_count..]);
                add(longest_prefix(index, &reference.module, &path, base_len));
            }
        }
        // Only Cargo dependency names resolve a relative path of a transcriber.
        _ if reference.origin == ReferenceOrigin::MacroTemplate => {}
        // Macro and attribute input never falls back to the crate root as edition 2015 paths do.
        _ if reference.origin == ReferenceOrigin::MacroInput => {
            let mut local = reference.module.segments.clone();
            local.extend_from_slice(&reference.segments);
            add(longest_prefix(
                index,
                &reference.module,
                &local,
                reference.module.segments.len() + 1,
            ));
        }
        _ => {
            add(longest_prefix(
                index,
                &reference.module,
                &reference.segments,
                1,
            ));
            if !reference.module.segments.is_empty() {
                let mut local = reference.module.segments.clone();
                local.extend_from_slice(&reference.segments);
                add(longest_prefix(
                    index,
                    &reference.module,
                    &local,
                    reference.module.segments.len() + 1,
                ));
            }
        }
    }

    candidates
}

/// Resolves a path whose first segment is an import, from what the import names. The imported
/// item stays part of the path, so `Client::new` after `use crate::api::Client;` cannot lead to a
/// module `api::new`.
fn resolve_from_alias(
    reference: &RawReference,
    alias: &InternalResolution,
    index: &BTreeMap<LogicalModule, String>,
) -> InternalResolution {
    let mut path = alias.module.segments.clone();
    path.extend(alias.tail.iter().cloned());
    path.extend(reference.segments.iter().skip(1).cloned());
    resolve_in_module(index, alias, path)
}

/// Resolves `path`, written from the crate root of `base`'s crate, to its longest prefix that is
/// a module, but no shorter than `base`'s module.
fn resolve_in_module(
    index: &BTreeMap<LogicalModule, String>,
    base: &InternalResolution,
    path: Vec<String>,
) -> InternalResolution {
    let minimum = base.module.segments.len();
    longest_prefix(index, &base.module, &path, minimum).unwrap_or_else(|| InternalResolution {
        source: base.source.clone(),
        module: base.module.clone(),
        tail: path[minimum..].to_vec(),
    })
}

/// Follows imports from the module that a path leads to while the rest of the path names one of
/// them, so that `crate::Database` after `pub use crate::infra::db::Database;` in the crate root
/// leads to `infra/db.rs`, the file that defines `Database`.
///
/// Only an import of something in the same crate is followed. A re-export of another crate's
/// item, such as `pub use reqwest::Client;` or `pub extern crate grep_matcher as matcher;`, keeps
/// the path at the re-exporting module, the crate's facade. So does an import with more than one
/// target, such as one for each `cfg`, and a glob import, which binds no name.
fn follow_reexports(
    mut resolution: InternalResolution,
    index: &BTreeMap<LogicalModule, String>,
    aliases: &AliasMap,
) -> InternalResolution {
    let mut followed = BTreeSet::new();
    while let Some(name) = resolution.tail.first() {
        let key = (resolution.module.clone(), name.clone());
        let Some(targets) = aliases.get(&key) else {
            break;
        };
        let mut targets = targets.iter();
        let (Some(AliasTarget::Internal(target)), None) = (targets.next(), targets.next()) else {
            break;
        };
        if !same_crate(&target.module, &resolution.module) || !followed.insert(key) {
            break;
        }
        let mut path = target.module.segments.clone();
        path.extend(target.tail.iter().cloned());
        path.extend(resolution.tail[1..].iter().cloned());
        let next = resolve_in_module(index, target, path);
        if next == resolution {
            break;
        }
        resolution = next;
    }
    resolution
}

/// Returns whether two modules belong to the same crate.
fn same_crate(left: &LogicalModule, right: &LogicalModule) -> bool {
    left.package == right.package
        && left.target == right.target
        && left.dependency_scope == right.dependency_scope
}

fn longest_prefix(
    index: &BTreeMap<LogicalModule, String>,
    context: &LogicalModule,
    path: &[String],
    minimum_length: usize,
) -> Option<InternalResolution> {
    for length in (minimum_length..=path.len()).rev() {
        let module = LogicalModule {
            package: context.package.clone(),
            dependency_scope: context.dependency_scope,
            target: context.target.clone(),
            segments: path[..length].to_vec(),
        };
        if let Some(source) = index.get(&module) {
            return Some(InternalResolution {
                source: source.clone(),
                module,
                tail: path[length..].to_vec(),
            });
        }
    }
    None
}

fn starts_with_explicit_root(segments: &[String]) -> bool {
    segments
        .first()
        .is_some_and(|segment| matches!(segment.as_str(), "crate" | "self" | "super"))
}

#[cfg(test)]
fn outcome_from_candidates(candidates: BTreeSet<InternalResolution>) -> ResolutionOutcome {
    match candidates.len() {
        0 => ResolutionOutcome::Unresolved,
        1 => match candidates.into_iter().next() {
            Some(candidate) => ResolutionOutcome::Found(candidate),
            None => ResolutionOutcome::Unresolved,
        },
        _ => ResolutionOutcome::Ambiguous(candidates.into_iter().collect()),
    }
}

#[cfg(test)]
enum ResolutionOutcome {
    Found(InternalResolution),
    Ambiguous(Vec<InternalResolution>),
    Unresolved,
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{
        AliasMap, AliasTarget, CargoAliasMap, ResolutionOutcome, classified_alias_candidates,
        collect_aliases, resolve_reference,
    };
    use crate::common::extraction::{
        DependencyTarget, ImportKind,
        cargo_project::CargoDependencyScope,
        dependency::{LogicalModule, RawReference, ReferenceOrigin},
    };

    fn module(target: &str, segments: &[&str]) -> LogicalModule {
        LogicalModule {
            package: "fixture".to_owned(),
            dependency_scope: CargoDependencyScope::Normal,
            target: target.to_owned(),
            segments: segments.iter().map(ToString::to_string).collect(),
        }
    }

    fn reference(current: LogicalModule, segments: &[&str]) -> RawReference {
        RawReference {
            source: "src/current.rs".to_owned(),
            module: current,
            segments: segments.iter().map(ToString::to_string).collect(),
            leading_colon: false,
            kind: ImportKind::PathReference,
            line: 1,
            column: 1,
            binding: None,
            declaration: None,
            ignored: false,
            origin: ReferenceOrigin::Source,
            written: String::new(),
        }
    }

    fn index() -> BTreeMap<LogicalModule, String> {
        [
            (module("lib", &[]), "src/lib.rs"),
            (module("lib", &["api"]), "src/api.rs"),
            (module("lib", &["api", "model"]), "src/api/model.rs"),
            (module("lib", &["consumer"]), "src/consumer.rs"),
            (
                module("lib", &["consumer", "local"]),
                "src/consumer/local.rs",
            ),
            (module("lib", &["sibling"]), "src/sibling.rs"),
        ]
        .into_iter()
        .map(|(module, source)| (module, source.to_owned()))
        .collect()
    }

    fn alias(current: LogicalModule, binding: &str) -> RawReference {
        let mut declaration = reference(current, &["self"]);
        declaration.kind = ImportKind::ExternCrate;
        declaration.binding = Some(binding.to_owned());
        declaration
    }

    fn use_alias(current: LogicalModule, segments: &[&str], binding: &str) -> RawReference {
        let mut reference = reference(current, segments);
        reference.kind = ImportKind::Use;
        reference.binding = Some(binding.to_owned());
        reference
    }

    fn collect_internal_aliases(
        references: &[RawReference],
        index: &BTreeMap<LogicalModule, String>,
    ) -> AliasMap {
        collect_aliases(references, index, CargoAliasMap::new())
    }

    fn assert_alias_target(reference: &RawReference, aliases: &AliasMap, expected: &str) {
        let ResolutionOutcome::Found(found) = resolve_reference(reference, &index(), aliases)
        else {
            panic!(
                "expected {expected} for {}, got no unique target",
                reference.rendered_path()
            );
        };
        assert_eq!(found.source, expected);
    }

    #[test]
    fn resolves_explicit_roots_and_longest_internal_prefix() {
        let reference = reference(
            module("lib", &["consumer"]),
            &["crate", "api", "model", "User"],
        );

        let ResolutionOutcome::Found(found) =
            resolve_reference(&reference, &index(), &AliasMap::new())
        else {
            panic!("fixture path should resolve uniquely");
        };

        assert_eq!(found.source, "src/api/model.rs");
        assert_eq!(found.module.segments, ["api", "model"]);
    }

    #[test]
    fn follows_a_re_export_only_while_it_has_one_target() {
        let index = index();
        let root = module("lib", &[]);
        let single = [use_alias(
            root.clone(),
            &["crate", "api", "model", "User"],
            "User",
        )];
        let reference = reference(module("lib", &["consumer"]), &["crate", "User"]);

        let ResolutionOutcome::Found(found) = resolve_reference(
            &reference,
            &index,
            &collect_internal_aliases(&single, &index),
        ) else {
            panic!("the re-exported name should resolve uniquely");
        };
        assert_eq!(found.source, "src/api/model.rs");
        assert_eq!(found.tail, ["User"]);

        // One re-export for each `cfg` leaves the path at the module that re-exports the name.
        let per_cfg = [
            single[0].clone(),
            use_alias(root, &["crate", "sibling", "User"], "User"),
        ];
        let ResolutionOutcome::Found(found) = resolve_reference(
            &reference,
            &index,
            &collect_internal_aliases(&per_cfg, &index),
        ) else {
            panic!("the re-exporting module should resolve uniquely");
        };
        assert_eq!(found.source, "src/lib.rs");
    }

    #[test]
    fn reports_bare_paths_that_match_root_and_local_modules_as_ambiguous() {
        let reference = reference(module("lib", &["consumer"]), &["local", "Thing"]);
        let mut index = index();
        index.insert(module("lib", &["local"]), "src/local.rs".to_owned());

        let ResolutionOutcome::Ambiguous(found) =
            resolve_reference(&reference, &index, &AliasMap::new())
        else {
            panic!("fixture path should be ambiguous");
        };

        assert_eq!(found.len(), 2);
    }

    #[test]
    fn resolves_bare_paths_of_macro_input_only_from_the_current_module() {
        let mut index = index();
        index.insert(module("lib", &["local"]), "src/local.rs".to_owned());
        let current = module("lib", &["consumer"]);
        let mut local = reference(current.clone(), &["local", "Thing"]);
        local.origin = ReferenceOrigin::MacroInput;
        let mut root = reference(current, &["sibling", "Thing"]);
        root.origin = ReferenceOrigin::MacroInput;

        let ResolutionOutcome::Found(found) = resolve_reference(&local, &index, &AliasMap::new())
        else {
            panic!("macro input should resolve from the current module");
        };

        assert_eq!(found.source, "src/consumer/local.rs");
        assert!(matches!(
            resolve_reference(&root, &index, &AliasMap::new()),
            ResolutionOutcome::Unresolved
        ));
    }

    #[test]
    fn resolves_only_crate_paths_of_macro_templates() {
        let index = index();
        let current = module("lib", &["consumer"]);
        let declarations = [use_alias(current.clone(), &["crate", "api"], "api")];
        let aliases = collect_internal_aliases(&declarations, &index);
        let template = |segments: &[&str]| {
            let mut reference = reference(current.clone(), segments);
            reference.origin = ReferenceOrigin::MacroTemplate;
            reference
        };
        let crate_path = template(&["crate", "api", "model", "User"]);

        let ResolutionOutcome::Found(found) = resolve_reference(&crate_path, &index, &aliases)
        else {
            panic!("a crate path of a template should resolve");
        };

        assert_eq!(found.source, "src/api/model.rs");
        for segments in [
            &["api", "model", "User"][..],
            &["local", "Thing"],
            &["self", "local", "Thing"],
            &["super", "sibling", "Thing"],
            &["sibling", "Thing"],
        ] {
            assert!(
                matches!(
                    resolve_reference(&template(segments), &index, &aliases),
                    ResolutionOutcome::Unresolved
                ),
                "{segments:?} should resolve where the macro is called"
            );
        }
    }

    #[test]
    fn resolves_paths_through_internal_aliases() {
        let current = module("lib", &["consumer"]);
        let crate_api = use_alias(current.clone(), &["crate", "api"], "public_api");

        for (declaration, binding, segments, expected) in [
            (
                crate_api,
                "public_api",
                &["public_api", "model", "User"][..],
                "src/api/model.rs",
            ),
            (
                alias(current.clone(), "this_crate"),
                "this_crate",
                &["this_crate", "api", "model", "User"][..],
                "src/api/model.rs",
            ),
        ] {
            let aliases = collect_internal_aliases(&[declaration], &index());
            let reference = reference(current.clone(), segments);

            let ResolutionOutcome::Found(found) = resolve_reference(&reference, &index(), &aliases)
            else {
                panic!("fixture alias {binding} should resolve uniquely");
            };

            assert_eq!(found.source, expected, "wrong target for alias {binding}");
        }
    }

    #[test]
    fn explicit_bindings_take_precedence_over_bare_module_candidates() {
        let current = module("lib", &["consumer"]);
        let crate_api = use_alias(current.clone(), &["crate", "api"], "local");

        for (declaration, binding, segments, expected) in [
            (crate_api, "local", &["local", "Thing"][..], "src/api.rs"),
            (
                alias(current.clone(), "api"),
                "api",
                &["api", "Risk"][..],
                "src/lib.rs",
            ),
        ] {
            let aliases = collect_internal_aliases(&[declaration], &index());
            let reference = reference(current.clone(), segments);

            let ResolutionOutcome::Found(found) = resolve_reference(&reference, &index(), &aliases)
            else {
                panic!("the explicit {binding} binding should win");
            };

            assert_eq!(found.source, expected, "wrong precedence for {binding}");
        }
    }

    #[test]
    fn root_self_crate_alias_resolves_root_reexport() {
        let root = module("lib", &[]);
        let aliases = collect_internal_aliases(&[alias(root.clone(), "this_crate")], &index());

        assert_alias_target(
            &reference(root, &["this_crate", "Risk"]),
            &aliases,
            "src/lib.rs",
        );
    }

    #[test]
    fn self_crate_aliases_respect_competing_library_and_binary_roots() {
        let targets = [
            ("lib", "src/lib.rs", "src/consumer.rs"),
            ("bin", "src/main.rs", "src/bin_consumer.rs"),
        ];
        let mut index = BTreeMap::new();
        let mut declarations = Vec::new();
        for (target, root, consumer) in targets {
            index.insert(module(target, &[]), root.to_owned());

            let mut declaration = alias(module(target, &["consumer"]), "local_crate");
            declaration.source = consumer.to_owned();
            index.insert(declaration.module.clone(), consumer.to_owned());
            declarations.push(declaration);
        }
        let mut library_only = declarations[0].clone();
        library_only.binding = Some("library_only".to_owned());
        let mut aliases = collect_internal_aliases(&declarations, &index);
        aliases.extend(collect_internal_aliases(&[library_only], &index));

        for (declaration, (target, root, _)) in declarations.iter().zip(targets) {
            let mut qualified = declaration.clone();
            qualified.kind = ImportKind::PathReference;
            qualified.binding = None;
            qualified.segments = vec!["local_crate".to_owned(), "Item".to_owned()];
            for reference in [declaration, &qualified] {
                let ResolutionOutcome::Found(found) =
                    resolve_reference(reference, &index, &aliases)
                else {
                    panic!(
                        "expected {} to resolve in target {target}",
                        reference.rendered_path(),
                    );
                };
                assert_eq!(found.source, root, "wrong root for target {target}");
            }

            qualified.segments[0] = "library_only".to_owned();
            let outcome = resolve_reference(&qualified, &index, &aliases);
            if target == "lib" {
                assert!(
                    matches!(outcome, ResolutionOutcome::Found(found) if found.source == root),
                    "the library-only alias should resolve inside lib",
                );
            } else {
                assert!(
                    matches!(outcome, ResolutionOutcome::Unresolved),
                    "a library-only alias must not leak into the bin target",
                );
            }
        }
    }

    #[test]
    fn root_self_crate_alias_reaches_child_modules_unless_shadowed() {
        let root = module("lib", &[]);
        let child = module("lib", &["consumer"]);
        let shadowing = module("lib", &["sibling"]);
        let aliases = collect_internal_aliases(
            &[
                alias(root, "this_crate"),
                use_alias(child.clone(), &["this_crate", "api"], "facade"),
                use_alias(shadowing.clone(), &["crate", "consumer"], "this_crate"),
            ],
            &index(),
        );

        assert_alias_target(
            &reference(child.clone(), &["this_crate", "api", "Model"]),
            &aliases,
            "src/api.rs",
        );
        assert_alias_target(
            &reference(child, &["facade", "model", "Model"]),
            &aliases,
            "src/api/model.rs",
        );
        assert_alias_target(
            &reference(shadowing, &["this_crate", "local", "Thing"]),
            &aliases,
            "src/consumer/local.rs",
        );
        assert!(matches!(
            resolve_reference(
                &reference(module("bin", &["consumer"]), &["this_crate", "api"]),
                &index(),
                &aliases
            ),
            ResolutionOutcome::Unresolved
        ));
    }

    #[test]
    fn use_via_renamed_self_crate_alias_resolves_root() {
        let current = module("lib", &["consumer"]);
        let aliases =
            collect_internal_aliases(&[alias(current.clone(), "renamed_crate")], &index());
        let import = use_alias(current, &["renamed_crate", "Risk"], "RenamedRisk");

        assert_alias_target(&import, &aliases, "src/lib.rs");
    }

    #[test]
    fn other_extern_crates_do_not_become_internal_aliases() {
        let mut declaration = reference(module("lib", &["consumer"]), &["api"]);
        declaration.kind = ImportKind::ExternCrate;
        declaration.binding = Some("other_crate".to_owned());

        let aliases = collect_internal_aliases(&[declaration], &index());

        assert!(aliases.is_empty());
    }

    #[test]
    fn nested_alias_does_not_leak_into_sibling_module() {
        let current = module("lib", &["consumer"]);
        let aliases = collect_internal_aliases(
            &[
                alias(current.clone(), "this_crate"),
                use_alias(current.clone(), &["this_crate", "api"], "facade"),
            ],
            &index(),
        );

        assert_alias_target(
            &reference(current, &["facade", "Model"]),
            &aliases,
            "src/api.rs",
        );
        for outside in [module("lib", &["sibling"]), module("bin", &["consumer"])] {
            assert!(matches!(
                resolve_reference(
                    &reference(outside, &["facade", "Model"]),
                    &index(),
                    &aliases
                ),
                ResolutionOutcome::Unresolved
            ));
        }
    }

    #[test]
    fn alias_cycles_settle_only_when_a_candidate_can_reach_them() {
        let current = module("lib", &["consumer"]);
        let declarations = [
            use_alias(current.clone(), &["left"], "right"),
            use_alias(current.clone(), &["right"], "left"),
            use_alias(current.clone(), &["orphan_a"], "orphan_b"),
            use_alias(current.clone(), &["orphan_b"], "orphan_a"),
            alias(current.clone(), "left"),
        ];
        let index = index();
        let aliases = collect_internal_aliases(&declarations, &index);

        assert_eq!(aliases.len(), 2);
        assert_alias_target(
            &reference(current.clone(), &["right", "api", "Model"]),
            &aliases,
            "src/api.rs",
        );
        assert!(matches!(
            resolve_reference(
                &reference(current, &["orphan_b", "Model"]),
                &index,
                &aliases
            ),
            ResolutionOutcome::Unresolved
        ));
    }

    #[test]
    fn chained_bindings_keep_internal_and_cargo_alternatives() {
        let current = module("lib", &["consumer"]);
        let declarations = [
            use_alias(current.clone(), &["binding", "api"], "facade"),
            alias(current.clone(), "binding"),
            use_alias(current.clone(), &["crate", "sibling"], "binding"),
        ];
        let serde = DependencyTarget::External("serde".into());
        let cargo = CargoAliasMap::from([(
            (current.clone(), "binding".into()),
            BTreeSet::from([AliasTarget::Cargo(serde.clone())]),
        )]);
        let index = index();
        let aliases = collect_aliases(&declarations, &index, cargo);
        let candidates = classified_alias_candidates(
            &reference(current, &["facade", "Model"]),
            &index,
            &aliases,
            |_| {},
        );

        assert_eq!(
            candidates,
            BTreeSet::from([
                DependencyTarget::Internal("src/api.rs".into()),
                DependencyTarget::Internal("src/sibling.rs".into()),
                serde,
            ])
        );
    }
}
