use fxxkai::cli::{self, CliOutcome};
use fxxkai::i18n::Message;
use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    let fallback = cli::best_effort_translator_for_process();
    let mut arguments = Vec::new();
    for argument in env::args_os().skip(1) {
        let Some(argument) = argument.to_str() else {
            eprintln!("fxxkai: {}", fallback.message(Message::ArgumentsUtf8));
            return ExitCode::from(2);
        };
        arguments.push(argument.to_owned());
    }
    let translator = match cli::translator_for_arguments(&arguments) {
        Ok(translator) => translator,
        Err(error) => {
            eprintln!("fxxkai: {error}");
            return exit_code(error.exit_code());
        }
    };
    match cli::run_with_translator(arguments, translator) {
        Ok(CliOutcome::Complete) => ExitCode::SUCCESS,
        Ok(CliOutcome::Exit(code)) => exit_code(code),
        Ok(CliOutcome::Action(action)) => match action.write_stdout() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!(
                    "fxxkai: {}",
                    translator.message(Message::WriteAuthorizedAction(&error))
                );
                ExitCode::from(1)
            }
        },
        Err(error) => {
            eprintln!("fxxkai: {error}");
            exit_code(error.exit_code())
        }
    }
}

fn exit_code(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
