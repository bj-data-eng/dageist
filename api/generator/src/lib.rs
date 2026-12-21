//! Generates and checks the public API audits of a workspace: its root crate,
//! each of its library crates, and the dependencies it builds on.
//!
//! An audit is the crate's public API as rustdoc JSON from a pinned nightly
//! toolchain describes it, one sorted line per item, as the `public-api`
//! crate writes it. A dependency is documented with the features a build of
//! the workspace's release package resolves for it, and its audit records the
//! dependency's version and those features, so an upgrade or a change of
//! features shows as a diff.
//!
//! The generator also writes two reference pages under `docs/reference/`
//! from the source: the packages and the grids.

use std::path::{Path, PathBuf};
use std::process::Command;

mod python;
mod reference;
mod release;

pub use python::{
    Binding, Kind, PythonAudit, PythonItem, Reached, RustApi, Traced, parse_inventory,
    read_binding_sources, render_python_artifact, trace_body, trace_item,
};

pub use reference::{
    Page, PageCheck, REFRESH_COMMAND, check_pages, compare_page, reference_pages, write_pages,
};

pub use release::{
    ExpectedFeatures, Graph, LeftOutFeature, Listed, Origin, Package, Unit, Upstream,
    check_release, compare, parse_graph, parse_tree_line, toolchain_channel, toolchain_problems,
};

/// The toolchain whose rustdoc writes the JSON, and whose Cargo reads the
/// builds. It is the toolchain the workspace and the upstream release build with.
const RUSTDOC_TOOLCHAIN: &str = "nightly-2026-09-01";

/// What the generator audits in a workspace.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Workspace<'a> {
    /// The package at the workspace root, audited to `api/public-api.txt`.
    pub root_package: &'a str,
    /// The prefix of the directories under `crates/` that hold its crates.
    pub crate_prefix: &'a str,
    /// The package a release builds, whose resolved features a dependency is documented with.
    pub release_package: &'a str,
    /// The host features selected for the release dependency graph.
    pub release_features: &'a [&'a str],
    /// The directory under `api/` that holds the dependencies' audits.
    pub dependency_directory: &'a str,
    /// The dependencies that are audited, by package name.
    pub dependencies: &'a [&'a str],
    /// Workspace libraries with a separate `.windows.txt` audit for their Windows public items.
    pub windows_audits: &'a [&'a str],
    /// The upstream project whose release build the workspace builds its dependencies like.
    pub upstream: Upstream<'a>,
    /// The audit of the upstream project's Python API, written beside the dependencies' audits.
    pub python: Option<PythonAudit<'a>>,
}

/// Why the Python binding's own features are left out: they connect Polars to Python.
const PYTHON_GLUE: &str = "connects Polars to Python for the Python binding";

/// What dageist audits: its own crates, and the Polars crates whose API its steps are built from.
pub const DAGEIST: Workspace<'static> = Workspace {
    root_package: "dageist",
    crate_prefix: "dageist-",
    release_package: "dageist-tauri",
    release_features: &["embedded-polars"],
    dependency_directory: "polars",
    dependencies: &["polars", "polars-lazy", "polars-plan"],
    // The rooted artifact store and its operations are Unix-only.
    windows_audits: &["dageist-fuzz"],
    upstream: Upstream {
        root: "vendor/polars",
        package: "polars-runtime-32",
        left_out_features: &[
            LeftOutFeature {
                krate: "polars-core",
                feature: "python",
                reason: PYTHON_GLUE,
            },
            LeftOutFeature {
                krate: "polars-error",
                feature: "python",
                reason: PYTHON_GLUE,
            },
            LeftOutFeature {
                krate: "polars-io",
                feature: "pyo3",
                reason: PYTHON_GLUE,
            },
            LeftOutFeature {
                krate: "polars-io",
                feature: "python",
                reason: PYTHON_GLUE,
            },
            LeftOutFeature {
                krate: "polars-io",
                feature: "parquet_kms",
                reason: "Parquet encryption with a key management client written in Python",
            },
            LeftOutFeature {
                krate: "polars-io",
                feature: "io_plugin_ffi",
                reason: IO_PLUGINS,
            },
            LeftOutFeature {
                krate: "polars-lazy",
                feature: "pyo3",
                reason: PYTHON_GLUE,
            },
            LeftOutFeature {
                krate: "polars-lazy",
                feature: "python",
                reason: PYTHON_GLUE,
            },
            LeftOutFeature {
                krate: "polars-mem-engine",
                feature: "pyo3",
                reason: PYTHON_GLUE,
            },
            LeftOutFeature {
                krate: "polars-mem-engine",
                feature: "python",
                reason: PYTHON_GLUE,
            },
            LeftOutFeature {
                krate: "polars-plan",
                feature: "python",
                reason: PYTHON_GLUE,
            },
            LeftOutFeature {
                krate: "polars-plan",
                feature: "io_plugin_ffi",
                reason: IO_PLUGINS,
            },
            LeftOutFeature {
                krate: "polars-stream",
                feature: "io_plugin_ffi",
                reason: IO_PLUGINS,
            },
            LeftOutFeature {
                krate: "polars-stream",
                feature: "pyo3",
                reason: PYTHON_GLUE,
            },
            LeftOutFeature {
                krate: "polars-stream",
                feature: "python",
                reason: PYTHON_GLUE,
            },
            LeftOutFeature {
                krate: "polars-utils",
                feature: "python",
                reason: PYTHON_GLUE,
            },
        ],
        left_out_crates: &[
            Listed {
                name: "polars-python",
                reason: "the Python binding itself",
            },
            Listed {
                name: "polars-io-ext-ffi",
                reason: "used only by the I/O plugin support the engine leaves out",
            },
            Listed {
                name: "polars-testing",
                reason: "used only by the Python binding, for its frame and series assertions",
            },
        ],
        extra_packages: &[
            #[cfg(target_vendor = "apple")]
            Listed {
                name: "objc2-exception-helper",
                reason: "Tauri turns on objc2's exception feature, and Polars' sysinfo uses objc2",
            },
        ],
        expected_features: &[
            ExpectedFeatures {
                package: "base64",
                only_here: &["default", "simd-unsafe"],
                only_in_release: &[],
                reason: "plist and tauri-codegen, which Tauri uses, take base64's default features",
            },
            ExpectedFeatures {
                package: "icu_properties",
                only_here: &["default"],
                only_in_release: &[],
                reason: "urlpattern, which Tauri's tauri-utils uses, takes its default features",
            },
            ExpectedFeatures {
                package: "matrixmultiply",
                only_here: &[],
                only_in_release: &["std"],
                reason: NUMPY,
            },
            #[cfg(not(windows))]
            ExpectedFeatures {
                package: "miniz_oxide",
                only_here: &["default"],
                only_in_release: &[],
                reason: "png, which Tauri's icon handling uses, takes its default features",
            },
            ExpectedFeatures {
                package: "ndarray",
                only_here: &[],
                only_in_release: &["default", "std"],
                reason: NUMPY,
            },
            ExpectedFeatures {
                package: "num-complex",
                only_here: &[],
                only_in_release: &["default", "std"],
                reason: NUMPY,
            },
            ExpectedFeatures {
                package: "num-integer",
                only_here: &[],
                only_in_release: &["default", "std"],
                reason: NUMPY,
            },
            #[cfg(target_vendor = "apple")]
            ExpectedFeatures {
                package: "objc2",
                only_here: &["disable-encoding-assertions", "exception"],
                only_in_release: &[],
                reason: "wry, Tauri's webview, turns them on",
            },
            #[cfg(target_vendor = "apple")]
            ExpectedFeatures {
                package: "objc2-core-foundation",
                only_here: &["CFUserNotification"],
                only_in_release: &[],
                reason: "rfd, which Tauri's dialog plugin and the bridge's file dialog use, turns it on for its alert",
            },
            ExpectedFeatures {
                package: "proc-macro2",
                only_here: &["span-locations"],
                only_in_release: &[],
                reason: "tauri-macros turns it on; proc-macro2 runs only while building",
            },
            ExpectedFeatures {
                package: "regex-automata",
                only_here: &["dfa-search"],
                only_in_release: &[],
                reason: GIX,
            },
            ExpectedFeatures {
                package: "serde_json",
                only_here: &["alloc"],
                only_in_release: &[],
                reason: "Tauri's jsonptr turns on alloc",
            },
            #[cfg(not(windows))]
            ExpectedFeatures {
                package: "simd-adler32",
                only_here: &["const-generics", "default", "std"],
                only_in_release: &[],
                reason: "fdeflate, which Tauri's PNG handling uses, takes its default features",
            },
            ExpectedFeatures {
                package: "smallvec",
                only_here: &["write"],
                only_in_release: &[],
                reason: GIX,
            },
            ExpectedFeatures {
                package: "tokio",
                only_here: &["process", "signal-hook-registry"],
                only_in_release: &[],
                reason: "the engine client supervises its subprocess with Tokio 1.54.1 process support, which enables the Unix signal registry",
            },
            ExpectedFeatures {
                package: "url",
                only_here: &["serde"],
                only_in_release: &[],
                reason: "Tauri's tauri-utils turns it on",
            },
            #[cfg(windows)]
            ExpectedFeatures {
                package: "windows",
                only_here: &[
                    "Win32_Devices",
                    "Win32_Devices_HumanInterfaceDevice",
                    "Win32_Globalization",
                    "Win32_Graphics",
                    "Win32_Graphics_Dwm",
                    "Win32_Graphics_Gdi",
                    "Win32_System_Com",
                    "Win32_System_Com_StructuredStorage",
                    "Win32_System_DataExchange",
                    "Win32_System_LibraryLoader",
                    "Win32_System_Ole",
                    "Win32_System_Variant",
                    "Win32_System_WinRT",
                    "Win32_System_WindowsProgramming",
                    "Win32_UI_Accessibility",
                    "Win32_UI_Controls",
                    "Win32_UI_HiDpi",
                    "Win32_UI_Input",
                    "Win32_UI_Input_Ime",
                    "Win32_UI_Input_KeyboardAndMouse",
                    "Win32_UI_Input_Pointer",
                    "Win32_UI_Input_Touch",
                    "Win32_UI_TextServices",
                    "Win32_UI_WindowsAndMessaging",
                ],
                only_in_release: &[],
                reason: "Tauri, tao, wry and WebView2 use Windows APIs beyond those Polars' sysinfo uses",
            },
            #[cfg(windows)]
            ExpectedFeatures {
                package: "windows-core",
                only_here: &["default"],
                only_in_release: &[],
                reason: "Tauri's tao, wry and webview2-com take its default features",
            },
            #[cfg(windows)]
            ExpectedFeatures {
                package: "windows-sys",
                only_here: &[
                    "Win32_Globalization",
                    "Win32_Graphics",
                    "Win32_Graphics_Dwm",
                    "Win32_Graphics_Gdi",
                    "Win32_Security_Authorization",
                    "Win32_System_Com",
                    "Win32_System_Environment",
                    "Win32_System_LibraryLoader",
                    "Win32_System_Registry",
                    "Win32_System_Time",
                    "Win32_UI",
                    "Win32_UI_Accessibility",
                    "Win32_UI_Controls",
                    "Win32_UI_HiDpi",
                    "Win32_UI_Input",
                    "Win32_UI_Input_KeyboardAndMouse",
                    "Win32_UI_Shell",
                    "Win32_UI_Shell_Common",
                    "Win32_UI_WindowsAndMessaging",
                ],
                only_in_release: &[],
                reason: "Tauri's menus, file dialogs and window effects, winreg, gix and the Windows source-stamp dependency use additional Windows APIs",
            },
            ExpectedFeatures {
                package: "zlib-rs",
                only_here: &["c-allocator", "default"],
                only_in_release: &[],
                reason: GIX,
            },
        ],
    },
    python: Some(PythonAudit {
        package: "vendor/polars/py-polars/src/polars",
        binding: "vendor/polars/crates/polars-python/src",
        rust_audits: &[
            "api/polars/polars.txt",
            "api/polars/polars-lazy.txt",
            "api/polars/polars-plan.txt",
        ],
    }),
};

/// Why the engine leaves out the I/O plugin support.
const IO_PLUGINS: &str = "only connects Polars to Python: the I/O plugins that hand Iceberg and \
     database reads to Python are found through their Python packages, and the engine has no locator \
     for them";

/// Why the build compiles some crates with more features than the release: the gix crates the
/// workspace keeps its repository with.
const GIX: &str = "gix, which the core's workspace keeps its repository with, turns it on: bstr \
     for regex-automata's dfa-search, gix-object for smallvec's write, and gix-zlib, which \
     dageist-pack also compresses its packs with, through zlib-rs's default features";

