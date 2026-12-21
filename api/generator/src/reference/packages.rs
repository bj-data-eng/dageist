//! Writes `docs/reference/packages.md`, the page that lists the packages of dageist.
//!
//! The page lists each Cargo package of the workspace and each npm package of the view. The facts
//! come from `cargo metadata`, with every feature on, and from the `package.json` files under
//! `ui/`. The description of each package comes from its manifest.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use super::{Page, REFRESH_COMMAND, table};

/// The page, from the workspace root.
const PAGE: &str = "docs/reference/packages.md";
/// The npm workspace of the view, from the workspace root.
const VIEW: &str = "ui";
/// The module that writes the page, from the workspace root.
const WRITER: &str = "api/generator/src/reference/packages.rs";
/// The script that sets which packages can have Polars in their tree, from the workspace root.
const APPLICATION_SIDE: &str = "api/check-application-side.py";
/// The Polars release source, from the workspace root.
const VENDORED: &str = "vendor/polars";
/// The path from the folder of the page to the workspace root, for links.
const TO_ROOT: &str = "../../";

/// Writes the page of the workspace at `root`.
pub(super) fn page(root: &Path) -> Result<Page, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("read {}: {error}", root.display()))?;
    let metadata = metadata(&root)?;
    let view = view_manifests(&root)?;
    Ok(Page {
        path: PAGE.to_owned(),
        text: render(&root, &metadata, &view)?,
    })
}

/// The output of `cargo metadata` for the workspace at `root`, with every feature on.
fn metadata(root: &Path) -> Result<Value, String> {
    let arguments = [
        "metadata",
        "--offline",
        "--locked",
        "--format-version",
        "1",
        "--all-features",
    ];
    let output = Command::new("cargo")
        .args(arguments)
        .current_dir(root)
        .output()
        .map_err(|error| format!("run `cargo {}`: {error}", arguments.join(" ")))?;
    if !output.status.success() {
        return Err(format!(
            "`cargo {}` failed: {}",
            arguments.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("read the output of `cargo metadata`: {error}"))
}

/// The `package.json` of the npm workspace under `root`, then the one of each of its packages,
/// each with its path and its content.
fn view_manifests(root: &Path) -> Result<Vec<(PathBuf, Value)>, String> {
    let view = root.join(VIEW);
    let workspace = view.join("package.json");
    let mut paths = vec![workspace.clone()];
    let manifest = read_json(&workspace)?;
    for pattern in manifest
        .get("workspaces")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let pattern = pattern.as_str().ok_or_else(|| {
            format!(
                "{} has a workspace that is not a string",
                workspace.display()
            )
        })?;
        paths.extend(
            folders(&view, pattern)?
                .into_iter()
                .map(|folder| folder.join("package.json")),
        );
    }
    paths
        .into_iter()
        .filter(|path| path.is_file())
        .map(|path| Ok((path.clone(), read_json(&path)?)))
        .collect()
}

/// The folders under `view` that a workspace pattern of npm names. The pattern is a path, or one
/// that ends in `/*` for each folder in it.
fn folders(view: &Path, pattern: &str) -> Result<Vec<PathBuf>, String> {
    let Some(parent) = pattern.strip_suffix("/*") else {
        if pattern.contains(['*', '?', '[', '{']) {
            return Err(format!(
                "the workspace pattern `{pattern}` of the view has a wildcard that the generator \
                 cannot read. It reads a path, or one that ends in `/*`."
            ));
        }
        return Ok(vec![view.join(pattern)]);
    };
    let parent = view.join(parent);
    let entries = std::fs::read_dir(&parent)
        .map_err(|error| format!("read {}: {error}", parent.display()))?;
    let mut found = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|error| format!("read {}: {error}", parent.display()))?
            .path();
        if path.is_dir() {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("read {}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("read {}: {error}", path.display()))
}

/// The text of the page, from the metadata of the Cargo workspace at `root` and the manifests of
/// the view.
fn render(root: &Path, metadata: &Value, view: &[(PathBuf, Value)]) -> Result<String, String> {
    let mut lines = vec![
        "# Packages".to_owned(),
        String::new(),
        "This page lists the Cargo packages of the workspace and the npm packages of the view, \
         with the dependencies between them."
            .to_owned(),
        String::new(),
        format!(
            "> The module [`{WRITER}`]({TO_ROOT}{WRITER}) of the API generator writes this page \
             from `cargo metadata` and the `package.json` files under `ui/`. Do not edit this \
             page. To refresh it, run `{REFRESH_COMMAND}`."
        ),
        String::new(),
    ];
    lines.extend(cargo_sections(root, metadata)?);
    lines.push(String::new());
    lines.extend(npm_section(root, view)?);
    Ok(lines.join("\n") + "\n")
}

fn code(text: &str) -> String {
    format!("`{text}`")
}

/// The text as a Markdown table cell: one line, with each `|` escaped.
fn cell(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "\\|")
}

/// The path of a file of the workspace at `root`, relative to it.
fn relative(root: &Path, path: &Path) -> Result<String, String> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| format!("{} is outside {}", path.display(), root.display()))?;
    Ok(relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/"))
}

