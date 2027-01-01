use std::mem;

use proc_macro2::{Delimiter, Ident, Spacing, Span, TokenStream, TokenTree};
use syn::{
    Arm, Attribute, Block, Expr, Field, File, ImplItem, Item, ItemExternCrate, ItemMacro, ItemUse,
    Local, Macro, Meta, Path, Stmt, StmtMacro, Token, TraitItem, Type, Variant, Visibility,
    parse::{ParseStream, Parser},
    punctuated::Punctuated,
    spanned::Spanned,
    visit::{self, Visit},
};

use super::{
    ImportKind,
    dependency::ReferenceOrigin,
    ignore_directive::DeclarationSpan,
    test_code::{
        TestCode, impl_item_attributes, is_test_only, item_attributes, trait_item_attributes,
    },
    use_tree::{FlattenedUse, flatten_use_tree},
};

/// Macros whose input is no code to depend on: text, file contents, environment values and code
/// templates for another crate.
const NON_CODE_MACROS: [&str; 12] = [
    "compile_error",
    "concat",
    "concat_idents",
    "env",
    "include_bytes",
    "include_str",
    "option_env",
    "parse_quote",
    "parse_quote_spanned",
    "quote",
    "quote_spanned",
    "stringify",
];

/// Attributes whose arguments never name a dependency, such as lint names like `clippy::all`.
const INERT_ATTRIBUTES: [&str; 7] = ["allow", "cfg", "deny", "doc", "expect", "forbid", "warn"];

