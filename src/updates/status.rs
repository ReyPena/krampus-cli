//! The line above the menu that says what can be updated.
//!
//! The menu waits for a key, so the background check writes to this line itself.

use std::io::{Write, stdout};
use std::sync::{Mutex, MutexGuard, PoisonError};

use terminal_size::{Width, terminal_size};

struct Line {
    text: String,
    /// The menu is open right below the line, with the cursor on its first row.
    open: bool,
}

static LINE: Mutex<Line> = Mutex::new(Line {
    text: String::new(),
    open: false,
});

fn line() -> MutexGuard<'static, Line> {
    LINE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Prints the line. The menu has to be opened right after.
pub fn open() {
    let mut line = line();
    println!("{}", fit(&line.text));
    line.open = true;
}

/// The menu is gone, so the line is not in its place any more.
pub fn close() {
    line().open = false;
}

pub fn set(text: String) {
    let mut line = line();
    if line.open {
        // Save the cursor, go up, write over the line, and come back.
        let _ = write!(stdout(), "\x1b7\x1b[1A\r{}\x1b[K\x1b8", fit(&text));
        let _ = stdout().flush();
    }
    line.text = text;
}

/// A second row would push the menu out of its place.
fn fit(text: &str) -> String {
    let width = terminal_size().map_or(80, |(Width(width), _)| width.into());
    cut(text, width)
}

fn cut(text: &str, width: usize) -> String {
    text.chars().take(width.saturating_sub(1)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_takes_a_second_row() {
        assert_eq!(cut("2 modules are behind", 80), "2 modules are behind");
        assert_eq!(cut("2 modules are behind", 10), "2 modules");
        assert_eq!(cut("2 modules", 0), "");
    }
}