/// A link to a file of the workspace, from the folder of the page.
fn link(root: &Path, path: &Path) -> Result<String, String> {
    let target = relative(root, path)?;
    Ok(format!("[{target}]({TO_ROOT}{target})"))
}

fn described(
    root: &Path,
    name: &str,
    description: Option<&str>,
    manifest: &Path,
) -> Result<String, String> {
    match description {
        Some(description) if !description.trim().is_empty() => Ok(cell(description)),
        _ => Err(format!(
            "`{name}` has no description in {}. Add one.",
            relative(root, manifest)?
        )),
    }
}

/// The items joined by commas, or a dash for no item.
fn listed(items: &[String]) -> String {
    if items.is_empty() {
        "—".to_owned()
    } else {
        items.join(", ")
    }
}

fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("the metadata of Cargo has no string `{key}`"))
}

fn array<'a>(value: &'a Value, key: &str) -> Result<&'a [Value], String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("the metadata of Cargo has no list `{key}`"))
}

/// The features of a package: each name with what it turns on.
fn feature_map(package: &Value) -> BTreeMap<String, Vec<String>> {
    package
        .get("features")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(name, enables)| {
            let enables = enables
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            (name.clone(), enables)
        })
        .collect()
}

/// The kind of a dependency as `cargo metadata` gives it: `None` for a normal dependency, or
/// `build` or `dev`.
fn kind(value: &Value) -> Option<&str> {
    value.get("kind").and_then(Value::as_str)
}

/// The packages and the resolved dependency graph of the metadata.
struct Graph<'a> {
    root: &'a Path,
    packages: HashMap<&'a str, &'a Value>,
    nodes: HashMap<&'a str, &'a Value>,
}

impl Graph<'_> {
    /// Whether the package is Polars: built from `vendor/polars`, or one of the crates of Polars.
    fn is_polars(&self, package: &Value) -> bool {
        let manifest = package
            .get("manifest_path")
            .and_then(Value::as_str)
            .map(Path::new);
        if manifest.is_some_and(|manifest| manifest.starts_with(self.root.join(VENDORED))) {
            return true;
        }
        let name = package.get("name").and_then(Value::as_str).unwrap_or("");
        name == "polars" || name.starts_with("polars-")
    }

    /// Whether a Polars package is in the tree of `start`.
    ///
    /// The first step follows the dependency kinds in `first_kinds`. Each later step follows the
    /// normal and build dependencies, because the development dependencies of a dependency are
    /// outside the tree.
    fn reaches(&self, start: &str, first_kinds: &[Option<&str>]) -> bool {
        let later_kinds = [None, Some("build")];
        let mut seen = BTreeSet::new();
        let mut pending = vec![(start, first_kinds)];
        while let Some((identifier, kinds)) = pending.pop() {
            let dependencies = self
                .nodes
                .get(identifier)
                .and_then(|node| node.get("deps"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten();
            for dependency in dependencies {
                let follows = dependency
                    .get("dep_kinds")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .any(|dependency_kind| kinds.contains(&kind(dependency_kind)));
                if !follows {
                    continue;
                }
                let Some(target) = dependency.get("pkg").and_then(Value::as_str) else {
                    continue;
                };
                if self
                    .packages
                    .get(target)
                    .is_some_and(|package| self.is_polars(package))
                {
                    return true;
                }
                if seen.insert(target) {
                    pending.push((target, &later_kinds));
                }
            }
        }
        false
    }

    fn polars_in_tree(&self, identifier: &str) -> &'static str {
        if self.reaches(identifier, &[None, Some("build")]) {
            "In its build"
        } else if self.reaches(identifier, &[Some("dev")]) {
            "In its tests"
        } else {
            "No"
        }
    }
}

