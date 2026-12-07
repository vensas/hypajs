use std::env;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;

use hypajs_test262::{Invocation, Setup, USAGE, execute, parse_args};

/// The hidden command the runner starts itself with to build one program, so a crash or a stack overflow in the
/// compiler fails that test instead of the run.
const BUILD_COMMAND: &str = "__build";

// The same stack as the hypajs command: parsing recurses once per nesting level of the source.
const COMPILER_STACK_BYTES: usize = 256 * 1024 * 1024;

const EXIT_ERROR: u8 = 2;

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1).peekable();
    if args.peek().is_some_and(|first| first == BUILD_COMMAND) {
        return build(args.skip(1).collect());
    }
    match parse_args(args) {
        Ok(Invocation::Help) => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Invocation::Run(options)) => {
            let compiler = match env::current_exe() {
                Ok(exe) => vec![exe.into_os_string(), BUILD_COMMAND.into()],
                Err(error) => {
                    return fail(&format!("cannot find the runner's own executable: {error}"));
                }
            };
            let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
            match execute(
                &Setup::new(root),
                &options,
                compiler,
                &mut io::stdout().lock(),
            ) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => ExitCode::FAILURE,
                Err(error) => fail(&error),
            }
        }
        Err(error) => fail(&format!("{error}\n\n{USAGE}")),
    }
}

fn fail(message: &str) -> ExitCode {
    eprintln!("error: {message}");
    ExitCode::from(EXIT_ERROR)
}

fn build(args: Vec<OsString>) -> ExitCode {
    let [source, output] = args.as_slice() else {
        return fail("usage: __build <SOURCE> <OUTPUT>");
    };
    let arguments: Vec<OsString> =
        vec!["build".into(), source.clone(), "-o".into(), output.clone()];
    let compiler = thread::Builder::new()
        .stack_size(COMPILER_STACK_BYTES)
        .spawn(move || {
            hypajs::run(
                arguments,
                &mut io::stdout().lock(),
                &mut io::stderr().lock(),
            )
            .unwrap_or_else(|error| {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            })
        });
    match compiler.map(|compiler| compiler.join()) {
        Ok(Ok(code)) => code,
        Ok(Err(_)) => fail("the compiler panicked"),
        Err(error) => fail(&format!("cannot start the compiler thread: {error}")),
    }
}
