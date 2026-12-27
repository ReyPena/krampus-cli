//! Check a site's security headers.

use krampus_kit::tool::{Answers, Question, Tool};

pub const TOOL: Tool = Tool {
    category: "web",
    name: "headers",
    about: "Check a site's security headers",
    questions: &[Question::required("site", "Which site?")],
    run,
};

fn run(_: &Answers) -> Result<(), String> {
    Err("This is not written yet.".into())
}
