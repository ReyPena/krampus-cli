//! The tools that are built in, so they are there from the first start and without internet.
//!
//! Each one lives in `modules`, and is also an official module.

use krampus_kit::tool::Tool;

pub const ALL: &[Tool] = &[
    krampus_ports::TOOL,
    krampus_hosts::TOOL,
    krampus_hash::TOOL,
    krampus_lock::TOOL,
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

    /// Everything in `modules` is published as an official module.
    #[test]
    fn every_tool_is_also_an_official_module() {
        for tool in ALL {
            let program = format!(
                "{}/modules/{}/src/main.rs",
                env!("CARGO_MANIFEST_DIR"),
                tool.name
            );
            assert!(std::path::Path::new(&program).exists(), "{program}");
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