/// Why the release compiles some numeric crates with more features.
const NUMPY: &str = "numpy, which Polars' Python glue uses, takes ndarray's default features, \
     and with them std in ndarray and the crates it builds on";

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ArtifactCheck {
    Current,
    Different,
    Missing,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    Generate,
    Check,
    List,
    /// Checks the release package's build against the upstream release build.
    CheckRelease,
    /// Compares the reference pages under `docs/reference/` with the source.
    CheckReference,
    /// Writes the reference pages under `docs/reference/` from the source.
    WriteReference,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TargetSelection {
    All,
    Root,
    Dependencies,
    Crate(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cli {
    pub action: Action,
    pub selection: TargetSelection,
}

impl Cli {
    pub fn parse<I, S>(args: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut args = args.into_iter().map(Into::into);
        let _program = args.next();

        let mut action = None;
        let mut selection = None;

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--all" => set_selection(&mut selection, TargetSelection::All)?,
                "--root" => set_selection(&mut selection, TargetSelection::Root)?,
                "--polars" => set_selection(&mut selection, TargetSelection::Dependencies)?,
                "--crate" => {
                    let Some(name) = args.next() else {
                        return Err("--crate requires a crate name".to_owned());
                    };
                    if name.starts_with("--") {
                        return Err("--crate requires a crate name".to_owned());
                    }
                    set_selection(&mut selection, TargetSelection::Crate(name))?;
                }
                "--list" => set_action(&mut action, Action::List)?,
                "--check" => set_action(&mut action, Action::Check)?,
                "--check-release" => set_action(&mut action, Action::CheckRelease)?,
                "--check-reference" => set_action(&mut action, Action::CheckReference)?,
                "--write-reference" => set_action(&mut action, Action::WriteReference)?,
                unknown if unknown.starts_with("--") => {
                    return Err(format!("unknown flag {unknown}"));
                }
                unknown => {
                    return Err(format!("unexpected argument {unknown}"));
                }
            }
        }

        if action == Some(Action::CheckRelease) && selection.is_some() {
            return Err(
                "--check-release checks the whole build and takes no target selector".to_owned(),
            );
        }
        if matches!(
            action,
            Some(Action::CheckReference | Action::WriteReference)
        ) && selection.is_some()
        {
            return Err(
                "--check-reference and --write-reference take every reference page and no target \
                 selector"
                    .to_owned(),
            );
        }
        Ok(Self {
            action: action.unwrap_or(Action::Generate),
            selection: selection.unwrap_or(TargetSelection::All),
        })
    }
}

/// Where an audited package comes from, which decides the features it is documented with.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Source {
    /// A package of the workspace, documented with its default features.
    Workspace,
    /// A dependency, documented with the features a build of the release package resolves for it.
    Dependency,
    /// The upstream project's Python API, traced through its binding to the Rust API.
    Python,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApiTarget {
    name: String,
    /// The package's directory, or the workspace root for a dependency.
    root: PathBuf,
    artifact: PathBuf,
    source: Source,
}

impl ApiTarget {
    pub fn new(
        name: impl Into<String>,
        root: impl Into<PathBuf>,
        artifact: impl Into<PathBuf>,
    ) -> Self {
        Self {
            name: name.into(),
            root: root.into(),
            artifact: artifact.into(),
            source: Source::Workspace,
        }
    }

    /// An audit of the dependency `name` of the workspace at `root`.
    pub fn dependency(
        name: impl Into<String>,
        root: impl Into<PathBuf>,
        artifact: impl Into<PathBuf>,
    ) -> Self {
        Self {
            name: name.into(),
            root: root.into(),
            artifact: artifact.into(),
            source: Source::Dependency,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest_path(&self) -> PathBuf {
        self.root.join("Cargo.toml")
    }

    pub fn artifact_path(&self) -> PathBuf {
        self.artifact.clone()
    }

    /// An audit of the upstream project's Python API, written for the workspace at `root`.
    pub fn python(root: impl Into<PathBuf>, artifact: impl Into<PathBuf>) -> Self {
        Self {
            name: "python".to_owned(),
            root: root.into(),
            artifact: artifact.into(),
            source: Source::Python,
        }
    }

    pub fn is_dependency(&self) -> bool {
        self.source == Source::Dependency
    }

    /// Whether the audit is about the upstream project: a dependency or its Python API.
    pub fn is_upstream(&self) -> bool {
        self.source != Source::Workspace
    }
}

/// Lists the audits of the workspace at `root`: its root package, then each
/// crate under `crates/` that has a library, by name, then its dependencies
/// in the order `workspace` gives them. A crate with only a binary has no
/// public API to audit.
pub fn discover_targets(root: &Path, workspace: &Workspace<'_>) -> Result<Vec<ApiTarget>, String> {
    let root_manifest = root.join("Cargo.toml");
    if !root_manifest.is_file() {
        return Err(format!("missing root manifest {}", root_manifest.display()));
    }

    let audit_path = |name: &str, path: PathBuf| {
        if cfg!(windows) && workspace.windows_audits.contains(&name) {
            path.with_extension("windows.txt")
        } else {
            path
        }
    };
    let mut targets = vec![ApiTarget::new(
        workspace.root_package,
        root,
        audit_path(
            workspace.root_package,
            root.join("api").join("public-api.txt"),
        ),
    )];
    let crates_dir = root.join("crates");

    if crates_dir.is_dir() {
        let mut crate_targets = Vec::new();
        for entry in std::fs::read_dir(&crates_dir).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            let Some(name) = path
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            if !name.starts_with(workspace.crate_prefix) {
                continue;
            }
            if !path.is_dir() {
                continue;
            }
            let manifest = path.join("Cargo.toml");
            if !manifest.is_file() {
                return Err(format!(
                    "API target {name} is present under crates/ but missing {}; restore the crate manifest in the source workspace",
                    manifest.display()
                ));
            }
            if !path.join("src").join("lib.rs").is_file() {
                continue;
            }
            let artifact = audit_path(
                &name,
                root.join("api").join("crates").join(format!("{name}.txt")),
            );
            crate_targets.push(ApiTarget::new(name, path, artifact));
        }
        crate_targets.sort_by(|left, right| left.name().cmp(right.name()));
        targets.extend(crate_targets);
    }

    let dependency_dir = root.join("api").join(workspace.dependency_directory);
    for name in workspace.dependencies {
        targets.push(ApiTarget::dependency(
            *name,
            root,
            dependency_dir.join(format!("{name}.txt")),
        ));
    }
    // The Python audit reads the dependencies' audits, so it comes after them.
    if workspace.python.is_some() {
        targets.push(ApiTarget::python(root, dependency_dir.join("python.txt")));
    }

    Ok(targets)
}

pub fn select_targets(
    root: &Path,
    workspace: &Workspace<'_>,
    selection: TargetSelection,
) -> Result<Vec<ApiTarget>, String> {
    let targets = discover_targets(root, workspace)?;
    match selection {
        TargetSelection::All => Ok(targets),
        TargetSelection::Root => Ok(targets
            .into_iter()
            .filter(|target| !target.is_dependency() && target.name() == workspace.root_package)
            .collect()),
        TargetSelection::Dependencies => {
            Ok(targets.into_iter().filter(ApiTarget::is_upstream).collect())
        }
        TargetSelection::Crate(name) => {
            let matches = targets
                .iter()
                .filter(|target| target.name() == name)
                .cloned()
                .collect::<Vec<_>>();
            if !matches.is_empty() {
                return Ok(matches);
            }
            let mut available = targets.iter().map(ApiTarget::name).collect::<Vec<_>>();
            available.dedup();
            Err(format!(
                "unknown API target {name}; available targets: {}",
                available.join(", "),
            ))
        }
    }
}

pub fn run<I, S>(root: &Path, workspace: &Workspace<'_>, args: I) -> Result<(), String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let cli = Cli::parse(args)?;

    match cli.action {
        Action::CheckRelease => check_release(
            root,
            workspace.release_package,
            workspace.release_features,
            &workspace.upstream,
        ),
        Action::CheckReference => check_pages(root, &reference_pages(root)?),
        Action::WriteReference => write_pages(root, &reference_pages(root)?),
        Action::List => {
            for target in select_targets(root, workspace, cli.selection)? {
                println!("{}", render_list_line(root, &target));
            }
            Ok(())
        }
        Action::Generate => {
            for target in select_targets(root, workspace, cli.selection)? {
                let generated = generate_target_artifact(&target, workspace)?;
                write_artifact(&target, &generated)?;
                println!("wrote {}", target.artifact_path().display());
            }
            Ok(())
        }
        Action::Check => {
            let mut stale = Vec::new();
            for target in select_targets(root, workspace, cli.selection)? {
                let generated = generate_target_artifact(&target, workspace)?;
                match compare_artifact(&target, &generated)? {
                    ArtifactCheck::Current => {
                        println!("current {}", target.artifact_path().display());
                    }
                    ArtifactCheck::Different | ArtifactCheck::Missing => {
                        stale.push(target.name().to_owned());
                    }
                }
            }

            if stale.is_empty() {
                Ok(())
            } else {
                Err(format!("stale API artifacts: {}", stale.join(", ")))
            }
        }
    }
}

pub fn render_list_line(root: &Path, target: &ApiTarget) -> String {
    if target.is_dependency() {
        return format!("{} dependency", target.name());
    }
    if target.source == Source::Python {
        return format!("{} upstream Python API", target.name());
    }
    let relative = target
        .root()
        .strip_prefix(root)
        .ok()
        .filter(|path| !path.as_os_str().is_empty());
    let path = relative
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| ".".to_owned());
    format!("{} {}", target.name(), path)
}

/// A package as Cargo resolves it in one build: its version and enabled features.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Resolved {
    pub version: String,
    /// Where it comes from, as Cargo writes it between brackets: a path or a git
    /// revision. `None` for the default registry.
    pub source: Option<String>,
    /// The enabled features, sorted.
    pub features: Vec<String>,
}

