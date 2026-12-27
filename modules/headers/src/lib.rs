//! Checks the headers a site sends to protect its visitors.

mod judge;
mod site;

use krampus_kit::ask;
use krampus_kit::tool::{Answers, Question, Tool};

use judge::{Finding, Grade};

pub const TOOL: Tool = Tool {
    category: "web",
    name: "headers",
    about: "Check a site's security headers",
    version: env!("CARGO_PKG_VERSION"),
    questions: &[Question::required("site", "Which site?")],
    run,
};

fn run(answers: &Answers) -> Result<(), String> {
    let start = site::read_address(answers.get("site").ok_or("Enter a site.")?)?;
    let page = site::get(start, ask::permission)?;

    println!("{} answered {}", clean(&page.address, 60), page.status);
    if page.status >= 400 {
        println!("This is an error page. The other pages may send other headers.");
    }
    println!();
    let findings = judge::judge(&page.headers, page.https);
    for finding in &findings {
        println!("{}", line(finding));
    }
    let versions = judge::versions(&page.headers);
    if !versions.is_empty() {
        println!("\nThese tell attackers which version to look up, so hide them:");
        for (name, value) in &versions {
            println!("{name:<25}  {}", clean(value, 50));
        }
    }
    println!("\n{}", summary(&findings, versions.len()));
    Ok(())
}

fn line(finding: &Finding) -> String {
    let grade = match finding.grade {
        Grade::Ok => "ok",
        Grade::Weak => "weak",
        Grade::Missing => "missing",
        Grade::Skipped => "skipped",
    };
    format!("{:<25}  {grade:<7}  {}", finding.header, finding.why)
}

fn summary(findings: &[Finding], versions: usize) -> String {
    let count = |grade| findings.iter().filter(|found| found.grade == grade).count();
    let mut text = format!(
        "{} ok, {} weak, {} missing",
        count(Grade::Ok),
        count(Grade::Weak),
        count(Grade::Missing)
    );
    if count(Grade::Skipped) > 0 {
        text += &format!(", {} skipped", count(Grade::Skipped));
    }
    match versions {
        0 => {}
        1 => text += ", 1 header gives away a version",
        many => text += &format!(", {many} headers give away a version"),
    }
    text
}

/// Makes text from a stranger safe to print: plain characters only, and not too many.
fn clean(text: &str, longest: usize) -> String {
    let plain = |c: char| {
        if c == ' ' || c.is_ascii_graphic() {
            c
        } else {
            '?'
        }
    };
    let mut short: String = text.chars().take(longest).map(plain).collect();
    if text.chars().count() > longest {
        short.truncate(longest - 3);
        short += "...";
    }
    short
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_text_from_strangers() {
        assert_eq!(clean("nginx/1.2 (x)", 50), "nginx/1.2 (x)");
        assert_eq!(clean("a\x1b[31m\r\n\u{9b}\u{202e}b", 50), "a?[31m????b");
        assert_eq!(clean("1234567890", 10), "1234567890");
        assert_eq!(clean("12345678901", 10), "1234567...");
        assert_eq!(clean(&"é".repeat(11), 10), "???????...");
    }

    #[test]
    fn sums_up() {
        let found = |grade| Finding {
            header: "x",
            grade,
            why: String::new(),
        };
        let findings = [Grade::Ok, Grade::Ok, Grade::Weak, Grade::Missing].map(found);
        assert_eq!(summary(&findings, 0), "2 ok, 1 weak, 1 missing");
        assert_eq!(
            summary(&[found(Grade::Skipped)], 1),
            "0 ok, 0 weak, 0 missing, 1 skipped, 1 header gives away a version"
        );
        assert!(summary(&findings, 2).ends_with("2 headers give away a version"));
    }
}
