//! Questions a tool asks while it runs, for what does not belong on a command line.

use inquire::{Confirm, InquireError, Password, PasswordDisplayMode, required};

/// Asks for a password without showing it. A new password is asked for twice.
pub fn password(new: bool) -> Result<String, String> {
    let mut prompt = Password::new("Password?")
        .with_display_mode(PasswordDisplayMode::Masked)
        .with_validator(required!("Type a password, or press esc to cancel."))
        .with_custom_confirmation_message("Same password again?")
        .with_custom_confirmation_error_message("The two passwords are different. Try again.");
    if !new {
        prompt = prompt.without_confirmation();
    }
    answer(prompt.prompt())
}

/// Asks for a password a module needs, without showing it.
pub fn secret(question: &str) -> Result<String, String> {
    answer(
        Password::new(question)
            .with_display_mode(PasswordDisplayMode::Masked)
            .with_validator(required!("Type an answer, or press esc to cancel."))
            .without_confirmation()
            .prompt(),
    )
}

/// Makes sure the user may test something that is not on their own network.
pub fn permission(target: &str) -> Result<(), String> {
    let question =
        format!("{target} is not on a private network. Do you have permission to test it?");
    if yes(&question)? {
        Ok(())
    } else {
        Err("Nothing was tested.".into())
    }
}

/// Asks a question where enter means no.
pub fn yes(question: &str) -> Result<bool, String> {
    answer(Confirm::new(question).with_default(false).prompt())
}

fn answer<T>(result: Result<T, InquireError>) -> Result<T, String> {
    result.map_err(|error| match error {
        InquireError::OperationInterrupted => std::process::exit(130),
        InquireError::OperationCanceled => "Cancelled.".into(),
        InquireError::NotTTY => "This has to be answered in a terminal.".into(),
        error => error.to_string(),
    })
}
