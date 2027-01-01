use std::{
    collections::BTreeMap,
    sync::{OnceLock, RwLock},
};

use super::{
    CargoProject, DEFAULT_EXCLUDED_DIRECTORIES, GraphExtraction, SourceOptions,
    extract_graph::extract_graph_uncached,
};
use crate::common::{ArchUnitError, CheckLogger, CheckOptions, LogLevel, TechnicalError};

const CFG_POLICY: &str = "conservative-union";
const FEATURE_POLICY: &str = "cargo-metadata-declarations";
const IGNORE_SCOPE_POLICY: &str = "declaration-comments-v1";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct GraphCacheKey {
    project: CargoProject,
    source_options: SourceOptions,
    excluded_directories: Vec<String>,
    cfg_policy: &'static str,
    feature_policy: &'static str,
    ignore_scope_policy: &'static str,
}

#[derive(Default)]
struct GraphCacheState {
    generation: u64,
    entries: BTreeMap<GraphCacheKey, GraphExtraction>,
}

static GRAPH_CACHE: OnceLock<RwLock<GraphCacheState>> = OnceLock::new();

fn graph_cache() -> &'static RwLock<GraphCacheState> {
    GRAPH_CACHE.get_or_init(|| RwLock::new(GraphCacheState::default()))
}

/// Builds the complete identity for inputs that can change graph extraction.
///
/// `CargoProject` includes canonical workspace and manifest paths, the target directory, workspace
/// members, target kinds/source roots, Cargo dependency declarations, and workspace exclusions.
/// New extraction toggles must be represented here before the extractor honors them.
fn build_graph_cache_key(project: &CargoProject, source_options: SourceOptions) -> GraphCacheKey {
    GraphCacheKey {
        project: project.clone(),
        source_options,
        excluded_directories: DEFAULT_EXCLUDED_DIRECTORIES
            .iter()
            .map(|directory| (*directory).to_owned())
            .collect(),
        cfg_policy: CFG_POLICY,
        feature_policy: FEATURE_POLICY,
        ignore_scope_policy: IGNORE_SCOPE_POLICY,
    }
}

/// Extracts or reuses the graph for one Cargo project and source configuration.
pub fn extract_graph(
    project: &CargoProject,
    source_options: SourceOptions,
) -> Result<GraphExtraction, ArchUnitError> {
    extract_graph_cached(project, source_options).map(|(extraction, _)| extraction)
}

/// Extracts a graph using the extraction-related settings from one architecture check.
///
/// [`CheckOptions::uses_fresh_graph`] bypasses the shared cache for this check.
/// [`CheckOptions::clears_cache`] empties it for the entire process before extraction.
/// Test, example, and benchmark target selection is mapped from
/// [`CheckOptions::includes_test_sources`], and the code that production targets compile only for
/// tests is left out when [`CheckOptions::excludes_test_code`] is set. The supplied project retains
/// its discovered metadata and source exclusions. Rediscover it to observe changes to those inputs.
pub fn extract_graph_with_options(
    project: &CargoProject,
    options: &CheckOptions,
) -> Result<GraphExtraction, ArchUnitError> {
    let source_options = options.source_options();
    let logger = CheckLogger::new(options.logging());
    logger.validate()?;
    if options.clears_cache() {
        clear_graph_cache()?;
    }
    let (extraction, cache_status) = if options.uses_fresh_graph() {
        (extract_graph_uncached(project, source_options)?, "bypass")
    } else {
        let (extraction, cached) = extract_graph_cached(project, source_options)?;
        (extraction, if cached { "hit" } else { "miss" })
    };
    if logger.is_enabled_for(LogLevel::Debug) {
        logger.log_progress(format!(
            "graph cache={cache_status}; clear requested={}; include test sources={}",
            options.clears_cache(),
            options.includes_test_sources(),
        ))?;
        logger.log_progress(format!(
            "extracted edges={}; diagnostics={}",
            extraction.graph().edges().len(),
            extraction.diagnostics().len()
        ))?;
        for edge in extraction.graph().edges() {
            if edge.is_self_edge() {
                logger.log_progress(format!("discovered file: {}", edge.source))?;
            } else {
                logger.log_progress(format!("dependency: {edge}"))?;
            }
        }
        for diagnostic in extraction.diagnostics() {
            logger.log_progress(format!("extraction diagnostic: {diagnostic:?}"))?;
        }
    }
    Ok(extraction)
}

/// Clears every memoized graph and its diagnostics in the current process.
pub fn clear_graph_cache() -> Result<(), ArchUnitError> {
    let mut cache = graph_cache()
        .write()
        .map_err(|_| cache_lock_error("clear"))?;
    cache.entries.clear();
    cache.generation = cache.generation.wrapping_add(1);
    Ok(())
}

fn extract_graph_cached(
    project: &CargoProject,
    source_options: SourceOptions,
) -> Result<(GraphExtraction, bool), ArchUnitError> {
    let key = build_graph_cache_key(project, source_options);
    let generation = {
        let cache = graph_cache().read().map_err(|_| cache_lock_error("read"))?;
        if let Some(extraction) = cache.entries.get(&key) {
            return Ok((extraction.clone(), true));
        }
        cache.generation
    };

    let extracted = extract_graph_uncached(project, source_options)?;
    let mut cache = graph_cache()
        .write()
        .map_err(|_| cache_lock_error("write"))?;
    if cache.generation != generation {
        return Ok((extracted, false));
    }
    Ok((cache.entries.entry(key).or_insert(extracted).clone(), false))
}

fn cache_lock_error(operation: &str) -> ArchUnitError {
    ArchUnitError::from(TechnicalError::new(format!(
        "could not {operation} the shared graph cache because its lock was poisoned"
    )))
}

#[cfg(test)]
mod tests {
    use super::{CFG_POLICY, build_graph_cache_key};
    use crate::common::{SourceOptions, locate_project};

    #[test]
    fn named_key_changes_with_source_options_and_captures_policy() {
        let project = locate_project().expect("this test runs inside a Cargo project");
        let production = build_graph_cache_key(&project, SourceOptions::new());
        let with_dev = build_graph_cache_key(&project, SourceOptions::new().with_dev_targets(true));

        assert_ne!(production, with_dev);
        assert_eq!(production.cfg_policy, CFG_POLICY);
        assert!(!production.excluded_directories.is_empty());
    }
}