fn dependency_entry(dependency: &Value, package: &Value) -> Result<String, String> {
    let name = string(dependency, "name")?;
    let mut entry = code(name);
    if kind(dependency) == Some("build") {
        entry.push_str(" (build)");
    }
    if dependency.get("optional").and_then(Value::as_bool) == Some(true) {
        let enabler = format!("dep:{name}");
        let turned_on_by = feature_map(package)
            .into_iter()
            .filter(|(_, enables)| enables.contains(&enabler))
            .map(|(feature, _)| code(&feature))
            .collect::<Vec<_>>();
        entry.push_str(&format!(" (turned on by {})", listed(&turned_on_by)));
    }
    let mut features = dependency
        .get("features")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    if !features.is_empty() {
        features.sort_unstable();
        let features = features.into_iter().map(code).collect::<Vec<_>>();
        entry.push_str(&format!(" with {}", listed(&features)));
    }
    Ok(entry)
}

/// The dependencies of the package on other members of the workspace, of the kinds in `kinds`.
fn workspace_dependencies(
    package: &Value,
    names: &BTreeSet<&str>,
    kinds: &[Option<&str>],
) -> Result<String, String> {
    let mut entries = BTreeSet::new();
    for dependency in array(package, "dependencies")? {
        let name = string(dependency, "name")?;
        let has_path = dependency
            .get("path")
            .and_then(Value::as_str)
            .is_some_and(|path| !path.is_empty());
        if names.contains(name) && has_path && kinds.contains(&kind(dependency)) {
            entries.insert((name.to_owned(), dependency_entry(dependency, package)?));
        }
    }
    Ok(listed(
        &entries
            .into_iter()
            .map(|(_, entry)| entry)
            .collect::<Vec<_>>(),
    ))
}

fn features(package: &Value) -> String {
    let all = feature_map(package);
    let defaults = all.get("default").cloned().unwrap_or_default();
    let entries = all
        .iter()
        .filter(|(name, _)| name.as_str() != "default")
        .map(|(name, enables)| {
            let mut entry = code(name);
            if !enables.is_empty() {
                let mut enables = enables.iter().map(String::as_str).collect::<Vec<_>>();
                enables.sort_unstable();
                let enables = enables.into_iter().map(code).collect::<Vec<_>>();
                entry.push_str(&format!(" ({})", enables.join(", ")));
            }
            if defaults.contains(name) {
                entry.push_str(", on by default");
            }
            entry
        })
        .collect::<Vec<_>>();
    listed(&entries)
}

