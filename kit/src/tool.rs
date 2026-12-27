//! What a tool is: a name, some questions and a function.

use std::collections::HashMap;
use std::path::PathBuf;

pub struct Tool {
    pub category: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// Goes up with every change, or nobody gets the new one: `env!("CARGO_PKG_VERSION")`.
    pub version: &'static str,
    /// Asked one by one in the menu, and taken in the same order on the command line.
    pub questions: &'static [Question],
    pub run: fn(&Answers) -> Result<(), String>,
}

pub struct Question {
    pub name: &'static str,
    pub ask: &'static str,
    pub required: bool,
}

impl Question {
    pub const fn required(name: &'static str, ask: &'static str) -> Self {
        Self {
            name,
            ask,
            required: true,
        }
    }

    /// May be left empty. Optional questions come after the required ones.
    pub const fn optional(name: &'static str, ask: &'static str) -> Self {
        Self {
            name,
            ask,
            required: false,
        }
    }
}

#[derive(Default)]
pub struct Answers(HashMap<String, String>);

impl Answers {
    pub fn set(&mut self, name: &str, value: &str) {
        self.0.insert(name.to_string(), value.trim().to_string());
    }

    /// The answer, or `None` when the question was left empty.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .get(name)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    }

    /// The answer as a file path. The shell does not expand `~/` for text typed in the menu.
    pub fn path(&self, name: &str) -> Option<PathBuf> {
        let text = self.get(name)?;
        let in_home = text
            .strip_prefix('~')
            .and_then(|rest| rest.strip_prefix(std::path::is_separator));
        match (in_home, std::env::home_dir()) {
            (Some(rest), Some(home)) => Some(home.join(rest)),
            _ => Some(PathBuf::from(text)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_answers_and_skips_empty_ones() {
        let mut answers = Answers::default();
        answers.set("file", " a b.txt ");
        answers.set("list", "  ");
        assert_eq!(answers.get("file"), Some("a b.txt"));
        assert_eq!(answers.get("list"), None);
        assert_eq!(answers.get("other"), None);
    }

    #[test]
    fn expands_the_home_folder() {
        let mut answers = Answers::default();
        answers.set("file", "~/a.txt");
        let expected = std::env::home_dir().unwrap().join("a.txt");
        assert_eq!(answers.path("file"), Some(expected));
    }
}
