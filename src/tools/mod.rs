//! Every tool krampus has. To add one, write its file and add a line here.

mod encryption;
mod network;

use crate::tool::Tool;

pub const ALL: &[Tool] = &[
    network::ports::TOOL,
    network::hosts::TOOL,
    encryption::hash::TOOL,
    encryption::lock::TOOL,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_its_own_name() {
        for (i, tool) in ALL.iter().enumerate() {
            assert!(ALL[..i].iter().all(|other| other.name != tool.name));
        }
    }

    #[test]
    fn required_questions_come_first() {
        for tool in ALL {
            assert!(
                tool.questions
                    .is_sorted_by_key(|question| !question.required)
            );
        }
    }
}
