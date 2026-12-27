mod ask;
mod goat;
mod menu;
mod modules;
mod tool;
mod tools;

use std::process::ExitCode;

use clap::{Arg, Command};

use tool::Answers;

fn main() -> ExitCode {
    let matches = command().get_matches();
    let result = match matches.subcommand() {
        None => menu::run(),
        Some((modules::COMMAND, given)) => modules::run(given),
        Some((name, given)) => {
            let tool = tools::ALL
                .iter()
                .find(|tool| tool.name == name)
                .expect("clap only accepts known tools");
            let mut answers = Answers::default();
            for question in tool.questions {
                if let Some(value) = given.get_one::<String>(question.name) {
                    answers.set(question.name, value);
                }
            }
            (tool.run)(&answers)
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}

/// The command line, built from the list of tools.
fn command() -> Command {
    Command::new("krampus")
        .version(env!("CARGO_PKG_VERSION"))
        .about("A small terminal toolbox for security testing. Run it alone to open the menu.")
        .after_help(goat::WARNING)
        .disable_help_subcommand(true)
        .subcommand_value_name("TOOL")
        .subcommand_help_heading("Tools")
        .subcommands(tools::ALL.iter().map(|tool| {
            Command::new(tool.name)
                .about(tool.about)
                .after_help(goat::WARNING)
                .args(tool.questions.iter().map(|question| {
                    Arg::new(question.name)
                        .help(question.ask)
                        .required(question.required)
                }))
        }))
        .subcommand(modules::command())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_is_valid() {
        command().debug_assert();
    }

    #[test]
    fn takes_the_answers_in_order() {
        let matches = command().get_matches_from(["krampus", "hash", "abcd", "words.txt"]);
        let (name, given) = matches.subcommand().unwrap();
        assert_eq!(name, "hash");
        assert_eq!(given.get_one::<String>("hash").unwrap(), "abcd");
        assert_eq!(given.get_one::<String>("wordlist").unwrap(), "words.txt");
    }
}
