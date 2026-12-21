# Check The Fuzz Framework

Because `dageist-fuzz` is a workspace member outside `default-members`, name it
in the commands. It does not need the view or the host:

```sh
cargo test --offline --locked -p dageist-fuzz
cargo test --offline --locked -p dageist-fuzz --all-features
cargo clippy --offline --locked -p dageist-fuzz --all-targets --all-features --no-deps -- -F unsafe-code -D warnings
```

Expect these results: the tests pass, and Clippy reports no warnings. By
default, the campaign tests that build isolated source checkouts and run
sanitizer-guided targets are ignored. The
[crate README](../../../../crates/dageist-fuzz/README.md) describes how to run
them. The crate's controlled author fixture under
`crates/dageist-fuzz/tests/fixtures/subject/` is a standalone workspace with its
own lock file.
