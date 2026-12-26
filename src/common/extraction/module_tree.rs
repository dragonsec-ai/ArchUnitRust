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
    cargo_project::workspace_identifier,
    dependency::{LogicalModule, RawReference, ReferenceOrigin},
    ignore_directive::{DeclarationSpan, IgnoredDeclarations},
    reference_visitor::{
        VisitedReference, item_position, module_items_in_macro, nests_too_deeply,
        references_in_attributes, references_in_item, references_in_macro_call,
        written_extern_crate, written_use, written_visibility,
    },
    use_tree::flatten_use_tree,
};

pub(crate) struct RawDependencyExtraction {
    pub index: BTreeMap<LogicalModule, String>,
    pub unparsed_modules: BTreeMap<LogicalModule, ExtractionDiagnostic>,
    pub references: Vec<RawReference>,
    pub diagnostics: Vec<ExtractionDiagnostic>,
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
        extractor.walk_source(
            source.path(),
            source.identifier(),
            module,
            module_directory,
            Declaration::CRATE_ROOT,
        );
    }

    let ModuleExtractor {
        mut index,
        unparsed_modules,
        excluded_modules,
        references,
        diagnostics,
        ignored_declarations,
        ..
    } = extractor;
    for (module, source) in excluded_modules {
        index.entry(module).or_insert(source);
    }
    let references = references
        .into_iter()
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
    }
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
        if self.active_files.iter().any(|active| active == path) {
            self.diagnostics.push(ExtractionDiagnostic::new(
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
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(error) => {
                let diagnostic = ExtractionDiagnostic::new(
                    source,
                    declaration_line,
                    ExtractionDiagnosticKind::ReadFile,
                    None,
                    Vec::new(),
                    Some(error.to_string()),
                );
                if marks_module {
                    self.unparsed_modules
                        .insert(module.clone(), diagnostic.clone());
                }
                self.diagnostics.push(diagnostic);
                return;
            }
        };
        let parsed = match syn::parse_file(&contents) {
            Ok(parsed) => parsed,
            Err(error) => {
                let diagnostic = ExtractionDiagnostic::new(
                    source,
                    Some(error.span().start().line.max(1)),
                    ExtractionDiagnosticKind::ParseFile,
                    None,
                    Vec::new(),
                    Some(error.to_string()),
                );
                if marks_module {
                    self.unparsed_modules
                        .insert(module.clone(), diagnostic.clone());
                }
                self.diagnostics.push(diagnostic);
                return;
            }
        };
        self.ignored_declarations
            .entry(source.to_owned())
            .or_insert_with(|| IgnoredDeclarations::from_source(&contents, &parsed));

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
        self.diagnostics.push(ExtractionDiagnostic::new(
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

    fn walk_items(
        &mut self,
        items: &[Item],
        source_path: &Path,
        source: &str,
        module: &LogicalModule,
        module_directory: &Path,
        context: ItemContext,
    ) {
        for item in items {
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
                        let references = references_in_item(item, context.origin);
                        self.push_references(references, source, module, true);
                    }
                }
                item => {
                    let references = references_in_item(item, context.origin);
                    self.push_references(references, source, module, true);
                }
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

        // A file named by a `#[path]` attribute starts where the declaring file is, or the
        // directory of the inline module around the declaration.
        let attributed = |relative: &Path| {
            let candidate = if context.inside_inline_module {
                module_directory.join(relative)
            } else {
                source_path
                    .parent()
                    .map_or_else(|| relative.to_path_buf(), |parent| parent.join(relative))
            };
            canonical_if_existing(candidate)
        };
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
            self.diagnostics.push(ExtractionDiagnostic::new(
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
                self.diagnostics.push(ExtractionDiagnostic::new(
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

        self.diagnostics.push(ExtractionDiagnostic::new(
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
