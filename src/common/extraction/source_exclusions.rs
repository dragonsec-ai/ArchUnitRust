use std::{
    cmp::Ordering,
    collections::BTreeMap,
    fs::{self, File},
    hash::{Hash, Hasher},
    io::{self, Read},
    path::Path,
};

use super::normalize_identifier;
use crate::common::{ArchUnitError, Pattern, TechnicalError, UserError};

const MAX_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub(super) struct SourceExclusions {
    files: Vec<Pattern>,
    directories: Vec<Pattern>,
}

impl SourceExclusions {
    pub(super) fn load(workspace_root: &Path) -> Result<Self, ArchUnitError> {
        let path = workspace_root.join(".archignore");
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(read_error(error)),
        };
        if !metadata.is_file() {
            return Err(UserError::new(".archignore must be a regular file").into());
        }

        let mut contents = Vec::new();
        File::open(path)
            .and_then(|file| file.take((MAX_BYTES + 1) as u64).read_to_end(&mut contents))
            .map_err(read_error)?;
        if contents.len() > MAX_BYTES {
            return Err(UserError::new(".archignore must be at most 1 MiB").into());
        }
        let contents = String::from_utf8(contents)
            .map_err(|error| UserError::with_source(".archignore must be UTF-8", error))?;
        Self::parse(&contents)
    }

    fn parse(contents: &str) -> Result<Self, ArchUnitError> {
        let mut normalized = BTreeMap::new();
        for (index, line) in contents.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let number = index + 1;
            let line = line.replace('\\', "/");
            if line.starts_with(['/', '!'])
                || line.contains('\0')
                || line.as_bytes().get(1) == Some(&b':')
                || line.split('/').any(|segment| segment == "..")
            {
                return Err(UserError::new(format!(
                    ".archignore line {number} requires a workspace-relative exclusion glob"
                ))
                .into());
            }
            let mut glob = normalize_identifier(&line);
            if glob.is_empty() {
                return Err(UserError::new(format!(
                    ".archignore line {number} requires a nonempty glob"
                ))
                .into());
            }
            if line.ends_with('/') {
                glob.push_str("/**");
            }
            normalized.entry(glob).or_insert(number);
        }

        let mut exclusions = Self::default();
        for (glob, line) in normalized {
            let compile = |pattern: &str| {
                Pattern::glob(pattern).map_err(|error| {
                    UserError::with_source(
                        format!("invalid .archignore glob on line {line}"),
                        error,
                    )
                })
            };
            exclusions.files.push(compile(&glob)?);
            if let Some(directory) = glob.strip_suffix("/**") {
                exclusions.directories.push(compile(directory)?);
            }
        }
        Ok(exclusions)
    }

    pub(super) fn excludes_file(&self, identifier: &str) -> bool {
        self.files.iter().any(|pattern| pattern.matches(identifier))
    }

    pub(super) fn excludes_directory(&self, identifier: &str) -> bool {
        self.directories
            .iter()
            .any(|pattern| pattern.matches(identifier))
    }

    fn globs(&self) -> impl Iterator<Item = &str> {
        // The sorted, normalized file globs also define every derived directory matcher.
        self.files.iter().map(Pattern::source)
    }
}

impl PartialEq for SourceExclusions {
    fn eq(&self, other: &Self) -> bool {
        self.globs().eq(other.globs())
    }
}

impl Eq for SourceExclusions {}

impl PartialOrd for SourceExclusions {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SourceExclusions {
    fn cmp(&self, other: &Self) -> Ordering {
        self.globs().cmp(other.globs())
    }
}

impl Hash for SourceExclusions {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.files.len().hash(state);
        self.globs().for_each(|glob| glob.hash(state));
    }
}

fn read_error(error: io::Error) -> ArchUnitError {
    TechnicalError::with_source("could not read workspace .archignore", error).into()
}

#[cfg(test)]
mod tests {
    use super::SourceExclusions;

    #[test]
    fn exclusion_identity_uses_sorted_normalized_globs() {
        let unix = SourceExclusions::parse("src/generated/\ncrates/*/tests/*.rs\n")
            .expect("valid Unix-authored patterns");
        let windows = SourceExclusions::parse(
            "\u{feff}# comment\r\ncrates\\*\\tests\\*.rs\r\n.\\src\\generated\\**\r\nsrc/generated/\n",
        )
        .expect("valid Windows-authored patterns");

        assert_eq!(unix, windows);
        assert!(unix.excludes_directory("src/generated"));
        assert!(unix.excludes_file("src/generated/deeper/broken.rs"));
        assert!(unix.excludes_file("crates/app/tests/extra.rs"));
        assert!(!unix.excludes_file("crates/app/src/extra.rs"));
    }

    #[test]
    fn rejects_invalid_patterns_at_their_line() {
        for invalid in [
            "/absolute",
            "C:\\outside",
            "../outside",
            "!src/lib.rs",
            "[",
            ".",
        ] {
            let error = SourceExclusions::parse(&format!("# comment\n{invalid}\n"))
                .expect_err("configuration should reject the invalid pattern");
            assert!(error.as_user().is_some(), "{error}");
            assert!(error.to_string().contains("line 2"), "{error}");
        }
    }
}