fn cargo_sections(root: &Path, metadata: &Value) -> Result<Vec<String>, String> {
    let mut packages = HashMap::new();
    for package in array(metadata, "packages")? {
        packages.insert(string(package, "id")?, package);
    }
    let resolve = metadata
        .get("resolve")
        .ok_or_else(|| "the metadata of Cargo has no `resolve`".to_owned())?;
    let mut nodes = HashMap::new();
    for node in array(resolve, "nodes")? {
        nodes.insert(string(node, "id")?, node);
    }
    let graph = Graph {
        root,
        packages,
        nodes,
    };
    let defaults = array(metadata, "workspace_default_members")?
        .iter()
        .filter_map(Value::as_str)
        .collect::<BTreeSet<_>>();
    let mut members = Vec::new();
    for identifier in array(metadata, "workspace_members")? {
        let identifier = identifier
            .as_str()
            .ok_or_else(|| "a workspace member of the metadata is not a string".to_owned())?;
        let package = graph.packages.get(identifier).ok_or_else(|| {
            format!("the workspace member `{identifier}` is not a package of the metadata")
        })?;
        members.push((string(package, "name")?, identifier, *package));
    }
    members.sort_by_key(|(name, _, _)| *name);
    let names = members
        .iter()
        .map(|(name, _, _)| *name)
        .collect::<BTreeSet<_>>();

    let mut packages_rows = Vec::new();
    let mut dependency_rows = Vec::new();
    let mut feature_rows = Vec::new();
    for (name, identifier, package) in &members {
        let manifest = PathBuf::from(string(package, "manifest_path")?);
        let description = package.get("description").and_then(Value::as_str);
        packages_rows.push(vec![
            code(name),
            link(root, &manifest)?,
            described(root, name, description, &manifest)?,
        ]);
        dependency_rows.push(vec![
            code(name),
            workspace_dependencies(package, &names, &[None, Some("build")])?,
            workspace_dependencies(package, &names, &[Some("dev")])?,
        ]);
        feature_rows.push(vec![
            code(name),
            features(package),
            if defaults.contains(identifier) {
                "Yes"
            } else {
                "No"
            }
            .to_owned(),
            graph.polars_in_tree(identifier).to_owned(),
        ]);
    }

    let mut lines = vec![
        "## Cargo Packages".to_owned(),
        String::new(),
        format!(
            "Each row is a member of the workspace in {}. The description is the `description` \
             field of the manifest of the package.",
            link(root, &root.join("Cargo.toml"))?
        ),
        String::new(),
    ];
    lines.extend(table(
        &["Package", "Manifest", "Description"],
        &packages_rows,
    ));
    lines.extend([
        String::new(),
        "## Dependencies Between Cargo Packages".to_owned(),
        String::new(),
        "The cells name packages of this workspace. Each manifest lists the remaining \
         dependencies with their versions."
            .to_owned(),
        String::new(),
    ]);
    lines.extend(table(
        &["Package", "Dependencies", "Development dependencies"],
        &dependency_rows,
    ));
    lines.extend([
        String::new(),
        "## Features And Polars".to_owned(),
        String::new(),
        format!(
            "Next to each feature is the list of what it turns on. The column \"Polars\" shows \
             where a package built from `vendor/polars` is in the dependency tree, with every \
             feature on. {} sets the packages that can have Polars in their tree.",
            link(root, &root.join(APPLICATION_SIDE))?
        ),
        String::new(),
    ]);
    lines.extend(table(
        &["Package", "Features", "In `default-members`", "Polars"],
        &feature_rows,
    ));
    Ok(lines)
}

/// The names of the packages that one field of a `package.json` lists.
fn listed_names<'a>(package: &'a Value, field: &str) -> impl Iterator<Item = &'a String> {
    package
        .get(field)
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|dependencies| dependencies.keys())
}

