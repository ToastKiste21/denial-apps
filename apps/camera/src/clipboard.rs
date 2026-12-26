//! A password on the clipboard, marked as one: Denial then keeps it out of its
//! clipboard history. GPUI's own clipboard has no word for that.

use std::io::Write;
use std::process::{Command, Stdio};

/// wl-copy, which takes what is copied from its input, never as an argument
/// others could read. It leaves a process behind that holds it until something
/// else is copied.
fn command() -> Command {
    let mut command = Command::new("wl-copy");
    command.args(["--sensitive", "--type", "text/plain;charset=utf-8"]);
    command
}

/// Puts `secret` on the clipboard; true once it is there. Waits for that.
pub fn copy_secret(secret: &str) -> bool {
    copied(command(), secret).unwrap_or_else(|error| {
        eprintln!("camera: wl-copy: {error}");
        false
    })
}

fn copied(mut command: Command, secret: &str) -> std::io::Result<bool> {
    let mut child = command.stdin(Stdio::piped()).spawn()?;
    let written = child.stdin.take().map_or(Ok(()), |mut input| input.write_all(secret.as_bytes()));
    let status = child.wait()?;
    written?;
    Ok(status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_copied_as_one_and_not_told_to_others() {
        assert!(command().get_args().any(|argument| argument == "--sensitive"));
        let mut takes = Command::new("sh");
        takes.args(["-c", "test \"$(cat)\" = 'long word'"]);
        assert!(copied(takes, "long word").unwrap());
        assert!(!copied(Command::new("false"), "").unwrap());
        assert!(copied(Command::new("no-such-program"), "").is_err());
    }
}
