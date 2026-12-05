use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args = std::env::args().skip(1);
    match hypajs::run(args, &mut io::stdout().lock(), &mut io::stderr().lock()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
