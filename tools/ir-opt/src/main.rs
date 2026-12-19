use drawing_ir_opt::cli::{self, Action};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match cli::parse(args) {
        Ok(Action::Help) => {
            print!("{}", cli::HELP);
            ExitCode::SUCCESS
        }
        Ok(Action::Version) => {
            println!("ir-opt {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Action::Run(options)) => match drawing_ir_opt::driver::run(&options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("ir-opt: error: {error}");
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("ir-opt: error: {error}");
            eprintln!("try 'ir-opt --help'");
            ExitCode::from(2)
        }
    }
}
