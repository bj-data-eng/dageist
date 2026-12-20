# Check The Build Against The Polars Release

The engine builds Polars from `vendor/polars` with the same features, crate
patches, dependency versions and toolchain as the Python Polars release there.
That release is `polars-runtime-32`, the runtime a plain `pip install polars`
installs. Both the dependency API audit and the release check explicitly
select the host's `embedded-polars` feature. The release check compares
that host build with the Polars release:

```sh
CARGO_NET_OFFLINE=true cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --check-release
```

Check the normal and build dependencies of both host configurations with:

```sh
cargo tree --offline --locked -p dageist-tauri --no-default-features --edges normal,build
cargo tree --offline --locked -p dageist-tauri --features embedded-polars --edges normal,build
```

The first graph excludes Polars and its adapter. The second includes the
adapter used for the release comparison.

The release check prints `dageist-tauri builds the crates of vendor/polars
as polars-runtime-32 does` and exits successfully when the builds match.
Otherwise it prints each difference and fails:

- a toolchain in [rust-toolchain.toml](../../../../rust-toolchain.toml) other than the
  release's, or than the one the generator runs Cargo with;
- a Polars crate built with features the release does not turn on, or
  without features it does;
- a Polars crate only one of the builds compiles;
- a package a Polars crate uses at another version or from another source
  than the release, as when a crate patch in the root
  [Cargo.toml](../../../../Cargo.toml) differs from Polars' own;
- a package Polars' crates use, compiled with features the release does not
  turn on, or without features it does. One program shares one copy of each
  package, so features another part of the program turns on reach Polars too.
  Only the Polars crates both builds compile count as users, not the Python
  binding's, and a package compiled both for the program and for build-time
  code is compared by the features of its copies together.

The generator lists every expected difference in its source, in
`api/generator/src/lib.rs`, with the reason for each. They include:

- the Python binding's own features and crates, which connect Polars to
  Python;
- `objc2-exception-helper`, which a feature Tauri turns on in `objc2` adds;
- features Tauri turns on in packages Polars also uses, such as `url`'s
  `serde`;
- `std` in `ndarray` and the numeric crates it builds on, and the default
  features of `ndarray`, `num-complex` and `num-integer`, which `numpy`, used by
  the Python binding, turns on in the release;
- crates and features only the I/O plugin support uses, which the engine
  leaves out, such as `polars-io-ext-ffi`;
- features that other dependencies of dageist turn on in packages Polars also
  uses: gix, which the core keeps its workspace repository with; the engine
  client's Tokio process support; and, on Windows, the `windows` crates that
  Tauri and its webview use.

A listed exception that no longer applies is reported too, so the list stays
current.

The check reads both builds for the platform it runs on, so a difference that
only another platform's build has is not covered.
