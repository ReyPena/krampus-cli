//! What the menu and the command line offer: the built-in tools and the installed modules.

use crate::modules::{self, Installed, Question};
use crate::tools;
use krampus_kit::tool::{Answers, Tool};

pub struct Entry {
    pub category: String,
    pub name: String,
    pub about: String,
    pub questions: Vec<Question>,
    action: Action,
}

enum Action {
    BuiltIn(fn(&Answers) -> Result<(), String>),
    Module(Box<Installed>),
}

/// Everything there is to run. When the modules cannot be read, says why and gives the rest.
///
/// This only reads one small file, so many modules do not slow down the start.
pub fn all() -> (Vec<Entry>, Option<String>) {
    match modules::installed() {
        Ok(modules) => (join(modules), None),
        Err(problem) => (join(Vec::new()), Some(problem)),
    }
}

/// Puts each module after the last entry of its category, or at the end.
fn join(modules: Vec<Installed>) -> Vec<Entry> {
    let mut entries: Vec<Entry> = tools::ALL.iter().map(Entry::from).collect();
    for module in modules {
        // A newer krampus may have a tool of its own with this name.
        if let Some(at) = tools::ALL
            .iter()
            .position(|tool| tool.name == module.module.name)
        {
            if module.replaces(&tools::ALL[at]) {
                let entry = Entry::from(module);
                let own = entries.iter().position(|other| other.name == entry.name);
                entries[own.expect("every built-in tool is there")] = entry;
            }
            continue;
        }
        let entry = Entry::from(module);
        let at = entries
            .iter()
            .rposition(|other| other.category == entry.category)
            .map_or(entries.len(), |last| last + 1);
        entries.insert(at, entry);
    }
    entries
}

impl Entry {
    /// Questions that are answered before the tool starts. Passwords are asked for later, so
    /// they never end up on a command line.
    pub fn open_questions(&self) -> impl Iterator<Item = &Question> {
        self.questions.iter().filter(|question| !question.password)
    }

    pub fn is_module(&self) -> bool {
        matches!(self.action, Action::Module(_))
    }

    pub fn run(&self, answers: &Answers) -> Result<(), String> {
        match &self.action {
            Action::BuiltIn(run) => run(answers),
            Action::Module(module) => modules::start(module, answers),
        }
    }
}

impl From<&Tool> for Entry {
    fn from(tool: &Tool) -> Self {
        let questions = tool.questions.iter().map(|question| Question {
            name: question.name.into(),
            ask: question.ask.into(),
            required: question.required,
            password: false,
        });
        Self {
            category: tool.category.into(),
            name: tool.name.into(),
            about: tool.about.into(),
            questions: questions.collect(),
            action: Action::BuiltIn(tool.run),
        }
    }
}

impl From<Installed> for Entry {
    fn from(installed: Installed) -> Self {
        let module = &installed.module;
        Self {
            category: module.category.clone(),
            name: module.name.clone(),
            about: module.about.clone(),
            questions: module.questions.clone(),
            action: Action::Module(Box::new(installed)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(category: &str, name: &str) -> Installed {
        let module = serde_json::json!({
            "source": "goat/tools",
            "module": {
                "name": name, "category": category, "about": "A module", "version": "1.0.0",
                "questions": [
                    { "name": "file", "ask": "Which file?", "required": true },
                    { "name": "key", "ask": "Key?", "required": true, "password": true }
                ],
                "binaries": {}
            }
        });
        serde_json::from_value(module).unwrap()
    }

    fn names(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn modules_sit_with_their_category() {
        let entries = join(vec![
            module("wifi", "scan"),
            module("network", "trace"),
            module("wifi", "probe"),
        ]);
        assert_eq!(
            names(&entries),
            ["ports", "hosts", "trace", "hash", "lock", "scan", "probe"]
        );
        assert!(entries[2].is_module() && !entries[0].is_module());
    }

    #[test]
    fn a_built_in_tool_wins_over_a_module_with_its_name() {
        let entries = join(vec![module("wifi", "ports")]);
        assert_eq!(names(&entries), ["ports", "hosts", "hash", "lock"]);
        assert!(!entries[0].is_module());
    }

    #[test]
    fn passwords_are_not_open_questions() {
        let entry = Entry::from(module("wifi", "scan"));
        let open: Vec<_> = entry.open_questions().map(|q| q.name.as_str()).collect();
        assert_eq!(open, ["file"]);
    }
}
