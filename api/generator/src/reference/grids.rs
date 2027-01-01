//! Writes `docs/reference/grids.md`, the page that lists the grids of `dageist-polars-fuzz`.
//!
//! The page lists each file of the grid folder with the number of its grids, whether the engine
//! worker judges their cells and the first paragraph of its module doc. A second table lists each
//! grid by name.
//!
//! The generator reads each file with `syn`. The name of a grid is the first argument of
//! `Grid::<P>::new`, `grid_in_a_process_of_its_own` or `Cells::new`. If that argument is a
//! parameter, a local binding or a constant, the generator follows it to the string literals that
//! the source gives it. A name that the generator cannot find stops the page with an error.
//!
//! The engine worker also judges the cells of a grid when its judge calls `Question::judge`,
//! `with_worker` or `parity::second_judge`. A grid whose judge calls `parity::unwired()` is not
//! wired: its tally says `worker parity: not wired into this grid` when a run asks for the worker.
//! The generator looks for these calls in the function that makes the grid and in its callees. If
//! that scope does not decide, it grows by the callers of its functions, up to three times. A grid
//! that the generator cannot decide stops the page with an error.
//!
//! A macro whose body does not parse as a list of expressions, and that names `Grid`, `Cells` or
//! `grid_in_a_process_of_its_own`, also stops the page with an error, because the generator cannot
//! find the grids that it makes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};

use super::{Page, REFRESH_COMMAND, table};

/// The page, from the workspace root.
const PAGE: &str = "docs/reference/grids.md";
/// The folder of the grid files, from the workspace root.
const FOLDER: &str = "crates/dageist-polars/fuzz/tests/grids";
/// The module that writes the page, from the workspace root.
const WRITER: &str = "api/generator/src/reference/grids.rs";
/// The root of the test target and the code that the grid files share. The page leaves out the
/// grids in them, because those check the shared code.
const SUPPORT: [&str; 4] = ["child.rs", "main.rs", "panic_support.rs", "shared_lines.rs"];
/// The number of times that the scope of a grid grows by the callers of its functions.
const GROWTHS: usize = 3;

/// Writes the page of the workspace at `root`.
pub(super) fn page(root: &Path) -> Result<Page, String> {
    let folder = root.join(FOLDER);
    let entries = std::fs::read_dir(&folder)
        .map_err(|error| format!("read {}: {error}", folder.display()))?;
    let mut files = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|error| format!("read {}: {error}", folder.display()))?
            .path();
        if path.extension().is_some_and(|extension| extension == "rs") && path.is_file() {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| format!("{} has a name that is not UTF-8", path.display()))?
                .to_owned();
            let text = std::fs::read_to_string(&path)
                .map_err(|error| format!("read {}: {error}", path.display()))?;
            files.push((name, text));
        }
    }
    let text = render(&files).map_err(|error| format!("cannot write {PAGE}: {error}"))?;
    Ok(Page {
        path: PAGE.to_owned(),
        text,
    })
}

/// The page, from the name and the content of each Rust file of the grid folder.
fn render(files: &[(String, String)]) -> Result<String, String> {
    let sources = Sources::read(files)?;
    let (grid_files, support) = sources.grid_files()?;
    let mut grids = grid_files
        .iter()
        .flat_map(|file| {
            file.grids
                .iter()
                .map(move |(name, wired)| (name.as_str(), file.source, *wired))
        })
        .collect::<Vec<_>>();
    grids.sort_by_key(|(name, _, _)| *name);
    let wired_count = grids.iter().filter(|(_, _, wired)| *wired).count();

    let mut lines = vec![
        "# Grids".to_owned(),
        String::new(),
        "This page lists each grid of `dageist-polars-fuzz`, the file that builds it and whether \
         the engine worker judges its cells a second time."
            .to_owned(),
        String::new(),
        format!(
            "> The module [`{WRITER}`](../../{WRITER}) of the API generator writes this page from \
             the files in [`{FOLDER}/`](../../{FOLDER}/). Do not edit it. To refresh it, run \
             `{REFRESH_COMMAND}`."
        ),
        String::new(),
        "The first table gives the number of grids in each file. The second lists each grid by \
         the name that its failures and its tally use."
            .to_owned(),
        String::new(),
        "In the column **Worker**, \"Yes\" means that the engine worker also judges the cells \
         when a run sets `DAGEIST_GRID_WORKER`. \"No\" means that the tally says `worker parity: \
         not wired into this grid` when a run sets the variable. \"Partly\" means that the file \
         has grids of the two kinds."
            .to_owned(),
        String::new(),
        format!(
            "The folder has {} grid files with {} grids. The engine worker judges the cells of \
             {wired_count} of them.",
            grid_files.len(),
            grids.len()
        ),
        String::new(),
        "## Grid files".to_owned(),
        String::new(),
    ];
    let mut file_rows = Vec::new();
    for file in &grid_files {
        file_rows.push(vec![
            link(&file.source.name),
            file.grids.len().to_string(),
            file.wiring().to_owned(),
            markdown(&file.source.first_paragraph()?),
        ]);
    }
    lines.extend(table(
        &["File", "Grids", "Worker", "Description"],
        &file_rows,
    ));
    lines.extend([String::new(), "## Grids".to_owned(), String::new()]);
    let grid_rows = grids
        .iter()
        .map(|(name, source, wired)| {
            vec![
                format!("`{name}`"),
                link(&source.name),
                if *wired { "Yes" } else { "No" }.to_owned(),
            ]
        })
        .collect::<Vec<_>>();
    lines.extend(table(&["Grid", "File", "Worker"], &grid_rows));
    lines.extend([
        String::new(),
        "## Support files".to_owned(),
        String::new(),
        "These hold the root of the test target and the shared code of the grid files. The \
         tables above leave out their grids, which test that code."
            .to_owned(),
        String::new(),
    ]);
    let mut support_rows = Vec::new();
    for source in support {
        support_rows.push(vec![
            link(&source.name),
            markdown(&source.first_paragraph()?),
        ]);
    }
    lines.extend(table(&["File", "Description"], &support_rows));
    lines.push(String::new());
    Ok(lines.join("\n"))
}