/// Finds the package `name` in the output of `cargo tree --prefix none
/// --format "{p}|{f}"` and returns its version and features, or `None` when
/// the tree does not hold it. A line names one package, as
/// `name vVERSION [(source)]|feature,feature`. The first line for `name` is
/// taken: should a tree hold `name` at two versions, the build of `name` on
/// its own is ambiguous and fails, so no audit is written from the wrong one.
pub fn find_resolved(tree: &str, name: &str) -> Option<Resolved> {
    tree.lines().find_map(|line| {
        let line = line.trim_end().trim_end_matches(" (*)");
        let (package, features) = line.split_once('|')?;
        let package = package.trim_end().trim_end_matches(" (proc-macro)");
        let mut words = package.splitn(3, ' ');
        if words.next()? != name {
            return None;
        }
        let version = words.next()?.strip_prefix('v')?.to_owned();
        let source = match words.next() {
            None => None,
            Some(rest) => Some(rest.strip_prefix('(')?.strip_suffix(')')?.to_owned()),
        };
        let mut features = features
            .split(',')
            .map(str::trim)
            .filter(|feature| !feature.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        features.sort();
        Some(Resolved {
            version,
            source,
            features,
        })
    })
}

/// Returns how the package `name` is resolved in a build of `spec` in the
/// workspace whose manifest is `manifest`. Only normal dependencies on the
/// host are followed, as `cargo rustdoc` builds the library for the host;
/// both sides of the release check are read the same way.
fn resolve_in_build(
    manifest: &Path,
    spec: &str,
    features: &[&str],
    name: &str,
) -> Result<Resolved, String> {
    let mut command = Command::new("rustup");
    command
        .args([
            "run",
            RUSTDOC_TOOLCHAIN,
            "cargo",
            "tree",
            "--locked",
            "--manifest-path",
        ])
        .arg(manifest)
        .args(["--package", spec, "--edges", "normal", "--prefix", "none"])
        .args(["--format", "{p}|{f}"]);
    if !features.is_empty() {
        command.arg("--features").arg(features.join(","));
    }
    let output = command
        .output()
        .map_err(|error| format!("run cargo tree for {spec}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo tree for {spec} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let tree = String::from_utf8_lossy(&output.stdout);
    find_resolved(&tree, name)
        .ok_or_else(|| format!("a build of {spec} does not include the package {name}"))
}

/// Succeeds when the dependency `name` would be documented as a release
/// builds it, and otherwise says what differs.
pub fn require_release_features(
    name: &str,
    release_package: &str,
    released: &Resolved,
    documented: &Resolved,
) -> Result<(), String> {
    if released == documented {
        return Ok(());
    }
    let only = |from: &Resolved, other: &Resolved| {
        from.features
            .iter()
            .filter(|feature| !other.features.contains(feature))
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    };
    Err(format!(
        "{name} would not be documented as a release builds it: the audit would document \
         {} and a build of {release_package} resolves {}; features only in the audit: [{}]; \
         features only in the release: [{}]",
        documented.version,
        released.version,
        only(documented, released),
        only(released, documented),
    ))
}

pub fn generate_target_artifact(
    target: &ApiTarget,
    workspace: &Workspace<'_>,
) -> Result<String, String> {
    if target.source == Source::Python {
        let audit = workspace
            .python
            .as_ref()
            .ok_or("the workspace describes no Python audit")?;
        let source = upstream_commit(target.root(), &workspace.upstream)?;
        return python::generate(target.root(), audit, Some(&source));
    }
    // A dependency is documented only when what rustdoc builds is what a release builds.
    let resolved = if target.is_dependency() {
        let manifest = target.manifest_path();
        let released = resolve_in_build(
            &manifest,
            workspace.release_package,
            workspace.release_features,
            target.name(),
        )?;
        let documented = resolve_in_build(&manifest, target.name(), &[], target.name())?;
        require_release_features(
            target.name(),
            workspace.release_package,
            &released,
            &documented,
        )?;
        Some(released)
    } else {
        None
    };

    let rustdoc_json = rustdoc_json::Builder::default()
        .toolchain(RUSTDOC_TOOLCHAIN)
        .manifest_path(target.manifest_path())
        .package(target.name())
        .build()
        .map_err(|error| format!("build rustdoc JSON for {}: {error}", target.name()))?;

    let public_api = public_api::Builder::from_rustdoc_json(rustdoc_json)
        .omit_blanket_impls(true)
        .omit_auto_trait_impls(true)
        .omit_auto_derived_impls(true)
        .build()
        .map_err(|error| format!("derive public API for {}: {error}", target.name()))?;

    // Rustdoc IDs are local to its JSON output and vary by target even when the public API
    // and the number of unresolved references agree.
    let missing_items = public_api.missing_item_ids().count();

    Ok(match resolved {
        None => render_api_artifact(target.name(), &public_api.to_string(), missing_items),
        Some(resolved) => render_dependency_artifact(
            target.name(),
            workspace.release_package,
            &resolved,
            describe_source(target.root(), &workspace.upstream, &resolved)?.as_deref(),
            &public_api.to_string(),
            missing_items,
        ),
    })
}

/// Reads a local absolute path in the source field printed by `cargo tree`.
fn cargo_path(source: &str) -> Option<&Path> {
    let path = Path::new(source);
    (path.is_absolute() || source.starts_with('/')).then_some(path)
}

/// Says where a dependency is built from, without anything particular to
/// this machine: the upstream checkout and its commit for a crate inside it,
/// or the git revision Cargo names. `None` for the default registry, or for
/// a path outside the upstream checkout.
fn describe_source(
    root: &Path,
    upstream: &Upstream<'_>,
    resolved: &Resolved,
) -> Result<Option<String>, String> {
    let Some(source) = &resolved.source else {
        return Ok(None);
    };
    let Some(path) = cargo_path(source) else {
        return Ok(Some(source.clone()));
    };
    let checkout = root.join(upstream.root);
    let inside = path.starts_with(&checkout)
        || checkout.canonicalize().is_ok_and(|checkout| {
            path.starts_with(&checkout)
                || path
                    .canonicalize()
                    .is_ok_and(|path| path.starts_with(&checkout))
        });
    if !inside {
        return Ok(None);
    }
    upstream_commit(root, upstream).map(Some)
}

/// Names the upstream checkout and the commit it is at, as `vendor/polars at <commit>`.
fn upstream_commit(root: &Path, upstream: &Upstream<'_>) -> Result<String, String> {
    let checkout = root.join(upstream.root);
    let output = Command::new("git")
        .arg("-C")
        .arg(&checkout)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|error| format!("run git in {}: {error}", checkout.display()))?;
    if !output.status.success() {
        return Err(format!(
            "read the commit of {}: {}",
            checkout.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let commit = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok(format!("{} at {commit}", upstream.root))
}

pub fn render_api_artifact(name: &str, api: &str, missing_items: usize) -> String {
    let mut output = String::new();
    output.push_str("# ");
    output.push_str(name);
    output.push_str(" public API\n");
    output.push_str("# generated by Dageist public API artifact tooling\n");
    push_missing(&mut output, missing_items);
    output.push('\n');
    output.push_str(api);
    output
}

/// Writes a dependency's audit: its version, where it is built from when
/// that is not the default registry, and the features a release builds it
/// with, one to a line, before its public API.
pub fn render_dependency_artifact(
    name: &str,
    release_package: &str,
    resolved: &Resolved,
    source: Option<&str>,
    api: &str,
    missing_items: usize,
) -> String {
    let mut output = String::new();
    output.push_str("# ");
    output.push_str(name);
    output.push_str(" public API\n");
    output.push_str("# generated by Dageist public API artifact tooling\n");
    output.push_str("# version: ");
    output.push_str(&resolved.version);
    output.push('\n');
    if let Some(source) = source {
        output.push_str("# source: ");
        output.push_str(source);
        output.push('\n');
    }
    output.push_str("# features a build of ");
    output.push_str(release_package);
    output.push_str(" enables:");
    if resolved.features.is_empty() {
        output.push_str(" none\n");
    } else {
        output.push('\n');
        for feature in &resolved.features {
            output.push_str("#   ");
            output.push_str(feature);
            output.push('\n');
        }
    }
    push_missing(&mut output, missing_items);
    output.push('\n');
    output.push_str(api);
    output
}

fn push_missing(output: &mut String, missing_items: usize) {
    if missing_items != 0 {
        output.push_str("# unresolved rustdoc references: ");
        output.push_str(&missing_items.to_string());
        output.push('\n');
    }
}

pub fn compare_artifact(target: &ApiTarget, generated: &str) -> Result<ArtifactCheck, String> {
    let artifact = target.artifact_path();
    if !artifact.exists() {
        return Ok(ArtifactCheck::Missing);
    }
    let current = std::fs::read_to_string(&artifact)
        .map_err(|error| format!("read {}: {error}", artifact.display()))?;
    if current == generated {
        Ok(ArtifactCheck::Current)
    } else {
        Ok(ArtifactCheck::Different)
    }
}

pub fn write_artifact(target: &ApiTarget, generated: &str) -> Result<(), String> {
    let artifact = target.artifact_path();
    let directory = artifact
        .parent()
        .ok_or_else(|| format!("artifact path has no parent: {}", artifact.display()))?;
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("create {}: {error}", directory.display()))?;
    std::fs::write(&artifact, generated)
        .map_err(|error| format!("write {}: {error}", artifact.display()))
}

fn set_action(action: &mut Option<Action>, value: Action) -> Result<(), String> {
    if action.replace(value).is_some() {
        return Err("choose only one action".to_owned());
    }
    Ok(())
}

fn set_selection(
    selection: &mut Option<TargetSelection>,
    value: TargetSelection,
) -> Result<(), String> {
    if selection.replace(value).is_some() {
        return Err("choose only one target selector".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A workspace laid out as dageist's is, under the fixture's own names.
    const FIXTURE: Workspace<'static> = Workspace {
        root_package: "app",
        crate_prefix: "app-",
        release_package: "app-host",
        release_features: &[],
        dependency_directory: "deps",
        dependencies: &["dep-facade", "dep"],
        windows_audits: &[],
        upstream: NO_UPSTREAM,
        python: None,
    };

    /// An upstream that a fixture does not check out.
    const NO_UPSTREAM: Upstream<'static> = Upstream {
        root: "vendor/up",
        package: "up-runtime",
        left_out_features: &[],
        left_out_crates: &[],
        extra_packages: &[],
        expected_features: &[],
    };

    #[test]
    fn no_args_defaults_to_all_generation() {
        let cli = Cli::parse(["generator"]).unwrap();

        assert_eq!(cli.selection, TargetSelection::All);
        assert_eq!(cli.action, Action::Generate);
    }

    #[test]
    fn parses_single_crate_check() {
        let cli = Cli::parse(["generator", "--check", "--crate", "dageist-engine"]).unwrap();

        assert_eq!(
            cli.selection,
            TargetSelection::Crate("dageist-engine".to_owned())
        );
        assert_eq!(cli.action, Action::Check);
    }

    #[test]
    fn parses_the_polars_selection() {
        let cli = Cli::parse(["generator", "--polars", "--list"]).unwrap();

        assert_eq!(cli.selection, TargetSelection::Dependencies);
        assert_eq!(cli.action, Action::List);
    }

    #[test]
    fn rejects_conflicting_target_selection() {
        for args in [
            ["generator", "--root", "--crate", "dageist-engine"],
            ["generator", "--polars", "--crate", "dageist-engine"],
        ] {
            let error = Cli::parse(args).unwrap_err();

            assert!(error.contains("choose only one target selector"));
        }
    }

    #[test]
    fn rejects_missing_crate_name() {
        for args in [
            vec!["generator", "--crate"],
            vec!["generator", "--crate", "--check"],
        ] {
            let error = Cli::parse(args).unwrap_err();

            assert!(error.contains("--crate requires a crate name"));
        }
    }

    #[test]
    fn rejects_unknown_flags() {
        let error = Cli::parse(["generator", "--target", "dageist-engine"]).unwrap_err();

        assert!(error.contains("unknown flag --target"));
    }

    #[test]
    fn the_release_check_takes_no_target_selector() {
        let cli = Cli::parse(["generator", "--check-release"]).unwrap();
        assert_eq!(cli.action, Action::CheckRelease);

        let error = Cli::parse(["generator", "--check-release", "--polars"]).unwrap_err();
        assert!(error.contains("takes no target selector"));
    }

    #[test]
    fn the_reference_modes_take_no_target_selector() {
        let cli = Cli::parse(["generator", "--check-reference"]).unwrap();
        assert_eq!(cli.action, Action::CheckReference);
        let cli = Cli::parse(["generator", "--write-reference"]).unwrap();
        assert_eq!(cli.action, Action::WriteReference);

        let error = Cli::parse(["generator", "--write-reference", "--root"]).unwrap_err();
        assert!(error.contains("no target selector"));
        let error = Cli::parse(["generator", "--check-reference", "--check"]).unwrap_err();
        assert!(error.contains("choose only one action"));
    }

    #[test]
    fn rejects_conflicting_actions() {
        let error = Cli::parse(["generator", "--list", "--check"]).unwrap_err();

        assert!(error.contains("choose only one action"));
    }

    #[test]
    fn artifact_path_is_root_owned_for_crate_target() {
        let target = ApiTarget::new(
            "dageist-engine",
            PathBuf::from("crates/dageist-engine"),
            PathBuf::from("api/crates/dageist-engine.txt"),
        );

        assert_eq!(
            target.manifest_path(),
            PathBuf::from("crates/dageist-engine/Cargo.toml")
        );
        assert_eq!(
            target.artifact_path(),
            PathBuf::from("api/crates/dageist-engine.txt")
        );
    }

    #[test]
    fn discovers_root_then_library_crates_by_name_then_dependencies_in_order() {
        let fixture = TempFixture::new("dageist-api-targets");
        fixture.file("Cargo.toml", "[package]\nname = \"app\"\n");
        fixture.library("crates/app-zeta", "app-zeta");
        fixture.library("crates/app-alpha", "app-alpha");
        fixture.file(
            "crates/app-host/Cargo.toml",
            "[package]\nname = \"app-host\"\n",
        );
        fixture.file("crates/app-host/src/main.rs", "fn main() {}\n");
        fixture.library("crates/other", "other");

        let targets = discover_targets(fixture.path(), &FIXTURE).unwrap();
        let listed = targets
            .iter()
            .map(|target| render_list_line(fixture.path(), target))
            .collect::<Vec<_>>();

        assert_eq!(
            listed,
            [
                "app .".to_owned(),
                format!(
                    "app-alpha {}",
                    Path::new("crates").join("app-alpha").display()
                ),
                format!(
                    "app-zeta {}",
                    Path::new("crates").join("app-zeta").display()
                ),
                "dep-facade dependency".to_owned(),
                "dep dependency".to_owned(),
            ],
            "a crate with only a binary and a directory without the prefix are not audited",
        );
    }

    #[test]
    fn a_dependency_is_documented_from_the_workspace_root_into_its_own_directory() {
        let fixture = TempFixture::new("dageist-api-dependency-target");
        fixture.file("Cargo.toml", "[package]\nname = \"app\"\n");

        let targets = select_targets(
            fixture.path(),
            &FIXTURE,
            TargetSelection::Crate("dep".to_owned()),
        )
        .unwrap();

        assert_eq!(
            targets,
            [ApiTarget::dependency(
                "dep",
                fixture.path(),
                fixture.path().join("api/deps/dep.txt"),
            )],
        );
        assert_eq!(
            targets[0].manifest_path(),
            fixture.path().join("Cargo.toml")
        );
    }

    #[test]
    fn selections_pick_the_root_the_dependencies_or_one_crate() {
        let fixture = TempFixture::new("dageist-api-selection");
        fixture.file("Cargo.toml", "[package]\nname = \"app\"\n");
        fixture.library("crates/app-engine", "app-engine");

        let names = |selection| {
            select_targets(fixture.path(), &FIXTURE, selection)
                .unwrap()
                .iter()
                .map(|target| target.name().to_owned())
                .collect::<Vec<_>>()
        };

        assert_eq!(names(TargetSelection::Root), ["app"]);
        assert_eq!(names(TargetSelection::Dependencies), ["dep-facade", "dep"]);
        assert_eq!(
            names(TargetSelection::Crate("app-engine".to_owned())),
            ["app-engine"]
        );
        assert_eq!(
            names(TargetSelection::All),
            ["app", "app-engine", "dep-facade", "dep"]
        );
    }

    #[test]
    fn windows_selects_its_own_audit_for_a_package_with_platform_items() {
        let fixture = TempFixture::new("dageist-api-windows-target");
        fixture.file("Cargo.toml", "[package]\nname = \"app\"\n");
        fixture.library("crates/app-engine", "app-engine");
        let workspace = Workspace {
            windows_audits: &["app-engine"],
            ..FIXTURE
        };
        let targets = discover_targets(fixture.path(), &workspace).unwrap();
        let expected = if cfg!(windows) {
            "api/crates/app-engine.windows.txt"
        } else {
            "api/crates/app-engine.txt"
        };
        assert_eq!(targets[1].artifact_path(), fixture.path().join(expected));
        assert_eq!(
            targets[2].artifact_path(),
            fixture.path().join("api/deps/dep-facade.txt")
        );
    }

    #[test]
    fn the_python_audit_follows_the_dependencies_and_is_selected_with_them() {
        let fixture = TempFixture::new("dageist-api-python-target");
        fixture.file("Cargo.toml", "[package]\nname = \"app\"\n");
        let workspace = Workspace {
            python: Some(PythonAudit {
                package: "vendor/up/python",
                binding: "vendor/up/binding",
                rust_audits: &["api/deps/dep.txt"],
            }),
            ..FIXTURE
        };

        let all = select_targets(fixture.path(), &workspace, TargetSelection::All).unwrap();
        let listed = all
            .iter()
            .map(|target| render_list_line(fixture.path(), target))
            .collect::<Vec<_>>();
        assert_eq!(
            listed,
            [
                "app .",
                "dep-facade dependency",
                "dep dependency",
                "python upstream Python API"
            ],
        );
        assert_eq!(
            all.last().unwrap().artifact_path(),
            fixture.path().join("api/deps/python.txt")
        );

        let upstream =
            select_targets(fixture.path(), &workspace, TargetSelection::Dependencies).unwrap();
        assert_eq!(
            upstream.iter().map(ApiTarget::name).collect::<Vec<_>>(),
            ["dep-facade", "dep", "python"]
        );
        let python = select_targets(
            fixture.path(),
            &workspace,
            TargetSelection::Crate("python".to_owned()),
        )
        .unwrap();
        assert_eq!(python.len(), 1);
    }

    #[test]
    fn ignores_matching_files_under_crates_directory() {
        let fixture = TempFixture::new("dageist-api-target-files");
        fixture.file("Cargo.toml", "[package]\nname = \"app\"\n");
        fixture.file("crates/app-not-a-directory", "not a crate directory\n");

        let targets = select_targets(fixture.path(), &FIXTURE, TargetSelection::All).unwrap();
        let names = targets
            .iter()
            .filter(|target| !target.is_dependency())
            .map(ApiTarget::name)
            .collect::<Vec<_>>();

        assert_eq!(names, vec!["app"]);
    }

    #[test]
    fn selecting_missing_crate_reports_available_targets() {
        let fixture = TempFixture::new("dageist-api-missing-target");
        fixture.file("Cargo.toml", "[package]\nname = \"app\"\n");
        fixture.library("crates/app-engine", "app-engine");

        let error = select_targets(
            fixture.path(),
            &FIXTURE,
            TargetSelection::Crate("missing".to_owned()),
        )
        .unwrap_err();

        assert_eq!(
            error,
            "unknown API target missing; available targets: app, app-engine, dep-facade, dep",
        );
    }

    #[test]
    fn crate_directory_without_manifest_reports_missing_source_manifest() {
        let fixture = TempFixture::new("dageist-api-missing-crate-manifest");
        fixture.file("Cargo.toml", "[package]\nname = \"app\"\n");
        std::fs::create_dir_all(fixture.path().join("crates/app-engine")).unwrap();

        let error = discover_targets(fixture.path(), &FIXTURE).unwrap_err();
        let manifest = fixture
            .path()
            .join("crates")
            .join("app-engine")
            .join("Cargo.toml");

        assert!(error.contains("app-engine"));
        assert!(error.contains(&manifest.display().to_string()));
        assert!(error.contains("restore the crate manifest in the source workspace"));
    }

    #[test]
    fn missing_root_manifest_is_reported() {
        let fixture = TempFixture::new("dageist-api-missing-root");

        let error = discover_targets(fixture.path(), &FIXTURE).unwrap_err();

        assert!(error.starts_with("missing root manifest"));
    }

    #[test]
    fn finds_a_package_by_its_whole_name_in_a_cargo_tree() {
        let tree = concat!(
            "app-host v0.1.0 (/work/crates/app-host)|\n",
            "polars v0.55.2|lazy,parquet\n",
            "polars-plan v0.55.2|strings,abs,cse\n",
            "polars-plan v0.55.2|strings,abs,cse (*)\n",
        );

        assert_eq!(
            find_resolved(tree, "polars-plan"),
            Some(Resolved {
                version: "0.55.2".to_owned(),
                source: None,
                features: vec!["abs".to_owned(), "cse".to_owned(), "strings".to_owned()],
            }),
        );
        assert_eq!(
            find_resolved(tree, "polars"),
            Some(Resolved {
                version: "0.55.2".to_owned(),
                source: None,
                features: vec!["lazy".to_owned(), "parquet".to_owned()],
            }),
            "a name that starts another package's name must not match it",
        );
        assert_eq!(
            find_resolved(tree, "app-host"),
            Some(Resolved {
                version: "0.1.0".to_owned(),
                source: Some("/work/crates/app-host".to_owned()),
                features: Vec::new(),
            }),
        );
        assert_eq!(find_resolved(tree, "polars-lazy"), None);
    }

    #[test]
    fn features_that_differ_from_the_release_are_named() {
        let released = Resolved {
            version: "0.55.2".to_owned(),
            source: None,
            features: vec!["abs".to_owned(), "strings".to_owned()],
        };
        let documented = Resolved {
            version: "0.55.2".to_owned(),
            source: None,
            features: vec!["cum_agg".to_owned(), "strings".to_owned()],
        };

        assert_eq!(
            require_release_features("polars-plan", "app-host", &released, &released),
            Ok(())
        );
        let error = require_release_features("polars-plan", "app-host", &released, &documented)
            .unwrap_err();
        assert!(error.contains("polars-plan would not be documented as a release builds it"));
        assert!(error.contains("a build of app-host"));
        assert!(error.contains("features only in the audit: [cum_agg]"));
        assert!(error.contains("features only in the release: [abs]"));
    }

    #[test]
    fn list_line_formats_root_as_dot() {
        let fixture = TempFixture::new("dageist-api-list-root");
        let target = ApiTarget::new(
            "dageist",
            fixture.path(),
            fixture.path().join("api/public-api.txt"),
        );

        assert_eq!(render_list_line(fixture.path(), &target), "dageist .");
    }

    #[test]
    fn render_api_artifact_uses_target_name_header() {
        let artifact = render_api_artifact("dageist-engine", "pub struct Engine;\n", 2);

        assert_eq!(
            artifact,
            concat!(
                "# dageist-engine public API\n",
                "# generated by Dageist public API artifact tooling\n",
                "# unresolved rustdoc references: 2\n",
                "\n",
                "pub struct Engine;\n",
            ),
        );
    }

    #[test]
    fn a_dependency_artifact_records_its_version_and_release_features() {
        let resolved = Resolved {
            version: "0.55.2".to_owned(),
            source: None,
            features: vec!["abs".to_owned(), "strings".to_owned()],
        };

        let artifact = render_dependency_artifact(
            "polars-plan",
            "dageist-tauri",
            &resolved,
            Some("vendor/polars at 7f902bd3ffd27ff82d14278a09a295ff2f7aed92"),
            "pub enum polars_plan::dsl::Expr\n",
            1,
        );

        assert_eq!(
            artifact,
            concat!(
                "# polars-plan public API\n",
                "# generated by Dageist public API artifact tooling\n",
                "# version: 0.55.2\n",
                "# source: vendor/polars at 7f902bd3ffd27ff82d14278a09a295ff2f7aed92\n",
                "# features a build of dageist-tauri enables:\n",
                "#   abs\n",
                "#   strings\n",
                "# unresolved rustdoc references: 1\n",
                "\n",
                "pub enum polars_plan::dsl::Expr\n",
            ),
        );
        let without = render_dependency_artifact(
            "dep",
            "app-host",
            &Resolved {
                version: "1.0.0".to_owned(),
                source: None,
                features: Vec::new(),
            },
            None,
            "pub struct dep::Shared\n",
            0,
        );
        assert!(
            without.contains("# version: 1.0.0\n# features a build of app-host enables: none\n\n")
        );
    }

    #[test]
    fn check_artifact_reports_difference_without_writing() {
        let fixture = TempFixture::new("dageist-api-check-different");
        fixture.file("api/public-api.txt", "old artifact\n");
        let target = ApiTarget::new(
            "dageist",
            fixture.path(),
            fixture.path().join("api/public-api.txt"),
        );

        let check = compare_artifact(&target, "new artifact\n").unwrap();

        assert_eq!(check, ArtifactCheck::Different);
        assert_eq!(
            std::fs::read_to_string(target.artifact_path()).unwrap(),
            "old artifact\n"
        );
        assert_eq!(
            compare_artifact(&target, "old artifact\n").unwrap(),
            ArtifactCheck::Current
        );
    }

    #[test]
    fn check_artifact_reports_a_missing_artifact() {
        let fixture = TempFixture::new("dageist-api-check-missing");
        let target = ApiTarget::new(
            "dageist",
            fixture.path(),
            fixture.path().join("api/public-api.txt"),
        );

        assert_eq!(
            compare_artifact(&target, "artifact\n").unwrap(),
            ArtifactCheck::Missing
        );
    }

    #[test]
    fn write_artifact_creates_api_directory() {
        let fixture = TempFixture::new("dageist-api-write");
        let target = ApiTarget::dependency(
            "polars-plan",
            fixture.path(),
            fixture.path().join("api/polars/polars-plan.txt"),
        );

        write_artifact(&target, "generated artifact\n").unwrap();

        assert_eq!(
            std::fs::read_to_string(fixture.path().join("api/polars/polars-plan.txt")).unwrap(),
            "generated artifact\n"
        );
    }

    /// Lays out a workspace whose release package depends on `dep`, a crate
    /// outside the workspace, as a registry crate is. The release turns on
    /// `wanted`; `dep` turns on `base` by default; no package turns on `unwanted`.
    /// `extra_member` adds a second member that turns on what it names.
    fn dependency_fixture(name: &str, extra_member: Option<&str>) -> TempFixture {
        let fixture = TempFixture::new(name);
        fixture.file(
            "dep/Cargo.toml",
            concat!(
                "[package]\nname = \"dep\"\nversion = \"1.2.3\"\nedition = \"2024\"\n",
                "[features]\ndefault = [\"base\"]\nbase = []\nwanted = []\nunwanted = []\n",
            ),
        );
        fixture.file(
            "dep/src/lib.rs",
            concat!(
                "pub struct Shared;\n",
                "#[cfg(feature = \"base\")]\npub struct BaseOnly;\n",
                "#[cfg(feature = \"wanted\")]\npub struct WantedOnly;\n",
                "#[cfg(feature = \"unwanted\")]\npub struct UnwantedOnly;\n",
            ),
        );
        let members = if extra_member.is_some() {
            "[\"crates/app-host\", \"crates/app-other\"]"
        } else {
            "[\"crates/app-host\"]"
        };
        fixture.file(
            "ws/Cargo.toml",
            &format!(
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
                 [workspace]\nmembers = {members}\nresolver = \"3\"\n"
            ),
        );
        fixture.file("ws/src/lib.rs", "pub struct App;\n");
        fixture.file(
            "ws/crates/app-host/Cargo.toml",
            concat!(
                "[package]\nname = \"app-host\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
                "[dependencies]\ndep = { path = \"../../../dep\", features = [\"wanted\"] }\n",
            ),
        );
        fixture.file("ws/crates/app-host/src/main.rs", "fn main() {}\n");
        if let Some(feature) = extra_member {
            fixture.file(
                "ws/crates/app-other/Cargo.toml",
                &format!(
                    "[package]\nname = \"app-other\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
                     [dependencies]\ndep = {{ path = \"../../../dep\", features = [\"{feature}\"] }}\n"
                ),
            );
            fixture.file("ws/crates/app-other/src/main.rs", "fn main() {}\n");
        }
        // The generator runs Cargo with `--locked`, so the workspace needs its lock file first.
        let status = Command::new("cargo")
            .args(["generate-lockfile", "--offline", "--manifest-path"])
            .arg(fixture.path().join("ws/Cargo.toml"))
            .status()
            .unwrap();
        assert!(status.success(), "the fixture's lock file must be written");
        fixture
    }

    /// The fixture's workspace, auditing only `dep`.
    const DEPENDENCY_FIXTURE: Workspace<'static> = Workspace {
        root_package: "app",
        crate_prefix: "app-",
        release_package: "app-host",
        release_features: &[],
        dependency_directory: "deps",
        dependencies: &["dep"],
        windows_audits: &[],
        upstream: NO_UPSTREAM,
        python: None,
    };

    #[test]
    #[ignore = "runs pinned nightly rustdoc on a fixture workspace; select explicitly with offline Cargo"]
    fn a_dependency_is_documented_with_the_features_the_release_turns_on() {
        let fixture = dependency_fixture("dageist-api-dependency-rustdoc", None);
        let root = fixture.path().join("ws");

        run(&root, &DEPENDENCY_FIXTURE, ["generator", "--polars"]).unwrap();

        let path = root.join("api/deps/dep.txt");
        let artifact = std::fs::read_to_string(&path).unwrap();
        assert!(
            artifact.starts_with(concat!(
                "# dep public API\n",
                "# generated by Dageist public API artifact tooling\n",
                "# version: 1.2.3\n",
                "# features a build of app-host enables:\n",
                "#   base\n",
                "#   default\n",
                "#   wanted\n",
            )),
            "{artifact}"
        );
        for item in ["Shared", "BaseOnly", "WantedOnly"] {
            assert!(
                artifact
                    .lines()
                    .any(|line| line == format!("pub struct dep::{item}")),
                "{item} is built by the release and must be in the audit",
            );
        }
        assert!(!artifact.contains("UnwantedOnly"));

        run(
            &root,
            &DEPENDENCY_FIXTURE,
            ["generator", "--check", "--polars"],
        )
        .unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            run(
                &root,
                &DEPENDENCY_FIXTURE,
                ["generator", "--check", "--polars"]
            )
            .unwrap_err(),
            "stale API artifacts: dep",
        );
        assert!(!path.exists(), "a check must not write the artifact");
    }

    #[test]
    #[ignore = "runs pinned nightly rustdoc on a fixture workspace; select explicitly with offline Cargo"]
    fn a_dependency_is_not_documented_with_features_the_release_does_not_build() {
        let fixture = dependency_fixture("dageist-api-dependency-mismatch", Some("unwanted"));
        let root = fixture.path().join("ws");

        let error = run(&root, &DEPENDENCY_FIXTURE, ["generator", "--polars"]).unwrap_err();

        assert!(error.contains("dep would not be documented as a release builds it"));
        assert!(error.contains("features only in the audit: [unwanted]"));
        assert!(!root.join("api/deps/dep.txt").exists());
    }

    /// The upstream directory the release-check tests name crates under.
    const UP: &str = "/work/vendor/up";

    /// An upstream whose release turns on `glue` in `up-core`, which the workspace leaves out.
    const UPSTREAM: Upstream<'static> = Upstream {
        root: "vendor/up",
        package: "up-runtime",
        left_out_features: &[LeftOutFeature {
            krate: "up-core",
            feature: "glue",
            reason: "test",
        }],
        left_out_crates: &[Listed {
            name: "up-binding",
            reason: "test",
        }],
        extra_packages: &[Listed {
            name: "host-only",
            reason: "test",
        }],
        expected_features: &[],
    };

    /// The release build: its runtime uses `up-core` and `up-binding`, which use registry crates.
    const RELEASE_TREE: &str = concat!(
        "0up-runtime v1.0.0 (/work/vendor/up/runtime)|default\n",
        "1up-core v1.0.0 (/work/vendor/up/core)|a,glue\n",
        "2hashbrown v0.17.1 (https://example.com/fork?rev=1#1)|default\n",
        "2libc v0.2.1|std\n",
        "1up-binding v1.0.0 (/work/vendor/up/binding)|\n",
        "2libc v0.2.1|std (*)\n",
    );

    /// The workspace's build: its host uses `up-core`, which here also uses
    /// `host-only` because a crate of the host turns on a feature that needs
    /// it, and `tauri`, which the check does not look at.
    fn our_tree(core: &str, extra: &str) -> String {
        format!(
            "0app-host v0.1.0 (/work/crates/app-host)|\n\
             1up-core v1.0.0 (/work/vendor/up/core)|{core}\n\
             2hashbrown v0.17.1 (https://example.com/fork?rev=1#1)|default\n\
             2libc v0.2.1|std\n\
             2host-only v1.0.0|\n\
             {extra}\
             1tauri v2.0.0|\n\
             2libc v0.2.1|std (*)\n\
             2tauri-only v1.0.0|\n"
        )
    }

    fn compared(ours: &str) -> Vec<String> {
        compare(
            &parse_graph(ours).unwrap(),
            &parse_graph(RELEASE_TREE).unwrap(),
            &UPSTREAM,
            Path::new(UP),
        )
    }

    #[test]
    fn reads_the_channel_of_a_toolchain_file() {
        let string = "# The release's toolchain.\n[toolchain]\nchannel = \"nightly-2026-09-01\"\ncomponents = [\"clippy\"]\n";

        assert_eq!(toolchain_channel(string), Some("nightly-2026-09-01"));
        assert_eq!(toolchain_channel("[toolchain]\n"), None);
    }

    #[test]
    fn a_toolchain_unlike_the_release_or_the_generator_is_named() {
        let generator = "nightly-2026-09-01";

        assert!(toolchain_problems(Some(generator), Some(generator), generator).is_empty());
        assert!(toolchain_problems(None, None, generator).is_empty());
        assert_eq!(
            toolchain_problems(Some("nightly-2026-08-01"), Some(generator), generator),
            [
                "the workspace builds with nightly-2026-08-01 and the release with nightly-2026-09-01",
                "the workspace builds with nightly-2026-08-01 and the generator runs Cargo with nightly-2026-09-01",
            ],
        );
        assert_eq!(
            toolchain_problems(None, Some(generator), generator),
            ["the workspace pins no toolchain and the release builds with nightly-2026-09-01"],
        );
    }

    #[test]
    fn reads_a_tree_line_of_each_source() {
        let (depth, package, features) =
            parse_tree_line("3hashbrown v0.17.1 (https://example.com/fork?rev=1#1)|a,b (*)")
                .unwrap();
        assert_eq!(depth, 3);
        assert_eq!(package.name, "hashbrown");
        assert_eq!(package.version, "0.17.1");
        assert_eq!(
            package.origin,
            Origin::Other("https://example.com/fork?rev=1#1".to_owned())
        );
        assert_eq!(features.into_iter().collect::<Vec<_>>(), ["a", "b"]);

        let (_, package, _) =
            parse_tree_line("12serde_derive v1.0.229 (proc-macro)|default").unwrap();
        assert_eq!(package.origin, Origin::Registry);
        assert_eq!(package.name, "serde_derive");

        let (_, package, features) = parse_tree_line("0up v1.0.0 (/work/vendor/up)|").unwrap();
        assert_eq!(
            package.origin,
            Origin::Path(PathBuf::from("/work/vendor/up"))
        );
        assert!(features.is_empty());

        assert!(parse_tree_line("[build-dependencies]").is_none());
    }

    #[test]
    #[cfg(windows)]
    fn reads_windows_paths_from_cargo_tree() {
        for path in [
            r"C:\checkout\vendor\polars\crates\polars-core",
            "C:/checkout/vendor/polars/crates/polars-core",
            r"\\server\share\checkout\vendor\polars\crates\polars-core",
            r"\\?\C:\checkout\vendor\polars\crates\polars-core",
        ] {
            let (_, package, _) =
                parse_tree_line(&format!("0polars-core v1.0.0 ({path})|")).unwrap();
            assert_eq!(package.origin, Origin::Path(PathBuf::from(path)));
        }

        let (_, package, _) = parse_tree_line(r"0polars-core v1.0.0 (C:polars-core)|").unwrap();
        assert_eq!(package.origin, Origin::Other("C:polars-core".to_owned()));
    }

    #[test]
    fn a_graph_keeps_the_dependencies_of_a_package_printed_once() {
        let graph = parse_graph(RELEASE_TREE).unwrap();
        let binding = graph
            .uses
            .keys()
            .find(|unit| unit.package.name == "up-binding")
            .unwrap();

        assert!(
            graph.uses[binding]
                .iter()
                .any(|unit| unit.package.name == "libc"),
            "a repeated package is still used where it repeats"
        );
        assert_eq!(graph.uses.len(), 5);
        assert!(
            parse_graph("2deep v1.0.0|\n").is_err(),
            "a line deeper than its parent is refused"
        );
    }

    #[test]
    fn a_package_compiled_twice_with_different_features_is_two_units() {
        // The program's digest uses no other package; the build-time copy of it uses block-buffer.
        let graph = parse_graph(concat!(
            "0app v0.1.0|\n",
            "1digest v0.10.7|alloc\n",
            "1codegen v1.0.0|\n",
            "2digest v0.10.7|alloc,block-buffer\n",
            "3block-buffer v0.10.4|\n",
        ))
        .unwrap();

        let digests = graph
            .uses
            .iter()
            .filter(|(unit, _)| unit.package.name == "digest")
            .map(|(_, used)| used.len())
            .collect::<Vec<_>>();
        assert_eq!(digests, [0, 1]);
    }

    #[test]
    fn a_build_that_matches_the_release_apart_from_listed_exceptions_passes() {
        assert_eq!(compared(&our_tree("a", "")), Vec::<String>::new());
    }

    #[test]
    fn features_built_unlike_the_release_are_named() {
        let problems = compared(&our_tree("a,b", ""));
        assert_eq!(
            problems,
            ["up-core is built with features the release does not turn on: b"]
        );

        let problems = compared(&our_tree("", ""));
        assert!(
            problems
                .contains(&"up-core is built without features the release turns on: a".to_owned())
        );
    }

    #[test]
    fn a_package_at_another_version_or_source_is_named_with_the_release_version() {
        let ours = our_tree("a", "").replace(
            "2hashbrown v0.17.1 (https://example.com/fork?rev=1#1)",
            "2hashbrown v0.17.1",
        );

        assert_eq!(
            compared(&ours),
            [
                "hashbrown 0.17.1 is used here; the release uses hashbrown 0.17.1 (https://example.com/fork?rev=1#1)"
            ],
        );
    }

    #[test]
    fn a_package_the_release_does_not_use_is_named() {
        let problems = compared(&our_tree("a", "2zstd v0.13.4|\n"));

        assert_eq!(
            problems,
            ["zstd 0.13.4 is used here and not by the release"]
        );
    }

    #[test]
    fn a_crate_of_the_workspace_outside_the_upstream_crates_is_not_compared() {
        // tauri and tauri-only are not used by an upstream crate, so they are not checked.
        let problems = compared(&our_tree("a", ""));

        assert!(problems.iter().all(|problem| !problem.contains("tauri")));
    }

    /// Compares `ours` with the release under `upstream`.
    fn compared_with(ours: &str, upstream: &Upstream<'_>) -> Vec<String> {
        compare(
            &parse_graph(ours).unwrap(),
            &parse_graph(RELEASE_TREE).unwrap(),
            upstream,
            Path::new(UP),
        )
    }

    #[test]
    fn a_shared_package_compiled_with_other_features_is_named() {
        let ours = our_tree("a", "").replacen("2libc v0.2.1|std\n", "2libc v0.2.1|std,extra\n", 1);
        assert_eq!(
            compared(&ours),
            ["libc 0.2.1 is compiled here with features the release does not turn on: extra"],
        );

        let ours = our_tree("a", "").replacen("2libc v0.2.1|std\n", "2libc v0.2.1|\n", 1);
        assert!(compared(&ours).contains(
            &"libc 0.2.1 is compiled without features the release turns on: std".to_owned()
        ),);
    }

    #[test]
    fn an_expected_feature_difference_passes_and_a_stale_one_is_named() {
        let ours = our_tree("a", "").replacen("2libc v0.2.1|std\n", "2libc v0.2.1|std,extra\n", 1);
        let expected = Upstream {
            expected_features: &[ExpectedFeatures {
                package: "libc",
                only_here: &["extra"],
                only_in_release: &[],
                reason: "test",
            }],
            ..UPSTREAM
        };
        assert_eq!(compared_with(&ours, &expected), Vec::<String>::new());

        assert_eq!(
            compared_with(&our_tree("a", ""), &expected),
            ["the expected feature extra of libc here no longer differs; remove it from the list"],
        );
    }

    /// Compares two trees under `upstream`.
    fn compared_trees(ours: &str, release: &str, upstream: &Upstream<'_>) -> Vec<String> {
        compare(
            &parse_graph(ours).unwrap(),
            &parse_graph(release).unwrap(),
            upstream,
            Path::new(UP),
        )
    }

    /// A release whose up-core uses one copy of `zlib`, compiled with `alloc` and `std`.
    const RELEASE_WITH_ZLIB: &str = concat!(
        "0up-runtime v1.0.0 (/work/vendor/up/runtime)|default\n",
        "1up-core v1.0.0 (/work/vendor/up/core)|a\n",
        "2zlib v1.0.0|alloc,std\n",
    );

    #[test]
    fn a_package_compiled_twice_is_compared_by_the_features_of_both_copies() {
        // Here zlib is compiled once for the program and once for build-time code, with the
        // release's features split between the copies.
        let ours = concat!(
            "0app-host v0.1.0 (/work/crates/app-host)|\n",
            "1up-core v1.0.0 (/work/vendor/up/core)|a\n",
            "2zlib v1.0.0|alloc\n",
            "2build-tool v1.0.0|\n",
            "3zlib v1.0.0|std\n",
        );
        let upstream = Upstream {
            left_out_features: &[],
            left_out_crates: &[],
            extra_packages: &[Listed {
                name: "build-tool",
                reason: "test",
            }],
            ..UPSTREAM
        };

        assert_eq!(
            compared_trees(ours, RELEASE_WITH_ZLIB, &upstream),
            Vec::<String>::new()
        );
    }

    #[test]
    fn an_expected_release_side_difference_passes_and_a_stale_one_is_named() {
        let ours = concat!(
            "0app-host v0.1.0 (/work/crates/app-host)|\n",
            "1up-core v1.0.0 (/work/vendor/up/core)|a\n",
            "2zlib v1.0.0|alloc\n",
        );
        let upstream = Upstream {
            left_out_features: &[],
            left_out_crates: &[],
            extra_packages: &[],
            expected_features: &[ExpectedFeatures {
                package: "zlib",
                only_here: &[],
                only_in_release: &["std"],
                reason: "test",
            }],
            ..UPSTREAM
        };
        assert_eq!(
            compared_trees(ours, RELEASE_WITH_ZLIB, &upstream),
            Vec::<String>::new()
        );

        let same = RELEASE_WITH_ZLIB.replace("|alloc,std\n", "|alloc\n");
        assert_eq!(
            compared_trees(ours, &same, &upstream),
            [
                "the expected feature std of zlib in the release no longer differs; remove it from the list"
            ],
        );
    }

    #[test]
    fn an_expected_difference_on_any_version_of_a_package_is_not_called_stale() {
        // zlib is used at two versions, and only one of them differs: first the one that sorts
        // first, then the one that sorts last.
        let release = concat!(
            "0up-runtime v1.0.0 (/work/vendor/up/runtime)|default\n",
            "1up-core v1.0.0 (/work/vendor/up/core)|a\n",
            "2zlib v1.0.0|std\n",
            "2zlib v2.0.0|std\n",
        );
        let upstream = Upstream {
            left_out_features: &[],
            left_out_crates: &[],
            extra_packages: &[],
            expected_features: &[ExpectedFeatures {
                package: "zlib",
                only_here: &["extra"],
                only_in_release: &[],
                reason: "test",
            }],
            ..UPSTREAM
        };

        for differing in ["1.0.0", "2.0.0"] {
            let features = |version: &str| {
                if version == differing {
                    "std,extra"
                } else {
                    "std"
                }
            };
            let ours = format!(
                "0app-host v0.1.0 (/work/crates/app-host)|\n\
                 1up-core v1.0.0 (/work/vendor/up/core)|a\n\
                 2zlib v1.0.0|{}\n\
                 2zlib v2.0.0|{}\n",
                features("1.0.0"),
                features("2.0.0"),
            );
            assert_eq!(
                compared_trees(&ours, release, &upstream),
                Vec::<String>::new(),
                "zlib {differing} differs",
            );
        }
    }

    #[test]
    fn a_package_only_a_left_out_crate_uses_in_the_release_is_not_compared() {
        // In the release only the binding uses zlib; here up-core uses it with other features.
        let release = RELEASE_TREE.replace(
            "1up-binding v1.0.0 (/work/vendor/up/binding)|\n",
            "1up-binding v1.0.0 (/work/vendor/up/binding)|\n2zlib v1.0.0|python\n",
        );
        let ours = our_tree("a", "2zlib v1.0.0|\n");

        let problems = compare(
            &parse_graph(&ours).unwrap(),
            &parse_graph(&release).unwrap(),
            &UPSTREAM,
            Path::new(UP),
        );

        assert_eq!(problems, Vec::<String>::new());
    }

    #[test]
    fn listed_exceptions_that_no_longer_apply_are_named() {
        // The release no longer turns on glue, builds up-binding, or differs on host-only.
        let release = RELEASE_TREE.replace("|a,glue\n", "|a\n").replace(
            "1up-binding v1.0.0 (/work/vendor/up/binding)|\n2libc v0.2.1|std (*)\n",
            "",
        );
        let ours = our_tree("a", "").replace("2host-only v1.0.0|\n", "");
        let problems = compare(
            &parse_graph(&ours).unwrap(),
            &parse_graph(&release).unwrap(),
            &UPSTREAM,
            Path::new(UP),
        );

        assert_eq!(
            problems,
            [
                "the left-out feature glue of up-core no longer applies; remove it from the list",
                "the left-out crate up-binding no longer applies; remove it from the list",
                "the extra package host-only no longer applies; remove it from the list",
            ],
        );
    }

    #[test]
    fn a_crate_the_release_builds_and_the_workspace_does_not_must_be_listed() {
        let upstream = Upstream {
            left_out_crates: &[],
            ..UPSTREAM
        };

        let problems = compare(
            &parse_graph(&our_tree("a", "")).unwrap(),
            &parse_graph(RELEASE_TREE).unwrap(),
            &upstream,
            Path::new(UP),
        );

        assert_eq!(
            problems,
            ["up-binding is built by the release and not here"]
        );
    }

    /// Lays out a workspace whose host builds `up-core` from an upstream
    /// workspace under `vendor/up`, whose own runtime builds it with `a` and
    /// `glue`. The host selects `host_features` when its optional adapter is enabled.
    fn release_fixture(name: &str, host_features: &str) -> TempFixture {
        let fixture = TempFixture::new(name);
        fixture.file(
            "Cargo.toml",
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
             [workspace]\nmembers = [\"crates/app-host\"]\nexclude = [\"vendor\"]\nresolver = \"3\"\n",
        );
        fixture.file("src/lib.rs", "pub struct App;\n");
        fixture.file(
            "crates/app-host/Cargo.toml",
            &format!(
                "[package]\nname = \"app-host\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
                 [features]\nembedded-polars = [\"dep:up-core\"]\n\
                 [dependencies]\nup-core = {{ path = \"../../vendor/up/core\", features = [{host_features}], optional = true }}\n"
            ),
        );
        fixture.file("crates/app-host/src/main.rs", "fn main() {}\n");
        fixture.file(
            "vendor/up/Cargo.toml",
            "[workspace]\nmembers = [\"core\", \"runtime\"]\nresolver = \"3\"\n",
        );
        fixture.file(
            "vendor/up/core/Cargo.toml",
            "[package]\nname = \"up-core\"\nversion = \"1.0.0\"\nedition = \"2024\"\n\
             [features]\na = []\nb = []\nglue = []\n",
        );
        fixture.file("vendor/up/core/src/lib.rs", "pub struct Core;\n");
        fixture.file(
            "vendor/up/runtime/Cargo.toml",
            "[package]\nname = \"up-runtime\"\nversion = \"1.0.0\"\nedition = \"2024\"\n\
             [dependencies]\nup-core = { path = \"../core\", features = [\"a\", \"glue\"] }\n",
        );
        fixture.file("vendor/up/runtime/src/lib.rs", "pub struct Runtime;\n");
        for manifest in ["Cargo.toml", "vendor/up/Cargo.toml"] {
            let status = Command::new("cargo")
                .args(["generate-lockfile", "--offline", "--manifest-path"])
                .arg(fixture.path().join(manifest))
                .status()
                .unwrap();
            assert!(status.success(), "the fixture's lock files must be written");
        }
        fixture
    }

    /// The fixture's upstream: the runtime's `glue` feature is the binding's own.
    const FIXTURE_UPSTREAM: Upstream<'static> = Upstream {
        root: "vendor/up",
        package: "up-runtime",
        left_out_features: &[LeftOutFeature {
            krate: "up-core",
            feature: "glue",
            reason: "test",
        }],
        left_out_crates: &[],
        extra_packages: &[],
        expected_features: &[],
    };

    #[test]
    #[ignore = "runs pinned nightly Cargo on a fixture workspace; select explicitly with offline Cargo"]
    fn a_build_of_the_upstream_crates_is_checked_against_the_release_build() {
        let fixture = release_fixture("dageist-api-release-check", "\"a\"");

        let enabled = &["embedded-polars"];
        check_release(fixture.path(), "app-host", enabled, &FIXTURE_UPSTREAM).unwrap();

        let manifest = fixture.path().join("Cargo.toml");
        let resolved = resolve_in_build(&manifest, "app-host", enabled, "up-core").unwrap();
        assert_eq!(resolved.features, ["a"]);
        let error = resolve_in_build(&manifest, "app-host", &[], "up-core").unwrap_err();
        assert_eq!(
            error,
            "a build of app-host does not include the package up-core"
        );
        let error = check_release(fixture.path(), "app-host", &[], &FIXTURE_UPSTREAM).unwrap_err();
        assert_eq!(
            error,
            "app-host does not build the crates of vendor/up as up-runtime does: 1 differences",
        );

        let fixture = release_fixture("dageist-api-release-mismatch", "\"a\", \"b\"");
        let error =
            check_release(fixture.path(), "app-host", enabled, &FIXTURE_UPSTREAM).unwrap_err();
        assert_eq!(
            error,
            "app-host does not build the crates of vendor/up as up-runtime does: 1 differences",
        );
    }

    #[test]
    #[ignore = "runs pinned Cargo against the actual Dageist workspace and the vendored release"]
    fn the_dageist_release_check_rejects_a_host_without_embedded_polars() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let error = check_release(&root, DAGEIST.release_package, &[], &DAGEIST.upstream)
            .expect_err("a process-only host cannot supply the reference Polars build");
        assert!(
            error.starts_with(
                "dageist-tauri does not build the crates of vendor/polars as polars-runtime-32 does:"
            ),
            "{error}"
        );
    }

    /// A Rust API with the few items the binding tests reach.
    fn small_api() -> RustApi {
        let mut api = RustApi::default();
        api.read(concat!(
            "pub fn polars_plan::dsl::Expr::cum_sum(self, reverse: bool) -> Self\n",
            "pub fn polars_plan::dsl::Expr::shift(self, n: polars_plan::dsl::Expr) -> Self\n",
            "pub fn polars_plan::dsl::Expr::shift_and_fill<E: core::convert::Into<polars_plan::dsl::Expr>>(self, n: E, fill: E) -> Self\n",
            "pub fn polars_plan::dsl::Expr::over<E: core::convert::AsRef<[IE]>, IE: core::convert::Into<polars_plan::dsl::Expr> + core::clone::Clone>(self, partition_by: E) -> polars_error::PolarsResult<Self>\n",
            "pub fn polars_plan::dsl::Expr::map<F>(self, function: F) -> Self where F: core::ops::function::Fn(i32) -> i32\n",
            "pub fn polars_plan::dsl::Expr::str(self) -> polars_plan::dsl::string::StringNameSpace\n",
            "pub fn polars_plan::dsl::string::StringNameSpace::to_uppercase(self) -> polars_plan::dsl::Expr\n",
            "pub fn polars_plan::dsl::functions::as_list(s: polars_plan::dsl::Expr) -> polars_plan::dsl::Expr\n",
            "pub const fn polars_plan::dsl::col(name: &str) -> polars_plan::dsl::Expr\n",
            "pub fn polars_plan::dsl::when<E>(condition: E) -> polars_plan::dsl::When\n",
            "pub fn polars_plan::dsl::When::then<E>(self, expr: E) -> polars_plan::dsl::Then\n",
            "pub fn polars_plan::dsl::ChainedWhen::then<E>(self, expr: E) -> polars_plan::dsl::ChainedThen\n",
            "pub fn polars_plan::dsl::Then::otherwise<E>(self, expr: E) -> polars_plan::dsl::Expr\n",
            "pub fn polars_plan::dsl::ChainedThen::otherwise<E>(self, expr: E) -> polars_plan::dsl::Expr\n",
            "pub fn polars_lazy::frame::LazyCsvReader::new_with_sources(sources: ScanSources) -> Self\n",
            "pub fn polars_lazy::frame::LazyCsvReader::with_separator(self, separator: u8) -> Self\n",
            "pub fn polars_lazy::frame::LazyCsvReader::with_n_rows(self, n: core::option::Option<usize>) -> Self\n",
            "pub fn polars_lazy::frame::LazyCsvReader::finish(self) -> polars_error::PolarsResult<polars_lazy::frame::LazyFrame>\n",
            "pub fn polars_lazy::frame::LazyJsonLineReader::new(source: ScanSources) -> Self\n",
            "pub fn polars_lazy::frame::LazyJsonLineReader::with_n_rows(self, n: core::option::Option<usize>) -> Self\n",
            "pub fn polars_lazy::frame::LazyJsonLineReader::finish(self) -> polars_error::PolarsResult<polars_lazy::frame::LazyFrame>\n",
            "pub fn polars_lazy::frame::LazyFrame::with_row_index(self, name: &str) -> Self\n",
            "pub fn polars_lazy::frame::LazyFrame::cache(self) -> Self\n",
            "pub fn polars_plan::dsl::functions::empty() -> polars_plan::dsl::Selector\n",
            "pub fn polars_plan::plans::DslPlan::serialize_versioned<W>(&self, writer: W) -> polars_error::PolarsResult<()>\n",
            "pub struct polars_plan::dsl::Expr\n",
        ));
        api
    }

    fn binding_of(source: &str) -> Binding {
        read_binding_sources(&[source.to_owned()], &small_api()).unwrap()
    }

    fn reached(binding: &Binding, owner: &str, name: &str) -> Vec<String> {
        binding[&(owner.to_owned(), name.to_owned())]
            .items
            .iter()
            .cloned()
            .collect()
    }

    #[test]
    fn reads_methods_by_type_and_free_functions_from_an_audit() {
        let api = small_api();

        assert_eq!(
            api.methods["Expr"]["cum_sum"].as_deref(),
            Some("Expr"),
            "Self is the type itself"
        );
        assert_eq!(
            api.methods["Expr"]["over"].as_deref(),
            Some("Expr"),
            "a result is looked through, and generics with Fn bounds are skipped"
        );
        assert_eq!(
            api.methods["Expr"]["map"].as_deref(),
            Some("Expr"),
            "a where clause is not the return type"
        );
        assert_eq!(
            api.methods["Expr"]["str"].as_deref(),
            Some("StringNameSpace")
        );
        assert_eq!(
            api.methods["LazyCsvReader"]["finish"].as_deref(),
            Some("LazyFrame")
        );
        assert_eq!(api.functions["as_list"].as_deref(), Some("Expr"));
        assert!(
            api.functions.contains_key("col"),
            "a const fn is a function too"
        );
        assert!(
            !api.functions.contains_key("Expr"),
            "a struct is not a function"
        );
    }

    #[test]
    fn a_binding_method_reaches_the_rust_methods_it_calls_on_the_wrapped_value() {
        let binding = binding_of(
            r#"
            #[pymethods]
            impl PyExpr {
                fn cum_sum(&self, reverse: bool) -> Self {
                    self.inner.clone().cum_sum(reverse).into()
                }
                fn str_to_uppercase(&self) -> Self {
                    self.inner
                        .clone()
                        .str()
                        .to_uppercase()
                        .into()
                }
                fn shift(&self, n: Self, fill_value: Option<Self>) -> Self {
                    let expr = self.inner.clone();
                    let out = match fill_value {
                        Some(v) => expr.shift_and_fill(n.inner, v.inner),
                        None => expr.shift(n.inner),
                    };
                    out.into()
                }
            }
            "#,
        );

        assert_eq!(reached(&binding, "PyExpr", "cum_sum"), ["Expr::cum_sum"]);
        assert_eq!(
            reached(&binding, "PyExpr", "str_to_uppercase"),
            ["Expr::str", "StringNameSpace::to_uppercase"]
        );
        assert_eq!(
            reached(&binding, "PyExpr", "shift"),
            ["Expr::shift", "Expr::shift_and_fill"]
        );
    }

    #[test]
    fn a_call_on_anything_but_the_wrapped_value_is_not_a_polars_method() {
        let binding = binding_of(
            r#"
            #[pymethods]
            impl PyExpr {
                fn over(&self, partition_by: Option<Vec<Self>>) -> Self {
                    let partition_by = partition_by.map(|by| by);
                    self.inner.clone().over(partition_by).into()
                }
            }
            "#,
        );

        assert_eq!(reached(&binding, "PyExpr", "over"), ["Expr::over"]);
    }

    #[test]
    fn a_method_counts_on_the_type_the_value_has_not_another_type_with_the_name() {
        let binding = binding_of(
            r#"
            #[pymethods]
            impl PyLazyFrame {
                fn new_from_ndjson(source: Sources, n_rows: Option<usize>, row_index: Option<String>) -> Self {
                    let mut lf = LazyJsonLineReader::new(source).with_n_rows(n_rows).finish()?;
                    if let Some(name) = row_index {
                        lf = lf.with_row_index(&name);
                    }
                    lf.into()
                }
            }
            #[pymethods]
            impl PyChainedWhen {
                fn then(&self, statement: PyExpr) -> PyChainedThen {
                    self.inner.clone().then(statement.inner).into()
                }
            }
            "#,
        );

        assert_eq!(
            reached(&binding, "PyLazyFrame", "new_from_ndjson"),
            [
                "LazyFrame::with_row_index",
                "LazyJsonLineReader::finish",
                "LazyJsonLineReader::new",
                "LazyJsonLineReader::with_n_rows"
            ],
        );
        assert_eq!(
            reached(&binding, "PyChainedWhen", "then"),
            ["ChainedWhen::then"]
        );
    }

    #[test]
    fn a_sibling_method_a_typed_field_and_a_qualified_path_are_read_as_they_are() {
        let binding = binding_of(
            r#"
            #[pymethods]
            impl PyExpr {
                fn str_upper(&self) -> Self {
                    self.uppercase()
                }
                fn uppercase(&self) -> Self {
                    self.inner.clone().str().to_uppercase().into()
                }
            }
            #[pymethods]
            impl PyLazyFrame {
                fn serialize(&self, writer: Writer) {
                    self.ldf.read().logical_plan.serialize_versioned(writer);
                }
                fn collect(&self) -> PyDataFrame {
                    let frame = DataFrame::empty();
                    frame.into()
                }
            }
            #[pyfunction]
            fn dtype_of(e: PyExpr) -> PyDataTypeExpr {
                DataTypeExpr::OfExpr(Box::new(e.inner)).into()
            }
            #[pyfunction]
            fn plan_filter(input: Arc<DslPlan>) -> PyLazyFrame {
                DslPlan::Filter { input, predicate: col("a") }.into()
            }
            #[pyfunction]
            fn arena_node(arena: &mut Arena<AExpr>) {
                arena.add(AExpr::Len);
            }
            #[pyfunction]
            fn arena_only(node: Node) -> bool {
                let arena: Arena<AExpr> = Arena::new();
                arena.get(node).is_some()
            }
            #[pyfunction]
            fn built(plan: DslPlan) -> PyLazyFrame {
                DslBuilder::from(plan).build().into()
            }
            #[pyfunction]
            fn plain_call(plan: DslPlan) -> PyLazyFrame {
                plan.into()
            }
            "#,
        );

        assert_eq!(
            reached(&binding, "PyExpr", "str_upper"),
            ["Expr::str", "StringNameSpace::to_uppercase"],
            "a helper method of the same binding type is followed"
        );
        assert_eq!(
            reached(&binding, "PyLazyFrame", "serialize"),
            ["DslPlan::serialize_versioned"],
            "a lazy frame's logical plan is a DslPlan"
        );
        assert!(
            reached(&binding, "PyLazyFrame", "collect").is_empty(),
            "DataFrame::empty is not the free function empty"
        );
        for name in ["plan_filter", "arena_node", "arena_only", "built"] {
            assert!(
                binding[&("module".to_owned(), name.to_owned())].internals,
                "{name} builds Polars' internals"
            );
        }
        assert!(!binding[&("module".to_owned(), "plain_call".to_owned())].internals);
        let dtype_of = &binding[&("module".to_owned(), "dtype_of".to_owned())];
        assert!(
            dtype_of.internals,
            "naming a variant of a Polars expression enum builds internals"
        );
    }

    #[test]
    fn a_constructor_is_listed_under_its_own_name_and_as_new() {
        let binding = binding_of(
            r#"
            #[pymethods]
            impl PyReader {
                #[new]
                fn new(name: &str) -> Self { Self { expr: col(name) } }
            }
            "#,
        );

        assert_eq!(reached(&binding, "PyReader", "__new__"), ["col()"]);
        assert_eq!(reached(&binding, "PyReader", "new"), ["col()"]);
    }

    #[test]
    fn module_functions_associated_functions_and_renames_are_followed() {
        let binding = binding_of(
            r#"
            #[pyfunction(name = "list")]
            pub fn as_list_py(s: PyExpr) -> PyExpr {
                as_list(s.inner).into()
            }
            #[pyfunction]
            #[pyo3(name = "col")]
            pub fn column(name: &str) -> PyExpr {
                dsl::col(name).into()
            }
            #[pymethods]
            impl PyLazyFrame {
                fn new_from_csv(sources: Sources, separator: u8) -> Self {
                    let mut r = LazyCsvReader::new_with_sources(sources);
                    r = r.with_separator(separator);
                    r.finish().into()
                }
            }
            mod nested {
                #[pyfunction]
                fn building() -> PyExpr {
                    Expr::Function { input: vec![], function: FunctionExpr::Abs }.into()
                }
            }
            "#,
        );

        assert_eq!(reached(&binding, "module", "list"), ["as_list()"]);
        assert_eq!(reached(&binding, "module", "col"), ["col()"]);
        assert_eq!(
            reached(&binding, "PyLazyFrame", "new_from_csv"),
            [
                "LazyCsvReader::finish",
                "LazyCsvReader::new_with_sources",
                "LazyCsvReader::with_separator"
            ]
        );
        let building = &binding[&("module".to_owned(), "building".to_owned())];
        assert!(building.items.is_empty());
        assert!(
            building.internals,
            "building Polars' expression enum is reported"
        );
    }

    fn item(owner: &str, name: &str, binding: &[(&str, &str)], uses: &[&str]) -> PythonItem {
        PythonItem {
            owner: owner.to_owned(),
            name: name.to_owned(),
            kind: "method".to_owned(),
            parameters: vec!["n=10".to_owned()],
            deprecated: false,
            binding: binding
                .iter()
                .map(|(kind, name)| ((*kind).to_owned(), (*name).to_owned()))
                .collect(),
            uses: uses.iter().map(|used| (*used).to_owned()).collect(),
        }
    }

    #[test]
    fn a_python_item_is_traced_and_sorted_into_its_kind() {
        let binding = binding_of(
            r#"
            #[pymethods]
            impl PyExpr {
                fn cum_sum(&self, reverse: bool) -> Self { self.inner.clone().cum_sum(reverse).into() }
                fn str_upper(&self) -> Self { self.inner.clone().str().to_uppercase().into() }
                fn meta_eq(&self, other: Self) -> bool { self.inner == other.inner }
            }
            "#,
        );

        let traced = trace_item(
            &item("Expr", "cum_sum", &[("PyExpr", "cum_sum")], &[]),
            &binding,
        );
        assert_eq!(traced.kind, Kind::SameName);
        assert_eq!(
            traced.line,
            "Expr.cum_sum(n=10) | PyExpr.cum_sum | Expr::cum_sum | same name"
        );

        let traced = trace_item(
            &item("Expr.str", "upper", &[("PyExpr", "str_upper")], &[]),
            &binding,
        );
        assert_eq!(traced.kind, Kind::OtherName);

        let traced = trace_item(&item("Expr", "head", &[], &["slice"]), &binding);
        assert_eq!(traced.kind, Kind::InPython);
        assert_eq!(traced.line, "Expr.head(n=10) | in Python from slice");

        let traced = trace_item(
            &item("Expr.meta", "eq", &[("PyExpr", "meta_eq")], &[]),
            &binding,
        );
        assert_eq!(traced.kind, Kind::NotResolved);

        let traced = trace_item(&item("Expr", "gone", &[("PyExpr", "gone")], &[]), &binding);
        assert_eq!(traced.kind, Kind::NotResolved);
        assert!(traced.line.contains("PyExpr.gone (not in the binding)"));
    }

    #[test]
    fn the_python_audit_counts_each_kind_in_its_header() {
        let traced = [
            Traced {
                kind: Kind::SameName,
                line: "a".to_owned(),
            },
            Traced {
                kind: Kind::InPython,
                line: "b".to_owned(),
            },
            Traced {
                kind: Kind::SameName,
                line: "c".to_owned(),
            },
        ];

        let artifact = render_python_artifact(Some("vendor/up at 1"), &traced);

        assert!(artifact.starts_with(
            "# Python Polars public API, traced through its binding to the Rust API\n"
        ));
        assert!(artifact.contains("# source: vendor/up at 1\n"));
        assert!(
            artifact
                .contains("# same name: 2\n# other name: 0\n# in Python: 1\n# not resolved: 0\n")
        );
        assert!(artifact.ends_with("\na\nb\nc\n"));
    }

    #[test]
    fn reads_the_inventory_the_python_reader_prints() {
        let items = parse_inventory(
            r#"[{"binding": [["PyExpr", "abs"]], "deprecated": false, "kind": "method",
                 "name": "abs", "owner": "Expr", "parameters": [], "uses": []}]"#,
        )
        .unwrap();

        assert_eq!(
            items,
            [item("Expr", "abs", &[("PyExpr", "abs")], &[])].map(|item| PythonItem {
                parameters: Vec::new(),
                ..item
            })
        );
        assert!(parse_inventory(r#"[{"owner": "Expr"}]"#).is_err());
    }

    #[test]
    fn the_python_audit_needs_the_dependency_audits_it_reads() {
        let fixture = TempFixture::new("dageist-api-python-missing");
        let audit = PythonAudit {
            package: "vendor/up/python",
            binding: "vendor/up/binding",
            rust_audits: &["api/deps/dep.txt"],
        };

        let error = python::generate(fixture.path(), &audit, None).unwrap_err();

        assert!(error.contains("api/deps/dep.txt"));
        assert!(error.ends_with("generate the dependency audits before the Python audit"));
    }

    /// Lays out the few files of a Python package the reader needs, each holding a little.
    fn python_fixture() -> TempFixture {
        let fixture = TempFixture::new("dageist-api-python");
        let empty = [
            ("expr/string.py", "ExprStringNameSpace"),
            ("expr/datetime.py", "ExprDateTimeNameSpace"),
            ("expr/list.py", "ExprListNameSpace"),
            ("expr/array.py", "ExprArrayNameSpace"),
            ("expr/categorical.py", "ExprCatNameSpace"),
            ("expr/name.py", "ExprNameNameSpace"),
            ("expr/struct.py", "ExprStructNameSpace"),
            ("expr/binary.py", "ExprBinaryNameSpace"),
            ("expr/meta.py", "ExprMetaNameSpace"),
            ("expr/map.py", "ExprMapNameSpace"),
            ("expr/ext.py", "ExprExtensionNameSpace"),
            ("lazyframe/group_by.py", "LazyGroupBy"),
        ];
        for (file, class) in empty {
            fixture.file(file, &format!("class {class}:\n    pass\n"));
        }
        fixture.file(
            "expr/whenthen.py",
            "class When:\n    pass\nclass Then:\n    pass\nclass ChainedWhen:\n    pass\nclass ChainedThen:\n    pass\n",
        );
        fixture.file(
            "expr/expr.py",
            concat!(
                "from polars._plr import arg_where as py_arg_where\n",
                "from polars._utils.parse.expr import parse_into_expression\n",
                "class Expr:\n",
                "    def __rand__(self, other):\n        other_expr = parse_into_expression(other)\n        return wrap_expr(other_expr.and_(self._pyexpr))\n",
                "    def map_batches(self, function):\n        return wrap_expr(self._pyexpr.map_batches(function))\n",
                "    def map_elements(self, function, strategy='thread_local'):\n        if strategy == 'threading':\n            return wrap_expr(plr.collect_all(function))\n        return self.map_batches(function)\n",
                "    def abs(self):\n        return wrap_expr(self._pyexpr.abs())\n",
                "    def head(self, n=10):\n        return self.slice(0, n)\n",
                "    def slice(self, offset, length=None, /):\n        return wrap_expr(self._pyexpr.slice(offset, length))\n",
                "    def arg_true(self):\n        return wrap_expr(py_arg_where(self._pyexpr))\n",
                "    def __add__(self, other):\n        return self._from_pyexpr(self._pyexpr + other)\n",
                "    def __rsub__(self, other):\n        return self._from_pyexpr(other - self._pyexpr)\n",
                "    def __neg__(self):\n        return wrap_expr(-self._pyexpr)\n",
                "    def __repr__(self):\n        return ''\n",
                "    def _hidden(self):\n        pass\n",
                "    @property\n    def str(self):\n        pass\n",
                "    @property\n    def width(self):\n        return self._pyexpr.width()\n",
                "    @deprecated(\"use abs\")\n    def absolute(self, *, strict=True):\n        return self.abs()\n",
                "    @deprecate_renamed_parameter(\"a\", \"b\")\n    def kept(self, b):\n        return wrap_expr(self._pyexpr.kept(b))\n",
            ),
        );
        fixture.file(
            "_utils/parse/expr.py",
            "def parse_into_expression(value) -> PyExpr:\n    return value\n",
        );
        fixture.file(
            "lazyframe/resolver.py",
            "import polars._reexport as pl\nclass Resolver:\n    def lazy(self):\n        return pl.LazyFrame.from_resolver(self)\n",
        );
        fixture.file(
            "lazyframe/frame.py",
            concat!(
                "from polars.lazyframe.engine_config import _select_engine\n",
                "class LazyFrame:\n",
                "    @classmethod\n    def from_resolver(cls, resolver):\n        return wrap_ldf(PyLazyFrame.from_lazyframe_resolver(resolver))\n",
                "    def execute(self, *, engine='auto'):\n        return _select_engine(engine).execute(self)\n",
                "    def filter(self, *predicates):\n        return self._filter(predicates)\n",
                "    def _filter(self, predicates):\n        return self._from_pyldf(self._ldf.filter(predicates))\n",
                "    def explain(self):\n        ldf = self._ldf.with_optimizations(1)\n        return ldf.describe_plan()\n",
                "    def collect(self, *, engine='auto', background=False):\n        engine_ = _select_engine(engine)\n        return engine_.collect(self, background=background)\n",
            ),
        );
        fixture.file(
            "lazyframe/engine.py",
            concat!(
                "class Engine:\n    def collect(self, lf):\n        raise NotImplementedError\n",
                "class _LocalEngine(Engine):\n",
                "    @overload\n    def collect(self, lf): ...\n",
                "    def collect(self, lf, background=False):\n        ldf = lf._ldf.with_optimizations(0)\n        if background:\n            return ldf.collect_concurrently()\n        return wrap_df(ldf.collect())\n",
                "    def execute(self, lf):\n        return self.collect(lf)\n",
                "class Unrelated:\n    def collect(self, lf):\n        return lf._ldf.unrelated()\n",
            ),
        );
        fixture.file(
            "lazyframe/engine_config.py",
            concat!(
                "from polars.lazyframe.engine import Engine, _LocalEngine\n",
                "def _select_engine(engine) -> Engine:\n    return _engine_from_name(engine)\n",
            ),
        );
        fixture.file(
            "functions/__init__.py",
            concat!(
                "from polars.functions.col import col\n",
                "from polars.functions.lazy import coalesce, count, dtype_of, arrow_reader, scan_thing\n",
                "from polars.functions.lazy import _private\n",
            ),
        );
        fixture.file(
            "functions/col.py",
            concat!(
                "class Col:\n",
                "    def __call__(self, name, *more_names):\n        return self._create(name)\n",
                "    def _create(self, name):\n        return wrap_expr(plr.col(name))\n",
                "col: Col = Col()\n",
            ),
        );
        fixture.file(
            "functions/lazy.py",
            concat!(
                "@overload\ndef coalesce(exprs): ...\n",
                "def coalesce(exprs, *more_exprs, eager=False):\n    return wrap_expr(plr.coalesce(exprs))\n",
                "def count(*columns):\n    return F.col(*columns).count()\n",
                "def dtype_of(expr):\n    from polars._plr import PyDataTypeExpr\n    return PyDataTypeExpr.of_expr(expr._pyexpr)\n",
                "def arrow_reader(source):\n    return wrap_ldf(plr.PyArrowCStreamReader(source).read())\n",
                "def scan_thing():\n    from polars.lazyframe.resolver import Resolver\n    return Resolver().lazy()\n",
                "def _private():\n    pass\n",
            ),
        );
        fixture.file(
            "io/__init__.py",
            "from polars.io.csv import read_csv, scan_csv\n",
        );
        fixture.file(
            "io/csv/__init__.py",
            "from polars.io.csv.functions import read_csv, scan_csv\n",
        );
        fixture.file(
            "io/csv/functions.py",
            concat!(
                "def read_csv(source):\n    pass\n",
                "from polars._plr import PyLazyFrame\n",
                "def scan_csv(source, *, has_header=True):\n    return wrap_ldf(PyLazyFrame.new_from_csv(source))\n",
            ),
        );
        fixture
    }

    #[test]
    fn the_python_reader_lists_methods_and_functions_with_their_binding_calls() {
        let fixture = python_fixture();

        let items = python::read_python(fixture.path()).unwrap();
        let find = |owner: &str, name: &str| {
            items
                .iter()
                .find(|item| item.owner == owner && item.name == name)
                .unwrap_or_else(|| panic!("{owner}.{name} is listed"))
        };
        let calls = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(kind, name)| ((*kind).to_owned(), (*name).to_owned()))
                .collect::<Vec<_>>()
        };

        assert_eq!(find("Expr", "abs").binding, calls(&[("PyExpr", "abs")]));
        assert_eq!(find("Expr", "head").parameters, ["n=10"]);
        assert!(find("Expr", "head").binding.is_empty());
        assert_eq!(find("Expr", "head").uses, ["slice"]);
        assert_eq!(
            find("Expr", "slice").parameters,
            ["offset", "length=None", "/"]
        );
        assert_eq!(
            find("Expr", "arg_true").binding,
            calls(&[("module", "arg_where")]),
            "a binding function imported under another name is a binding call"
        );
        assert_eq!(
            find("Expr", "__rand__").binding,
            calls(&[("PyExpr", "and_")]),
            "a local made by a function annotated to return a binding object holds one"
        );
        assert_eq!(
            find("Expr", "map_elements").binding,
            calls(&[("module", "collect_all")])
        );
        assert_eq!(
            find("Expr", "map_elements").uses,
            ["map_batches"],
            "a public method of the item's own class is listed as used, not followed"
        );
        assert_eq!(
            find("LazyFrame", "execute").binding,
            calls(&[
                ("PyLazyFrame", "collect"),
                ("PyLazyFrame", "with_optimizations")
            ]),
            "in a class reached by delegation, its own public methods are followed, \
             and a branch on a parameter the call leaves off is not"
        );
        assert_eq!(
            find("polars", "scan_thing").binding,
            calls(&[("PyLazyFrame", "from_lazyframe_resolver")]),
            "a method of a class made there, and a class method through pl, are followed"
        );
        assert_eq!(find("Expr", "__add__").kind, "operator");
        assert_eq!(
            find("Expr", "__add__").binding,
            calls(&[("PyExpr", "__add__")])
        );
        assert_eq!(
            find("Expr", "__rsub__").binding,
            calls(&[("PyExpr", "__sub__")]),
            "the binding's own operator is called whichever side the binding object is on"
        );
        assert_eq!(
            find("Expr", "__neg__").binding,
            calls(&[("PyExpr", "__neg__")])
        );
        assert_eq!(find("Expr", "width").kind, "property");
        assert_eq!(find("Expr", "width").binding, calls(&[("PyExpr", "width")]));
        assert!(find("Expr", "absolute").deprecated);
        assert_eq!(find("Expr", "absolute").parameters, ["*", "strict=True"]);
        assert!(
            !find("Expr", "kept").deprecated,
            "a renamed parameter does not deprecate the method"
        );
        assert!(
            items
                .iter()
                .all(|item| !["_hidden", "str", "__repr__"].contains(&item.name.as_str())),
            "private methods, namespace accessors and other dunders are not listed"
        );
        assert_eq!(
            find("LazyFrame", "filter").binding,
            calls(&[("PyLazyFrame", "filter")]),
            "a private method of the class is followed"
        );
        assert_eq!(
            find("LazyFrame", "explain").binding,
            calls(&[
                ("PyLazyFrame", "describe_plan"),
                ("PyLazyFrame", "with_optimizations")
            ]),
            "a local holding the binding object is followed"
        );
        assert_eq!(
            find("LazyFrame", "collect").binding,
            calls(&[
                ("PyLazyFrame", "collect"),
                ("PyLazyFrame", "collect_concurrently"),
                ("PyLazyFrame", "with_optimizations")
            ]),
            "the method of the class a private helper of another module is annotated to return, \
             and of its subclasses, is followed, and not that of another class there"
        );
        assert_eq!(find("polars", "col").binding, calls(&[("module", "col")]));
        assert_eq!(find("polars", "col").parameters, ["name", "*more_names"]);
        assert_eq!(
            find("polars", "coalesce").parameters,
            ["exprs", "*more_exprs", "eager=False"],
            "an overload stub is passed over"
        );
        assert_eq!(find("polars", "count").uses, ["col", "count"]);
        assert_eq!(
            find("polars", "dtype_of").binding,
            calls(&[("PyDataTypeExpr", "of_expr")]),
            "a binding class imported from the binding module is followed"
        );
        assert_eq!(
            find("polars", "arrow_reader").binding,
            calls(&[("PyArrowCStreamReader", "__new__")]),
            "a binding class called through the module is its constructor"
        );
        assert_eq!(
            find("polars", "scan_csv").binding,
            calls(&[("PyLazyFrame", "new_from_csv")]),
            "a re-exported function is found where it is defined"
        );
        assert!(
            items
                .iter()
                .all(|item| item.name != "read_csv" && item.name != "_private")
        );
    }

    #[test]
    fn the_python_reader_leaves_out_only_branches_an_unset_parameter_cannot_take() {
        let fixture = python_fixture();
        fixture.file(
            "functions/__init__.py",
            "from polars.functions.flags import (unset, positional, keyword, spread, starred, both, \
             both_reversed, false_default, rebound, method_passed, receiver_helper, pruned_receiver, \
             held, calls_public)\n",
        );
        fixture.file(
            "lazyframe/group_by.py",
            "class LazyGroupBy:\n    def agg(self, *aggs):\n        return F.agg(aggs)\n",
        );
        fixture.file(
            "functions/flags.py",
            concat!(
                "def _helper(x, flag=False, other=None, *, kw=None):\n",
                "    if flag:\n        plr.flag_on()\n",
                "    if not flag:\n        plr.flag_off()\n",
                "    if other is None:\n        plr.other_unset()\n",
                "    if other is not None:\n        plr.other_set()\n",
                "    if kw:\n        plr.kw_on()\n",
                "    return plr.flag_on_expr() if flag else plr.flag_off_expr()\n",
                "def _false_default(flag=False):\n",
                "    if flag is not None:\n        plr.false_is_not_none()\n",
                "    if flag is None:\n        plr.false_is_none()\n",
                "def _rebound(flag=None):\n",
                "    if flag is None:\n        flag = True\n",
                "    if flag:\n        plr.rebound_on()\n",
                "class _Runner:\n",
                "    def run(self, flag=False):\n        if flag:\n            plr.run_flag_on()\n",
                "def _make(flag=False) -> _Runner:\n",
                "    if flag:\n        plr.make_flag_on()\n",
                "    return _Runner()\n",
                "def _held(x, flag=False):\n",
                "    value = x\n",
                "    if flag:\n        value = x._pyexpr\n",
                "    return value.held_method()\n",
                "def _pruned_receiver(flag=False):\n",
                "    runner = None\n",
                "    if flag:\n        runner = _Runner()\n",
                "    return runner.run(True)\n",
                "def unset(x):\n    return _helper(x)\n",
                "def positional(x):\n    return _helper(x, True, 1)\n",
                "def keyword(x):\n    return _helper(x, kw=True)\n",
                "def spread(x, **options):\n    return _helper(x, **options)\n",
                "def starred(x, *rest):\n    return _helper(x, *rest)\n",
                "def both(x):\n    _helper(x)\n    return _helper(x, True)\n",
                "def both_reversed(x):\n    _helper(x, True)\n    return _helper(x)\n",
                "def false_default():\n    return _false_default()\n",
                "def rebound():\n    return _rebound()\n",
                "def method_passed():\n    return _Runner().run(True)\n",
                "def receiver_helper():\n    return _make().run(True)\n",
                "def pruned_receiver():\n    return _pruned_receiver()\n",
                "def held(x):\n    return _held(x)\n",
                "def calls_public(x):\n    return unset(x)\n",
            ),
        );

        let items = python::read_python(fixture.path()).unwrap();
        let calls = |name: &str| -> Vec<&str> {
            let item = items
                .iter()
                .find(|item| item.owner == "polars" && item.name == name)
                .unwrap_or_else(|| panic!("polars.{name} is listed"));
            item.binding.iter().map(|(_, call)| call.as_str()).collect()
        };
        let uses = |owner: &str, name: &str| {
            items
                .iter()
                .find(|item| item.owner == owner && item.name == name)
                .unwrap_or_else(|| panic!("{owner}.{name} is listed"))
                .uses
                .clone()
        };
        let all = [
            "flag_off",
            "flag_off_expr",
            "flag_on",
            "flag_on_expr",
            "kw_on",
            "other_set",
            "other_unset",
        ];

        assert_eq!(
            calls("unset"),
            ["flag_off", "flag_off_expr", "other_unset"],
            "`if flag`, `not flag`, `is None`, `is not None` and a conditional expression \
             each keep only the branch an unset parameter takes, keyword-only parameters included"
        );
        assert_eq!(
            calls("positional"),
            [
                "flag_off",
                "flag_off_expr",
                "flag_on",
                "flag_on_expr",
                "other_set",
                "other_unset"
            ],
            "a parameter passed by position keeps both branches"
        );
        assert_eq!(
            calls("keyword"),
            ["flag_off", "flag_off_expr", "kw_on", "other_unset"]
        );
        assert_eq!(
            calls("spread"),
            all,
            "a call spreading keywords may pass any parameter"
        );
        assert_eq!(
            calls("starred"),
            all,
            "a call spreading positions may pass any parameter"
        );
        for name in ["both", "both_reversed"] {
            assert_eq!(
                calls(name),
                [
                    "flag_off",
                    "flag_off_expr",
                    "flag_on",
                    "flag_on_expr",
                    "other_unset"
                ],
                "a helper called with and without a parameter keeps both branches"
            );
        }
        assert_eq!(
            calls("false_default"),
            ["false_is_not_none"],
            "a parameter that defaults to False is not None"
        );
        assert_eq!(
            calls("rebound"),
            ["rebound_on"],
            "a parameter the function assigns is not known to stay off"
        );
        assert_eq!(
            calls("method_passed"),
            ["run_flag_on"],
            "`self` takes no argument of the call"
        );
        assert_eq!(
            calls("receiver_helper"),
            ["run_flag_on"],
            "a helper a method is called on keeps the parameters of its own call"
        );
        assert!(
            calls("pruned_receiver").is_empty(),
            "an instance made only in a branch that cannot run is not followed"
        );
        assert!(
            calls("held").is_empty(),
            "a binding object held only in a branch that cannot run is not followed"
        );
        assert_eq!(
            uses("polars", "calls_public"),
            ["unset"],
            "a public function of the same module is listed as used"
        );
        assert_eq!(
            uses("LazyGroupBy", "agg"),
            ["agg"],
            "a method built from a function of the same name lists it"
        );
    }

    struct TempFixture {
        root: std::path::PathBuf,
    }

    impl TempFixture {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "{name}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&root).unwrap();
            Self { root }
        }

        fn path(&self) -> &std::path::Path {
            &self.root
        }

        fn file(&self, relative: &str, contents: &str) {
            let path = self.root.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }

        /// Writes a crate with a library at `relative`.
        fn library(&self, relative: &str, name: &str) {
            self.file(
                &format!("{relative}/Cargo.toml"),
                &format!("[package]\nname = \"{name}\"\n"),
            );
            self.file(&format!("{relative}/src/lib.rs"), "\n");
        }
    }

    impl Drop for TempFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}
