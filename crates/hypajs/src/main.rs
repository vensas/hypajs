use std::io;
use std::panic;
use std::process::ExitCode;
use std::thread;

// Parsing and tree walks recurse once per nesting level of the source. The default main-thread
// stack overflows at a few thousand levels; only the pages a thread touches are committed.
const COMPILER_STACK_BYTES: usize = 256 * 1024 * 1024;

fn main() -> ExitCode {
    let compiler = thread::Builder::new()
        .name("compiler".to_owned())
        .stack_size(COMPILER_STACK_BYTES)
        .spawn(run);
    match compiler {
        Ok(compiler) => compiler
            .join()
            .unwrap_or_else(|panic| panic::resume_unwind(panic)),
        Err(error) => {
            eprintln!("error: cannot start the compiler thread: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> ExitCode {
    let args = std::env::args_os().skip(1);
    match hypajs::run(args, &mut io::stdout().lock(), &mut io::stderr().lock()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