fn link(name: &str) -> String {
    format!("[`{name}`](../../{FOLDER}/{name})")
}

/// The doc text as a table cell. A link of rustdoc becomes its words, and each `|` is escaped.
fn markdown(text: &str) -> String {
    let mut plain = String::new();
    let mut rest = text;
    // A link with a target, `[text](target)`, becomes `text`.
    while let Some(open) = rest.find('[') {
        plain.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let link = after.find(']').and_then(|close| {
            let target = after[close + 1..].strip_prefix('(')?;
            let end = target.find(')')?;
            (close > 0).then(|| (&after[..close], &target[end + 1..]))
        });
        match link {
            Some((words, next)) => {
                plain.push_str(words);
                rest = next;
            }
            None => {
                plain.push('[');
                rest = after;
            }
        }
    }
    plain.push_str(rest);

    let mut cell = String::new();
    let mut rest = plain.as_str();
    // A link to an item, ``[`item`]``, becomes `` `item` ``.
    while let Some(open) = rest.find("[`") {
        cell.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        let item = after
            .find(['`', ']'])
            .filter(|end| *end > 0 && after[*end..].starts_with("`]"));
        match item {
            Some(end) => {
                cell.push('`');
                cell.push_str(&after[..end]);
                cell.push('`');
                rest = &after[end + 2..];
            }
            None => {
                cell.push('[');
                rest = &rest[open + 1..];
            }
        }
    }
    cell.push_str(rest);
    cell.replace('|', "\\|")
}

/// Where a grid name or a call stands: in a function, or in a `static` or `const` outside one.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Anchor {
    Function(String),
    Item(String),
}

/// A function, or a `static` or `const` outside one, with the local bindings of its body in the
/// order of the source.
struct Context {
    anchor: Anchor,
    parameters: Vec<String>,
    bindings: Vec<(String, syn::Expr)>,
}

/// A call of a path, such as `Grid::<P>::new(...)` or `helper(...)`.
struct Call {
    segments: Vec<String>,
    arguments: Vec<syn::Expr>,
    context: Option<usize>,
    /// The number of bindings of the context that come before the call.
    bindings: usize,
}

impl Call {
    fn callee(&self) -> &str {
        self.segments.last().map_or("", String::as_str)
    }

    fn makes_a_grid(&self) -> bool {
        let before_last = self
            .segments
            .len()
            .checked_sub(2)
            .map(|at| self.segments[at].as_str());
        self.callee() == "grid_in_a_process_of_its_own"
            || (self.callee() == "new" && matches!(before_last, Some("Grid" | "Cells")))
    }
}

/// A `static` or `const` whose value is a string literal.
struct Constant {
    name: String,
    value: String,
    anchor: Anchor,
}

/// What the body of one function holds, for the wiring of a grid.
#[derive(Default)]
struct Body {
    /// The functions that it calls by path, and the names that it gives as arguments.
    called: BTreeSet<String>,
    /// Each identifier that it holds, except a method or a field after a `.`.
    named: BTreeSet<String>,
    wired: bool,
    unwired: bool,
}

/// One Rust file of the grid folder.
struct Source {
    name: String,
    stem: String,
    file: syn::File,
    contexts: Vec<Context>,
    calls: Vec<Call>,
    constants: Vec<Constant>,
    functions: Vec<(String, Body)>,
    /// The modules that it names as `super::module`.
    modules: BTreeSet<String>,
}

impl Source {
    fn read(name: &str, text: &str) -> Result<Self, String> {
        let file = syn::parse_file(text).map_err(|error| format!("{name}: {error}"))?;
        let mut collector = Collector::default();
        collector.visit_file(&file);
        if let Some(macro_name) = collector.unread.first() {
            return Err(format!(
                "{name}: the macro `{macro_name}!` has a body that names a grid maker and that the \
                 generator cannot read"
            ));
        }
        Ok(Self {
            name: name.to_owned(),
            stem: name.strip_suffix(".rs").unwrap_or(name).to_owned(),
            file,
            contexts: collector.contexts,
            calls: collector.calls,
            constants: collector.constants,
            functions: collector.functions,
            modules: collector.modules,
        })
    }

