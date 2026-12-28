//! Packs the committed tables of allowed combinations into the copy that the library embeds,
//! and takes the digest of their text.
//!
//! The library and this script share the modules below, so the text is read the one way. A text
//! that does not read fails the build with its file and line, except under the variable that asks
//! for a refresh of the tables. The `tables` target of `dageist-polars-fuzz` writes the text again,
//! and it needs this library to build, so the library is then built with no tables.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::PathBuf;

#[expect(dead_code, reason = "the library uses the rest of the module")]
#[path = "src/allowed/context.rs"]
mod context;
#[expect(dead_code, reason = "the library uses the rest of the module")]
#[path = "src/allowed/dtype.rs"]
mod dtype;
#[path = "src/allowed/pack.rs"]
mod pack;
#[expect(dead_code, reason = "the library uses the rest of the module")]
#[path = "src/allowed/packed.rs"]
mod packed;
#[expect(dead_code, reason = "the library uses the rest of the module")]
#[path = "src/allowed/spelling.rs"]
mod spelling;
#[expect(dead_code, reason = "the library uses the rest of the module")]
#[path = "src/allowed/text_form.rs"]
mod text_form;

/// The variable that asks the `tables` target to write the tables again.
const REFRESH: &str = "DAGEIST_REFRESH_TABLES";

fn main() {
    let package = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("package directory"));
    let folder = package.join("../../api/catalogue");
    let sources = [
        "context.rs",
        "dtype.rs",
        "pack.rs",
        "packed.rs",
        "spelling.rs",
        "text_form.rs",
    ];
    println!("cargo::rerun-if-changed=build.rs");
    for source in sources {
        println!("cargo::rerun-if-changed=src/allowed/{source}");
    }
    // Cargo looks at every file of a folder that is named here, and at the folder's own time,
    // which a removed file changes.
    println!("cargo::rerun-if-changed={}", folder.display());

    let files = text_form::read_folder(&folder)
        .unwrap_or_else(|error| panic!("api/catalogue cannot be read: {error}"));
    let packed = pack::pack(&files).unwrap_or_else(|error| {
        assert!(
            env::var_os(REFRESH).is_some(),
            "{error}\nWhere the text no longer agrees with the catalogue, a refresh of the \
             tables writes it again: \
             .agents/skills/dageist-catalogue/references/refresh-the-tables.md"
        );
        // Only this build depends on the variable, so Cargo is told of it here alone: a build
        // without it then runs this script again, and fails while the text does not read.
        println!("cargo::rerun-if-env-changed={REFRESH}");
        println!("cargo::warning=the tables are left empty for a refresh: {error}");
        pack::pack(&BTreeMap::new()).expect("no file is a text that does not read")
    });
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("build output directory"));
    fs::write(out.join("tables.bin"), packed).expect("the packed tables are written");
    fs::write(out.join("tables.digest"), pack::digest(&files))
        .expect("the digest of the tables is written");
}
