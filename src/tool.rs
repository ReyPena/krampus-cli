//! What a tool is: a name, some questions and a function.

use std::collections::HashMap;

pub struct Tool {
    pub category: &'static str,
    pub name: &'static str,
    pub about: &'static str,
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
pub struct Answers(HashMap<&'static str, String>);

impl Answers {
    pub fn set(&mut self, name: &'static str, value: &str) {
        self.0.insert(name, value.trim().to_string());
    }

    /// The answer, or `None` when the question was left empty.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .get(name)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    }
}
