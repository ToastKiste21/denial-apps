//! dmail's `org.dmail.Voice1`, the modem's calls, and callaudio's
//! `org.callaudio.CallAudio1`, which mutes the microphone during one and
//! moves it to the loudspeaker; and `org.dmail.Emergency1`, by which dmail
//! says whether a call would have sound. See
//! Phonewave's services/modem/dmail/DESIGN.md and services/audio/callaudio.

use zbus::proxy;

/// Someone has tested emergency calls on this phone the proper way, and
/// said so with this file; Denial's shell reads it too.
const EMERGENCY_TESTED: &str = "/etc/denial/emergency-calls-tested";

/// Id, number (empty when withheld), direction (`in` or `out`), state, and
/// the Unix time it connected (0 until then).
pub type CallRow = (u8, String, String, String, i64);
/// A call of the log: id, number (empty when withheld), direction (`in` or
/// `out`), outcome (answered, missed, declined, unanswered), and the Unix
/// times it started, connected (0 if it never did) and ended.
pub type LoggedCall = (u64, String, String, String, i64, i64, i64);

#[proxy(
    interface = "org.dmail.Voice1",
    default_service = "org.dmail",
    default_path = "/org/dmail"
)]
pub trait Voice1 {
    /// States: dialing, alerting, incoming, waiting, active, held, ending.
    /// Ended calls leave the list.
    #[zbus(property)]
    fn calls(&self) -> zbus::Result<Vec<CallRow>>;

    /// Returns the new call's id. A number is digits, +, * and #.
    fn dial(&self, number: &str) -> zbus::Result<u8>;

    fn answer(&self, id: u8) -> zbus::Result<()>;

    /// Ends a call, or turns down an incoming one.
    fn hangup(&self, id: u8) -> zbus::Result<()>;

    /// Returns once the digits have sounded.
    fn send_dtmf(&self, id: u8, digits: &str) -> zbus::Result<()>;

    /// Puts an active call on hold; it shows held in `Calls` once the
    /// network has done it.
    fn hold(&self, id: u8) -> zbus::Result<()>;

    /// Takes a held call off hold, as Hold.
    fn resume(&self, id: u8) -> zbus::Result<()>;

    /// Up to `limit` logged calls with ids below `before` (0 for the newest),
    /// newest first.
    fn list_call_log(&self, before: u64, limit: u32) -> zbus::Result<Vec<LoggedCall>>;

    /// CallLogDeleted follows.
    fn delete_logged_call(&self, id: u64) -> zbus::Result<()>;

    /// A call that ended went into the log.
    #[zbus(signal)]
    fn call_logged(&self, id: u64) -> zbus::Result<()>;

    #[zbus(signal)]
    fn call_log_deleted(&self, id: u64) -> zbus::Result<()>;
}

/// `Emergency1.Status`: state, number, rehearsal, attempt, reason, sound,
/// asked for, connected, and radio kept until.
type EmergencyStatus = (String, String, bool, u32, String, String, i64, i64, i64);

/// Emergency calls. dmail has it for AT modems only, whose calls go through
/// the phone's own sound.
#[proxy(
    interface = "org.dmail.Emergency1",
    default_service = "org.dmail",
    default_path = "/org/dmail"
)]
pub trait Emergency1 {
    #[zbus(property)]
    fn status(&self) -> zbus::Result<EmergencyStatus>;
}

/// Whether the phone can place calls, as dmail last said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Standing {
    /// Nothing was heard yet, or dmail does not say: a modem that carries
    /// the sound itself.
    #[default]
    Unsaid,
    /// dmail does not run.
    NoService,
    /// The way of the sound was tested.
    Works,
    /// It was not, and dmail turns calls down.
    Unproven,
    /// There is none, and dmail turns calls down.
    Silent,
}

impl Standing {
    /// From the word for the sound in `Emergency1.Status`.
    pub fn parse(sound: &str) -> Self {
        match sound {
            "ready" => Standing::Works,
            "unproven" => Standing::Unproven,
            _ => Standing::Silent,
        }
    }
}

/// Whether nobody has said that emergency calls were tested.
pub fn emergency_untested() -> bool {
    !std::path::Path::new(EMERGENCY_TESTED).exists()
}

#[proxy(
    interface = "org.callaudio.CallAudio1",
    default_service = "org.callaudio",
    default_path = "/org/callaudio"
)]
pub trait CallAudio1 {
    /// The other side hears nothing; each call starts unmuted.
    #[zbus(property)]
    fn muted(&self) -> zbus::Result<bool>;

    #[zbus(property)]
    fn set_muted(&self, muted: bool) -> zbus::Result<()>;

    /// The call plays on the loudspeaker, else the earpiece; each call
    /// starts on the earpiece.
    #[zbus(property)]
    fn speaker(&self) -> zbus::Result<bool>;

    #[zbus(property)]
    fn set_speaker(&self, speaker: bool) -> zbus::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::Standing;

    #[test]
    fn calls_work_only_where_dmail_says_so() {
        assert_eq!(Standing::parse("ready"), Standing::Works);
        assert_eq!(Standing::parse("unproven"), Standing::Unproven);
        assert_eq!(Standing::parse("none"), Standing::Silent);
        // A word a later dmail may say is no promise.
        assert_eq!(Standing::parse("something-new"), Standing::Silent);
    }
}
