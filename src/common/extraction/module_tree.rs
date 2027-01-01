use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use syn::{
    Attribute, Expr, Item, ItemExternCrate, ItemMod, ItemUse, Lit, Meta, Token, Visibility,
    ext::IdentExt, punctuated::Punctuated, spanned::Spanned,
};

use super::{
    CargoProject, ExtractionDiagnostic, ExtractionDiagnosticKind, ImportKind, SourceFile,
    SourceOptions,
    cargo_project::{CargoDependencyScope, workspace_identifier},
    dependency::{LogicalModule, RawReference, ReferenceOrigin},
    ignore_directive::{DeclarationSpan, IgnoredDeclarations},
    reference_visitor::{
        VisitedReference, defines_module_declaring_macro, item_position, module_items_in_macro,
        nests_too_deeply, references_in_attributes, references_in_item, references_in_macro_call,
        written_extern_crate, written_use, written_visibility,
    },
    test_code::{TestCode, is_test_only, item_attributes},
    use_tree::flatten_use_tree,
};

pub(crate) struct RawDependencyExtraction {
    pub index: BTreeMap<LogicalModule, String>,
    pub unparsed_modules: BTreeMap<LogicalModule, ExtractionDiagnostic>,
    pub references: Vec<RawReference>,
    pub diagnostics: Vec<ExtractionDiagnostic>,
    /// The files that production targets compile only for tests, which are left out.
    pub test_files: BTreeSet<String>,
}

pub(crate) fn extract_raw_dependencies(
    project: &CargoProject,
    options: SourceOptions,
    sources: &[SourceFile],
) -> RawDependencyExtraction {
    let available = sources
        .iter()
        .map(|source| (source.path().to_path_buf(), source.identifier().to_owned()))
        .collect();
    let mut extractor = ModuleExtractor {
        project,
        available,
        index: BTreeMap::new(),
        unparsed_modules: BTreeMap::new(),
        excluded_modules: BTreeMap::new(),
        references: Vec::new(),
        diagnostics: Vec::new(),
        active_files: Vec::new(),
        ignored_declarations: BTreeMap::new(),
        conditional_modules: BTreeSet::new(),
        alternatives: BTreeSet::new(),
        alternative_depth: 0,
        reached: BTreeSet::new(),
        unreached_depth: 0,
        crate_roots: Vec::new(),
        include_test_code: !options.excludes_test_code(),
        test_modules: BTreeSet::new(),
        test_files: BTreeSet::new(),
        walked_files: BTreeSet::new(),
        macro_declaring_crates: BTreeSet::new(),
    };

    for target in project.source_targets(options) {
        let source = target.source();
        if !extractor.available.contains_key(source.path()) {
            continue;
        }
        let target_id = format!(
            "{}::{}@{}",
            target.package(),
            target.name(),
            source.identifier()
        );
        let module = LogicalModule {
            package: target.package().to_owned(),
            dependency_scope: target.dependency_scope(),
            target: target_id,
            segments: Vec::new(),
        };
        let module_directory = source
            .path()
            .parent()
            .map_or_else(PathBuf::new, Path::to_path_buf);
        // A build script declares its modules, so no file is read as one by its location.
        if target.dependency_scope() != CargoDependencyScope::Build {
            extractor.crate_roots.push(CrateRoot {
                directory: module_directory.clone(),
                module: module.clone(),
                name: target.name().to_owned(),
                is_library: target.is_dependency_target(),
            });
        }
        extractor.walk_source(
            source.path(),
            source.identifier(),
            module,
            module_directory,
            Declaration::CRATE_ROOT,
        );
    }
    extractor.read_unreached_files();

    let ModuleExtractor {
        mut index,
        unparsed_modules,
        excluded_modules,
        references,
        diagnostics,
        ignored_declarations,
        test_modules,
        mut test_files,
        walked_files,
        ..
    } = extractor;
    for (module, source) in excluded_modules {
        index.entry(module).or_insert(source);
    }
    // A file that another declaration reads as production code stays.
    test_files.retain(|file| !walked_files.contains(file));
    let references = references
        .into_iter()
        .filter(|reference| !declares_test_module(reference, &test_modules))
        .map(|mut reference| {
            reference.ignored =
                ignored_declarations
                    .get(&reference.source)
                    .is_some_and(|directives| {
                        directives.ignores(reference.declaration, &reference.rendered_path())
                    });
            reference
        })
        .collect();

    RawDependencyExtraction {
        index,
        unparsed_modules,
        references,
        diagnostics,
        test_files,
    }
}

/// Returns whether a reference is the `mod` declaration of a module that compiles only for tests,
/// as the declaration of a file that starts with `#![cfg(test)]` is.
fn declares_test_module(reference: &RawReference, test_modules: &BTreeSet<LogicalModule>) -> bool {
    reference.kind == ImportKind::Mod
        && reference
            .segments
            .first()
            .is_some_and(|first| first == "crate")
        && test_modules.contains(&LogicalModule {
            segments: reference.segments[1..].to_vec(),
            ..reference.module.clone()
        })
}