/// Words that cannot be a path segment, apart from `crate`, `self`, `Self` and `super`.
///
/// `gen` is missing on purpose: before edition 2024 it is an ordinary name, and from edition 2024
/// on it cannot be followed by `::`.
const KEYWORDS: [&str; 44] = [
    "as", "async", "await", "become", "box", "break", "const", "do", "dyn", "else", "enum",
    "extern", "false", "final", "fn", "for", "if", "impl", "in", "let", "loop", "macro", "match",
    "mod", "move", "mut", "priv", "pub", "ref", "return", "static", "struct", "trait", "true",
    "try", "type", "typeof", "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// Stands for `$crate` while a `use` declaration of a transcriber is parsed.
const DOLLAR_CRATE: &str = "__archunit_dollar_crate";

/// How deeply delimited groups may nest in macro input, a `macro_rules!` body or attribute
/// arguments for them to be read.
///
/// `syn` parses and visits such input recursively. In a debug build, about 60 nested functions or
/// 140 nested arrays exhaust the 2 MiB stack of a test thread, while macro input in real code
/// rarely nests more than a dozen levels. Deeper input is skipped like input that does not parse.
const MAX_INPUT_NESTING: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VisitedReference {
    pub segments: Vec<String>,
    pub leading_colon: bool,
    pub kind: ImportKind,
    pub line: usize,
    pub column: usize,
    pub declaration: Option<DeclarationSpan>,
    pub origin: ReferenceOrigin,
    pub written: String,
    /// The name an import binds in its module, for an import that a module-level macro such as
    /// `cfg_if!` declares.
    pub binding: Option<String>,
}

/// Returns the references in a module-level item written where `origin` says: in the file itself
/// or in the input of a macro call that declares modules. With [`TestCode::Skip`], nested items,
/// fields, variants, statements and match arms that compile only for tests are left out.
pub(crate) fn references_in_item(
    item: &Item,
    origin: ReferenceOrigin,
    test_code: TestCode,
) -> Vec<VisitedReference> {
    let mut visitor = ReferenceVisitor {
        origin,
        module_level: matches!(item, Item::Macro(_)),
        test_code,
        ..ReferenceVisitor::default()
    };
    visitor.visit_item(item);
    visitor.references
}

pub(crate) fn references_in_attributes(
    attributes: &[Attribute],
    origin: ReferenceOrigin,
) -> Vec<VisitedReference> {
    let mut visitor = ReferenceVisitor {
        origin,
        ..ReferenceVisitor::default()
    };
    for attribute in attributes {
        visitor.visit_attribute(attribute);
    }
    visitor.references
}

/// Returns the references in the attributes and the path of a module-level macro call, without
/// those in its input.
pub(crate) fn references_in_macro_call(
    item: &ItemMacro,
    origin: ReferenceOrigin,
) -> Vec<VisitedReference> {
    let mut visitor = ReferenceVisitor {
        origin,
        ..ReferenceVisitor::default()
    };
    for attribute in &item.attrs {
        visitor.visit_attribute(attribute);
    }
    if !calls_exported_macro(&item.mac.path) {
        visitor.record_path(&item.mac.path, ImportKind::MacroReference);
    }
    visitor.references
}

/// Returns the items in the input of a module-level macro call when they declare a module, as in
/// `cfg_rt! { pub mod runtime; }`, also through another macro call in the input.
///
/// The input is read as the contents of a file, inner attributes included, or else each
/// brace-delimited group in it is. The groups cover every branch of
/// `cfg_if! { if #[cfg(unix)] { mod unix; } else { mod other; } }`, since the analysis does not
/// evaluate `cfg`. Input that declares no module, input that nests too deeply and the input of
/// macros that take no code return `None`, so that it is read as macro input.
pub(crate) fn module_items_in_macro(item: &ItemMacro) -> Option<Vec<Item>> {
    let items = items_in_macro_input(&item.mac)?;
    declares_modules(&items).then_some(items)
}

/// Returns whether a module-level macro call defines a `macro_rules!` macro that declares a module
/// file in one of its transcribers, as serde's `crate_root!` declares `pub mod de;`, also when
/// the definition is in the input of another macro call. Syntax cannot follow such declarations,
/// so only the location of the module's file says which module it is.
pub(crate) fn defines_module_declaring_macro(item: &ItemMacro) -> bool {
    if item.mac.path.is_ident("macro_rules") {
        return declares_module_files(macro_rules_transcribers(item.mac.tokens.clone()));
    }
    macro_rules_bodies(&item.mac.tokens)
        .into_iter()
        .any(|body| declares_module_files(macro_rules_transcribers(body)))
}

/// Returns the one-based line and column at which an item's visibility or keyword starts.
pub(crate) fn item_position(visibility: &Visibility, keyword: Span) -> (usize, usize) {
    match visibility {
        Visibility::Inherited => span_position(keyword),
        Visibility::Public(_) | Visibility::Restricted(_) => span_position(visibility.span()),
    }
}

/// Renders a visibility as written, followed by a space, such as `pub(crate) `.
pub(crate) fn written_visibility(visibility: &Visibility) -> String {
    match visibility {
        Visibility::Inherited => String::new(),
        Visibility::Public(_) => "pub ".to_owned(),
        Visibility::Restricted(restricted) => {
            let path = written_path(&restricted.path);
            if restricted.in_token.is_some() {
                format!("pub(in {path}) ")
            } else {
                format!("pub({path}) ")
            }
        }
    }
}

/// Renders one import of a `use` declaration as written, such as `pub(crate) use tokio::sync::*`.
pub(crate) fn written_use(item: &ItemUse, flattened: &FlattenedUse) -> String {
    let leading_colon = if item.leading_colon.is_some() {
        "::"
    } else {
        ""
    };
    let visibility = written_visibility(&item.vis);
    format!("{visibility}use {leading_colon}{}", flattened.written)
}

/// Renders an `extern crate` declaration as written, such as `extern crate tokio as tk`.
pub(crate) fn written_extern_crate(item: &ItemExternCrate) -> String {
    let visibility = written_visibility(&item.vis);
    match &item.rename {
        Some((_, rename)) => format!("{visibility}extern crate {} as {rename}", item.ident),
        None => format!("{visibility}extern crate {}", item.ident),
    }
}

/// Renders a path without its generic arguments, such as `::core::mem::take`.
fn written_path(path: &Path) -> String {
    let segments = path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect::<Vec<_>>()
        .join("::");
    if path.leading_colon.is_some() {
        format!("::{segments}")
    } else {
        segments
    }
}

fn span_position(span: Span) -> (usize, usize) {
    let start = span.start();
    (start.line.max(1), start.column + 1)
}

#[derive(Default)]
struct ReferenceVisitor {
    references: Vec<VisitedReference>,
    origin: ReferenceOrigin,
    /// Whether `crate` in the transcriber being read names the crate that calls the macro, as it
    /// does in an exported macro. Only `$crate` always names the defining crate.
    call_site_crate: bool,
    /// Whether the macro or import being read is declared at module level, as the imports in a
    /// module-level `cfg_if!` are. Such imports bind names in the module.
    module_level: bool,
    /// Whether the code that compiles only for tests is read.
    test_code: TestCode,
}

impl ReferenceVisitor {
    /// Returns whether these attributes leave out what they are attached to, as test code that
    /// is not read.
    fn skips(&self, attributes: &[Attribute]) -> bool {
        self.test_code == TestCode::Skip && is_test_only(attributes)
    }
}

impl ReferenceVisitor {
    /// Runs `visit` with its references attributed to `origin`, unless the enclosing origin is
    /// even less reliable.
    fn within(&mut self, origin: ReferenceOrigin, visit: impl FnOnce(&mut Self)) {
        let enclosing = self.origin;
        self.origin = enclosing.max(origin);
        visit(self);
        self.origin = enclosing;
    }

    fn record_path(&mut self, path: &Path, kind: ImportKind) {
        let segments = path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect::<Vec<_>>();
        let leading_colon = path.leading_colon.is_some();
        let written = written_path(path);
        self.record_segments(segments, leading_colon, kind, path.span(), written);
    }

    fn record_segments(
        &mut self,
        segments: Vec<String>,
        leading_colon: bool,
        kind: ImportKind,
        span: Span,
        written: String,
    ) {
        if segments.len() < 2 {
            return;
        }
        let (line, column) = span_position(span);
        self.references.push(VisitedReference {
            segments,
            leading_colon,
            kind,
            line,
            column,
            declaration: None,
            origin: self.origin,
            written,
            binding: None,
        });
    }

    fn record_use(&mut self, item: &ItemUse) {
        let kind = if matches!(item.vis, Visibility::Inherited) {
            ImportKind::Use
        } else {
            ImportKind::PubUse
        };
        let (line, column) = item_position(&item.vis, item.use_token.span);
        let declaration = Some(DeclarationSpan::new(item.span()));
        let binds = self.module_level && self.origin != ReferenceOrigin::MacroTemplate;
        for flattened in flatten_use_tree(&item.tree) {
            let written = written_use(item, &flattened);
            self.references.push(VisitedReference {
                segments: flattened.segments,
                leading_colon: item.leading_colon.is_some(),
                kind,
                line,
                column,
                declaration,
                origin: self.origin,
                written,
                binding: flattened.binding.filter(|_| binds),
            });
        }
    }

    /// Visits macro input that parses as Rust: comma-separated expressions, statements or items.
    /// Otherwise each comma-separated argument is visited on its own. Other input is not read.
    fn visit_macro_input(&mut self, tokens: TokenStream) {
        // Only the imports and macros directly in the input of a module-level macro are module
        // level themselves.
        let module_level = mem::take(&mut self.module_level);
        if let Ok(expressions) =
            Punctuated::<Expr, Token![,]>::parse_terminated.parse2(tokens.clone())
        {
            for expression in &expressions {
                self.visit_expr(expression);
            }
        } else if let Ok(statements) = Block::parse_within.parse2(tokens.clone()) {
            for statement in &statements {
                self.module_level = module_level && declares_module_items(statement);
                self.visit_stmt(statement);
            }
        } else if let Ok(items) = parse_items.parse2(tokens.clone()) {
            self.visit_input_items(&items, module_level);
        } else {
            for argument in macro_arguments(tokens) {
                self.visit_macro_argument(argument, module_level);
            }
        }
        self.module_level = module_level;
    }

    /// Visits a macro argument that parses as an expression or a type, or else the
    /// brace-delimited groups of items in it, as in `cfg_if!`.
    fn visit_macro_argument(&mut self, argument: TokenStream, module_level: bool) {
        if let Ok(expression) = syn::parse2::<Expr>(argument.clone()) {
            self.visit_expr(&expression);
        } else if let Ok(ty) = syn::parse2::<Type>(argument.clone()) {
            self.visit_type(&ty);
        } else {
            let groups = argument.into_iter().filter_map(|tree| match tree {
                TokenTree::Group(group) if group.delimiter() == Delimiter::Brace => Some(group),
                _ => None,
            });
            for group in groups {
                if let Ok(items) = parse_items.parse2(group.stream()) {
                    self.visit_input_items(&items, module_level);
                }
            }
        }
    }

    fn visit_input_items(&mut self, items: &[Item], module_level: bool) {
        for item in items {
            self.module_level = module_level && matches!(item, Item::Use(_) | Item::Macro(_));
            self.visit_item(item);
        }
        self.module_level = false;
    }

    fn record_attribute(&mut self, meta: &Meta) {
        let path = meta.path();
        if path.is_ident("derive") {
            if let Meta::List(list) = meta {
                if let Ok(paths) =
                    list.parse_args_with(Punctuated::<Path, Token![,]>::parse_terminated)
                {
                    self.within(ReferenceOrigin::MacroInput, |visitor| {
                        for path in &paths {
                            visitor.record_path(path, ImportKind::MacroReference);
                        }
                    });
                }
            }
            return;
        }
        if path.is_ident("cfg_attr") {
            // The first argument is the predicate; the others are conditionally applied attributes.
            if let Some(metas) = nested_metas(meta) {
                self.within(ReferenceOrigin::MacroInput, |visitor| {
                    for meta in metas.iter().skip(1) {
                        visitor.record_attribute(meta);
                    }
                });
            }
            return;
        }
        if INERT_ATTRIBUTES.iter().any(|name| path.is_ident(name)) {
            return;
        }

        self.record_path(path, ImportKind::MacroReference);
        self.within(ReferenceOrigin::MacroInput, |visitor| {
            visitor.record_attribute_arguments(meta);
        });
    }

    /// Records the paths in attribute arguments written as nested attribute syntax, such as
    /// `fields(id = crate::ids::next())`. Other arguments are not read.
    fn record_attribute_arguments(&mut self, meta: &Meta) {
        match meta {
            Meta::Path(_) => {}
            Meta::List(_) => {
                if let Some(nested) = nested_metas(meta) {
                    for meta in &nested {
                        self.record_path(meta.path(), ImportKind::PathReference);
                        self.record_attribute_arguments(meta);
                    }
                }
            }
            Meta::NameValue(name_value) => self.visit_expr(&name_value.value),
        }
    }

    /// Reads a `macro_rules!` definition, which `#[macro_export]` makes callable from other crates.
    fn record_macro_definition(&mut self, body: TokenStream, exported: bool) {
        if nests_too_deeply(&body) {
            return;
        }
        let enclosing = self.call_site_crate;
        self.call_site_crate = enclosing || exported;
        self.within(ReferenceOrigin::MacroTemplate, |visitor| {
            visitor.record_macro_rules(body);
        });
        self.call_site_crate = enclosing;
    }

    /// Records the paths in each transcriber of a `macro_rules!` body. Matchers only describe the
    /// input, so they are skipped.
    fn record_macro_rules(&mut self, body: TokenStream) {
        for transcriber in macro_rules_transcribers(body) {
            self.record_template(transcriber);
        }
    }

    /// Records the paths in a `macro_rules!` transcriber, where `$crate` names the defining crate.
    fn record_template(&mut self, tokens: TokenStream) {
        let tokens = tokens.into_iter().collect::<Vec<_>>();
        let mut index = 0;
        while index < tokens.len() {
            index = match &tokens[index] {
                TokenTree::Group(group) => {
                    self.record_template(group.stream());
                    index + 1
                }
                // A lifetime or label such as `'a` is no path segment.
                TokenTree::Punct(punct) if punct.as_char() == '\'' => index + 2,
                TokenTree::Ident(ident) if ident == "use" => {
                    self.record_template_use(&tokens, index)
                }
                TokenTree::Ident(ident)
                    if ident == "macro_rules" && is_punct(&tokens, index + 1, '!') =>
                {
                    // The name is an identifier or a metavariable such as `$name`.
                    let body = if is_punct(&tokens, index + 2, '$') {
                        index + 4
                    } else {
                        index + 3
                    };
                    if let Some(TokenTree::Group(group)) = tokens.get(body) {
                        let exported = exported_by_attributes_before(&tokens, index);
                        self.record_macro_definition(group.stream(), exported);
                    }
                    body + 1
                }
                _ => self.record_template_path(&tokens, index),
            };
        }
    }

    fn record_template_path(&mut self, tokens: &[TokenTree], index: usize) -> usize {
        let Some(path) = token_path(tokens, index) else {
            return index + 1;
        };
        let mut next = path.end;
        if path.macro_call {
            // Step over the `!`, and over the input of a macro that takes no code.
            next += if path.takes_code() { 1 } else { 2 };
        } else if path_separator_at(tokens, next) && is_group(tokens, next + 2) {
            // A use tree outside a `use` declaration that could be read.
            return next + 3;
        }
        if path.is_recorded(self.call_site_crate) {
            let kind = if path.macro_call {
                ImportKind::MacroReference
            } else {
                ImportKind::PathReference
            };
            self.record_segments(
                path.segments,
                path.leading_colon,
                kind,
                path.span,
                path.written,
            );
        }
        next
    }

    /// Records a `use` declaration of a transcriber that parses once `$crate` stands for the
    /// defining crate. Declarations assembled from metavariables are skipped.
    fn record_template_use(&mut self, tokens: &[TokenTree], index: usize) -> usize {
        let Some(semicolon) = (index..tokens.len()).find(|&end| is_punct(tokens, end, ';')) else {
            return tokens.len();
        };
        let mut declaration = Vec::new();
        let mut position = visibility_start(tokens, index);
        while position <= semicolon {
            match (&tokens[position], tokens.get(position + 1)) {
                (TokenTree::Punct(dollar), Some(TokenTree::Ident(name)))
                    if dollar.as_char() == '$' && name == "crate" =>
                {
                    declaration.push(TokenTree::Ident(Ident::new(DOLLAR_CRATE, name.span())));
                    position += 2;
                }
                (TokenTree::Punct(dollar), _) if dollar.as_char() == '$' => return semicolon + 1,
                (tree, _) => {
                    declaration.push(tree.clone());
                    position += 1;
                }
            }
        }
        if let Ok(item) = syn::parse2::<ItemUse>(declaration.into_iter().collect()) {
            let first = self.references.len();
            self.record_use(&item);
            let mut imports = self.references.split_off(first);
            let call_site_crate = self.call_site_crate;
            imports.retain_mut(|import| match import.segments.first().map(String::as_str) {
                Some(DOLLAR_CRATE) => {
                    import.segments[0] = "crate".to_owned();
                    import.written = import.written.replacen(DOLLAR_CRATE, "$crate", 1);
                    true
                }
                Some("crate") => !call_site_crate,
                Some("self" | "super") => false,
                _ => true,
            });
            self.references.append(&mut imports);
        }
        semicolon + 1
    }
}

/// Splits macro input at its top-level commas. A comma inside a group or inside generic
/// arguments, as in `HashMap<K, V>`, stays in its argument.
fn macro_arguments(tokens: TokenStream) -> Vec<TokenStream> {
    let mut arguments = Vec::new();
    let mut argument = Vec::new();
    let mut depth = 0_usize;
    let mut joined_to = None;
    for tree in tokens {
        let mut separator = false;
        let mut joint = None;
        if let TokenTree::Punct(punct) = &tree {
            match punct.as_char() {
                '<' => depth += 1,
                // `->` and `=>` end in `>` without closing generic arguments.
                '>' if !matches!(joined_to, Some('-' | '=')) => depth = depth.saturating_sub(1),
                ',' => separator = depth == 0,
                _ => {}
            }
            if punct.spacing() == Spacing::Joint {
                joint = Some(punct.as_char());
            }
        }
        joined_to = joint;
        if separator {
            arguments.push(argument.drain(..).collect());
        } else {
            argument.push(tree);
        }
    }
    if !argument.is_empty() {
        arguments.push(argument.into_iter().collect());
    }
    arguments
}

/// Returns whether a statement of macro input declares items of the enclosing module when the
/// macro is called at module level: an import or another macro call.
fn declares_module_items(statement: &Stmt) -> bool {
    matches!(
        statement,
        Stmt::Item(Item::Use(_) | Item::Macro(_)) | Stmt::Macro(_)
    )
}

/// Parses the attributes listed in `meta`, as in `cfg_attr(test, derive(Debug))`, unless they nest
/// too deeply to be read.
fn nested_metas(meta: &Meta) -> Option<Punctuated<Meta, Token![,]>> {
    let Meta::List(list) = meta else {
        return None;
    };
    if nests_too_deeply(&list.tokens) {
        return None;
    }
    list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .ok()
}

/// Returns whether delimited groups nest deeper than [`MAX_INPUT_NESTING`] in `tokens`.
///
/// The depth is measured without recursion, since the input can nest deeply enough to exhaust
/// the stack.
pub(crate) fn nests_too_deeply(tokens: &TokenStream) -> bool {
    let mut pending = vec![(tokens.clone(), 0)];
    while let Some((stream, depth)) = pending.pop() {
        for tree in stream {
            if let TokenTree::Group(group) = tree {
                if depth == MAX_INPUT_NESTING {
                    return true;
                }
                pending.push((group.stream(), depth + 1));
            }
        }
    }
    false
}

/// Returns the items in the input of a module-level macro call: the whole input when it parses as
/// the contents of a file, or else the items of each brace-delimited group that does.
///
/// The `#[cfg(..)]` written before a group, as in `cfg_if! { if #[cfg(test)] { mod tests; } }`,
/// is added to each item of the group, so the items carry the `cfg` under which they compile. An
/// `else` group carries none: it compiles when no earlier `cfg` holds.
fn items_in_macro_input(mac: &Macro) -> Option<Vec<Item>> {
    if mac.path.is_ident("macro_rules")
        || !takes_code(&mac.path)
        || !mentions_mod(&mac.tokens)
        || nests_too_deeply(&mac.tokens)
    {
        return None;
    }
    if let Ok(file) = syn::parse2::<File>(mac.tokens.clone()) {
        return Some(file.items);
    }
    let mut items = None::<Vec<Item>>;
    let trees = mac.tokens.clone().into_iter().collect::<Vec<_>>();
    let mut branch_cfg = Vec::new();
    for (index, tree) in trees.iter().enumerate() {
        let TokenTree::Group(group) = tree else {
            continue;
        };
        match group.delimiter() {
            Delimiter::Bracket if is_punct(&trees, index.wrapping_sub(1), '#') => {
                let attribute = trees[index - 1..=index].iter().cloned().collect();
                if let Ok(attributes) = Attribute::parse_outer.parse2(attribute) {
                    branch_cfg.extend(
                        attributes
                            .into_iter()
                            .filter(|attribute| attribute.path().is_ident("cfg")),
                    );
                }
            }
            Delimiter::Brace => {
                if let Ok(file) = syn::parse2::<File>(group.stream()) {
                    let mut branch = file.items;
                    for item in &mut branch {
                        if let Some(attributes) = item_attributes_mut(item) {
                            attributes.splice(0..0, branch_cfg.iter().cloned());
                        }
                    }
                    items.get_or_insert_with(Vec::new).extend(branch);
                }
                branch_cfg.clear();
            }
            _ => {}
        }
    }
    items
}

/// Returns the outer attributes of an item, for the items that have attributes.
fn item_attributes_mut(item: &mut Item) -> Option<&mut Vec<Attribute>> {
    match item {
        Item::Const(item) => Some(&mut item.attrs),
        Item::Enum(item) => Some(&mut item.attrs),
        Item::ExternCrate(item) => Some(&mut item.attrs),
        Item::Fn(item) => Some(&mut item.attrs),
        Item::ForeignMod(item) => Some(&mut item.attrs),
        Item::Impl(item) => Some(&mut item.attrs),
        Item::Macro(item) => Some(&mut item.attrs),
        Item::Mod(item) => Some(&mut item.attrs),
        Item::Static(item) => Some(&mut item.attrs),
        Item::Struct(item) => Some(&mut item.attrs),
        Item::Trait(item) => Some(&mut item.attrs),
        Item::TraitAlias(item) => Some(&mut item.attrs),
        Item::Type(item) => Some(&mut item.attrs),
        Item::Union(item) => Some(&mut item.attrs),
        Item::Use(item) => Some(&mut item.attrs),
        _ => None,
    }
}

/// Returns whether the keyword `mod` occurs in `tokens`, measured without recursion.
fn mentions_mod(tokens: &TokenStream) -> bool {
    let mut pending = vec![tokens.clone()];
    while let Some(stream) = pending.pop() {
        for tree in stream {
            match tree {
                TokenTree::Ident(ident) if ident == "mod" => return true,
                TokenTree::Group(group) => pending.push(group.stream()),
                _ => {}
            }
        }
    }
    false
}

/// Returns the transcribers of a `macro_rules!` body, in which every rule is
/// `(matcher) => {transcriber}`.
fn macro_rules_transcribers(body: TokenStream) -> Vec<TokenStream> {
    let rules = body.into_iter().collect::<Vec<_>>();
    let mut transcribers = Vec::new();
    let mut index = 0;
    while matches!(rules.get(index), Some(TokenTree::Group(_))) {
        let Some(TokenTree::Group(transcriber)) = rules.get(index + 3) else {
            break;
        };
        if !is_joint_punct(&rules, index + 1, '=') || !is_punct(&rules, index + 2, '>') {
            break;
        }
        transcribers.push(transcriber.stream());
        index += 4;
        if is_punct(&rules, index, ';') {
            index += 1;
        }
    }
    transcribers
}

/// Returns the bodies of the `macro_rules!` definitions in `tokens`, also inside groups, found
/// without recursion.
fn macro_rules_bodies(tokens: &TokenStream) -> Vec<TokenStream> {
    let mut bodies = Vec::new();
    let mut pending = vec![tokens.clone()];
    while let Some(stream) = pending.pop() {
        let trees = stream.into_iter().collect::<Vec<_>>();
        for (index, tree) in trees.iter().enumerate() {
            match tree {
                TokenTree::Group(group) => pending.push(group.stream()),
                TokenTree::Ident(ident)
                    if ident == "macro_rules" && is_punct(&trees, index + 1, '!') =>
                {
                    // The name is an identifier or a metavariable such as `$name`.
                    let body = if is_punct(&trees, index + 2, '$') {
                        index + 4
                    } else {
                        index + 3
                    };
                    if let Some(TokenTree::Group(group)) = trees.get(body) {
                        bodies.push(group.stream());
                    }
                }
                _ => {}
            }
        }
    }
    bodies
}

/// Returns whether one of these transcribers declares a module file, `mod name;` or
/// `mod $name;`, also inside a group, found without recursion.
fn declares_module_files(transcribers: Vec<TokenStream>) -> bool {
    let mut pending = transcribers;
    while let Some(stream) = pending.pop() {
        let trees = stream.into_iter().collect::<Vec<_>>();
        for (index, tree) in trees.iter().enumerate() {
            match tree {
                TokenTree::Group(group) => pending.push(group.stream()),
                TokenTree::Ident(ident) if ident == "mod" => {
                    let name = if is_punct(&trees, index + 1, '$') {
                        index + 2
                    } else {
                        index + 1
                    };
                    if matches!(trees.get(name), Some(TokenTree::Ident(_)))
                        && is_punct(&trees, name + 1, ';')
                    {
                        return true;
                    }
                }
                _ => {}
            }
        }
    }
    false
}

fn declares_modules(items: &[Item]) -> bool {
    items.iter().any(|item| match item {
        Item::Mod(_) => true,
        Item::Macro(item) => {
            items_in_macro_input(&item.mac).is_some_and(|items| declares_modules(&items))
        }
        _ => false,
    })
}

fn parse_items(input: ParseStream) -> syn::Result<Vec<Item>> {
    let mut items = Vec::new();
    while !input.is_empty() {
        items.push(input.parse()?);
    }
    Ok(items)
}

/// Returns whether a macro path is `crate::name`. It calls a `#[macro_export]` macro, which can
/// be defined in any file of the crate, so the path names no file.
fn calls_exported_macro(path: &Path) -> bool {
    path.leading_colon.is_none() && path.segments.len() == 2 && path.segments[0].ident == "crate"
}

fn takes_code(path: &Path) -> bool {
    let Some(last) = path.segments.last() else {
        return true;
    };
    !NON_CODE_MACROS.contains(&last.ident.to_string().as_str())
}

/// Returns whether attributes export a macro, as `#[macro_export]` does, also under `cfg_attr`.
fn exports_macro(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|attribute| match &attribute.meta {
        Meta::Path(path) => path.is_ident("macro_export"),
        Meta::List(list) => {
            list.path.is_ident("macro_export")
                || (list.path.is_ident("cfg_attr") && mentions_macro_export(list.tokens.clone()))
        }
        Meta::NameValue(_) => false,
    })
}

