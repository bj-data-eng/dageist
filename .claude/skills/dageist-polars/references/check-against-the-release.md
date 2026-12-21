# Check The Build Against The Polars Release

The engine builds Polars from `vendor/polars`. It uses the same features, crate
patches, dependency versions and toolchain as the Python Polars release in that
folder. That release is `polars-runtime-32`. A plain `pip install polars`
installs this runtime. The dependency API audit and the release check both
select the `embedded-polars` feature of the host by name. The release check
compares the host, built with this feature, with the Polars release:

```sh
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --check-release
```

Use these commands to check the normal and build dependencies of the two host
configurations:

```sh
cargo tree --offline --locked -p dageist-tauri --no-default-features --edges normal,build
cargo tree --offline --locked -p dageist-tauri --features embedded-polars --edges normal,build
```

The first graph excludes Polars and its adapter. The second includes the
adapter that the release check uses.

When the builds match, the release check prints `dageist-tauri builds the
crates of vendor/polars as polars-runtime-32 does`. Then it exits successfully.
Otherwise, it prints each difference. Then it fails. It finds these differences:

- A toolchain in [rust-toolchain.toml](../../../../rust-toolchain.toml) that is
  different from that of the release, or from the one with which the generator
  runs Cargo.
- A Polars crate built with features that are different from those that the
  release turns on: an additional feature or a missing one.
- A Polars crate that only one of the two builds compiles.
- A package that a Polars crate uses at a version or from a source different
  from that of the release. This occurs, for example, when a crate patch in the
  root [Cargo.toml](../../../../Cargo.toml) is different from Polars' own.
- A package that Polars' crates use, compiled with features that are different
  from those that the release turns on: an additional feature or a missing one.
  All parts of a program share one copy of each package. For this reason, a
  feature that another part turns on also reaches Polars. Only the Polars
  crates that both builds compile count as users. This rule excludes the crates
  of the Python binding. If Cargo compiles a package for the program and for
  build-time code, the check compares the features of its two copies together.

The generator lists each expected difference in its source, in
`api/generator/src/lib.rs`, with the reason for it. The list includes:

- The Python binding's own features and crates, which connect Polars to
  Python.
- `objc2-exception-helper`. A feature that Tauri turns on in `objc2` adds it.
- Features that Tauri turns on in packages that Polars also uses, such as
  `serde` in `url`.
- Features that `numpy` turns on in the release. The Python binding uses
  `numpy`. These features are `std` in `ndarray` and in the numeric crates that
  `ndarray` builds on, and the default features of `ndarray`, `num-complex` and
  `num-integer`.
- Crates and features that only the I/O plugin support uses, such as
  `polars-io-ext-ffi`. The engine leaves them out.
- Features that other dependencies of dageist turn on in packages that Polars
  also uses. These dependencies are gix, the Tokio process support of the
  engine client and, on Windows, the `windows` crates that Tauri and its
  webview use. The core uses gix to keep its workspace repository.

The release check also reports each expected difference in the list that no
longer applies. This keeps the list current.

The check reads both builds for the platform that it runs on. For this reason,
it does not cover a difference that is specific to the build of another
platform.