    /// The first paragraph of the module doc, as one line.
    fn first_paragraph(&self) -> Result<String, String> {
        let mut words = Vec::new();
        for attribute in &self.file.attrs {
            let Some(line) = doc_line(attribute) else {
                break;
            };
            let line = line.trim();
            if line.is_empty() {
                if words.is_empty() {
                    continue;
                }
                break;
            }
            words.push(line.to_owned());
        }
        if words.is_empty() {
            return Err(format!("{} has no module doc", self.name));
        }
        Ok(words.join(" "))
    }

    fn bodies<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Body> {
        self.functions
            .iter()
            .filter(move |(function, _)| function == name)
            .map(|(_, body)| body)
    }

    fn defines(&self, name: &str) -> bool {
        self.bodies(name).next().is_some()
    }

    /// The functions whose body holds `name`, by name.
    fn users(&self, name: &str) -> BTreeSet<String> {
        self.functions
            .iter()
            .filter(|(function, body)| function != name && body.named.contains(name))
            .map(|(function, _)| function.clone())
            .collect()
    }

    /// The names in `names` that the file defines, with each function that they call at any depth.
    fn reached(&self, names: &BTreeSet<String>) -> BTreeSet<String> {
        let mut scope = BTreeSet::new();
        let mut pending = names.iter().cloned().collect::<Vec<_>>();
        while let Some(name) = pending.pop() {
            if !self.defines(&name) || !scope.insert(name.clone()) {
                continue;
            }
            for body in self.bodies(&name) {
                pending.extend(body.called.iter().cloned());
            }
        }
        scope
    }

    /// Whether the functions in `names`, and each callee of theirs, make the engine worker judge
    /// the cells. The answer is `None` when they call both kinds, or when they call neither.
    fn verdict(&self, names: &BTreeSet<String>) -> Option<bool> {
        let scope = self.reached(names);
        let bodies = scope.iter().flat_map(|name| self.bodies(name));
        let (mut wired, mut unwired) = (false, false);
        for body in bodies {
            wired |= body.wired;
            unwired |= body.unwired;
        }
        (wired != unwired).then_some(wired)
    }

    /// Whether the engine worker judges the cells of a grid whose name and call stand at
    /// `anchors`.
    ///
    /// The scope starts at the function of each anchor. An anchor in a `static` or `const` gives
    /// each function that names the item instead. If the scope does not decide, it grows by the
    /// callers of its functions, up to three times.
    fn wiring(&self, anchors: &BTreeSet<Anchor>) -> Option<bool> {
        let mut names = BTreeSet::new();
        for anchor in anchors {
            match anchor {
                Anchor::Function(name) => {
                    names.insert(name.clone());
                }
                Anchor::Item(name) => names.extend(self.users(name)),
            }
        }
        for _ in 0..GROWTHS {
            if let Some(verdict) = self.verdict(&names) {
                return Some(verdict);
            }
            let callers = names
                .iter()
                .flat_map(|name| self.users(name))
                .collect::<Vec<_>>();
            names.extend(callers);
        }
        self.verdict(&names)
    }
}

/// The text of a doc attribute, such as the line of a `//!` comment.
fn doc_line(attribute: &syn::Attribute) -> Option<String> {
    if !matches!(attribute.style, syn::AttrStyle::Inner(_)) || !attribute.path().is_ident("doc") {
        return None;
    }
    let syn::Meta::NameValue(pair) = &attribute.meta else {
        return None;
    };
    match &pair.value {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(text),
            ..
        }) => Some(text.value()),
        _ => None,
    }
}

/// A grid name that the source gives, with the file and the place of its literal.
struct Named {
    name: String,
    holder: usize,
    anchor: Option<Anchor>,
}

/// A grid file: its source and whether the engine worker judges each of its grids.
struct GridFile<'a> {
    source: &'a Source,
    grids: BTreeMap<String, bool>,
}

impl GridFile<'_> {
    fn wiring(&self) -> &'static str {
        let wired = self.grids.values().filter(|wired| **wired).count();
        if wired == self.grids.len() {
            "Yes"
        } else if wired == 0 {
            "No"
        } else {
            "Partly"
        }
    }
}

/// The Rust files of the grid folder, sorted by name.
struct Sources {
    sources: Vec<Source>,
}

impl Sources {
    fn read(files: &[(String, String)]) -> Result<Self, String> {
        let mut sources = files
            .iter()
            .map(|(name, text)| Source::read(name, text))
            .collect::<Result<Vec<_>, _>>()?;
        sources.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(Self { sources })
    }

