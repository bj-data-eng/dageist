#![forbid(unsafe_code)]

#[cfg(unix)]
fn main() {
    std::process::exit(dageist_fuzz::campaign::main_entry(
        std::env::args_os().skip(1),
    ));
}

#[cfg(not(unix))]
fn main() -> std::process::ExitCode {
    eprintln!(
        "{}",
        dageist_fuzz::execution::ExecutionError::UnsupportedHost
    );
    std::process::ExitCode::from(2)
}
