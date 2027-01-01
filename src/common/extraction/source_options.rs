/// Options that change Cargo source discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[non_exhaustive]
pub struct SourceOptions {
    include_dev_targets: bool,
    exclude_test_code: bool,
}

impl SourceOptions {
    /// Creates the production-target-only source configuration.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            include_dev_targets: false,
            exclude_test_code: false,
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

    /// Returns whether the code that production targets compile only for tests is left out.
    #[must_use]
    pub const fn excludes_test_code(self) -> bool {
        self.exclude_test_code
    }

    /// Controls whether the code that production targets compile only for tests is left out:
    /// items under `#[cfg(test)]` or another `cfg` that holds only with `test`, such as
    /// `#[cfg(test)] mod tests;` with the file it names, a file that starts with `#![cfg(test)]`,
    /// and functions marked `#[test]`.
    ///
    /// Such code is read by default. Test, example, and benchmark targets are always read whole.
    #[must_use]
    pub const fn with_test_code_excluded(mut self, exclude: bool) -> Self {
        self.exclude_test_code = exclude;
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
    fn leaving_out_test_code_is_opt_in_and_independent_of_development_targets() {
        assert!(!SourceOptions::default().excludes_test_code());
        assert!(!SourceOptions::new().excludes_test_code());
        assert!(
            !SourceOptions::new()
                .with_dev_targets(true)
                .excludes_test_code()
        );
        let options = SourceOptions::new().with_test_code_excluded(true);
        assert!(options.excludes_test_code());
        assert!(!options.includes_dev_targets());
        assert!(
            options
                .with_dev_targets(true)
                .with_test_code_excluded(true)
                .includes_dev_targets()
        );
    }
}
