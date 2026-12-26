use super::ImportKind;

/// One place in a source file where a dependency is written.
///
/// Locations belong to the source file of their [`crate::Edge`]. Lines and columns are one-based,
/// and columns count characters. Locations order by position.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub struct DependencyLocation {
    /// The one-based line on which the dependency syntax starts.
    pub line: usize,
    /// The one-based column at which the dependency syntax starts.
    pub column: usize,
    /// The Rust syntax that produced the dependency.
    pub kind: ImportKind,
    /// The dependency as written in source, such as `pub(crate) use tokio::sync::*` or
    /// `crate::db::query`, so that a text search finds it.
    pub written: String,
    /// For a dependency on an external crate, the path it names there, from the crate's
    /// Cargo-visible name on, such as `std::fs::read_to_string` for `fs::read_to_string` after
    /// `use std::fs;`. External module rules match their patterns against it.
    pub external_path: Option<String>,
}

impl DependencyLocation {
    /// Creates one source position of a dependency.
    #[must_use]
    pub fn new(line: usize, column: usize, kind: ImportKind, written: impl Into<String>) -> Self {
        Self {
            line,
            column,
            kind,
            written: written.into(),
            external_path: None,
        }
    }

    /// Returns this location with the path it names in an external crate, such as `std::fs`.
    #[must_use]
    pub fn with_external_path(mut self, path: impl Into<String>) -> Self {
        self.external_path = Some(path.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::DependencyLocation;
    use crate::common::ImportKind;

    #[test]
    fn orders_locations_by_source_position() {
        let mut locations = [
            DependencyLocation::new(7, 2, ImportKind::PathReference, "crate::db::query"),
            DependencyLocation::new(3, 9, ImportKind::Use, "use crate::db::Pool"),
            DependencyLocation::new(3, 5, ImportKind::Use, "use crate::db::Row"),
        ];
        locations.sort();

        let positions = locations
            .iter()
            .map(|location| (location.line, location.column))
            .collect::<Vec<_>>();
        assert_eq!(positions, [(3, 5), (3, 9), (7, 2)]);
        assert_eq!(locations[0].written, "use crate::db::Row");
    }
}
