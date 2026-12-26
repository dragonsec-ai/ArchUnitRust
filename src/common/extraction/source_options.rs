/// Options that change Cargo source discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[non_exhaustive]
pub struct SourceOptions {
    include_dev_targets: bool,
    include_test_code: bool,
}

impl SourceOptions {
    /// Creates the production-only source configuration: no test, example or benchmark target,
    /// and no code that the production targets compile only for tests.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            include_dev_targets: false,
            include_test_code: false,
        }
    }

    /// Returns whether Cargo test, example, and benchmark targets are included.
    #[must_use]
    pub const fn includes_dev_targets(self) -> bool {
        self.include_dev_targets
    }

    /// Controls whether Cargo test, example, and benchmark targets are included.
    #[must_use]
    pub const fn with_dev_targets(mut self, include: bool) -> Self {
        self.include_dev_targets = include;
        self
    }

    /// Returns whether the code that production targets compile only for tests is read.
    #[must_use]
    pub const fn includes_test_code(self) -> bool {
        self.include_test_code
    }

    /// Controls whether the code that production targets compile only for tests is read: items
    /// under `#[cfg(test)]` or another `cfg` that requires `test`, such as `#[cfg(test)] mod
    /// tests;` and the file it names, and functions marked `#[test]`. Test, example and benchmark
    /// targets are always read whole.
    #[must_use]
    pub const fn with_test_code(mut self, include: bool) -> Self {
        self.include_test_code = include;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::SourceOptions;

    #[test]
    fn development_targets_are_opt_in() {
        assert!(!SourceOptions::default().includes_dev_targets());
        assert!(
            SourceOptions::new()
                .with_dev_targets(true)
                .includes_dev_targets()
        );
    }

    #[test]
    fn test_code_is_opt_in_and_independent_of_development_targets() {
        assert!(!SourceOptions::default().includes_test_code());
        assert!(
            !SourceOptions::new()
                .with_dev_targets(true)
                .includes_test_code()
        );
        let options = SourceOptions::new().with_test_code(true);
        assert!(options.includes_test_code());
        assert!(!options.includes_dev_targets());
    }
}
