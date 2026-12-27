//! Look up the DNS records of a domain.

use krampus_kit::tool::{Answers, Question, Tool};

pub const TOOL: Tool = Tool {
    category: "network",
    name: "dns",
    about: "Look up the DNS records of a domain",
    questions: &[Question::required("domain", "Which domain?")],
    run,
};

fn run(_: &Answers) -> Result<(), String> {
    Err("This is not written yet.".into())
}
