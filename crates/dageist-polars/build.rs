//! Embed the source and compiler inputs of the native Polars worker.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "src/engine_worker/build_fingerprint.rs"]
mod build_fingerprint;
#[path = "src/engine_worker/build_sources.rs"]
mod build_sources;

use build_fingerprint::Fingerprint;

const RELEASE_INPUTS: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "crates/dageist-catalog/Cargo.toml",
    "crates/dageist-engine-contract/Cargo.toml",
    "crates/dageist-polars/Cargo.toml",
    "crates/dageist-polars/build.rs",
];

const PROFILE_OVERRIDES: &[&str] = &["DEBUG_ASSERTIONS", "OVERFLOW_CHECKS", "PANIC"];

const CARGO_INPUTS: &[&str] = &[
    "TARGET",
    "PROFILE",
    "OPT_LEVEL",
    "DEBUG",
    "CARGO_CFG_TARGET_FEATURE",
    "CARGO_CFG_FEATURE",
    "CARGO_ENCODED_RUSTFLAGS",
];

fn main() {
    if let Err(error) = embed() {
        panic!("cannot identify the Polars worker build: {error}");
    }
}

fn embed() -> Result<(), Box<dyn std::error::Error>> {
    let package = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("package directory"));
    let root = package.join("../..").canonicalize()?;
    let pin = verified_pin(&root)?;
    let mut records = BTreeMap::new();
    for name in RELEASE_INPUTS {
        track_file(&root, &root.join(name), &mut records)?;
    }
    for name in [".cargo/config", ".cargo/config.toml"] {
        let path = root.join(name);
        if path.is_file() {
            track_file(&root, &path, &mut records)?;
        }
    }
    let adapter_source = package.join("src").canonicalize()?;
    println!("cargo::rerun-if-changed={}", adapter_source.display());
    read_source_tree(&root, &adapter_source, &mut records)?;

    for key in CARGO_INPUTS {
        track_env(key, &mut records);
    }
    // Cargo may resolve a custom profile's PROFILE value to its parent.
    // Record these semantic overrides for the three supported native profiles.
    for profile in ["DEV", "RELEASE", "MEASURE"] {
        for setting in PROFILE_OVERRIDES {
            track_env(&format!("CARGO_PROFILE_{profile}_{setting}"), &mut records);
        }
    }
    let rustc = env::var_os("RUSTC").ok_or("Cargo did not provide RUSTC")?;
    let version = successful(Command::new(rustc).arg("-vV").output()?, "compiler version")?;
    records.insert("compiler/version".to_owned(), version);

    let bytes = compiled_fingerprint(pin.as_bytes(), &records);
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("build output directory"));
    fs::write(out_dir.join("polars-build-fingerprint"), bytes)?;
    Ok(())
}

fn track_env(key: &str, records: &mut BTreeMap<String, Vec<u8>>) {
    println!("cargo::rerun-if-env-changed={key}");
    if let Some(value) = env::var_os(key) {
        records.insert(format!("cargo/{key}"), value.as_encoded_bytes().to_vec());
    }
}

fn compiled_fingerprint(pin: &[u8], records: &BTreeMap<String, Vec<u8>>) -> [u8; 32] {
    let mut identity = Fingerprint::new(b"dageist.polars.compiled.v1");
    identity.field(b"polars-gitlink", pin);
    for (name, contents) in records {
        identity.field(name.as_bytes(), contents);
    }
    identity.finish()
}

fn track_file(
    root: &Path,
    path: &Path,
    records: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed={}", path.display());
    let name = path.strip_prefix(root)?;
    let name = name.to_str().ok_or("non-Unicode worker build input path")?;
    records.insert(
        format!("source/{}", name.replace(std::path::MAIN_SEPARATOR, "/")),
        fs::read(path)?,
    );
    Ok(())
}

/// Records the source of the adapter that a build of it other than a test build compiles.
fn read_source_tree(
    root: &Path,
    directory: &Path,
    records: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut sources = Vec::new();
    source_files(directory, &mut sources)?;
    let mut test_only: Vec<PathBuf> = Vec::new();
    for source in &sources {
        let contents = fs::read_to_string(source)?;
        for name in build_sources::test_only_modules(&contents) {
            test_only.extend(build_sources::test_only_paths(source, &name));
        }
    }
    for source in sources {
        if test_only.iter().any(|path| source.starts_with(path)) {
            continue;
        }
        let contents = fs::read_to_string(&source)?;
        let name = source.strip_prefix(root)?;
        let name = name.to_str().ok_or("non-Unicode worker build input path")?;
        println!("cargo::rerun-if-changed={}", source.display());
        records.insert(
            format!("source/{}", name.replace(std::path::MAIN_SEPARATOR, "/")),
            build_sources::without_trailing_tests(&contents)
                .as_bytes()
                .to_vec(),
        );
    }
    Ok(())
}

fn source_files(
    directory: &Path,
    found: &mut Vec<PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            source_files(&path, found)?;
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
    Ok(())
}

fn verified_pin(root: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let checkout = root.join("vendor/polars");
    if !checkout.join(".git").exists() {
        return Err("initialize the vendor/polars submodule before building".into());
    }
    println!(
        "cargo::rerun-if-changed={}",
        checkout.join(".git").display()
    );
    // A warm Cargo target can rebuild Polars from changed files without any
    // Git metadata changing. Recheck the pin when the native source tree or
    // its workspace configuration changes, while avoiding Python and docs.
    for name in [
        "crates",
        ".cargo",
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
    ] {
        println!("cargo::rerun-if-changed={}", checkout.join(name).display());
    }
    let entry = git(root, &["ls-files", "--stage", "--", "vendor/polars"])?;
    let fields: Vec<_> = entry.split_whitespace().collect();
    let ["160000", pin, "0", "vendor/polars"] = fields.as_slice() else {
        return Err("vendor/polars must have an unambiguous gitlink in the workspace index".into());
    };
    let actual = git(&checkout, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    if *pin != actual {
        return Err(format!("vendor/polars is at {actual}, but its gitlink records {pin}").into());
    }
    let diff = git_command(&checkout)
        .args(["diff-index", "--quiet", "HEAD", "--"])
        .output()?;
    if diff.status.code() == Some(1) {
        return Err("vendor/polars contains tracked changes".into());
    }
    successful(diff, "check Polars checkout")?;

    for (repo, names) in [
        (root, &["index"][..]),
        (checkout.as_path(), &["HEAD", "index", "packed-refs"][..]),
    ] {
        for name in names {
            track_git_path(repo, name)?;
        }
    }
    let symbolic_head = git_command(&checkout)
        .args(["symbolic-ref", "-q", "HEAD"])
        .output()?;
    if symbolic_head.status.code() != Some(1) {
        let reference = String::from_utf8(successful(symbolic_head, "Polars HEAD reference")?)?;
        track_git_path(&checkout, reference.trim())?;
    }
    Ok(actual)
}

fn track_git_path(repo: &Path, name: &str) -> Result<(), Box<dyn std::error::Error>> {
    let path = git(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-path", name],
    )?;
    if Path::new(&path).exists() {
        println!("cargo::rerun-if-changed={path}");
    }
    Ok(())
}

fn git(repo: &Path, arguments: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let output = git_command(repo).args(arguments).output()?;
    let stdout = String::from_utf8(successful(output, "read Git build identity")?)?;
    Ok(stdout.trim_end_matches(['\r', '\n']).to_owned())
}

fn git_command(repo: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(repo)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE");
    command
}

fn successful(output: Output, operation: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{operation}: {}: {}", output.status, detail.trim()).into());
    }
    Ok(output.stdout)
}
