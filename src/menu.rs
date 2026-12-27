//! The list of tools and the questions they ask.

use std::fmt;

use inquire::{InquireError, Select, Text, required};

use crate::goat;
use crate::tool::{Answers, Tool};
use crate::tools;

struct Row(&'static Tool);

impl fmt::Display for Row {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Tool {
            category,
            name,
            about,
            ..
        } = self.0;
        write!(f, "{category:<12} {name:<8} {about}")
    }
}

/// Runs until the user leaves the list with esc, or presses ctrl-c anywhere.
pub fn run() -> Result<(), String> {
    goat::show();
    match browse() {
        Ok(()) | Err(InquireError::OperationInterrupted) => Ok(()),
        Err(InquireError::NotTTY) => {
            Err("The menu needs a terminal. See krampus --help to run a tool directly.".into())
        }
        Err(error) => Err(error.to_string()),
    }
}

fn browse() -> Result<(), InquireError> {
    loop {
        let rows = tools::ALL.iter().map(Row).collect();
        let picked = Select::new("Pick a tool", rows)
            .with_scorer(&|typed, _, row, _| matches(typed, row).then_some(0))
            .with_formatter(&|row| row.value.0.name.to_string())
            .with_help_message("type to filter, up/down move, enter choose, esc quit")
            .prompt_skippable()?;
        let Some(Row(tool)) = picked else {
            return Ok(());
        };
        if let Some(answers) = ask(tool)? {
            println!();
            if let Err(problem) = (tool.run)(&answers) {
                println!("{problem}");
            }
            println!();
        }
    }
}

/// Every typed word has to be somewhere in the row.
fn matches(typed: &str, row: &str) -> bool {
    let row = row.to_lowercase();
    typed
        .to_lowercase()
        .split_whitespace()
        .all(|word| row.contains(word))
}

/// Esc goes back one question, and from the first one to the list (`None`).
fn ask(tool: &Tool) -> Result<Option<Answers>, InquireError> {
    let mut answers = Answers::default();
    let mut at = 0;
    while let Some(question) = tool.questions.get(at) {
        let mut prompt = Text::new(question.ask).with_help_message("enter continue, esc back");
        if question.required {
            prompt = prompt.with_validator(required!("Type an answer, or press esc to go back."));
        }
        match prompt.prompt_skippable()? {
            Some(answer) => {
                answers.set(question.name, &answer);
                at += 1;
            }
            None if at == 0 => return Ok(None),
            None => at -= 1,
        }
    }
    Ok(Some(answers))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_by_category_name_or_description() {
        let row = "encryption   hash     Identify a hash";
        assert!(matches("", row));
        assert!(matches("enc", row));
        assert!(matches("HASH encr", row));
        assert!(!matches("network", row));
    }
}
