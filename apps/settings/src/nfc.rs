//! NFC for Android's apps, through droidloomd (`{"command": "nfc"}`,
//! `{"command": "set_nfc", "enabled": …}`). Android has the only programs
//! that use the chip, so its switch is Android's own; Android remembers it.

use std::path::Path;

use serde_json::{Value, json};

use crate::droidloom::{self, Silence};

/// Droidloom's mark that the cell gets the chip, and the chip itself.
const HANDED_OVER: &str = "/etc/droidloom/nfc";
const CHIP: &str = "/dev/st21nfc";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Neither a chip nor Droidloom's mark for one.
    Absent,
    /// Android is off, or still starting.
    AndroidOff,
    Off,
    On,
    Broken(Reason),
}

/// Why NFC does not work although there is something of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Set up, but the chip is not there: its driver is off.
    NoController,
    /// The chip is there, but Droidloom does not hand it to Android.
    NotSetUp,
    /// Both are there, but Android started before they were.
    RestartAndroid,
    /// Android's NFC service does not answer, or droidloomd is too old to
    /// know the question.
    NoAnswer,
}

/// Whether this machine has something of NFC, for when droidloomd cannot
/// say.
fn equipped() -> bool {
    [HANDED_OVER, CHIP]
        .iter()
        .any(|path| Path::new(path).exists())
}

/// What droidloomd's `answer` says, on a machine that is `equipped` or not.
/// None when it did not answer in time: then what was known stands.
fn state_in(answer: Result<Value, Silence>, equipped: bool) -> Option<State> {
    let unknown = if equipped {
        State::Broken(Reason::NoAnswer)
    } else {
        State::Absent
    };
    let answer = match answer {
        Ok(answer) => answer,
        Err(Silence::Late) => return None,
        Err(Silence::Gone) if equipped => return Some(State::AndroidOff),
        Err(_) => return Some(unknown),
    };
    let nfc = &answer["nfc"];
    Some(match nfc["state"].as_str() {
        Some("absent") => State::Absent,
        Some("android_off") => State::AndroidOff,
        Some("off") => State::Off,
        Some("on") => State::On,
        Some("error") => State::Broken(match nfc["reason"].as_str() {
            Some("no_controller") => Reason::NoController,
            Some("not_set_up") => Reason::NotSetUp,
            Some("restart_android") => Reason::RestartAndroid,
            _ => Reason::NoAnswer,
        }),
        _ => unknown,
    })
}

/// How NFC is now; blocks for a few seconds at most.
pub fn read() -> Option<State> {
    state_in(droidloom::quick(&json!({"command": "nfc"})), equipped())
}

/// Turns NFC on or off in Android; blocks. Android does it after the answer,
/// so `read` says when it is done.
pub fn set(on: bool) -> Result<(), Silence> {
    droidloom::quick(&json!({"command": "set_nfc", "enabled": on})).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::os::unix::net::UnixListener;
    use std::time::Duration;

    fn said(nfc: Value) -> Option<State> {
        state_in(Ok(json!({"ok": true, "nfc": nfc})), true)
    }

    #[test]
    fn reads_every_state_droidloomd_names() {
        assert_eq!(said(json!({"state": "absent"})), Some(State::Absent));
        assert_eq!(
            said(json!({"state": "android_off"})),
            Some(State::AndroidOff)
        );
        assert_eq!(said(json!({"state": "off"})), Some(State::Off));
        assert_eq!(said(json!({"state": "on"})), Some(State::On));
        for (word, reason) in [
            ("no_controller", Reason::NoController),
            ("not_set_up", Reason::NotSetUp),
            ("restart_android", Reason::RestartAndroid),
            ("no_answer", Reason::NoAnswer),
            ("something_new", Reason::NoAnswer),
        ] {
            assert_eq!(
                said(json!({"state": "error", "reason": word})),
                Some(State::Broken(reason)),
                "{word}"
            );
        }
    }

    #[test]
    fn without_droidloomd_the_machine_itself_says_what_there_is() {
        assert_eq!(state_in(Err(Silence::Gone), true), Some(State::AndroidOff));
        assert_eq!(state_in(Err(Silence::Gone), false), Some(State::Absent));
        // A droidloomd from before NFC refuses the request.
        let refused = || Err(Silence::Refused("unknown variant `nfc`".to_owned()));
        assert_eq!(
            state_in(refused(), true),
            Some(State::Broken(Reason::NoAnswer))
        );
        assert_eq!(state_in(refused(), false), Some(State::Absent));
        // An answer without the field is no answer about NFC.
        assert_eq!(
            state_in(Ok(json!({"ok": true})), false),
            Some(State::Absent)
        );
    }

    #[test]
    fn a_late_answer_leaves_what_was_known() {
        assert_eq!(state_in(Err(Silence::Late), true), None);
        assert_eq!(state_in(Err(Silence::Late), false), None);
    }

    #[test]
    fn the_socket_answers_refuses_or_keeps_waiting() {
        let folder =
            std::env::temp_dir().join(format!("denial-settings-nfc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let socket = folder.join("control.sock");
        let ask = |limit| droidloom::quick_at(&socket, &json!({"command": "nfc"}), limit);
        assert_eq!(ask(Duration::from_secs(1)), Err(Silence::Gone));

        let listener = UnixListener::bind(&socket).unwrap();
        let server = std::thread::spawn(move || {
            for reply in [
                Some(r#"{"ok":true,"state":"running","nfc":{"state":"on"}}"#),
                Some(r#"{"ok":false,"message":"NFC is not on this phone"}"#),
                None,
            ] {
                let (mut client, _) = listener.accept().unwrap();
                let mut asked = String::new();
                client.read_to_string(&mut asked).unwrap();
                assert_eq!(asked, r#"{"command":"nfc"}"#);
                match reply {
                    Some(reply) => client.write_all(reply.as_bytes()).unwrap(),
                    None => std::thread::sleep(Duration::from_millis(400)),
                }
            }
        });
        assert_eq!(state_in(ask(Duration::from_secs(2)), true), Some(State::On));
        assert_eq!(
            ask(Duration::from_secs(2)),
            Err(Silence::Refused("NFC is not on this phone".to_owned()))
        );
        assert_eq!(ask(Duration::from_millis(100)), Err(Silence::Late));
        server.join().unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