    /// Each grid file with its grids, and the support sources.
    fn grid_files(&self) -> Result<(Vec<GridFile<'_>>, Vec<&Source>), String> {
        let missing = SUPPORT
            .iter()
            .filter(|name| !self.sources.iter().any(|source| source.name == **name))
            .copied()
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            return Err(format!(
                "the support files {} are not in {FOLDER}",
                missing.join(", ")
            ));
        }
        let mut files = Vec::new();
        let mut support = Vec::new();
        for (index, source) in self.sources.iter().enumerate() {
            if SUPPORT.contains(&source.name.as_str()) {
                support.push(source);
                continue;
            }
            files.push(self.grid_file(index)?);
        }
        let mut owners = BTreeMap::<&str, Vec<&str>>::new();
        for file in &files {
            for name in file.grids.keys() {
                owners.entry(name).or_default().push(&file.source.name);
            }
        }
        let repeated = owners
            .iter()
            .filter(|(_, owners)| owners.len() > 1)
            .map(|(name, owners)| format!("`{name}` in {}", owners.join(", ")))
            .collect::<Vec<_>>();
        if !repeated.is_empty() {
            return Err(format!(
                "a grid name occurs in more than one file: {}",
                repeated.join("; ")
            ));
        }
        Ok((files, support))
    }

    fn grid_file(&self, index: usize) -> Result<GridFile<'_>, String> {
        let source = &self.sources[index];
        let mut made = BTreeMap::<String, BTreeSet<Anchor>>::new();
        for call in source.calls.iter().filter(|call| call.makes_a_grid()) {
            let Some(argument) = call.arguments.first() else {
                return Err(format!("{}: a grid is made with no name", source.name));
            };
            let mut seen = BTreeSet::new();
            let named = self.resolve(index, call.context, call.bindings, argument, &mut seen)?;
            for Named {
                name,
                holder,
                anchor,
            } in named
            {
                let anchors = made.entry(name).or_default();
                if let Some(context) = call.context {
                    anchors.insert(source.contexts[context].anchor.clone());
                }
                if let Some(anchor) = anchor.filter(|_| holder == index) {
                    anchors.insert(anchor);
                }
            }
        }
        if made.is_empty() {
            return Err(format!(
                "{} makes no grid. If it holds shared code, add it to `SUPPORT` in {WRITER}.",
                source.name
            ));
        }
        let mut grids = BTreeMap::new();
        let mut unknown = Vec::new();
        for (name, anchors) in made {
            match source.wiring(&anchors) {
                Some(wired) => {
                    grids.insert(name, wired);
                }
                None => unknown.push(name),
            }
        }
        if !unknown.is_empty() {
            return Err(format!(
                "{}: the generator cannot tell whether the engine worker judges the grids {}",
                source.name,
                unknown.join(", ")
            ));
        }
        Ok(GridFile { source, grids })
    }

    /// The grid names that the expression can hold. The expression stands in a context of the file
    /// at `index`, after its first `bindings` local bindings.
    fn resolve(
        &self,
        index: usize,
        context: Option<usize>,
        bindings: usize,
        expression: &syn::Expr,
        seen: &mut BTreeSet<(usize, Option<usize>, usize, String)>,
    ) -> Result<Vec<Named>, String> {
        let source = &self.sources[index];
        let anchor = context.map(|context| source.contexts[context].anchor.clone());
        let mut literals = Literals::default();
        literals.visit_expr(expression);
        if !literals.found.is_empty() {
            return Ok(literals
                .found
                .into_iter()
                .map(|name| Named {
                    name,
                    holder: index,
                    anchor: anchor.clone(),
                })
                .collect());
        }
        let place = match &anchor {
            Some(Anchor::Function(name)) => format!("{}, in `{name}`", source.name),
            Some(Anchor::Item(name)) => format!("{}, in `{name}`", source.name),
            None => source.name.clone(),
        };
        let Some(name) = identifier(expression) else {
            return Err(format!(
                "{place}: the name of a grid is not a string literal or one identifier"
            ));
        };
        // The keys of the resolutions that lead to this one. A key that comes back is a cycle.
        let key = (index, context, bindings, name.clone());
        if !seen.insert(key.clone()) {
            return Err(format!(
                "{place}: the name of a grid, `{name}`, refers to itself"
            ));
        }
        let found = self.resolve_name(index, context, bindings, &name, &place, seen);
        seen.remove(&key);
        found
    }

    /// The grid names that the identifier `name` can hold: a local binding before the expression,
    /// a parameter of its function, or a constant of a file.
    fn resolve_name(
        &self,
        index: usize,
        context: Option<usize>,
        bindings: usize,
        name: &str,
        place: &str,
        seen: &mut BTreeSet<(usize, Option<usize>, usize, String)>,
    ) -> Result<Vec<Named>, String> {
        let source = &self.sources[index];
        if let Some(context_index) = context {
            let held = &source.contexts[context_index];
            let binding = held.bindings[..bindings]
                .iter()
                .rposition(|(bound, _)| *bound == name);
            if let Some(position) = binding {
                let value = &held.bindings[position].1;
                return self.resolve(index, context, position, value, seen);
            }
            if let Some(position) = held.parameters.iter().position(|held| *held == name) {
                return self.given(index, context_index, position, seen);
            }
        }
        let holders =
            std::iter::once(index).chain((0..self.sources.len()).filter(|other| *other != index));
        for holder in holders {
            let constant = self.sources[holder]
                .constants
                .iter()
                .find(|constant| constant.name == name);
            if let Some(constant) = constant {
                return Ok(vec![Named {
                    name: constant.value.clone(),
                    holder,
                    anchor: Some(constant.anchor.clone()),
                }]);
            }
        }
        Err(format!(
            "{place}: the generator cannot find the name of a grid, `{name}`"
        ))
    }

    /// The grid names that the callers of the function of a context give it at the parameter
    /// `position`. The callers are in the same file, or in another that names its module.
    fn given(
        &self,
        index: usize,
        context: usize,
        position: usize,
        seen: &mut BTreeSet<(usize, Option<usize>, usize, String)>,
    ) -> Result<Vec<Named>, String> {
        let source = &self.sources[index];
        let held = &source.contexts[context];
        let Anchor::Function(function) = &held.anchor else {
            return Ok(Vec::new());
        };
        let mut found = Vec::new();
        for (caller_index, caller) in self.sources.iter().enumerate() {
            if caller_index != index && !caller.modules.contains(&source.stem) {
                continue;
            }
            for call in caller.calls.iter().filter(|call| call.callee() == function) {
                if let Some(argument) = call.arguments.get(position) {
                    found.extend(self.resolve(
                        caller_index,
                        call.context,
                        call.bindings,
                        argument,
                        seen,
                    )?);
                }
            }
        }
        if found.is_empty() {
            return Err(format!(
                "{}: no call of `{function}` gives its parameter `{}` a grid name",
                source.name, held.parameters[position]
            ));
        }
        Ok(found)
    }
}