struct ModuleExtractor<'a> {
    project: &'a CargoProject,
    available: BTreeMap<PathBuf, String>,
    index: BTreeMap<LogicalModule, String>,
    unparsed_modules: BTreeMap<LogicalModule, ExtractionDiagnostic>,
    excluded_modules: BTreeMap<LogicalModule, String>,
    references: Vec<RawReference>,
    diagnostics: Vec<ExtractionDiagnostic>,
    active_files: Vec<PathBuf>,
    ignored_declarations: BTreeMap<String, IgnoredDeclarations>,
    /// Modules whose first declaration depends on `cfg`.
    conditional_modules: BTreeSet<LogicalModule>,
    /// Files read as another file of an already known module, with that module.
    alternatives: BTreeSet<(LogicalModule, String)>,
    /// How many alternative files are being read, one inside the other.
    alternative_depth: usize,
    /// Every file that a `mod` declaration or a crate root leads to.
    reached: BTreeSet<String>,
    /// How many files that no `mod` declaration reaches are being read, one inside the other.
    unreached_depth: usize,
    crate_roots: Vec<CrateRoot>,
    /// Whether the code that production targets compile only for tests is read.
    include_test_code: bool,
    /// Modules that production targets compile only for tests, which are left out.
    test_modules: BTreeSet<LogicalModule>,
    /// The files of those modules.
    test_files: BTreeSet<String>,
    /// Every file whose items are read.
    walked_files: BTreeSet<String>,
    /// The root modules of the crates that define a `macro_rules!` macro whose transcriber
    /// declares a module file, as serde's `crate_root!` does.
    macro_declaring_crates: BTreeSet<LogicalModule>,
}

/// The root module of a crate and the directory its `mod` declarations start from.
struct CrateRoot {
    directory: PathBuf,
    module: LogicalModule,
    name: String,
    is_library: bool,
}

/// Where a module is declared.
#[derive(Clone, Copy)]
struct Declaration {
    /// The line of the `mod` declaration, which a crate root has none of.
    line: Option<usize>,
    /// Whether the declaration is in the input of a macro call, as in `cfg_rt! { mod runtime; }`.
    in_macro: bool,
    /// Whether the declaration or its file depends on `cfg`: it is in a macro call, carries a
    /// `#[cfg]` attribute or picks its file with `#[cfg_attr(.., path = "..")]`.
    conditional: bool,
}

impl Declaration {
    const CRATE_ROOT: Self = Self {
        line: None,
        in_macro: false,
        conditional: false,
    };
}

/// How the items being walked are written.
#[derive(Clone, Copy)]
struct ItemContext {
    /// Whether the items are in an inline module, `mod name { .. }`, from where a `#[path]`
    /// attribute starts.
    inside_inline_module: bool,
    /// Whether the items are in the file itself or in the input of a macro call.
    origin: ReferenceOrigin,
}

impl ItemContext {
    const FILE: Self = Self {
        inside_inline_module: false,
        origin: ReferenceOrigin::Source,
    };

    const fn in_macro(self) -> bool {
        matches!(self.origin, ReferenceOrigin::MacroInput)
    }
}

/// What registering a module and its file found.
enum Registration {
    /// The module is new.
    New,
    /// The module is known with this file already.
    Known,
    /// The module is known with another file, and one of the declarations depends on `cfg`, as
    /// when `cfg_if!` picks one file for each platform. The file is read for its references, while
    /// paths to the module keep leading to the first file.
    Alternative,
    /// The module is known with another file.
    Conflict,
}

