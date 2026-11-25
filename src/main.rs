#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    meshblot::cli::main_entry(std::env::args_os().skip(1))
}
