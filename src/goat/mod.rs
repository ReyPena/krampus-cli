//! The goat and the warning under it.

use anstream::println;
use terminal_size::{Height, Width, terminal_size};

pub const WARNING: &str = "\
WARNING: for legal use only. Test only what you own or have permission to test.
The author is not responsible for misuse or damage caused by this tool.";

const LARGE: &str = include_str!("large.txt");
const SMALL: &str = include_str!("small.txt");
/// Lines the title, the warning and the list need under the goat.
const ROOM: usize = 11;
/// The part of that room that is not rows of the list.
const AROUND_ROWS: usize = 6;

/// Shows the biggest goat that fits. The warning is always shown.
///
/// Gives the number of rows the list can have without pushing the goat off the screen.
///
/// `anstream` drops the colors for files, for `NO_COLOR` and for consoles without them.
pub fn show() -> usize {
    let (width, height) =
        terminal_size().map_or((80, 24), |(Width(w), Height(h))| (w.into(), h.into()));

    let goat = pick(width, height);
    if let Some(goat) = goat {
        println!("{}", paint(&center(goat, width)));
    }
    println!("\x1b[1m{}\x1b[0m", center("K R A M P U S", width));
    println!("\x1b[33m{}\x1b[0m\n", center(WARNING, width));
    let taken = goat.map_or(0, |goat| goat.lines().count()) + AROUND_ROWS;
    height.saturating_sub(taken).clamp(5, 15)
}

fn pick(width: usize, height: usize) -> Option<&'static str> {
    [LARGE, SMALL]
        .into_iter()
        .find(|goat| widest(goat) <= width && goat.lines().count() + ROOM <= height)
}

/// Dark red, with bright embers for eyes.
fn paint(goat: &str) -> String {
    format!(
        "\x1b[31m{}\x1b[0m",
        goat.replace('O', "\x1b[1;91mO\x1b[0;31m")
    )
}

fn center(text: &str, width: usize) -> String {
    let margin = " ".repeat(width.saturating_sub(widest(text)) / 2);
    let lines: Vec<String> = text.lines().map(|line| format!("{margin}{line}")).collect();
    lines.join("\n")
}

fn widest(text: &str) -> usize {
    text.lines().map(str::len).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_goat_that_fits() {
        assert_eq!(pick(120, 50), Some(LARGE));
        assert_eq!(pick(80, 24), Some(SMALL));
        assert_eq!(pick(80, 12), None);
        assert_eq!(pick(20, 50), None);
    }

    #[test]
    fn goats_are_ascii_with_two_eyes() {
        for goat in [LARGE, SMALL] {
            assert!(goat.is_ascii());
            assert_eq!(goat.matches('O').count(), 2);
        }
    }

    #[test]
    fn centers_by_the_widest_line() {
        assert_eq!(center("ab\nabcd", 10), "   ab\n   abcd");
        assert_eq!(center("abcd", 2), "abcd");
    }
}
