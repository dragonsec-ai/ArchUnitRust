use crate::common::{LoggingOptions, SourceOptions};

/// Options that control how one terminal architecture check runs.
///
/// The default is deliberately defensive and quiet: empty selections fail, logging is disabled,
/// an existing graph cache may be reused, and test-only source targets are excluded. Builders
/// consume and return the bag so a configured value can be cloned and branched without mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CheckOptions {
    allow_empty_tests: bool,
    logging: Option<LoggingOptions>,
    clear_cache: bool,
    fresh_graph: bool,
    include_test_sources: bool,
    exclude_test_code: bool,
}

impl CheckOptions {
    /// Creates the ordinary strict, quiet check configuration.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            allow_empty_tests: false,
            logging: None,
            clear_cache: false,
            fresh_graph: false,
            include_test_sources: false,
            exclude_test_code: false,
        }
    }

    /// Returns whether a selector that matches nothing may pass.
    #[must_use]
    pub const fn allows_empty_tests(&self) -> bool {
        self.allow_empty_tests
    }

    /// Controls whether a selector that matches nothing may pass.
    #[must_use]
    pub const fn with_allow_empty_tests(mut self, allow: bool) -> Self {
        self.allow_empty_tests = allow;
        self
    }

    /// Returns this check's logging configuration, or `None` when it is quiet.
    #[must_use]
    pub const fn logging(&self) -> Option<&LoggingOptions> {
        self.logging.as_ref()
    }

    /// Enables per-check logging with the supplied configuration.
    #[must_use]
    pub fn with_logging(mut self, logging: LoggingOptions) -> Self {
        self.logging = Some(logging);
        self
    }

    /// Returns whether the shared extraction cache must be cleared before this check.
    #[must_use]
    pub const fn clears_cache(&self) -> bool {
        self.clear_cache
    }

    /// Controls whether extraction starts from an empty graph cache.
    #[must_use]
    pub const fn with_clear_cache(mut self, clear: bool) -> Self {
        self.clear_cache = clear;
        self
    }

    /// Returns whether this check extracts its graph without using the shared cache.
    #[must_use]
    pub const fn uses_fresh_graph(&self) -> bool {
        self.fresh_graph
    }

    /// Reads current Rust sources for this check without reading or updating the shared graph.
    ///
    /// An explicitly requested global clear still applies before this check.
    #[must_use]
    pub const fn with_fresh_graph(mut self, fresh: bool) -> Self {
        self.fresh_graph = fresh;
        self
    }

    /// Returns whether Cargo test, example, and benchmark targets participate in analysis.
    #[must_use]
    pub const fn includes_test_sources(&self) -> bool {
        self.include_test_sources
    }

    /// Controls whether Cargo test, example, and benchmark targets participate in analysis.
    #[must_use]
    pub const fn with_test_sources(mut self, include: bool) -> Self {
        self.include_test_sources = include;
        self
    }

    /// Returns whether the code that production targets compile only for tests is left out.
    #[must_use]
    pub const fn excludes_test_code(&self) -> bool {
        self.exclude_test_code
    }

    /// Controls whether the code that production targets compile only for tests is left out, so
    /// that a rule about production code does not fail because a unit test imports what the
    /// production code must not.
    ///
    /// This covers items under `#[cfg(test)]` or another `cfg` that holds only with `test`, such
    /// as `#[cfg(all(test, unix))]`, the file of `#[cfg(test)] mod tests;` and every file below
    /// it, a file that starts with `#![cfg(test)]`, and functions marked `#[test]` or
    /// `#[tokio::test]`. Code under `#[cfg(any(test, feature = "testing"))]` also compiles
    /// without `test`, so it stays. Such code is read by default.
    ///
    /// This is independent of [`with_test_sources`](Self::with_test_sources): test, example, and
    /// benchmark targets are read whole when they participate.
    #[must_use]
    pub const fn with_test_code_excluded(mut self, exclude: bool) -> Self {
        self.exclude_test_code = exclude;
        self
    }

    /// Returns the source selection of this check.
    pub(crate) const fn source_options(&self) -> SourceOptions {
        SourceOptions::new()
            .with_dev_targets(self.include_test_sources)
            .with_test_code_excluded(self.exclude_test_code)
    }
}

impl Default for CheckOptions {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::CheckOptions;
    use crate::common::LoggingOptions;

    #[test]
    fn defaults_are_strict_quiet_cached_and_production_only() {
        let options = CheckOptions::default();

        assert!(!options.allows_empty_tests());
        assert!(options.logging().is_none());
        assert!(!options.clears_cache());
        assert!(!options.uses_fresh_graph());
        assert!(!options.includes_test_sources());
        assert!(!options.excludes_test_code());
        assert!(!options.source_options().excludes_test_code());
    }

    #[test]
    fn consuming_builders_compose_every_current_option() {
        let options = CheckOptions::new()
            .with_allow_empty_tests(true)
            .with_logging(LoggingOptions::new())
            .with_clear_cache(true)
            .with_fresh_graph(true)
            .with_test_sources(true)
            .with_test_code_excluded(true);

        assert!(options.allows_empty_tests());
        assert!(options.logging().is_some());
        assert!(options.clears_cache());
        assert!(options.uses_fresh_graph());
        assert!(options.includes_test_sources());
        assert!(options.excludes_test_code());
        assert!(options.source_options().includes_dev_targets());
        assert!(options.source_options().excludes_test_code());
    }

    #[test]
    fn test_sources_and_test_code_are_separate_switches() {
        let sources = CheckOptions::new().with_test_sources(true).source_options();
        let code = CheckOptions::new()
            .with_test_code_excluded(true)
            .source_options();

        assert!(sources.includes_dev_targets());
        assert!(!sources.excludes_test_code());
        assert!(!code.includes_dev_targets());
        assert!(code.excludes_test_code());
    }

    #[test]
    fn configured_bags_can_be_branched_without_mutating_the_base() {
        let base = CheckOptions::new().with_clear_cache(true);
        let derived = base.clone().with_allow_empty_tests(true);

        assert!(!base.allows_empty_tests());
        assert!(base.clears_cache());
        assert!(derived.allows_empty_tests());
        assert!(derived.clears_cache());
    }
}
