mod entries;
mod fetch;
mod goat;
mod manage;
mod menu;
mod modules;
mod store;
mod tools;
mod updates;

use std::process::ExitCode;

use clap::{Arg, Command};

use entries::Entry;
use krampus_kit::tool::Answers;

fn main() -> ExitCode {
    krampus_kit::program::stop_when_nobody_reads_on();
    let (entries, problem) = entries::all();
    let matches = command(&entries).try_get_matches().unwrap_or_else(|error| {
        // It may be why a module is not known.
        if let Some(problem) = &problem {
            eprintln!("{problem}\n");
        }
        error.exit()
    });
    let result = match matches.subcommand() {
        None => menu::run(),
        Some((modules::COMMAND, given)) => modules::run(given),
        Some(("update", _)) => updates::update_krampus(),
        Some((name, given)) => {
            let entry = entries
                .iter()
                .find(|entry| entry.name == name)
                .expect("clap only accepts known tools");
            let mut answers = Answers::default();
            for question in entry.open_questions() {
                if let Some(value) = given.get_one::<String>(&question.name) {
                    answers.set(&question.name, value);
                }
            }
            entry.run(&answers)
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            if !problem.is_empty() {
                eprintln!("{problem}");
            }
            ExitCode::FAILURE
        }
    }
}

/// The command line, built from the tools and modules.
fn command(entries: &[Entry]) -> Command {
    Command::new("krampus")
        .version(env!("CARGO_PKG_VERSION"))
        .about("A small terminal toolbox for security testing. Run it alone to open the menu.")
        .after_help(goat::WARNING)
        .disable_help_subcommand(true)
        .subcommand_value_name("TOOL")
        .subcommand_help_heading("Tools")
        .subcommands(entries.iter().map(|entry| {
            Command::new(&entry.name)
                .about(&entry.about)
                .after_help(goat::WARNING)
                .args(entry.open_questions().map(|question| {
                    Arg::new(&question.name)
                        .help(&question.ask)
                        .required(question.required)
                }))
        }))
        .subcommand(modules::command())
        .subcommand(Command::new("update").about("Get the newest krampus"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built_in() -> Vec<Entry> {
        tools::ALL.iter().map(Entry::from).collect()
    }

    #[test]
    fn command_line_is_valid() {
        command(&built_in()).debug_assert();
    }

    #[test]
    fn takes_the_answers_in_order() {
        let matches =
            command(&built_in()).get_matches_from(["krampus", "hash", "abcd", "words.txt"]);
        let (name, given) = matches.subcommand().unwrap();
        assert_eq!(name, "hash");
        assert_eq!(given.get_one::<String>("hash").unwrap(), "abcd");
        assert_eq!(given.get_one::<String>("wordlist").unwrap(), "words.txt");
    }
}