impl ModuleExtractor<'_> {
    fn walk_source(
        &mut self,
        path: &Path,
        source: &str,
        module: LogicalModule,
        module_directory: PathBuf,
        declaration: Declaration,
    ) {
        self.reached.insert(source.to_owned());
        if self.active_files.iter().any(|active| active == path) {
            self.push_diagnostic(ExtractionDiagnostic::new(
                source,
                declaration.line,
                ExtractionDiagnosticKind::ModuleCycle,
                Some(module.segments.join("::")),
                vec![source.to_owned()],
                None,
            ));
            return;
        }
        match self.register_module(&module, source, declaration) {
            Registration::New => self.read_source(
                path,
                source,
                &module,
                &module_directory,
                declaration.line,
                true,
            ),
            Registration::Alternative => {
                if self
                    .alternatives
                    .insert((module.clone(), source.to_owned()))
                {
                    self.alternative_depth += 1;
                    self.read_source(
                        path,
                        source,
                        &module,
                        &module_directory,
                        declaration.line,
                        false,
                    );
                    self.alternative_depth -= 1;
                }
            }
            Registration::Known | Registration::Conflict => {}
        }
    }

    /// Reads and walks the file of a module. A file that cannot be read or parsed marks the module
    /// as unparsed, unless the file is an alternative one.
    fn read_source(
        &mut self,
        path: &Path,
        source: &str,
        module: &LogicalModule,
        module_directory: &Path,
        declaration_line: Option<usize>,
        marks_module: bool,
    ) {
        match parse_source(path) {
            Ok((contents, parsed)) => {
                self.walk_file(path, source, module, module_directory, &contents, &parsed);
            }
            Err(failure) => {
                let (kind, line) = match failure.line {
                    Some(line) => (ExtractionDiagnosticKind::ParseFile, Some(line)),
                    None => (ExtractionDiagnosticKind::ReadFile, declaration_line),
                };
                let diagnostic = ExtractionDiagnostic::new(
                    source,
                    line,
                    kind,
                    None,
                    Vec::new(),
                    Some(failure.detail),
                );
                if marks_module && self.unreached_depth == 0 {
                    self.unparsed_modules
                        .insert(module.clone(), diagnostic.clone());
                }
                self.push_diagnostic(diagnostic);
            }
        }
    }

    fn walk_file(
        &mut self,
        path: &Path,
        source: &str,
        module: &LogicalModule,
        module_directory: &Path,
        contents: &str,
        parsed: &syn::File,
    ) {
        // `#![cfg(test)]` at the top of a file makes the whole module test code.
        if self.test_code(module) == TestCode::Skip && is_test_only(&parsed.attrs) {
            self.test_modules.insert(module.clone());
            self.test_files.insert(source.to_owned());
            if self
                .index
                .get(module)
                .is_some_and(|indexed| indexed == source)
            {
                self.index.remove(module);
            }
            return;
        }
        self.walked_files.insert(source.to_owned());
        self.ignored_declarations
            .entry(source.to_owned())
            .or_insert_with(|| IgnoredDeclarations::from_source(contents, parsed));

        self.active_files.push(path.to_path_buf());
        self.walk_items(
            &parsed.items,
            path,
            source,
            module,
            module_directory,
            ItemContext::FILE,
        );
        self.active_files.pop();
    }

    /// Reports a diagnostic, which does not keep rules from being checked while a file that no
    /// `mod` declaration reaches is read.
    fn push_diagnostic(&mut self, diagnostic: ExtractionDiagnostic) {
        if self.unreached_depth > 0 {
            self.diagnostics.push(diagnostic.in_unreached_file());
        } else {
            self.diagnostics.push(diagnostic);
        }
    }

    /// Reads every file that no `mod` declaration reached as the module its location names, when
    /// its crate defines a `macro_rules!` macro that declares modules, and reports each such file
    /// with an unreached-file diagnostic. Shallower files go first, so that a `mod.rs` file leads
    /// to the files it declares.
    fn read_unreached_files(&mut self) {
        let mut unreached = self
            .available
            .iter()
            .filter(|(_, identifier)| !self.reached.contains(*identifier))
            .map(|(path, identifier)| (path.clone(), identifier.clone()))
            .collect::<Vec<_>>();
        // A `mod.rs` file is as deep as the module it is the file of.
        unreached.sort_by_cached_key(|(path, identifier)| {
            let is_mod_file = path.file_name().is_some_and(|name| name == "mod.rs");
            (
                path.components().count() - usize::from(is_mod_file),
                identifier.clone(),
            )
        });
        for (path, identifier) in unreached {
            if self.reached.contains(&identifier) {
                continue;
            }
            let (subject, detail) = match self.read_unreached_file(&path, &identifier) {
                // A file below a module that compiles only for tests is test code too.
                Ok(None) => {
                    self.test_files.insert(identifier);
                    continue;
                }
                Ok(Some((module, name))) => {
                    let module_path = module_path(&module.segments);
                    (
                        Some(module.segments.join("::")),
                        format!(
                            "no mod declaration reaches the file, so it is read by its location as {module_path} of crate {name}"
                        ),
                    )
                }
                Err(reason) => (
                    None,
                    format!("no mod declaration reaches the file and {reason}, so it is not read"),
                ),
            };
            self.push_diagnostic(ExtractionDiagnostic::new(
                identifier,
                None,
                ExtractionDiagnosticKind::UnreachedFile,
                subject,
                Vec::new(),
                Some(detail),
            ));
        }
    }

    /// Reads a file that no `mod` declaration reached as the module that its location names in
    /// the crate whose root directory is closest, and returns the module and crate, or `None` for
    /// a file in a module that compiles only for tests.
    ///
    /// Only a crate that defines a `macro_rules!` macro that declares modules reads such a file.
    /// In any other crate no declaration can lead to the file, so rustc never compiles it either.
    fn read_unreached_file(
        &mut self,
        path: &Path,
        identifier: &str,
    ) -> Result<Option<(LogicalModule, String)>, String> {
        let root = self.owning_crate_root(path)?;
        let relative = path
            .strip_prefix(&root.directory)
            .map_err(|_| "no crate root's directory contains it".to_owned())?;
        let mut segments = relative
            .components()
            .map(|component| component.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        if let Some(last) = segments.last_mut() {
            if let Some(stem) = last.strip_suffix(".rs") {
                *last = stem.to_owned();
            }
        }
        if segments.len() > 1 && segments.last().is_some_and(|last| last == "mod") {
            segments.pop();
        }
        let segments = segments
            .iter()
            .map(|segment| {
                module_name(segment).ok_or_else(|| format!("{segment} is no module name"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let in_test_module = (0..=segments.len()).any(|length| {
            self.test_modules.contains(&LogicalModule {
                segments: segments[..length].to_vec(),
                ..root.module.clone()
            })
        });
        if in_test_module {
            return Ok(None);
        }
        // The declarations of a module that does not parse are unknown, so whatever is below it
        // stays unknown too, and paths through it keep blocking rules.
        for length in 0..segments.len() {
            let ancestor = LogicalModule {
                segments: segments[..length].to_vec(),
                ..root.module.clone()
            };
            if self.unparsed_modules.contains_key(&ancestor) {
                return Err(format!(
                    "{} around it cannot be parsed",
                    module_path(&ancestor.segments)
                ));
            }
        }
        if !self.macro_declaring_crates.contains(&root.module) {
            return Err(format!(
                "no macro_rules! macro of crate {} declares a module",
                root.name
            ));
        }
        let module = LogicalModule {
            segments,
            ..root.module.clone()
        };
        let name = root.name.clone();
        if let Some(existing) = self.index.get(&module) {
            return Err(format!(
                "{} is read from {existing}",
                module_path(&module.segments)
            ));
        }
        let (contents, parsed) = parse_source(path)
            .map_err(|failure| format!("it does not parse: {}", failure.detail))?;

        self.reached.insert(identifier.to_owned());
        self.index.insert(module.clone(), identifier.to_owned());
        self.unreached_depth += 1;
        self.walk_file(
            path,
            identifier,
            &module,
            &module_directory_for_file(path),
            &contents,
            &parsed,
        );
        self.unreached_depth -= 1;
        Ok(Some((module, name)))
    }

    /// Returns the crate root whose directory is the closest one around `path`, preferring a
    /// library to the other crates in the same directory.
    fn owning_crate_root(&self, path: &Path) -> Result<&CrateRoot, String> {
        let around = self
            .crate_roots
            .iter()
            .filter(|root| path.starts_with(&root.directory))
            .collect::<Vec<_>>();
        let Some(depth) = around
            .iter()
            .map(|root| root.directory.components().count())
            .max()
        else {
            return Err("no crate root's directory contains it".to_owned());
        };
        let closest = around
            .into_iter()
            .filter(|root| root.directory.components().count() == depth)
            .collect::<Vec<_>>();
        let libraries = closest
            .iter()
            .copied()
            .filter(|root| root.is_library)
            .collect::<Vec<_>>();
        match (closest.as_slice(), libraries.as_slice()) {
            ([root], _) | (_, [root]) => Ok(root),
            _ => {
                let mut names = closest
                    .iter()
                    .map(|root| root.name.as_str())
                    .collect::<Vec<_>>();
                names.sort_unstable();
                names.dedup();
                Err(format!("the crates {} could each own it", names.join(", ")))
            }
        }
    }

    fn register_module(
        &mut self,
        module: &LogicalModule,
        source: &str,
        declaration: Declaration,
    ) -> Registration {
        let Some(existing) = self.index.get(module) else {
            self.index.insert(module.clone(), source.to_owned());
            if declaration.conditional {
                self.conditional_modules.insert(module.clone());
            }
            return Registration::New;
        };
        if existing == source {
            return Registration::Known;
        }
        if self.is_alternative(module, declaration) {
            return Registration::Alternative;
        }
        self.push_diagnostic(ExtractionDiagnostic::new(
            source,
            declaration.line,
            ExtractionDiagnosticKind::AmbiguousModule,
            Some(module.segments.join("::")),
            vec![existing.clone(), source.to_owned()],
            None,
        ));
        Registration::Conflict
    }

    /// Returns whether another file for a known module is a `cfg` alternative: one of the two
    /// declarations depends on `cfg`, or an alternative file declares the module. Two declarations
    /// that do not depend on `cfg` cannot both compile, so they stay ambiguous.
    fn is_alternative(&self, module: &LogicalModule, declaration: Declaration) -> bool {
        declaration.conditional
            || self.alternative_depth > 0
            || self.conditional_modules.contains(module)
    }

    /// Returns whether the code that this module's target compiles only for tests is read. Test,
    /// example and benchmark targets are read whole.
    fn test_code(&self, module: &LogicalModule) -> TestCode {
        if self.include_test_code || module.dependency_scope == CargoDependencyScope::Development {
            TestCode::Read
        } else {
            TestCode::Skip
        }
    }

    fn walk_items(
        &mut self,
        items: &[Item],
        source_path: &Path,
        source: &str,
        module: &LogicalModule,
        module_directory: &Path,
        context: ItemContext,
    ) {
        let test_code = self.test_code(module);
        for item in items {
            if test_code == TestCode::Skip && is_test_only(item_attributes(item)) {
                self.skip_test_item(item, source_path, module, module_directory, context);
                continue;
            }
            match item {
                Item::Mod(item_mod) => self.walk_module_item(
                    item_mod,
                    source_path,
                    source,
                    module,
                    module_directory,
                    context,
                ),
                Item::Use(item_use) => {
                    self.collect_attributes(&item_use.attrs, source, module, context.origin);
                    self.collect_use(item_use, source, module, context.origin);
                }
                Item::ExternCrate(item_extern) => {
                    self.collect_attributes(&item_extern.attrs, source, module, context.origin);
                    self.collect_extern_crate(item_extern, source, module, context.origin);
                }
                Item::Macro(item_macro) => {
                    if defines_module_declaring_macro(item_macro) {
                        self.macro_declaring_crates.insert(LogicalModule {
                            segments: Vec::new(),
                            ..module.clone()
                        });
                    }
                    if let Some(macro_items) = module_items_in_macro(item_macro) {
                        // Items in the input of a macro call that declares modules, as tokio's
                        // `cfg_rt! { pub mod runtime; }` does, are items of this module.
                        let references = references_in_macro_call(item_macro, context.origin);
                        self.push_references(references, source, module, false);
                        self.walk_items(
                            &macro_items,
                            source_path,
                            source,
                            module,
                            module_directory,
                            ItemContext {
                                origin: ReferenceOrigin::MacroInput,
                                ..context
                            },
                        );
                    } else {
                        let references = references_in_item(item, context.origin, test_code);
                        self.push_references(references, source, module, true);
                    }
                }
                item => {
                    let references = references_in_item(item, context.origin, test_code);
                    self.push_references(references, source, module, true);
                }
            }
        }
    }

    /// Leaves out an item that compiles only for tests with the modules it declares, also those
    /// that a macro call declares, as `#[cfg(test)] cfg_if! { if #[cfg(unix)] { mod unix_tests; } }`
    /// does.
    fn skip_test_item(
        &mut self,
        item: &Item,
        source_path: &Path,
        module: &LogicalModule,
        module_directory: &Path,
        context: ItemContext,
    ) {
        match item {
            Item::Mod(item_mod) => {
                self.skip_test_module(item_mod, source_path, module, module_directory, context);
            }
            Item::Macro(item_macro) => {
                for macro_item in module_items_in_macro(item_macro).unwrap_or_default() {
                    self.skip_test_item(
                        &macro_item,
                        source_path,
                        module,
                        module_directory,
                        context,
                    );
                }
            }
            _ => {}
        }
    }

    /// Leaves out a module that compiles only for tests, such as `#[cfg(test)] mod tests;`, with
    /// each file it can be read from, so that no file below it is read by its location either.
    fn skip_test_module(
        &mut self,
        item: &ItemMod,
        source_path: &Path,
        module: &LogicalModule,
        module_directory: &Path,
        context: ItemContext,
    ) {
        let mut segments = module.segments.clone();
        segments.push(item.ident.to_string());
        self.test_modules.insert(LogicalModule {
            segments,
            ..module.clone()
        });
        if item.content.is_some() {
            return;
        }
        let mut candidates = match literal_path_attribute(&item.attrs) {
            Some(relative) => vec![attributed_path(
                &relative,
                source_path,
                module_directory,
                context,
            )],
            None => {
                let file_name = item.ident.unraw().to_string();
                vec![
                    module_directory.join(format!("{file_name}.rs")),
                    module_directory.join(&file_name).join("mod.rs"),
                ]
            }
        };
        candidates.extend(
            conditional_path_attributes(&item.attrs)
                .iter()
                .map(|relative| attributed_path(relative, source_path, module_directory, context)),
        );
        for candidate in candidates {
            if let Some(identifier) = self.available.get(&candidate) {
                self.reached.insert(identifier.clone());
                self.test_files.insert(identifier.clone());
            }
        }
    }

    fn push_references(
        &mut self,
        references: Vec<VisitedReference>,
        source: &str,
        module: &LogicalModule,
        keeps_bindings: bool,
    ) {
        for reference in references {
            self.references.push(RawReference {
                source: source.to_owned(),
                module: module.clone(),
                segments: reference.segments,
                leading_colon: reference.leading_colon,
                kind: reference.kind,
                line: reference.line,
                column: reference.column,
                binding: reference.binding.filter(|_| keeps_bindings),
                declaration: reference.declaration,
                ignored: false,
                origin: reference.origin,
                written: reference.written,
            });
        }
    }

    fn walk_module_item(
        &mut self,
        item: &ItemMod,
        source_path: &Path,
        source: &str,
        module: &LogicalModule,
        module_directory: &Path,
        context: ItemContext,
    ) {
        self.collect_attributes(&item.attrs, source, module, context.origin);
        let line = item.span().start().line.max(1);
        let name = item.ident.to_string();
        let mut child_segments = module.segments.clone();
        child_segments.push(name.clone());
        let child_module = LogicalModule {
            package: module.package.clone(),
            dependency_scope: module.dependency_scope,
            target: module.target.clone(),
            segments: child_segments,
        };
        let conditional_paths = conditional_path_attributes(&item.attrs);
        let declaration = Declaration {
            line: Some(line),
            in_macro: context.in_macro(),
            conditional: context.in_macro()
                || has_cfg_attribute(&item.attrs)
                || !conditional_paths.is_empty(),
        };

        let path_attribute = self.path_attribute(&item.attrs, source, line);
        if let Some((_, inline_items)) = &item.content {
            self.push_module_reference(item, source, module, &child_module, context.origin);
            // An inline module declared once for each `cfg` has each of its bodies read.
            if matches!(
                self.register_module(&child_module, source, declaration),
                Registration::Conflict
            ) {
                return;
            }
            let child_directory = match path_attribute {
                PathAttribute::Literal(path) => source_path
                    .parent()
                    .map_or_else(PathBuf::new, |parent| parent.join(path)),
                PathAttribute::Absent | PathAttribute::Invalid => module_directory.join(&name),
            };
            self.walk_items(
                inline_items,
                source_path,
                source,
                &child_module,
                &child_directory,
                ItemContext {
                    inside_inline_module: true,
                    ..context
                },
            );
            return;
        }
        if matches!(path_attribute, PathAttribute::Invalid) {
            self.push_module_reference(item, source, module, &child_module, context.origin);
            return;
        }

        let attributed =
            |relative: &Path| attributed_path(relative, source_path, module_directory, context);
        let mut candidates = match &path_attribute {
            PathAttribute::Literal(relative) => vec![attributed(relative)],
            PathAttribute::Absent | PathAttribute::Invalid => {
                let file_name = item.ident.unraw().to_string();
                vec![
                    module_directory.join(format!("{file_name}.rs")),
                    module_directory.join(&file_name).join("mod.rs"),
                ]
            }
        };
        let named_by_path_attribute = matches!(path_attribute, PathAttribute::Literal(_));
        let matches = candidates
            .iter()
            .filter_map(|candidate| self.module_file(candidate, named_by_path_attribute))
            .collect::<Vec<_>>();
        if matches.len() > 1 {
            self.push_module_reference(item, source, module, &child_module, context.origin);
            self.push_diagnostic(ExtractionDiagnostic::new(
                source,
                Some(line),
                ExtractionDiagnosticKind::AmbiguousModule,
                Some(name),
                matches.into_iter().map(|file| file.identifier).collect(),
                None,
            ));
            return;
        }
        // Each `#[cfg_attr(.., path = "..")]` names the file for some `cfg`, so every file named
        // is read, as are the files of every `cfg_if!` branch.
        let mut files = matches;
        for relative in &conditional_paths {
            let candidate = attributed(relative);
            if let Some(file) = self.module_file(&candidate, true) {
                if !files
                    .iter()
                    .any(|known| known.identifier == file.identifier)
                {
                    files.push(file);
                }
            }
            candidates.push(candidate);
        }

        let Some(first) = files.first() else {
            if let Some(excluded) = candidates
                .iter()
                .find_map(|candidate| self.excluded_module_source(candidate))
            {
                self.push_module_reference(item, source, module, &child_module, context.origin);
                // Retain the module prefix without reading the excluded file. This keeps
                // qualified references from falling back to an included parent module.
                self.excluded_modules
                    .entry(child_module)
                    .or_insert(excluded);
            } else if !declaration.in_macro {
                // A macro can drop or rewrite the declarations in its input, so only a
                // declaration outside macro calls needs its file.
                self.push_module_reference(item, source, module, &child_module, context.origin);
                self.push_diagnostic(ExtractionDiagnostic::new(
                    source,
                    Some(line),
                    ExtractionDiagnosticKind::MissingModule,
                    Some(name),
                    candidates.iter().map(|path| display_path(path)).collect(),
                    None,
                ));
            }
            return;
        };
        // The module path leads to the first file, so an alternative file gets no `mod`
        // reference that would lead there.
        let alternative = self
            .index
            .get(&child_module)
            .is_some_and(|existing| *existing != first.identifier)
            && self.is_alternative(&child_module, declaration);
        if !alternative {
            self.push_module_reference(item, source, module, &child_module, context.origin);
        }
        for file in &files {
            self.walk_source(
                &file.path,
                &file.identifier,
                child_module.clone(),
                file.module_directory.clone(),
                declaration,
            );
        }
    }

    /// Returns the source file at `candidate`, with the directory its own `mod` declarations
    /// start from.
    fn module_file(&self, candidate: &Path, named_by_path_attribute: bool) -> Option<ModuleFile> {
        let identifier = self.available.get(candidate)?.clone();
        // rustc reads a file named by a `#[path]` attribute like a `mod.rs` file, so the modules
        // it declares are its siblings.
        let module_directory = if named_by_path_attribute {
            candidate
                .parent()
                .map_or_else(PathBuf::new, Path::to_path_buf)
        } else {
            module_directory_for_file(candidate)
        };
        Some(ModuleFile {
            path: candidate.to_path_buf(),
            identifier,
            module_directory,
        })
    }

    /// Records a `mod` declaration as a reference from the declaring file to the module.
    fn push_module_reference(
        &mut self,
        item: &ItemMod,
        source: &str,
        module: &LogicalModule,
        child_module: &LogicalModule,
        origin: ReferenceOrigin,
    ) {
        let name = item.ident.to_string();
        let mut absolute_path = vec!["crate".to_owned()];
        absolute_path.extend(child_module.segments.iter().cloned());
        let (line, column) = item_position(&item.vis, item.mod_token.span);
        self.references.push(RawReference {
            source: source.to_owned(),
            module: module.clone(),
            segments: absolute_path,
            leading_colon: false,
            kind: ImportKind::Mod,
            line,
            column,
            binding: Some(name.clone()),
            declaration: Some(DeclarationSpan::new(item.span())),
            ignored: false,
            origin,
            written: format!("{}mod {name}", written_visibility(&item.vis)),
        });
    }

    fn excluded_module_source(&self, path: &Path) -> Option<String> {
        let identifier = workspace_identifier(self.project.root(), path)?;
        (self.project.excludes_source(&identifier)
            && fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file()))
        .then_some(identifier)
    }

    fn collect_use(
        &mut self,
        item: &ItemUse,
        source: &str,
        module: &LogicalModule,
        origin: ReferenceOrigin,
    ) {
        let kind = if matches!(item.vis, Visibility::Inherited) {
            ImportKind::Use
        } else {
            ImportKind::PubUse
        };
        let (line, column) = item_position(&item.vis, item.use_token.span);
        for flattened in flatten_use_tree(&item.tree) {
            let written = written_use(item, &flattened);
            self.references.push(RawReference {
                source: source.to_owned(),
                module: module.clone(),
                segments: flattened.segments,
                leading_colon: item.leading_colon.is_some(),
                kind,
                line,
                column,
                binding: flattened.binding,
                declaration: Some(DeclarationSpan::new(item.span())),
                ignored: false,
                origin,
                written,
            });
        }
    }

    fn collect_extern_crate(
        &mut self,
        item: &ItemExternCrate,
        source: &str,
        module: &LogicalModule,
        origin: ReferenceOrigin,
    ) {
        let (line, column) = item_position(&item.vis, item.extern_token.span);
        self.references.push(RawReference {
            source: source.to_owned(),
            module: module.clone(),
            segments: vec![item.ident.to_string()],
            leading_colon: false,
            kind: ImportKind::ExternCrate,
            line,
            column,
            binding: Some(
                item.rename
                    .as_ref()
                    .map_or_else(|| item.ident.to_string(), |(_, rename)| rename.to_string()),
            ),
            declaration: Some(DeclarationSpan::new(item.span())),
            ignored: false,
            origin,
            written: written_extern_crate(item),
        });
    }

    fn collect_attributes(
        &mut self,
        attributes: &[Attribute],
        source: &str,
        module: &LogicalModule,
        origin: ReferenceOrigin,
    ) {
        let references = references_in_attributes(attributes, origin);
        self.push_references(references, source, module, false);
    }

    fn path_attribute(
        &mut self,
        attributes: &[Attribute],
        source: &str,
        line: usize,
    ) -> PathAttribute {
        let Some(attribute) = attributes
            .iter()
            .find(|attribute| attribute.path().is_ident("path"))
        else {
            return PathAttribute::Absent;
        };
        if let Meta::NameValue(name_value) = &attribute.meta {
            if let Expr::Lit(expression) = &name_value.value {
                if let Lit::Str(path) = &expression.lit {
                    return PathAttribute::Literal(PathBuf::from(path.value()));
                }
            }
        }

        self.push_diagnostic(ExtractionDiagnostic::new(
            source,
            Some(line),
            ExtractionDiagnosticKind::InvalidPathAttribute,
            Some("path".to_owned()),
            Vec::new(),
            None,
        ));
        PathAttribute::Invalid
    }
}

enum PathAttribute {
    Absent,
    Literal(PathBuf),
    Invalid,
}

/// Returns the path that a `#[path = "..."]` attribute names, if it names one.
fn literal_path_attribute(attributes: &[Attribute]) -> Option<PathBuf> {
    let attribute = attributes
        .iter()
        .find(|attribute| attribute.path().is_ident("path"))?;
    let Meta::NameValue(name_value) = &attribute.meta else {
        return None;
    };
    let Expr::Lit(expression) = &name_value.value else {
        return None;
    };
    let Lit::Str(path) = &expression.lit else {
        return None;
    };
    Some(PathBuf::from(path.value()))
}

/// Returns the file that a `#[path]` attribute names. The path starts where the declaring file
/// is, or in the directory of the inline module around the declaration.
fn attributed_path(
    relative: &Path,
    source_path: &Path,
    module_directory: &Path,
    context: ItemContext,
) -> PathBuf {
    let candidate = if context.inside_inline_module {
        module_directory.join(relative)
    } else {
        source_path
            .parent()
            .map_or_else(|| relative.to_path_buf(), |parent| parent.join(relative))
    };
    canonical_if_existing(candidate)
}

/// A source file found for a `mod` declaration.
struct ModuleFile {
    path: PathBuf,
    identifier: String,
    /// The directory from which the `mod` declarations of the file start.
    module_directory: PathBuf,
}

fn has_cfg_attribute(attributes: &[Attribute]) -> bool {
    attributes
        .iter()
        .any(|attribute| attribute.path().is_ident("cfg"))
}

/// Returns the files that `#[cfg_attr(predicate, path = "..")]` attributes name, also when
/// `cfg_attr` attributes nest.
fn conditional_path_attributes(attributes: &[Attribute]) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for attribute in attributes {
        if attribute.path().is_ident("cfg_attr") {
            if let Meta::List(list) = &attribute.meta {
                if nests_too_deeply(&list.tokens) {
                    continue;
                }
                if let Ok(metas) =
                    list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                {
                    collect_conditional_paths(metas.iter().skip(1), &mut paths);
                }
            }
        }
    }
    paths
}

fn collect_conditional_paths<'a>(metas: impl Iterator<Item = &'a Meta>, paths: &mut Vec<PathBuf>) {
    for meta in metas {
        match meta {
            Meta::NameValue(name_value) if name_value.path.is_ident("path") => {
                if let Expr::Lit(expression) = &name_value.value {
                    if let Lit::Str(path) = &expression.lit {
                        paths.push(PathBuf::from(path.value()));
                    }
                }
            }
            Meta::List(list) if list.path.is_ident("cfg_attr") => {
                if let Ok(nested) =
                    list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                {
                    collect_conditional_paths(nested.iter().skip(1), paths);
                }
            }
            _ => {}
        }
    }
}

/// Why a source file could not be read or parsed, with the line of a syntax error.
struct SourceFailure {
    line: Option<usize>,
    detail: String,
}

fn parse_source(path: &Path) -> Result<(String, syn::File), SourceFailure> {
    let contents = fs::read_to_string(path).map_err(|error| SourceFailure {
        line: None,
        detail: error.to_string(),
    })?;
    let parsed = syn::parse_file(&contents).map_err(|error| SourceFailure {
        line: Some(error.span().start().line.max(1)),
        detail: error.to_string(),
    })?;
    Ok((contents, parsed))
}

/// Returns a file or directory name as a module name, as a raw identifier such as `r#match` for a
/// keyword, or `None` when no module can have the name.
fn module_name(name: &str) -> Option<String> {
    if syn::parse_str::<syn::Ident>(name).is_ok() {
        return Some(name.to_owned());
    }
    let raw = format!("r#{name}");
    syn::parse_str::<syn::Ident>(&raw).is_ok().then_some(raw)
}

fn module_path(segments: &[String]) -> String {
    let mut path = vec!["crate"];
    path.extend(segments.iter().map(String::as_str));
    path.join("::")
}

fn canonical_if_existing(path: PathBuf) -> PathBuf {
    match fs::canonicalize(&path) {
        Ok(canonical) => canonical,
        Err(_) => path,
    }
}

fn module_directory_for_file(path: &Path) -> PathBuf {
    let parent = path.parent().map_or_else(PathBuf::new, Path::to_path_buf);
    if path.file_name().is_some_and(|name| name == "mod.rs") {
        return parent;
    }
    path.file_stem()
        .map_or(parent.clone(), |stem| parent.join(stem))
}

fn display_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
