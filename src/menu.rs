//! The list of tools and the questions they ask.

use std::fmt;

use inquire::{InquireError, Select, Text, required};

use crate::goat;
use crate::tool::{Answers, Question, Tool};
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
        if let Some(answers) = ask(tool, prompt)? {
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
fn ask(
    tool: &Tool,
    mut prompt: impl FnMut(&Question) -> Result<Option<String>, InquireError>,
) -> Result<Option<Answers>, InquireError> {
    let mut answers = Answers::default();
    let mut at = 0;
    while let Some(question) = tool.questions.get(at) {
        match prompt(question)? {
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

fn prompt(question: &Question) -> Result<Option<String>, InquireError> {
    let mut prompt = Text::new(question.ask).with_help_message("enter continue, esc back");
    if question.required {
        prompt = prompt.with_validator(required!("Type an answer, or press esc to go back."));
    }
    prompt.prompt_skippable()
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

    const TOOL: Tool = Tool {
        category: "test",
        name: "test",
        about: "Two questions",
        questions: &[
            Question::required("first", "First?"),
            Question::optional("second", "Second?"),
        ],
        run: |_| Ok(()),
    };

    /// Answers the questions with `typed`, where `None` is esc. Also gives the order asked.
    fn answer(typed: &[Option<&str>]) -> (Option<Answers>, Vec<&'static str>) {
        let mut asked = Vec::new();
        let mut typed = typed.iter();
        let answers = ask(&TOOL, |question| {
            asked.push(question.name);
            Ok(typed.next().unwrap().map(String::from))
        });
        (answers.unwrap(), asked)
    }

    #[test]
    fn asks_every_question_in_order() {
        let (answers, asked) = answer(&[Some("a"), Some("")]);
        let answers = answers.unwrap();
        assert_eq!(asked, ["first", "second"]);
        assert_eq!(answers.get("first"), Some("a"));
        assert_eq!(answers.get("second"), None);
    }

    #[test]
    fn esc_goes_back_one_question() {
        let (answers, asked) = answer(&[Some("a"), None, Some("b"), Some("c")]);
        let answers = answers.unwrap();
        assert_eq!(asked, ["first", "second", "first", "second"]);
        assert_eq!(answers.get("first"), Some("b"));
        assert_eq!(answers.get("second"), Some("c"));
    }

    #[test]
    fn esc_on_the_first_question_goes_to_the_list() {
        assert!(answer(&[None]).0.is_none());
    }

    #[test]
    fn ctrl_c_stops_the_questions() {
        let stopped = ask(&TOOL, |_| Err(InquireError::OperationInterrupted));
        assert!(matches!(stopped, Err(InquireError::OperationInterrupted)));
    }

    #[test]
    fn a_row_shows_the_category_name_and_description() {
        let row = Row(&TOOL).to_string();
        assert_eq!(row, "test         test     Two questions");
    }
}
