mod cli;
mod cli_eval;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.first().map(String::as_str) == Some("eval") {
        return match cli_eval::run_eval(&args[1..]) {
            Ok(code) => ExitCode::from(code as u8),
            Err(error) => {
                eprintln!("engraphia: {error}");
                ExitCode::from(2)
            }
        };
    }
    match cli::run(&args) {
        Ok(code) => ExitCode::from(code as u8),
        Err(error) => {
            eprintln!("engraphia: {error}");
            ExitCode::from(2)
        }
    }
}