/// Returns whether the `#[...]` attributes in front of the token at `index` export a macro.
fn exported_by_attributes_before(tokens: &[TokenTree], index: usize) -> bool {
    let mut position = index;
    while position >= 2 && is_punct(tokens, position - 2, '#') {
        match &tokens[position - 1] {
            TokenTree::Group(group) if group.delimiter() == Delimiter::Bracket => {
                if mentions_macro_export(group.stream()) {
                    return true;
                }
            }
            _ => return false,
        }
        position -= 2;
    }
    false
}

fn mentions_macro_export(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|tree| match tree {
        TokenTree::Ident(ident) => ident == "macro_export",
        TokenTree::Group(group) => mentions_macro_export(group.stream()),
        TokenTree::Punct(_) | TokenTree::Literal(_) => false,
    })
}

/// A qualified path found in the tokens of a `macro_rules!` transcriber.
struct TokenPath {
    /// The segments, in which `$crate` reads as `crate`.
    segments: Vec<String>,
    /// The path as written, with `$crate`.
    written: String,
    leading_colon: bool,
    span: Span,
    end: usize,
    macro_call: bool,
    /// Whether the path starts at or continues with a metavariable such as `$name`, so that it is
    /// only complete where the macro is called.
    metavariable: bool,
    dollar_crate: bool,
}