/// The one identifier that an expression names, such as `name` or `&name`.
fn identifier(expression: &syn::Expr) -> Option<String> {
    match expression {
        syn::Expr::Path(path) if path.qself.is_none() => {
            path.path.get_ident().map(ToString::to_string)
        }
        syn::Expr::Reference(reference) => identifier(&reference.expr),
        syn::Expr::Paren(inner) => identifier(&inner.expr),
        syn::Expr::Group(inner) => identifier(&inner.expr),
        _ => None,
    }
}

/// The name that a pattern binds, such as `name` in `let name: &str`.
fn bound(pattern: &syn::Pat) -> Option<String> {
    match pattern {
        syn::Pat::Ident(ident) => Some(ident.ident.to_string()),
        syn::Pat::Type(typed) => bound(&typed.pat),
        syn::Pat::Reference(reference) => bound(&reference.pat),
        _ => None,
    }
}

/// The expressions of a macro body, such as the arguments of `assert!(...)`. The list is empty for
/// a body of another form.
fn macro_expressions(mac: &syn::Macro) -> Vec<syn::Expr> {
    read_macro(mac).unwrap_or_default()
}

/// The expressions of a macro body, or `None` for a body of another form.
fn read_macro(mac: &syn::Macro) -> Option<Vec<syn::Expr>> {
    mac.parse_body_with(Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated)
        .ok()
        .map(|expressions| expressions.into_iter().collect())
}

/// Whether the body of a macro names a function or a type that makes a grid.
fn names_a_grid_maker(mac: &syn::Macro) -> bool {
    mac.tokens
        .to_string()
        .split(|character: char| !(character.is_alphanumeric() || character == '_'))
        .any(|word| matches!(word, "Grid" | "Cells" | "grid_in_a_process_of_its_own"))
}

/// The string literals of an expression.
#[derive(Default)]
struct Literals {
    found: Vec<String>,
}

impl Visit<'_> for Literals {
    fn visit_lit_str(&mut self, literal: &syn::LitStr) {
        self.found.push(literal.value());
    }

    fn visit_macro(&mut self, mac: &syn::Macro) {
        for expression in macro_expressions(mac) {
            self.visit_expr(&expression);
        }
    }
}

/// Reads the contexts, calls, constants and function bodies of a file.
#[derive(Default)]
struct Collector {
    contexts: Vec<Context>,
    current: Option<usize>,
    calls: Vec<Call>,
    constants: Vec<Constant>,
    functions: Vec<(String, Body)>,
    modules: BTreeSet<String>,
    /// The macros that name a grid maker and have a body that the generator cannot read.
    unread: Vec<String>,
}

impl Collector {
    fn function(
        &mut self,
        name: &syn::Ident,
        inputs: &Punctuated<syn::FnArg, syn::Token![,]>,
        block: &syn::Block,
    ) {
        let parameters = inputs
            .iter()
            .map(|input| match input {
                syn::FnArg::Receiver(_) => "self".to_owned(),
                syn::FnArg::Typed(typed) => bound(&typed.pat).unwrap_or_default(),
            })
            .collect();
        let mut body = Body::default();
        body.visit_block(block);
        self.functions.push((name.to_string(), body));
        self.within(
            Anchor::Function(name.to_string()),
            parameters,
            |collector| {
                collector.visit_block(block);
            },
        );
    }

    fn within(&mut self, anchor: Anchor, parameters: Vec<String>, visit: impl FnOnce(&mut Self)) {
        self.contexts.push(Context {
            anchor,
            parameters,
            bindings: Vec::new(),
        });
        let outer = self.current.replace(self.contexts.len() - 1);
        visit(self);
        self.current = outer;
    }

    /// Records a `static` or `const` and reads its value.
    fn item(&mut self, name: &syn::Ident, value: &syn::Expr) {
        let anchor = match self.current {
            Some(context) => self.contexts[context].anchor.clone(),
            None => Anchor::Item(name.to_string()),
        };
        if let syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(literal),
            ..
        }) = value
        {
            self.constants.push(Constant {
                name: name.to_string(),
                value: literal.value(),
                anchor: anchor.clone(),
            });
        }
        if self.current.is_some() {
            self.visit_expr(value);
        } else {
            self.within(anchor, Vec::new(), |collector| collector.visit_expr(value));
        }
    }
}