fn npm_section(root: &Path, view: &[(PathBuf, Value)]) -> Result<Vec<String>, String> {
    let mut manifests = Vec::new();
    for (manifest, package) in view {
        let name = package.get("name").and_then(Value::as_str).ok_or_else(|| {
            format!(
                "{} has no `name`",
                relative(root, manifest).unwrap_or_default()
            )
        })?;
        manifests.push((name, manifest, package));
    }
    manifests.sort_by_key(|(name, _, _)| *name);
    let names = manifests
        .iter()
        .map(|(name, _, _)| *name)
        .collect::<BTreeSet<_>>();
    let mut rows = Vec::new();
    for (name, manifest, package) in &manifests {
        let mut entries = BTreeSet::new();
        for field in ["dependencies", "peerDependencies", "optionalDependencies"] {
            for dependency in listed_names(package, field) {
                if names.contains(dependency.as_str()) {
                    entries.insert((dependency.clone(), code(dependency)));
                }
            }
        }
        for dependency in listed_names(package, "devDependencies") {
            if names.contains(dependency.as_str()) {
                entries.insert((
                    dependency.clone(),
                    format!("{} (development)", code(dependency)),
                ));
            }
        }
        let description = package.get("description").and_then(Value::as_str);
        rows.push(vec![
            code(name),
            link(root, manifest)?,
            described(root, name, description, manifest)?,
            listed(
                &entries
                    .into_iter()
                    .map(|(_, entry)| entry)
                    .collect::<Vec<_>>(),
            ),
        ]);
    }
    let mut lines = vec![
        "## npm Packages".to_owned(),
        String::new(),
        format!(
            "The rows are the npm workspace in {} and each package in it. The column \"Depends \
             on\" names other packages of the view. Each `package.json` lists the remaining \
             dependencies with their versions.",
            link(root, &root.join(VIEW).join("package.json"))?
        ),
        String::new(),
    ];
    lines.extend(table(
        &["Package", "Manifest", "Description", "Depends on"],
        &rows,
    ));
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The metadata of a workspace of three packages under `/w`: `app` uses `app-engine` in its
    /// tests, and `app-engine` builds on `polars-core`, a crate of Polars.
    fn metadata() -> Value {
        json!({
            "packages": [
                {
                    "id": "app 0.1.0",
                    "name": "app",
                    "manifest_path": "/w/Cargo.toml",
                    "description": "The  core.\n It | holds the graph.",
                    "features": {},
                    "dependencies": [
                        {"name": "app-model", "kind": null, "path": "/w/crates/app-model",
                         "optional": false, "features": []},
                        {"name": "app-engine", "kind": "dev", "path": "/w/crates/app-engine",
                         "optional": false, "features": ["test-util", "fast"]},
                        {"name": "serde", "kind": null, "optional": false, "features": []}
                    ]
                },
                {
                    "id": "app-engine 0.1.0",
                    "name": "app-engine",
                    "manifest_path": "/w/crates/app-engine/Cargo.toml",
                    "description": "The engine.",
                    "features": {"default": ["fast"], "fast": [], "test-util": [],
                                 "python": ["dep:app-model"]},
                    "dependencies": [
                        {"name": "app-model", "kind": "build", "path": "/w/crates/app-model",
                         "optional": true, "features": []}
                    ]
                },
                {
                    "id": "app-model 0.1.0",
                    "name": "app-model",
                    "manifest_path": "/w/crates/app-model/Cargo.toml",
                    "description": "The model.",
                    "features": {},
                    "dependencies": []
                },
                {
                    "id": "polars-core 1.0.0",
                    "name": "polars-core",
                    "manifest_path": "/registry/polars-core/Cargo.toml",
                    "features": {},
                    "dependencies": []
                }
            ],
            "workspace_members": ["app-model 0.1.0", "app 0.1.0", "app-engine 0.1.0"],
            "workspace_default_members": ["app 0.1.0"],
            "resolve": {"nodes": [
                {"id": "app 0.1.0", "deps": [
                    {"pkg": "app-model 0.1.0", "dep_kinds": [{"kind": null}]},
                    {"pkg": "app-engine 0.1.0", "dep_kinds": [{"kind": "dev"}]}
                ]},
                {"id": "app-engine 0.1.0", "deps": [
                    {"pkg": "polars-core 1.0.0", "dep_kinds": [{"kind": null}]}
                ]},
                {"id": "app-model 0.1.0", "deps": []},
                {"id": "polars-core 1.0.0", "deps": []}
            ]}
        })
    }

    fn view() -> Vec<(PathBuf, Value)> {
        vec![
            (
                PathBuf::from("/w/ui/package.json"),
                json!({"name": "app-ui", "description": "The view.",
                       "devDependencies": {"vite": "1"}}),
            ),
            (
                PathBuf::from("/w/ui/apps/shell/package.json"),
                json!({"name": "@app/shell", "description": "The shell.",
                       "dependencies": {"@app/design": "*", "react": "19"},
                       "devDependencies": {"@app/design": "*"}}),
            ),
            (
                PathBuf::from("/w/ui/packages/design/package.json"),
                json!({"name": "@app/design", "description": "The tokens."}),
            ),
        ]
    }

    fn section(page: &str, heading: &str) -> Vec<String> {
        page.split("\n## ")
            .find(|part| part.starts_with(heading))
            .unwrap_or_else(|| panic!("the page has no section {heading}"))
            .lines()
            .filter(|line| line.starts_with("| `"))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn each_cargo_package_is_a_row_with_its_manifest_and_one_line_description() {
        let page = render(Path::new("/w"), &metadata(), &view()).unwrap();

        assert_eq!(
            section(&page, "Cargo Packages"),
            [
                "| `app` | [Cargo.toml](../../Cargo.toml) | The core. It \\| holds the graph. |",
                "| `app-engine` | [crates/app-engine/Cargo.toml](../../crates/app-engine/Cargo.toml) \
                 | The engine. |",
                "| `app-model` | [crates/app-model/Cargo.toml](../../crates/app-model/Cargo.toml) \
                 | The model. |",
            ]
        );
    }

    #[test]
    fn the_dependencies_name_packages_of_the_workspace_with_their_kind_and_features() {
        let page = render(Path::new("/w"), &metadata(), &view()).unwrap();

        assert_eq!(
            section(&page, "Dependencies Between Cargo Packages"),
            [
                "| `app` | `app-model` | `app-engine` with `fast`, `test-util` |",
                "| `app-engine` | `app-model` (build) (turned on by `python`) | — |",
                "| `app-model` | — | — |",
            ]
        );
    }

    #[test]
    fn the_polars_column_says_whether_polars_is_in_the_build_or_the_tests() {
        let page = render(Path::new("/w"), &metadata(), &view()).unwrap();

        assert_eq!(
            section(&page, "Features And Polars"),
            [
                "| `app` | — | Yes | In its tests |",
                "| `app-engine` | `fast`, on by default, `python` (`dep:app-model`), `test-util` \
                 | No | In its build |",
                "| `app-model` | — | No | No |",
            ]
        );
    }

    #[test]
    fn a_package_built_from_the_vendored_source_is_polars() {
        let mut metadata = metadata();
        metadata["packages"][3]["name"] = json!("arrow-format");
        metadata["packages"][3]["manifest_path"] =
            json!("/w/vendor/polars/crates/arrow-format/Cargo.toml");

        let page = render(Path::new("/w"), &metadata, &view()).unwrap();
        let polars = section(&page, "Features And Polars")
            .iter()
            .map(|row| {
                row.trim_end_matches(" |")
                    .rsplit(" | ")
                    .next()
                    .unwrap()
                    .to_owned()
            })
            .collect::<Vec<_>>();

        assert_eq!(polars, ["In its tests", "In its build", "No"]);
    }

    #[test]
    fn each_npm_package_names_the_packages_of_the_view_that_it_depends_on() {
        let page = render(Path::new("/w"), &metadata(), &view()).unwrap();

        assert_eq!(
            section(&page, "npm Packages"),
            [
                "| `@app/design` | [ui/packages/design/package.json](../../ui/packages/design/\
                 package.json) | The tokens. | — |",
                "| `@app/shell` | [ui/apps/shell/package.json](../../ui/apps/shell/package.json) \
                 | The shell. | `@app/design`, `@app/design` (development) |",
                "| `app-ui` | [ui/package.json](../../ui/package.json) | The view. | — |",
            ]
        );
    }

    #[test]
    fn a_package_without_a_description_stops_the_page() {
        let mut metadata = metadata();
        metadata["packages"][2]["description"] = json!("  ");

        let error = render(Path::new("/w"), &metadata, &view()).unwrap_err();

        assert_eq!(
            error,
            "`app-model` has no description in crates/app-model/Cargo.toml. Add one."
        );
    }

    #[test]
    fn a_workspace_pattern_that_ends_in_a_star_names_each_folder_in_it() {
        let root = std::env::temp_dir().join(format!(
            "reference-view-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("packages/b")).unwrap();
        std::fs::create_dir_all(root.join("packages/a")).unwrap();
        std::fs::write(root.join("packages/note.md"), "").unwrap();

        let found = folders(&root, "packages/*");
        let unread = folders(&root, "packages/**");
        std::fs::remove_dir_all(&root).unwrap();

        assert_eq!(
            found.unwrap(),
            [root.join("packages/a"), root.join("packages/b")]
        );
        assert!(unread.unwrap_err().contains("`packages/**`"));
    }
}
