mod modules;

use clap::Command;
use modules::interactive_menu::init_interactive_menu;
use terminal_size::{Height, Width, terminal_size};

fn main() {
    let app = Command::new("Krampus")
        .version("1.0.0")
        .author("Rey")
        .about("Utility extendable cli");

    let matches = app
        .subcommand(
            Command::new("interactive")
                .visible_alias("i")
                .about("Run in interactive mode"),
        )
        // .arg(Arg::new("interactive")
        // .long("interactive")
        // .short('i')
        // .help("Run in interactive mode"))
        .get_matches();

    let term_dimensions: (usize, usize) = match terminal_size() {
        Some((Width(w), Height(h))) => (w.into(), h.into()),
        None => (80, 20),
    };

    match matches.subcommand() {
        Some(("interactive", _sub_matches)) => init_interactive_menu(term_dimensions),
        _ => {
            // No subcommand provided, display help or handle accordingly
            println!("Please provide a subcommand. Use '--help' for usage information.");
        }
    }
}