impl TokenPath {
    fn takes_code(&self) -> bool {
        let name = self.segments.last().map_or("", String::as_str);
        !NON_CODE_MACROS.contains(&name)
    }

    /// Returns whether the path names something the defining crate knows.
    ///
    /// Paths with a metavariable, and paths that start at `self`, `super` or `Self`, resolve where
    /// the macro is called, and so does `crate` in an exported macro. A `$crate::name!` call names
    /// an exported macro, which can live in any file.
    fn is_recorded(&self, call_site_crate: bool) -> bool {
        let first = self.segments.first().map(String::as_str);
        let exported_macro = self.macro_call && self.segments.len() == 2 && first == Some("crate");
        let call_site = match first {
            Some("self" | "super" | "Self") => true,
            Some("crate") => call_site_crate && !self.dollar_crate,
            _ => false,
        };
        !self.metavariable && !exported_macro && !call_site
    }
}

fn token_path(tokens: &[TokenTree], start: usize) -> Option<TokenPath> {
    let mut leading_colon = false;
    let dollar_crate = is_punct(tokens, start, '$');
    let mut metavariable = false;
    let (first, mut written, mut index) = if dollar_crate {
        let name = ident_at(tokens, start + 1)?;
        metavariable = name != "crate";
        let written = format!("${name}");
        (name, written, start + 2)
    } else if path_separator_at(tokens, start) && leading_colon_allowed(tokens, start) {
        leading_colon = true;
        let name = path_segment_at(tokens, start + 2)?;
        let written = format!("::{name}");
        (name, written, start + 3)
    } else {
        let name = path_segment_at(tokens, start)?;
        (name.clone(), name, start + 1)
    };
    let mut segments = vec![first];
    while path_separator_at(tokens, index) {
        let Some(segment) = path_segment_at(tokens, index + 2) else {
            break;
        };
        written.push_str("::");
        written.push_str(&segment);
        segments.push(segment);
        index += 3;
    }
    let dollar_crate = dollar_crate && !metavariable;
    metavariable |= path_separator_at(tokens, index) && is_punct(tokens, index + 2, '$');

    Some(TokenPath {
        segments,
        written,
        leading_colon,
        span: tokens[start].span(),
        end: index,
        macro_call: is_punct(tokens, index, '!') && is_group(tokens, index + 1),
        metavariable,
        dollar_crate,
    })
}

