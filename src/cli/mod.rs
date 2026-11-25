mod options;
mod recipe;
mod run;

use std::ffi::OsString;
use std::process::ExitCode;

use options::{parse, Request};

pub fn main_entry(args: impl IntoIterator<Item = OsString>) -> ExitCode {
    let result = parse(args);
    match result {
        Ok(Request::Help) => {
            print!("{}", options::HELP);
            ExitCode::SUCCESS
        }
        Ok(Request::Version) => {
            println!("meshblot {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Request::Run(command)) => match run::execute(*command) {
            Ok(status) => ExitCode::from(status),
            Err(error) => {
                eprintln!("meshblot: {error}");
                ExitCode::from(2)
            }
        },
        Err(error) => {
            eprintln!("meshblot: {error}");
            eprintln!("See meshblot help for usage.");
            ExitCode::from(64)
        }
    }
}