impl Visit<'_> for Collector {
    fn visit_item_fn(&mut self, function: &syn::ItemFn) {
        self.function(&function.sig.ident, &function.sig.inputs, &function.block);
    }

    fn visit_impl_item_fn(&mut self, function: &syn::ImplItemFn) {
        self.function(&function.sig.ident, &function.sig.inputs, &function.block);
    }

    fn visit_trait_item_fn(&mut self, function: &syn::TraitItemFn) {
        if let Some(block) = &function.default {
            self.function(&function.sig.ident, &function.sig.inputs, block);
        }
    }

    fn visit_item_const(&mut self, item: &syn::ItemConst) {
        self.item(&item.ident, &item.expr);
    }

    fn visit_item_static(&mut self, item: &syn::ItemStatic) {
        self.item(&item.ident, &item.expr);
    }

    fn visit_impl_item_const(&mut self, item: &syn::ImplItemConst) {
        self.item(&item.ident, &item.expr);
    }

    fn visit_local(&mut self, local: &syn::Local) {
        visit::visit_local(self, local);
        let (Some(context), Some(name), Some(init)) =
            (self.current, bound(&local.pat), &local.init)
        else {
            return;
        };
        self.contexts[context]
            .bindings
            .push((name, (*init.expr).clone()));
    }

    fn visit_expr_call(&mut self, call: &syn::ExprCall) {
        if let syn::Expr::Path(path) = call.func.as_ref() {
            self.calls.push(Call {
                segments: path
                    .path
                    .segments
                    .iter()
                    .map(|segment| segment.ident.to_string())
                    .collect(),
                arguments: call.args.iter().cloned().collect(),
                context: self.current,
                bindings: self
                    .current
                    .map_or(0, |context| self.contexts[context].bindings.len()),
            });
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_path(&mut self, path: &syn::Path) {
        let mut segments = path.segments.iter();
        if let (Some(first), Some(second)) = (segments.next(), segments.next())
            && first.ident == "super"
        {
            self.modules.insert(second.ident.to_string());
        }
        visit::visit_path(self, path);
    }

    fn visit_use_path(&mut self, path: &syn::UsePath) {
        if path.ident == "super" {
            match path.tree.as_ref() {
                syn::UseTree::Path(next) => {
                    self.modules.insert(next.ident.to_string());
                }
                syn::UseTree::Name(next) => {
                    self.modules.insert(next.ident.to_string());
                }
                syn::UseTree::Rename(next) => {
                    self.modules.insert(next.ident.to_string());
                }
                syn::UseTree::Group(group) => {
                    for tree in &group.items {
                        match tree {
                            syn::UseTree::Path(next) => {
                                self.modules.insert(next.ident.to_string());
                            }
                            syn::UseTree::Name(next) => {
                                self.modules.insert(next.ident.to_string());
                            }
                            syn::UseTree::Rename(next) => {
                                self.modules.insert(next.ident.to_string());
                            }
                            syn::UseTree::Glob(_) | syn::UseTree::Group(_) => {}
                        }
                    }
                }
                syn::UseTree::Glob(_) => {}
            }
        }
        visit::visit_use_path(self, path);
    }

    fn visit_macro(&mut self, mac: &syn::Macro) {
        visit::visit_macro(self, mac);
        match read_macro(mac) {
            Some(expressions) => {
                for expression in expressions {
                    self.visit_expr(&expression);
                }
            }
            None if names_a_grid_maker(mac) => self.unread.push(
                mac.path
                    .segments
                    .last()
                    .map_or_else(String::new, |segment| segment.ident.to_string()),
            ),
            None => {}
        }
    }
}

/// Whether an identifier names a value of `Question` in the grid files: `asked`, or lowercase
/// letters and `_` around `question`.
fn names_a_question(name: &str) -> bool {
    name == "asked"
        || (name.contains("question")
            && name
                .chars()
                .all(|character| character.is_ascii_lowercase() || character == '_'))
}

/// Whether the receiver of a `.judge(...)` is a value of `Question`. Calls of methods, such as
/// `.with_dtypes()`, can stand between the value and `.judge`.
fn is_question(receiver: &syn::Expr) -> bool {
    match receiver {
        syn::Expr::Path(path) => path
            .path
            .segments
            .last()
            .is_some_and(|segment| names_a_question(&segment.ident.to_string())),
        syn::Expr::Field(field) => {
            matches!(&field.member, syn::Member::Named(name) if names_a_question(&name.to_string()))
        }
        syn::Expr::Call(call) => matches!(call.func.as_ref(), syn::Expr::Path(path)
        if path.path.segments.last().is_some_and(|segment| {
            names_a_question(&segment.ident.to_string())
        })),
        syn::Expr::MethodCall(call) => {
            names_a_question(&call.method.to_string()) || is_question(&call.receiver)
        }
        _ => false,
    }
}

/// The name that an argument gives, such as the judge in `.judge(judged)`.
fn given_name(argument: &syn::Expr) -> Option<String> {
    match argument {
        syn::Expr::Path(path) if path.qself.is_none() => {
            path.path.get_ident().map(ToString::to_string)
        }
        _ => None,
    }
}

impl Visit<'_> for Body {
    fn visit_expr_call(&mut self, call: &syn::ExprCall) {
        if let syn::Expr::Path(path) = call.func.as_ref() {
            let segments = path
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect::<Vec<_>>();
            match segments.as_slice() {
                [.., last] if last == "with_worker" => self.wired = true,
                [.., parity, last] if parity == "parity" && last == "second_judge" => {
                    self.wired = true;
                }
                [.., last] if last == "unwired" && call.args.is_empty() => self.unwired = true,
                _ => {}
            }
            if let Some(last) = segments.last() {
                self.called.insert(last.clone());
            }
        }
        self.called.extend(call.args.iter().filter_map(given_name));
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &syn::ExprMethodCall) {
        let method = call.method.to_string();
        if (method == "judge" && is_question(&call.receiver)) || method == "with_worker" {
            self.wired = true;
        }
        if method == "unwired" && call.args.is_empty() {
            self.unwired = true;
        }
        self.called.extend(call.args.iter().filter_map(given_name));
        // The method name stays out of `named`.
        self.visit_expr(&call.receiver);
        if let Some(turbofish) = &call.turbofish {
            self.visit_angle_bracketed_generic_arguments(turbofish);
        }
        for argument in &call.args {
            self.visit_expr(argument);
        }
    }

    fn visit_expr_field(&mut self, field: &syn::ExprField) {
        // The field name stays out of `named`.
        self.visit_expr(&field.base);
    }

    fn visit_ident(&mut self, ident: &syn::Ident) {
        self.named.insert(ident.to_string());
    }

    fn visit_macro(&mut self, mac: &syn::Macro) {
        visit::visit_macro(self, mac);
        for expression in macro_expressions(mac) {
            self.visit_expr(&expression);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The support files, each with a module doc.
    fn support() -> Vec<(String, String)> {
        SUPPORT
            .iter()
            .map(|name| {
                (
                    (*name).to_owned(),
                    format!("//! The support file {name}.\n"),
                )
            })
            .collect()
    }

    fn files(grid_files: &[(&str, &str)]) -> Vec<(String, String)> {
        let mut files = support();
        files.extend(
            grid_files
                .iter()
                .map(|(name, text)| ((*name).to_owned(), (*text).to_owned())),
        );
        files
    }

    /// The grids of each grid file, with whether the engine worker judges each.
    fn grids(grid_files: &[(&str, &str)]) -> Result<BTreeMap<String, Vec<(String, bool)>>, String> {
        let sources = Sources::read(&files(grid_files))?;
        let (files, _) = sources.grid_files()?;
        Ok(files
            .into_iter()
            .map(|file| {
                (
                    file.source.name.clone(),
                    file.grids.into_iter().collect::<Vec<_>>(),
                )
            })
            .collect())
    }

    fn named(names: &[(&str, bool)]) -> Vec<(String, bool)> {
        names
            .iter()
            .map(|(name, wired)| ((*name).to_owned(), *wired))
            .collect()
    }

    #[test]
    fn a_grid_named_by_a_literal_with_a_question_judge_is_wired() {
        let source = r#"//! Doc.
fn grid() {
    Grid::<Point>::new("first")
        .judge(|point| question(point).with_dtypes().judge(point));
}
"#;

        assert_eq!(
            grids(&[("one.rs", source)]).unwrap()["one.rs"],
            named(&[("first", true)])
        );
    }

    #[test]
    fn a_grid_whose_judge_calls_unwired_is_not_wired() {
        let source = r#"//! Doc.
fn grid() {
    Grid::<Point>::new("first").judge(|point| judged(point).second_judge(parity::unwired()));
}
"#;

        assert_eq!(
            grids(&[("one.rs", source)]).unwrap()["one.rs"],
            named(&[("first", false)])
        );
    }

    #[test]
    fn a_grid_name_in_a_parameter_comes_from_each_caller() {
        let source = r#"//! Doc.
fn grid(name: &'static str) -> Grid<Point> {
    Grid::<Point>::new(name).judge(judged)
}

fn judged(point: &Point) -> Judged {
    asked(point).judge()
}

#[test]
fn receivers() {
    grid("receivers");
}

#[test]
fn contexts() {
    let name = "contexts";
    grid(name);
}
"#;

        assert_eq!(
            grids(&[("one.rs", source)]).unwrap()["one.rs"],
            named(&[("contexts", true), ("receivers", true)])
        );
    }

    #[test]
    fn a_grid_name_in_a_constant_of_another_file_is_found() {
        let grid = r#"//! Doc.
use super::names::SHARED;

fn grid() {
    Grid::<Point>::new(SHARED).judge(|point| point.with_worker());
}
"#;
        let names = "//! Doc.\npub(super) const SHARED: &str = \"shared\";\nfn \
                     grid() { Grid::new(\"names\").judge(parity::unwired()); }\n";

        let found = grids(&[("one.rs", grid), ("names.rs", names)]).unwrap();

        assert_eq!(found["one.rs"], named(&[("shared", true)]));
        assert_eq!(found["names.rs"], named(&[("names", false)]));
    }

    #[test]
    fn a_grid_in_a_static_takes_the_wiring_of_the_functions_that_use_it() {
        let source = r#"//! Doc.
const GRID: &str = "in-a-child";
static CELLS: Cells = Cells::new(GRID, "serves");

#[test]
fn grid() {
    Grid::new(GRID).judge(|point| CELLS.judge(point).second_judge(parity::unwired()));
}
"#;

        assert_eq!(
            grids(&[("one.rs", source)]).unwrap()["one.rs"],
            named(&[("in-a-child", false)])
        );
    }

    #[test]
    fn a_grid_whose_function_does_not_decide_takes_the_wiring_of_its_caller() {
        let wired = r#"//! Doc.
fn grid() {
    Grid::<Point>::new("first").judge(judged);
}

fn all() {
    grid();
    cells.with_worker();
}
"#;
        let unwired = r#"//! Doc.
fn grid() {
    Grid::<Point>::new("first").judge(judged);
}

fn all() {
    grid();
    parity::unwired();
}
"#;

        assert_eq!(
            grids(&[("one.rs", wired)]).unwrap()["one.rs"],
            named(&[("first", true)])
        );
        assert_eq!(
            grids(&[("one.rs", unwired)]).unwrap()["one.rs"],
            named(&[("first", false)])
        );
    }

    #[test]
    fn a_grid_whose_scope_holds_both_kinds_stops_the_page() {
        let source = r#"//! Doc.
fn grid() {
    Grid::<Point>::new("first").judge(|point| question.judge(point));
    parity::unwired();
}
"#;

        let error = grids(&[("one.rs", source)]).unwrap_err();

        assert_eq!(
            error,
            "one.rs: the generator cannot tell whether the engine worker judges the grids first"
        );
    }

    #[test]
    fn a_grid_name_that_is_an_expression_stops_the_page() {
        let source = r#"//! Doc.
fn grid(point: Point) {
    Grid::<Point>::new(point.name()).judge(|point| question.judge(point));
}
"#;

        let error = grids(&[("one.rs", source)]).unwrap_err();

        assert_eq!(
            error,
            "one.rs, in `grid`: the name of a grid is not a string literal or one identifier"
        );
    }

    #[test]
    fn a_grid_name_in_two_files_stops_the_page() {
        let source = "//! Doc.\nfn grid() { Grid::new(\"same\").judge(|point| \
                      question.judge(point)); }\n";

        let error = grids(&[("one.rs", source), ("two.rs", source)]).unwrap_err();

        assert_eq!(
            error,
            "a grid name occurs in more than one file: `same` in one.rs, two.rs"
        );
    }

    #[test]
    fn a_macro_that_names_a_grid_maker_and_is_not_readable_stops_the_page() {
        let source = r#"//! Doc.
macro_rules! make {
    ($name:literal) => {
        Grid::<Point>::new($name).judge(|point| question.judge(point))
    };
}
"#;

        let error = grids(&[("one.rs", source)]).unwrap_err();

        assert_eq!(
            error,
            "one.rs: the macro `macro_rules!` has a body that names a grid maker and that the \
             generator cannot read"
        );
    }

    #[test]
    fn a_macro_that_names_no_grid_maker_is_not_an_error() {
        let source = r#"//! Doc.
macro_rules! twice {
    ($value:expr) => {
        $value + $value
    };
}

fn grid() {
    Grid::<Point>::new("first").judge(|point| question.judge(point));
}
"#;

        assert_eq!(
            grids(&[("one.rs", source)]).unwrap()["one.rs"],
            named(&[("first", true)])
        );
    }

    #[test]
    fn a_file_that_makes_no_grid_stops_the_page() {
        let error = grids(&[("helpers.rs", "//! Doc.\nfn helper() {}\n")]).unwrap_err();

        assert!(error.starts_with("helpers.rs makes no grid."));
    }

    #[test]
    fn the_description_is_the_first_paragraph_of_the_module_doc() {
        let source = Source::read(
            "one.rs",
            "//!\n//! The grids of this file\n//! hold `round`.\n//!\n//! More.\nfn a() {}\n",
        )
        .unwrap();

        assert_eq!(
            source.first_paragraph().unwrap(),
            "The grids of this file hold `round`."
        );
    }

    #[test]
    fn a_link_of_rustdoc_in_a_description_becomes_its_text() {
        assert_eq!(
            markdown("See [`Grid`] and [the judge](crate::judge), a | b, [x] and [`y`."),
            "See `Grid` and the judge, a \\| b, [x] and [`y`."
        );
    }

    #[test]
    fn the_page_counts_the_grids_and_lists_each_file() {
        let source = r#"//! The grids of this file hold `round` to Polars.
fn wired_grid() {
    Grid::<Point>::new("round-wired").judge(|point| question.judge(point));
}

fn unwired_grid() {
    Grid::<Point>::new("round-unwired").judge(|point| judged(point));
}

fn judged(point: &Point) -> Judged {
    Judged::new(point).second_judge(parity::unwired())
}
"#;

        let page = render(&files(&[("round.rs", source)])).unwrap();

        assert!(page.contains(
            "The folder has 1 grid files with 2 grids. The engine worker judges the cells of 1 of \
             them."
        ));
        assert!(page.contains(&format!(
            "| [`round.rs`](../../{FOLDER}/round.rs) | 2 | Partly | The grids of this file hold \
             `round` to Polars. |"
        )));
        assert!(page.contains(&format!(
            "| `round-unwired` | [`round.rs`](../../{FOLDER}/round.rs) | No |"
        )));
        assert!(page.contains(&format!(
            "| [`main.rs`](../../{FOLDER}/main.rs) | The support file main.rs. |"
        )));
        assert!(page.ends_with("|\n"));
    }
}