/// Returns where the visibility of the `use` declaration at `index` starts, as in `pub(crate)`.
fn visibility_start(tokens: &[TokenTree], index: usize) -> usize {
    if index >= 1 && is_ident(tokens, index - 1, "pub") {
        index - 1
    } else if index >= 2
        && is_parenthesized(tokens, index - 1)
        && is_ident(tokens, index - 2, "pub")
    {
        index - 2
    } else {
        index
    }
}

fn ident_at(tokens: &[TokenTree], index: usize) -> Option<String> {
    match tokens.get(index) {
        Some(TokenTree::Ident(ident)) => Some(ident.to_string()),
        _ => None,
    }
}

fn is_ident(tokens: &[TokenTree], index: usize, name: &str) -> bool {
    match tokens.get(index) {
        Some(TokenTree::Ident(ident)) => ident == name,
        _ => false,
    }
}

fn path_segment_at(tokens: &[TokenTree], index: usize) -> Option<String> {
    let name = ident_at(tokens, index)?;
    (!is_keyword(&name)).then_some(name)
}

fn is_group(tokens: &[TokenTree], index: usize) -> bool {
    matches!(tokens.get(index), Some(TokenTree::Group(_)))
}

fn is_parenthesized(tokens: &[TokenTree], index: usize) -> bool {
    match tokens.get(index) {
        Some(TokenTree::Group(group)) => group.delimiter() == Delimiter::Parenthesis,
        _ => false,
    }
}

fn is_punct(tokens: &[TokenTree], index: usize, character: char) -> bool {
    match tokens.get(index) {
        Some(TokenTree::Punct(punct)) => punct.as_char() == character,
        _ => false,
    }
}

fn is_joint_punct(tokens: &[TokenTree], index: usize, character: char) -> bool {
    match tokens.get(index) {
        Some(TokenTree::Punct(punct)) => {
            punct.as_char() == character && punct.spacing() == Spacing::Joint
        }
        _ => false,
    }
}

fn path_separator_at(tokens: &[TokenTree], index: usize) -> bool {
    is_joint_punct(tokens, index, ':') && is_punct(tokens, index + 1, ':')
}

/// Returns whether `::` at `index` starts a path instead of continuing a generic one, as in
/// `Vec::<u8>::new`.
fn leading_colon_allowed(tokens: &[TokenTree], index: usize) -> bool {
    let Some(previous) = index.checked_sub(1) else {
        return true;
    };
    match &tokens[previous] {
        // `->` and `=>` end in `>`, while any other `>` closes generic arguments.
        TokenTree::Punct(punct) if punct.as_char() == '>' => is_arrow_end(tokens, previous),
        TokenTree::Punct(_) => true,
        // A keyword, or the name of a lifetime as in `&'a ::core::primitive::u8`.
        TokenTree::Ident(ident) => {
            is_keyword(&ident.to_string()) || is_lifetime_name(tokens, previous)
        }
        TokenTree::Group(_) | TokenTree::Literal(_) => false,
    }
}

/// Returns whether the identifier at `index` names a lifetime or label, as in `'a`.
fn is_lifetime_name(tokens: &[TokenTree], index: usize) -> bool {
    index > 0 && is_joint_punct(tokens, index - 1, '\'')
}

fn is_arrow_end(tokens: &[TokenTree], index: usize) -> bool {
    index > 0 && (is_joint_punct(tokens, index - 1, '-') || is_joint_punct(tokens, index - 1, '='))
}

fn is_keyword(word: &str) -> bool {
    KEYWORDS.contains(&word)
}

impl<'ast> Visit<'ast> for ReferenceVisitor {
    fn visit_item(&mut self, item: &'ast Item) {
        if !self.skips(item_attributes(item)) {
            visit::visit_item(self, item);
        }
    }

    fn visit_impl_item(&mut self, item: &'ast ImplItem) {
        if !self.skips(impl_item_attributes(item)) {
            visit::visit_impl_item(self, item);
        }
    }

    fn visit_trait_item(&mut self, item: &'ast TraitItem) {
        if !self.skips(trait_item_attributes(item)) {
            visit::visit_trait_item(self, item);
        }
    }

    fn visit_field(&mut self, field: &'ast Field) {
        if !self.skips(&field.attrs) {
            visit::visit_field(self, field);
        }
    }

    fn visit_variant(&mut self, variant: &'ast Variant) {
        if !self.skips(&variant.attrs) {
            visit::visit_variant(self, variant);
        }
    }

    fn visit_local(&mut self, local: &'ast Local) {
        if !self.skips(&local.attrs) {
            visit::visit_local(self, local);
        }
    }

    fn visit_stmt_macro(&mut self, statement: &'ast StmtMacro) {
        if !self.skips(&statement.attrs) {
            visit::visit_stmt_macro(self, statement);
        }
    }

