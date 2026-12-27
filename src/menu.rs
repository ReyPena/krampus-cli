//! The list of tools and the questions they ask.

use std::fmt;
use std::io::{IsTerminal, stdin};

use inquire::{InquireError, Select, Text, required};
use semver::Version;

use crate::entries::{self, Entry};
use crate::modules::Question;
use crate::updates::{self, status};
use crate::{goat, manage};
use krampus_kit::tool::Answers;

enum Row<'a> {
    Tool {
        entry: &'a Entry,
        /// Space for the longest name.
        width: usize,
    },
    Manage {
        installed: usize,
        behind: usize,
    },
    /// Only there when there is a newer krampus.
    Update(Version),
}

impl fmt::Display for Row<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Tool { entry, width } => {
                let Entry {
                    category,
                    name,
                    about,
                    ..
                } = entry;
                write!(f, "{category:<12} {name:<width$} {about}")
            }
            Self::Manage { installed: 0, .. } => {
                write!(
                    f,
                    "Manage modules        Add more tools, nothing installed yet"
                )
            }
            Self::Manage { installed, behind } => {
                write!(
                    f,
                    "Manage modules        Add or remove tools, {installed} installed"
                )?;
                match behind {
                    0 => Ok(()),
                    behind => write!(f, ", {behind} behind"),
                }
            }
            Self::Update(version) => {
                write!(f, "Update krampus        Get version {version}")
            }
        }
    }
}

/// Runs until the user leaves the list with esc, or presses ctrl-c anywhere.
pub fn run() -> Result<(), String> {
    let rows = goat::show();
    if stdin().is_terminal() {
        updates::start();
    }
    match browse(rows) {
        Ok(()) | Err(InquireError::OperationInterrupted) => Ok(()),
        Err(InquireError::NotTTY) => {
            Err("The menu needs a terminal. See krampus --help to run a tool directly.".into())
        }
        Err(error) => Err(error.to_string()),
    }
}

fn browse(mut page: usize) -> Result<(), InquireError> {
    loop {
        let (entries, problem) = entries::all();
        if let Some(problem) = problem {
            println!("{problem}\n");
        }
        let mut rows = rows(&entries, updates::modules_behind());
        rows.extend(updates::newer_krampus().map(Row::Update));
        updates::refresh();
        status::open();
        let picked = Select::new("Pick a tool", rows)
            .with_page_size(page)
            .with_scorer(&|typed, _, row, _| matches(typed, row).then_some(0))
            .with_formatter(&|row| match row.value {
                Row::Tool { entry, .. } => entry.name.clone(),
                Row::Manage { .. } => "Manage modules".into(),
                Row::Update(_) => "Update krampus".into(),
            })
            .with_help_message("type to filter, up/down move, enter choose, esc quit")
            .prompt_skippable();
        status::close();
        // The goat has moved up by the next time, so there is more room.
        page = page.max(10);
        let entry = match picked? {
            None => return Ok(()),
            Some(Row::Manage { .. }) => {
                manage::run()?;
                continue;
            }
            Some(Row::Update(_)) => {
                println!();
                if let Err(problem) = updates::update_krampus() {
                    println!("{problem}");
                }
                continue;
            }
            Some(Row::Tool { entry, .. }) => entry,
        };
        if let Some(answers) = ask(entry, prompt)? {
            println!();
            if let Err(problem) = entry.run(&answers)
                && !problem.is_empty()
            {
                println!("{problem}");
            }
        }
    }
}

fn rows(entries: &[Entry], behind: usize) -> Vec<Row<'_>> {
    let longest = entries.iter().map(|entry| entry.name.len()).max();
    let width = longest.unwrap_or(0).max(8);
    let installed = entries.iter().filter(|entry| entry.is_module()).count();
    entries
        .iter()
        .map(|entry| Row::Tool { entry, width })
        .chain([Row::Manage { installed, behind }])
        .collect()
}

/// A list to choose from, where esc gives `None`.
pub fn pick<T: fmt::Display>(
    question: &str,
    options: Vec<T>,
    esc: &str,
) -> Result<Option<T>, InquireError> {
    let help = format!("type to filter, up/down move, enter choose, esc {esc}");
    Select::new(question, options)
        .with_scorer(&|typed, _, row, _| matches(typed, row).then_some(0))
        .with_help_message(&help)
        .prompt_skippable()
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
    entry: &Entry,
    mut prompt: impl FnMut(&Question) -> Result<Option<String>, InquireError>,
) -> Result<Option<Answers>, InquireError> {
    let mut answers = Answers::default();
    let questions: Vec<&Question> = entry.open_questions().collect();
    let mut at = 0;
    while let Some(question) = questions.get(at) {
        match prompt(question)? {
            Some(answer) => {
                answers.set(&question.name, &answer);
                at += 1;
            }
            None if at == 0 => return Ok(None),
            None => at -= 1,
        }
    }
    Ok(Some(answers))
}

fn prompt(question: &Question) -> Result<Option<String>, InquireError> {
    let mut prompt = Text::new(&question.ask).with_help_message("enter continue, esc back");
    if question.required {
        prompt = prompt.with_validator(required!("Type an answer, or press esc to go back."));
    }
    prompt.prompt_skippable()
}

#[cfg(test)]
mod tests {
    use super::*;
    use krampus_kit::tool::{Question, Tool};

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
        version: "0.1.0",
        questions: &[
            Question::required("first", "First?"),
            Question::optional("second", "Second?"),
        ],
        run: |_| Ok(()),
    };

    /// Answers the questions with `typed`, where `None` is esc. Also gives the order asked.
    fn answer(typed: &[Option<&str>]) -> (Option<Answers>, Vec<String>) {
        let mut asked = Vec::new();
        let mut typed = typed.iter();
        let answers = ask(&Entry::from(&TOOL), |question| {
            asked.push(question.name.clone());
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
        let stopped = ask(&Entry::from(&TOOL), |_| {
            Err(InquireError::OperationInterrupted)
        });
        assert!(matches!(stopped, Err(InquireError::OperationInterrupted)));
    }

    #[test]
    fn rows_line_up_and_end_with_manage() {
        let mut long = Entry::from(&TOOL);
        long.name = "a-long-name".into();
        let entries = [Entry::from(&TOOL), long];
        let rows: Vec<String> = rows(&entries, 0).iter().map(Row::to_string).collect();
        assert_eq!(
            rows,
            [
                "test         test        Two questions",
                "test         a-long-name Two questions",
                "Manage modules        Add more tools, nothing installed yet",
            ]
        );
    }
}