    fn visit_arm(&mut self, arm: &'ast Arm) {
        if !self.skips(&arm.attrs) {
            visit::visit_arm(self, arm);
        }
    }

    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        for attribute in &item.attrs {
            self.visit_attribute(attribute);
        }
        self.record_use(item);
    }

    fn visit_item_extern_crate(&mut self, item: &'ast ItemExternCrate) {
        for attribute in &item.attrs {
            self.visit_attribute(attribute);
        }
        let (line, column) = item_position(&item.vis, item.extern_token.span);
        self.references.push(VisitedReference {
            segments: vec![item.ident.to_string()],
            leading_colon: false,
            kind: ImportKind::ExternCrate,
            line,
            column,
            declaration: Some(DeclarationSpan::new(item.span())),
            origin: self.origin,
            written: written_extern_crate(item),
            binding: None,
        });
    }

    fn visit_path(&mut self, path: &'ast Path) {
        self.record_path(path, ImportKind::PathReference);
        visit::visit_path(self, path);
    }

    fn visit_item_macro(&mut self, item: &'ast ItemMacro) {
        for attribute in &item.attrs {
            self.visit_attribute(attribute);
        }
        if item.mac.path.is_ident("macro_rules") {
            self.record_macro_definition(item.mac.tokens.clone(), exports_macro(&item.attrs));
        } else {
            self.visit_macro(&item.mac);
        }
    }

    fn visit_macro(&mut self, node: &'ast Macro) {
        if node.path.is_ident("macro_rules") {
            // Without its attributes, the definition is read as if it were exported.
            self.record_macro_definition(node.tokens.clone(), true);
            return;
        }
        if !calls_exported_macro(&node.path) {
            self.record_path(&node.path, ImportKind::MacroReference);
        }
        if takes_code(&node.path) && !nests_too_deeply(&node.tokens) {
            self.within(ReferenceOrigin::MacroInput, |visitor| {
                visitor.visit_macro_input(node.tokens.clone());
            });
        }
    }

    fn visit_attribute(&mut self, attribute: &'ast Attribute) {
        self.record_attribute(&attribute.meta);
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use syn::Item;

    use super::{
        MAX_INPUT_NESTING, defines_module_declaring_macro, module_items_in_macro,
        references_in_item,
    };
    use crate::common::{
        ImportKind,
        extraction::{
            dependency::ReferenceOrigin::{self, MacroInput, MacroTemplate, Source},
            test_code::TestCode,
        },
    };

    #[test]
    fn leaves_out_nested_test_code_only_when_asked() {
        let source = r#"
            impl crate::domain::Port for Handler {
                fn call(&self) -> crate::domain::Value {
                    #[cfg(test)]
                    use crate::fixtures::sample;
                    #[cfg(test)]
                    let checked = crate::fixtures::check();
                    match crate::domain::value() {
                        #[cfg(test)]
                        crate::fixtures::Value::Fake => crate::fixtures::fake(),
                        value => value,
                    }
                }

                #[cfg(all(test, unix))]
                fn helper() -> crate::fixtures::Helper {
                    crate::fixtures::Helper
                }
            }
        "#;
        let item = syn::parse_str::<Item>(source).expect("fixture item should parse");
        let paths = |test_code| {
            references_in_item(&item, Source, test_code)
                .into_iter()
                .map(|reference| reference.segments.join("::"))
                .collect::<Vec<_>>()
        };

        let production = paths(TestCode::Skip);
        let everything = paths(TestCode::Read);

        assert_eq!(
            production,
            [
                "crate::domain::Port",
                "crate::domain::Value",
                "crate::domain::value"
            ]
        );
        for test_path in [
            "crate::fixtures::sample",
            "crate::fixtures::check",
            "crate::fixtures::Value::Fake",
            "crate::fixtures::fake",
            "crate::fixtures::Helper",
        ] {
            assert!(
                everything.iter().any(|path| path == test_path),
                "{test_path}"
            );
        }
    }

    #[test]
    fn visits_qualified_paths_in_signatures_bodies_patterns_impls_and_attributes() {
        let source = r#"
            #[serde::instrument]
            impl crate::domain::Port for crate::api::Handler {
                fn call(
                    input: std::collections::HashMap<String, crate::domain::Value>,
                ) -> core::option::Option<crate::domain::Value> {
                    let crate::domain::Marker::Active = crate::domain::marker();
                    tokio::join!(crate::api::work());
                    None
                }
            }
        "#;
        let item = syn::parse_str::<Item>(source).expect("fixture item should parse");
        let references = references_in_item(&item, Source, TestCode::Read);
        let paths = references
            .iter()
            .map(|reference| reference.segments.join("::"))
            .collect::<Vec<_>>();

        for expected in [
            "serde::instrument",
            "crate::domain::Port",
            "crate::api::Handler",
            "std::collections::HashMap",
            "crate::domain::Value",
            "core::option::Option",
            "crate::domain::Marker::Active",
            "crate::domain::marker",
            "tokio::join",
            "crate::api::work",
        ] {
            assert!(
                paths.contains(&expected.to_owned()),
                "missing path {expected}"
            );
        }
        assert!(references.iter().any(|reference| {
            reference.segments == ["tokio", "join"] && reference.kind == ImportKind::MacroReference
        }));
    }

    fn visited(source: &str) -> Vec<(String, ImportKind, usize, usize)> {
        let item = syn::parse_str::<Item>(source).expect("fixture item should parse");
        references_in_item(&item, Source, TestCode::Read)
            .into_iter()
            .map(|reference| {
                let path = reference.segments.join("::");
                let path = if reference.leading_colon {
                    format!("::{path}")
                } else {
                    path
                };
                (path, reference.kind, reference.line, reference.column)
            })
            .collect()
    }

    fn located(
        path: &str,
        kind: ImportKind,
        line: usize,
        column: usize,
    ) -> (String, ImportKind, usize, usize) {
        (path.to_owned(), kind, line, column)
    }

    /// Returns each reference as written, with the context in which it was written.
    fn written(source: &str) -> Vec<(String, ReferenceOrigin)> {
        let item = syn::parse_str::<Item>(source).expect("fixture item should parse");
        references_in_item(&item, Source, TestCode::Read)
            .into_iter()
            .map(|reference| (reference.written, reference.origin))
            .collect()
    }

    fn written_in(written: &str, origin: ReferenceOrigin) -> (String, ReferenceOrigin) {
        (written.to_owned(), origin)
    }

    #[test]
    fn records_paths_in_macro_arguments_that_parse_as_rust() {
        let references = visited(
            "fn run() {
    println!(\"{}\", crate::report::summary());
    let _ = vec![crate::model::Item::new(); 2];
    assert_eq!(crate::gen::value(), 'a'.len_utf8());
}",
        );

        assert_eq!(
            references,
            [
                located("crate::report::summary", ImportKind::PathReference, 2, 20),
                located("crate::model::Item::new", ImportKind::PathReference, 3, 18),
                located("crate::gen::value", ImportKind::PathReference, 4, 16),
            ]
        );
    }

    #[test]
    fn reads_each_argument_that_parses_when_the_whole_input_does_not() {
        let references = visited(
            "fn markers() {
    data_marker!(
        /// The marker.
        GlyphV1,
        PropertyMap<'static, crate::bidi::Glyph>,
        is_singleton = true,
    );
    test_bake!(Trie<'static, u32>, const, crate::trie::Trie::new(), potential_utf);
    impl_subtag!(Subtag, extensions::private, const, HashMap<u8, crate::cache::Entry>);
}",
        );

        assert_eq!(
            references,
            [
                located("crate::bidi::Glyph", ImportKind::PathReference, 5, 30),
                located("crate::trie::Trie::new", ImportKind::PathReference, 8, 43),
                located("extensions::private", ImportKind::PathReference, 9, 26),
                located("crate::cache::Entry", ImportKind::PathReference, 9, 66),
            ]
        );
    }

    #[test]
    fn reads_imports_in_macro_input_as_whole_use_trees() {
        let references = written(
            "fn wiring() {
    cfg_if_like! {
        use crate::backend::{db::Pool};
    }
    cfg_if::cfg_if! {
        if #[cfg(unix)] {
            pub(crate) use crate::unix::Socket;
        } else {
            use crate::portable::Socket as PortableSocket;
        }
    }
}",
        );

        assert_eq!(
            references,
            [
                written_in("use crate::backend::db::Pool", MacroInput),
                written_in("cfg_if::cfg_if", Source),
                written_in("pub(crate) use crate::unix::Socket", MacroInput),
                written_in("use crate::portable::Socket as PortableSocket", MacroInput),
            ]
        );
    }

    #[test]
    fn binds_the_names_that_imports_in_module_level_macro_input_declare() {
        let bindings = |source: &str| {
            let item = syn::parse_str::<Item>(source).expect("fixture item should parse");
            references_in_item(&item, Source, TestCode::Read)
                .into_iter()
                .map(|reference| (reference.written, reference.binding))
                .collect::<Vec<_>>()
        };
        let bound =
            |written: &str, binding: Option<&str>| (written.to_owned(), binding.map(str::to_owned));

        let module_level = bindings(
            "cfg_if::cfg_if! {
    if #[cfg(unix)] {
        use crate::backend::db;
        fn connect() {
            use crate::backend::pool::Pool;
        }
    } else {
        pub(crate) use crate::portable::db as store;
    }
}",
        );
        let in_function = bindings(
            "fn wiring() {
    cfg_if_like! {
        use crate::backend::db;
    }
}",
        );

        assert_eq!(
            module_level,
            [
                bound("cfg_if::cfg_if", None),
                bound("use crate::backend::db", Some("db")),
                bound("use crate::backend::pool::Pool", None),
                bound("pub(crate) use crate::portable::db as store", Some("store")),
            ]
        );
        assert_eq!(in_function, [bound("use crate::backend::db", None)]);
    }

    #[test]
    fn skips_macro_input_that_is_no_code_or_does_not_parse() {
        let references = written(
            "fn names() {
    let _ = stringify!(crate::db::Pool);
    let _ = concat!(\"crate::db::\", \"Pool\");
    let _ = env!(\"CARGO_PKG_NAME\");
    let _ = quote::quote! { crate::generated::Thing };
    let _ = serde_json::json!({ \"pool\": crate::db::Pool::name() });
}",
        );

        assert_eq!(
            references,
            [
                written_in("quote::quote", Source),
                written_in("serde_json::json", Source),
            ]
        );
    }

    #[test]
    fn reads_macro_input_only_up_to_the_nesting_limit() {
        let tables = |depth: usize| {
            let (open, close) = ("[".repeat(depth), "]".repeat(depth));
            format!("fn tables() {{ let _ = vec![{open}crate::db::ROWS{close}]; }}")
        };

        assert_eq!(
            written(&tables(MAX_INPUT_NESTING)),
            [written_in("crate::db::ROWS", MacroInput)]
        );
        assert!(written(&tables(MAX_INPUT_NESTING + 1)).is_empty());
    }

    #[test]
    fn skips_deeply_nested_input_without_exhausting_a_test_thread() {
        let (open, close) = ("[".repeat(600), "]".repeat(600));
        let source = format!(
            "mod nested {{
    fn read() {{
        let _ = vec![{open}crate::db::ROWS{close}];
    }}
    macro_rules! template {{
        () => {{ {open}$crate::db::ROWS{close} }};
    }}
    #[tracing::instrument(fields(rows = {open}crate::db::ROWS{close}))]
    fn traced() {{}}
}}"
        );

        // The stack of a libtest test thread, which such input used to overflow.
        let references = thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(move || written(&source))
            .expect("a thread with the stack of a test thread should start")
            .join()
            .expect("deeply nested input should not exhaust the stack");

        assert_eq!(references, [written_in("tracing::instrument", Source)]);
    }

    #[test]
    fn calls_of_exported_macros_through_the_crate_root_name_no_file() {
        let references = written(
            "fn call() {
    crate::inner!();
    crate::macros::inner!();
}",
        );

        let expected = written_in("crate::macros::inner", Source);
        assert_eq!(references, [expected]);
    }

    #[test]
    fn reads_transcribers_but_not_matchers_of_macro_rules() {
        let source = "macro_rules! render {
    ($name:ident::Verbatim) => {};
    ($value:expr) => {{
        fn pass<'a>(x: &'a ::core::primitive::u8) -> &'a ::core::primitive::u8 { x }
        let _ = stringify!($crate::db::Pool);
        self::local::helper(super::parent::VALUE);
        $crate::inner!();
        $crate::__private::format!(\"{}\", $value::DEFAULT, $crate::errors::Error::$variant);
        use $crate::backend::{db::Pool};
        $crate::report::render($value, ::core::mem::take)
    }};
}";

        assert_eq!(
            visited(source),
            [
                located("::core::primitive::u8", ImportKind::PathReference, 4, 28),
                located("::core::primitive::u8", ImportKind::PathReference, 4, 58),
                located("crate::__private::format", ImportKind::MacroReference, 8, 9),
                located("crate::backend::db::Pool", ImportKind::Use, 9, 9),
                located("crate::report::render", ImportKind::PathReference, 10, 9),
                located("::core::mem::take", ImportKind::PathReference, 10, 40),
            ]
        );
        assert_eq!(
            written(source),
            [
                written_in("::core::primitive::u8", MacroTemplate),
                written_in("::core::primitive::u8", MacroTemplate),
                written_in("$crate::__private::format", MacroTemplate),
                written_in("use $crate::backend::db::Pool", MacroTemplate),
                written_in("$crate::report::render", MacroTemplate),
                written_in("::core::mem::take", MacroTemplate),
            ]
        );
    }

    #[test]
    fn reads_crate_paths_only_in_macros_that_other_crates_cannot_call() {
        let references = written(
            "mod macros {
    #[macro_export]
    macro_rules! exported {
        () => {
            crate::provider::Baked;
            use crate::provider::Data;
            $crate::util::helper();
        };
    }

    #[cfg_attr(feature = \"export\", macro_export)]
    macro_rules! maybe_exported {
        () => {
            crate::provider::Baked
        };
    }

    macro_rules! internal {
        ($name:ident) => {
            crate::provider::Baked;
            use crate::provider::Data;
            #[macro_export]
            macro_rules! $name {
                ($value:ident::Verbatim) => {
                    crate::provider::Generated
                };
            }
        };
    }
}",
        );

        assert_eq!(
            references,
            [
                written_in("$crate::util::helper", MacroTemplate),
                written_in("crate::provider::Baked", MacroTemplate),
                written_in("use crate::provider::Data", MacroTemplate),
            ]
        );
    }

    #[test]
    fn reads_gen_as_a_path_segment() {
        let references = visited(
            "macro_rules! value {
    () => { $crate::gen::value() };
}",
        );

        let expected = located("crate::gen::value", ImportKind::PathReference, 2, 13);
        assert_eq!(references, [expected]);
    }

    #[test]
    fn records_attribute_arguments_written_as_attribute_syntax_but_not_lint_names() {
        let source = "#[cfg_attr(feature = \"serde\", derive(serde::Serialize))]
#[clap(value_parser = crate::parsers::port)]
#[allow(clippy::module_name_repetitions)]
#[tracing::instrument(fields(id = crate::ids::next()))]
#[diesel(belongs_to(crate::models::User))]
#[test_case(crate::cases::one() ; \"one\")]
struct Settings;";

        assert_eq!(
            visited(source),
            [
                located("serde::Serialize", ImportKind::MacroReference, 1, 38),
                located("crate::parsers::port", ImportKind::PathReference, 2, 23),
                located("tracing::instrument", ImportKind::MacroReference, 4, 3),
                located("crate::ids::next", ImportKind::PathReference, 4, 35),
                located("crate::models::User", ImportKind::PathReference, 5, 21),
            ]
        );
        let origins = written(source)
            .into_iter()
            .map(|(_, origin)| origin)
            .collect::<Vec<_>>();
        assert_eq!(
            origins,
            [MacroInput, MacroInput, Source, MacroInput, MacroInput]
        );
    }

    #[test]
    fn writes_imports_with_their_visibility_globs_and_renames() {
        let references = written(
            "mod wiring {
    pub(crate) use tokio::sync::*;
    use crate::util::helper as h;
    pub(in crate::api) use self::model::{User, Role as R};
    pub use ::serde::Serialize;
    pub(crate) extern crate alloc as heap;
}",
        );
        let written = references
            .into_iter()
            .map(|(written, _)| written)
            .collect::<Vec<_>>();

        assert_eq!(
            written,
            [
                "pub(crate) use tokio::sync::*",
                "use crate::util::helper as h",
                "pub(in crate::api) use self::model::User",
                "pub(in crate::api) use self::model::Role as R",
                "pub use ::serde::Serialize",
                "pub(crate) extern crate alloc as heap",
            ]
        );
    }

    #[test]
    fn skips_code_templates_and_positions_imports_at_their_keyword() {
        let references = visited(
            "fn expand() {
    #[allow(unused_imports)]
    use crate::api::Handler;
    let _ = quote::quote! { crate::generated::Thing };
}",
        );

        assert_eq!(
            references,
            [
                located("crate::api::Handler", ImportKind::Use, 3, 5),
                located("quote::quote", ImportKind::MacroReference, 4, 13),
            ]
        );
    }

    #[test]
    fn records_qualified_derive_paths_as_macro_references() {
        let item = syn::parse_str::<Item>(
            "#[derive(serde::Serialize, crate::macros::Local)] struct Value;",
        )
        .expect("fixture item should parse");
        let references = references_in_item(&item, Source, TestCode::Read);

        assert!(references.iter().any(|reference| {
            reference.segments == ["serde", "Serialize"]
                && reference.kind == ImportKind::MacroReference
        }));
        assert!(references.iter().any(|reference| {
            reference.segments == ["crate", "macros", "Local"]
                && reference.kind == ImportKind::MacroReference
        }));
    }

    /// Returns the names of the modules declared in the input of a module-level macro call, also
    /// through the macro calls in that input.
    fn declared_modules(source: &str) -> Option<Vec<String>> {
        fn collect(items: &[Item], names: &mut Vec<String>) {
            for item in items {
                match item {
                    Item::Mod(item) => names.push(item.ident.to_string()),
                    Item::Macro(item) => {
                        if let Some(items) = module_items_in_macro(item) {
                            collect(&items, names);
                        }
                    }
                    _ => {}
                }
            }
        }
        let Item::Macro(item) = syn::parse_str::<Item>(source).expect("fixture item should parse")
        else {
            panic!("fixture should be a macro call");
        };
        let items = module_items_in_macro(&item)?;
        let mut names = Vec::new();
        collect(&items, &mut names);
        Some(names)
    }

    #[test]
    fn reads_the_modules_that_macro_input_declares_in_every_cfg_branch() {
        assert_eq!(
            declared_modules("cfg_rt! { pub mod runtime; pub use runtime::Runtime; }"),
            Some(vec!["runtime".to_owned()])
        );
        assert_eq!(
            declared_modules(
                "cfg_if::cfg_if! {
                    if #[cfg(unix)] { mod unix; } else if #[cfg(windows)] { mod windows; }
                    else { mod other; }
                }"
            ),
            Some(vec![
                "unix".to_owned(),
                "windows".to_owned(),
                "other".to_owned()
            ])
        );
        assert_eq!(
            declared_modules("cfg_feature! { #![feature = \"client\"] pub mod client; }"),
            Some(vec!["client".to_owned()])
        );
        assert_eq!(
            declared_modules("cfg_net! { cfg_io! { mod nested; } }"),
            Some(vec!["nested".to_owned()])
        );
        assert_eq!(
            declared_modules("switch! { crate::cfg::web => { mod web; } _ => { mod fallback; } }"),
            Some(vec!["web".to_owned(), "fallback".to_owned()])
        );
    }

    #[test]
    fn keeps_the_cfg_of_each_cfg_if_branch_on_the_items_it_declares() {
        let Item::Macro(item) = syn::parse_str::<Item>(
            "cfg_if::cfg_if! {
                if #[cfg(test)] { mod tests; use crate::fixtures::Sample; }
                else if #[cfg(all(unix, not(loom)))] { mod unix; }
                else { mod other; }
            }",
        )
        .expect("fixture item should parse") else {
            panic!("fixture should be a macro call");
        };
        let items = module_items_in_macro(&item).expect("the input declares modules");
        let cfgs = items
            .iter()
            .map(|item| {
                let attributes = match item {
                    Item::Mod(item) => &item.attrs,
                    Item::Use(item) => &item.attrs,
                    _ => panic!("fixture declares only modules and imports"),
                };
                attributes
                    .iter()
                    .map(|attribute| match &attribute.meta {
                        syn::Meta::List(list) if list.path.is_ident("cfg") => {
                            list.tokens.to_string()
                        }
                        _ => panic!("only cfg attributes are added"),
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();

        assert_eq!(
            cfgs,
            [
                vec!["test".to_owned()],
                vec!["test".to_owned()],
                vec!["all (unix , not (loom))".to_owned()],
                Vec::new(),
            ]
        );
    }

    #[test]
    fn leaves_macro_input_without_modules_to_be_read_as_macro_input() {
        assert_eq!(
            declared_modules("cfg_net! { pub use crate::net::TcpStream; }"),
            None
        );
        assert_eq!(declared_modules("stringify! { mod text; }"), None);
        assert_eq!(
            declared_modules("macro_rules! declare { () => { mod a; }; }"),
            None
        );
        assert_eq!(declared_modules("vec![1, 2, 3];"), None);
    }

    #[test]
    fn reads_modules_in_macro_input_only_up_to_the_nesting_limit() {
        let declaration = |depth: usize| {
            let (open, close) = ("[".repeat(depth), "]".repeat(depth));
            format!("cfg_net! {{ mod net; const ROWS: u8 = {open}0{close}; }}")
        };

        assert_eq!(
            declared_modules(&declaration(MAX_INPUT_NESTING)),
            Some(vec!["net".to_owned()])
        );
        assert_eq!(declared_modules(&declaration(MAX_INPUT_NESTING + 1)), None);

        let nested_calls = |depth: usize| {
            let (open, close) = ("cfg_net! { ".repeat(depth), " }".repeat(depth));
            format!("cfg_net! {{ {open}mod deep;{close} }}")
        };
        assert_eq!(
            declared_modules(&nested_calls(MAX_INPUT_NESTING)),
            Some(vec!["deep".to_owned()])
        );
        assert_eq!(declared_modules(&nested_calls(MAX_INPUT_NESTING + 1)), None);
    }

    #[test]
    fn recognizes_macro_rules_templates_that_declare_module_files() {
        let defines = |source: &str| {
            let Item::Macro(item) =
                syn::parse_str::<Item>(source).expect("fixture item should parse")
            else {
                panic!("fixture should be a macro item");
            };
            defines_module_declaring_macro(&item)
        };

        for source in [
            "macro_rules! crate_root { () => { mod lib { pub use core::*; } pub mod de; }; }",
            "macro_rules! declare { ($name:ident) => { mod $name; }; }",
            "macro_rules! twice { () => {}; ($x:expr) => { #[cfg(unix)] { mod unix; } }; }",
            "cfg_if! { if #[cfg(unix)] { macro_rules! declare { () => { mod unix; } } } }",
        ] {
            assert!(defines(source), "{source} should declare a module file");
        }
        for source in [
            "macro_rules! cfg_net { ($($item:item)*) => { $( #[cfg(feature = \"net\")] $item )* }; }",
            "macro_rules! inline { () => { mod tests {} }; }",
            "macro_rules! matcher { (mod $name:ident;) => {}; }",
            "cfg_rt! { pub mod runtime; }",
            "stringify! { mod text; }",
        ] {
            assert!(!defines(source), "{source} should declare no module file");
        }
    }
}
