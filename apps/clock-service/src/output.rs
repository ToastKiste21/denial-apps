//! How loud an alarm plays.
//!
//! An alarm's sound goes through the same output as everything else, and its
//! volume is the one last set for music, which may be none. While an alarm
//! rings the output is brought to a level that is heard, and put back
//! afterwards. What it was before is written down first, so that a daemon
//! that starts again after a crash or a reboot puts it back too.
//!
//! What may be in somebody's ear has a limit as well. Only a loudspeaker
//! that says it is one counts as such; anything else is taken for
//! headphones.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use denial_clock::dbus::write_file;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The least a loudspeaker plays an alarm at, in percent as Denial's volume
/// bar counts it.
const SPEAKER_LEAST: u32 = 80;
/// The same for headphones.
const EAR_LEAST: u32 = 45;
/// The most headphones play an alarm at, whatever the volume.
const EAR_MOST: u32 = 60;
/// During a call the alarm plays into it, at the ear or not: never louder
/// than this, and the volume stays.
const CALL_MOST: u32 = 45;

/// The sound server's full volume.
const FULL: u32 = 65_536;
/// How long the sound server has for an answer.
const PATIENCE: Duration = Duration::from_secs(2);

const fn percent(of_full: u32) -> u32 {
    of_full * (FULL / 4) / 25
}

/// Where an output plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Speaker,
    /// At an ear, as far as anybody can tell.
    Ear {
        bluetooth: bool,
    },
    /// Into a phone call.
    Call,
}

impl Place {
    /// The least and the most an alarm plays at there.
    const fn range(self) -> (u32, u32) {
        match self {
            Place::Speaker => (percent(SPEAKER_LEAST), FULL),
            Place::Ear { .. } => (percent(EAR_LEAST), percent(EAR_MOST)),
            Place::Call => (0, percent(CALL_MOST)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub name: String,
    pub place: Place,
    /// Per channel, of `FULL`.
    pub volumes: Vec<u32>,
    pub muted: bool,
    /// False when nothing is plugged in there.
    pub ready: bool,
}

impl Output {
    fn level(&self) -> u32 {
        self.volumes.iter().copied().max().unwrap_or(FULL)
    }
}

/// The outputs, and which of them sound goes to on its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outputs {
    pub default: String,
    pub all: Vec<Output>,
}

impl Outputs {
    fn named(&self, name: &str) -> Option<&Output> {
        self.all.iter().find(|output| output.name == name)
    }

    /// The outputs an alarm plays on: the one everything plays on, and with
    /// headphones the loudspeaker too, since those may lie anywhere by the
    /// morning. Where socket and loudspeaker share one output, the
    /// headphones ring alone.
    fn for_alarm(&self) -> Vec<&Output> {
        let Some(default) = self.named(&self.default) else {
            return Vec::new();
        };
        let mut outputs = vec![default];
        if matches!(default.place, Place::Ear { .. }) {
            outputs.extend(
                self.all
                    .iter()
                    .find(|output| output.place == Place::Speaker && output.ready),
            );
        }
        outputs
    }
}

/// The sound server's volumes.
pub trait Mixer {
    fn read(&self) -> Option<Outputs>;
    fn set_volume(&self, output: &str, volumes: &[u32]) -> bool;
    fn set_muted(&self, output: &str, muted: bool) -> bool;
}

/// `pactl`, which every PipeWire and PulseAudio desktop has.
pub struct Pactl;

impl Mixer for Pactl {
    fn read(&self) -> Option<Outputs> {
        let json = |what: &[&str]| -> Option<Value> {
            let mut arguments = vec!["--format=json"];
            arguments.extend(what);
            serde_json::from_slice(&pactl(&arguments)?).ok()
        };
        outputs_of(&json(&["info"])?, &json(&["list", "sinks"])?)
    }

    fn set_volume(&self, output: &str, volumes: &[u32]) -> bool {
        let volumes: Vec<String> = volumes.iter().map(u32::to_string).collect();
        let mut arguments = vec!["set-sink-volume", output];
        arguments.extend(volumes.iter().map(String::as_str));
        pactl(&arguments).is_some()
    }

    fn set_muted(&self, output: &str, muted: bool) -> bool {
        pactl(&["set-sink-mute", output, if muted { "1" } else { "0" }]).is_some()
    }
}

/// What `pactl` said, or None when it failed or took too long: a sound
/// server that hangs must not hold up the alarm.
fn pactl(arguments: &[&str]) -> Option<Vec<u8>> {
    let mut child = Command::new("pactl")
        .args(arguments)
        // In other languages its numbers have a comma, and its JSON breaks.
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (said, hears) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = stdout.read_to_end(&mut bytes).is_ok();
        let _ = said.send(read.then_some(bytes));
    });
    let bytes = hears.recv_timeout(PATIENCE).ok().flatten();
    if bytes.is_none() {
        let _ = child.kill();
    }
    let ended = child.wait().ok()?;
    bytes.filter(|_| ended.success())
}

/// The outputs in what `pactl --format=json info` and `list sinks` say.
fn outputs_of(info: &Value, sinks: &Value) -> Option<Outputs> {
    let all = sinks
        .as_array()?
        .iter()
        .filter_map(|sink| {
            let volumes = sink["volume"].as_object()?;
            Some(Output {
                name: sink["name"].as_str()?.to_owned(),
                place: place_of(sink),
                volumes: channels(sink)
                    .iter()
                    .filter_map(|channel| volumes.get(channel)?["value"].as_u64())
                    .map(|value| value as u32)
                    .collect(),
                muted: sink["mute"].as_bool().unwrap_or(false),
                ready: active_port(sink)
                    .is_none_or(|port| port["availability"].as_str() != Some("not available")),
            })
        })
        .collect();
    Some(Outputs {
        default: info["default_sink_name"].as_str()?.to_owned(),
        all,
    })
}

/// The channels in the order `pactl set-sink-volume` takes them.
fn channels(sink: &Value) -> Vec<String> {
    match sink["channel_map"].as_str() {
        Some(map) if !map.is_empty() => map.split(',').map(str::to_owned).collect(),
        _ => sink["volume"]
            .as_object()
            .map(|volumes| volumes.keys().cloned().collect())
            .unwrap_or_default(),
    }
}

fn active_port(sink: &Value) -> Option<&Value> {
    let active = sink["active_port"].as_str()?;
    sink["ports"]
        .as_array()?
        .iter()
        .find(|port| port["name"].as_str() == Some(active))
}

fn place_of(sink: &Value) -> Place {
    let property = |name: &str| sink["properties"][name].as_str().unwrap_or_default();
    let port = active_port(sink)
        .and_then(|port| port["type"].as_str())
        .unwrap_or_default();
    // "Voice Call" is ALSA's name for the profile a phone calls with.
    if property("device.profile.name").starts_with("Voice Call")
        || ["Earpiece", "Handset"].contains(&port)
    {
        return Place::Call;
    }
    if property("device.bus") == "bluetooth" || property("device.api") == "bluez5" {
        return Place::Ear { bluetooth: true };
    }
    let speaker = match port {
        "" => ["internal", "speaker"].contains(&property("device.form_factor")),
        port => port == "Speaker",
    };
    if speaker {
        Place::Speaker
    } else {
        Place::Ear { bluetooth: false }
    }
}

/// One output's part of an alarm.
#[derive(Clone, Debug, PartialEq)]
pub struct Voice {
    /// The output, or None for whichever sound goes to on its own.
    pub output: Option<String>,
    /// The share of the tone's amplitude it plays.
    pub gain: f32,
}

/// An output whose volume an alarm raised, and what it was before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Raised {
    output: String,
    volumes: Vec<u32>,
    muted: bool,
    raised_to: u32,
    /// From an alarm that is over: put back only what nobody has changed
    /// since.
    #[serde(skip, default = "over")]
    over: bool,
}

const fn over() -> bool {
    true
}

impl Raised {
    /// Whether `now` still is as the alarm left it, but for rounding.
    fn stands(&self, now: &Output) -> bool {
        !now.muted && now.level().abs_diff(self.raised_to) <= FULL / 100
    }
}

/// The outputs an alarm raised.
pub struct Level<M> {
    mixer: M,
    file: PathBuf,
    raised: Vec<Raised>,
}

impl<M: Mixer> Level<M> {
    /// `file` keeps what the outputs were before; what an earlier run left
    /// there is still to be put back.
    pub fn open(mixer: M, file: PathBuf) -> Self {
        let raised = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            mixer,
            file,
            raised,
        }
    }

    /// Whether there are outputs to put back.
    pub fn is_raised(&self) -> bool {
        !self.raised.is_empty()
    }

    /// Brings the outputs an alarm plays on to a level that is heard, each
    /// once: whoever turns one down while it rings has it as they like. Says
    /// what to play where. An output that takes over later is raised then.
    pub fn raise(&mut self) -> Vec<Voice> {
        let plain = Voice {
            output: None,
            gain: 1.0,
        };
        let Some(outputs) = self.mixer.read() else {
            return vec![plain];
        };
        let voices: Vec<Voice> = outputs
            .for_alarm()
            .into_iter()
            .map(|output| Voice {
                output: (output.name != outputs.default).then(|| output.name.clone()),
                gain: self.settle(output),
            })
            .collect();
        if voices.is_empty() {
            vec![plain]
        } else {
            voices
        }
    }

    /// Raises `output` if it is too quiet; the gain that keeps an alarm
    /// below the most it may play at there.
    fn settle(&mut self, output: &Output) -> f32 {
        let (least, most) = output.place.range();
        let mut level = output.level();
        self.raised.retain_mut(|raised| {
            if raised.output != output.name || !raised.over {
                return true;
            }
            raised.over = false;
            raised.stands(output)
        });
        let raised = self
            .raised
            .iter()
            .any(|raised| raised.output == output.name);
        if !raised && output.place != Place::Call && (level < least || output.muted) {
            level = level.max(least);
            self.raised.push(Raised {
                output: output.name.clone(),
                volumes: output.volumes.clone(),
                muted: output.muted,
                raised_to: level,
                over: false,
            });
            self.save();
            let volumes = vec![level; output.volumes.len().max(1)];
            if !self.mixer.set_volume(&output.name, &volumes)
                || !self.mixer.set_muted(&output.name, false)
            {
                eprintln!("denial-clockd: raising the volume of {}", output.name);
            }
        }
        if level > most {
            // The server's volumes are the cube root of the amplitude.
            (most as f32 / level as f32).powi(3)
        } else {
            1.0
        }
    }

    /// Puts the outputs back. One that is gone, as headphones pulled out in
    /// the middle, waits until it is there.
    pub fn put_back(&mut self) {
        if self.raised.is_empty() {
            return;
        }
        let outputs = self.mixer.read();
        let mixer = &self.mixer;
        self.raised.retain_mut(|raised| {
            let now = outputs.as_ref().and_then(|now| now.named(&raised.output));
            let Some(now) = now else {
                raised.over = true;
                return true;
            };
            if raised.over && !raised.stands(now) {
                return false;
            }
            // Muted first, so that nothing is heard at the old volume.
            let muted = !raised.muted || mixer.set_muted(&raised.output, true);
            let back = mixer.set_volume(&raised.output, &raised.volumes);
            raised.over = true;
            !(muted && back)
        });
        self.save();
    }

    fn save(&self) {
        let saved = if self.raised.is_empty() {
            match std::fs::remove_file(&self.file) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }
        } else {
            serde_json::to_vec(&self.raised)
                .map_err(std::io::Error::from)
                .and_then(|json| write_file(&self.file, &json))
        };
        if let Err(error) = saved {
            eprintln!("denial-clockd: noting the volume: {error}");
        }
    }
}

/// Where `Level` keeps its notes, beside the daemon's state.
pub fn notes_path(state: &Path) -> PathBuf {
    state.with_file_name("volume.json")
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use serde_json::json;

    use super::*;

    /// A sound server the test turns the knobs of.
    #[derive(Clone)]
    struct Desk(Rc<RefCell<Option<Outputs>>>);

    impl Desk {
        fn new(default: &str, outputs: &[(&str, Place, u32)]) -> Self {
            Self(Rc::new(RefCell::new(Some(Outputs {
                default: default.into(),
                all: outputs
                    .iter()
                    .map(|&(name, place, level)| Output {
                        name: name.into(),
                        place,
                        volumes: vec![percent(level); 2],
                        muted: false,
                        ready: true,
                    })
                    .collect(),
            }))))
        }

        fn with(&self, name: &str, change: impl FnOnce(&mut Output)) {
            let mut outputs = self.0.borrow_mut();
            let all = &mut outputs.as_mut().unwrap().all;
            change(all.iter_mut().find(|output| output.name == name).unwrap());
        }

        fn level(&self, name: &str) -> (u32, bool) {
            let outputs = self.0.borrow();
            let output = outputs.as_ref().unwrap().named(name).unwrap();
            (output.level(), output.muted)
        }

        fn change(&self, change: impl FnOnce(&mut Outputs)) {
            change(self.0.borrow_mut().as_mut().unwrap());
        }
    }

    impl Mixer for Desk {
        fn read(&self) -> Option<Outputs> {
            self.0.borrow().clone()
        }

        fn set_volume(&self, output: &str, volumes: &[u32]) -> bool {
            self.with(output, |output| output.volumes = volumes.to_vec());
            true
        }

        fn set_muted(&self, output: &str, muted: bool) -> bool {
            self.with(output, |output| output.muted = muted);
            true
        }
    }

    fn file() -> PathBuf {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        std::env::temp_dir().join(format!(
            "denial-clockd-volume-{}-{}.json",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    const EAR: Place = Place::Ear { bluetooth: false };
    const BUDS: Place = Place::Ear { bluetooth: true };
    const PLAIN: [Voice; 1] = [Voice {
        output: None,
        gain: 1.0,
    }];

    #[test]
    fn silent_speaker_is_raised_and_put_back() {
        let desk = Desk::new("speaker", &[("speaker", Place::Speaker, 0)]);
        desk.with("speaker", |speaker| {
            speaker.volumes = vec![0, 100];
            speaker.muted = true;
        });
        let mut level = Level::open(desk.clone(), file());
        assert_eq!(level.raise(), PLAIN);
        assert_eq!(desk.level("speaker"), (percent(80), false));
        assert!(level.file.exists(), "written down while it rings");

        level.put_back();
        let outputs = desk.read().unwrap();
        assert_eq!(outputs.all[0].volumes, [0, 100]);
        assert!(outputs.all[0].muted);
        assert!(!level.file.exists() && !level.is_raised());
    }

    #[test]
    fn loud_enough_stays_as_it_is() {
        let desk = Desk::new("speaker", &[("speaker", Place::Speaker, 95)]);
        let mut level = Level::open(desk.clone(), file());
        assert_eq!(level.raise(), PLAIN);
        assert_eq!(desk.level("speaker"), (percent(95), false));
        assert!(!level.is_raised());
    }

    /// Turned down while it rings: not up again before the next alarm.
    #[test]
    fn whoever_turns_it_down_has_it_quieter() {
        let desk = Desk::new("speaker", &[("speaker", Place::Speaker, 10)]);
        let mut level = Level::open(desk.clone(), file());
        level.raise();
        desk.with("speaker", |speaker| speaker.volumes = vec![percent(30); 2]);
        level.raise();
        assert_eq!(desk.level("speaker").0, percent(30));
        level.put_back();
        assert_eq!(desk.level("speaker").0, percent(10));
        level.raise();
        assert_eq!(desk.level("speaker").0, percent(80));
        level.put_back();
    }

    #[test]
    fn headphones_have_a_limit() {
        let desk = Desk::new("ear", &[("ear", EAR, 5)]);
        let mut level = Level::open(desk.clone(), file());
        assert_eq!(level.raise(), PLAIN);
        assert_eq!(desk.level("ear").0, percent(45));
        level.put_back();

        // Music at full volume: the alarm is no louder than 60 percent.
        desk.with("ear", |ear| ear.volumes = vec![FULL; 2]);
        let voices = level.raise();
        assert_eq!(voices.len(), 1);
        assert!((voices[0].gain - 0.216).abs() < 0.001, "{voices:?}");
        assert_eq!(desk.level("ear").0, FULL, "the music keeps its volume");
        assert!(!level.is_raised());
    }

    #[test]
    fn bluetooth_headphones_do_not_ring_alone() {
        let desk = Desk::new(
            "buds",
            &[("speaker", Place::Speaker, 20), ("buds", BUDS, 100)],
        );
        let mut level = Level::open(desk.clone(), file());
        let voices = level.raise();
        assert_eq!(voices.len(), 2);
        assert!(voices[0].output.is_none() && voices[0].gain < 0.25);
        assert_eq!(voices[1].output.as_deref(), Some("speaker"));
        assert_eq!(voices[1].gain, 1.0);
        assert_eq!(desk.level("speaker").0, percent(80));
        level.put_back();
        assert_eq!(desk.level("speaker").0, percent(20));
    }

    /// Left plugged in overnight, beside the bed.
    #[test]
    fn wired_headphones_do_not_ring_alone_either() {
        let desk = Desk::new("ear", &[("ear", EAR, 100), ("speaker", Place::Speaker, 20)]);
        let mut level = Level::open(desk.clone(), file());
        let voices = level.raise();
        assert_eq!(voices.len(), 2);
        assert!(voices[0].output.is_none() && voices[0].gain < 0.25);
        assert_eq!(voices[1].output.as_deref(), Some("speaker"));
        assert_eq!(voices[1].gain, 1.0);
        assert_eq!(desk.level("speaker").0, percent(80));
        level.put_back();
        assert_eq!(desk.level("speaker").0, percent(20));

        // No loudspeaker there: nothing else is touched.
        desk.with("speaker", |speaker| speaker.ready = false);
        assert_eq!(level.raise().len(), 1);
        assert_eq!(desk.level("speaker").0, percent(20));
    }

    #[test]
    fn a_call_keeps_its_volume() {
        let desk = Desk::new("call", &[("call", Place::Call, 10)]);
        let mut level = Level::open(desk.clone(), file());
        assert_eq!(level.raise(), PLAIN);
        assert_eq!(desk.level("call").0, percent(10));
        desk.with("call", |call| call.volumes = vec![FULL]);
        assert!(level.raise()[0].gain < 0.1);
        assert!(!level.is_raised());
    }

    /// Headphones pulled out while the alarm rings: the speaker takes over
    /// and is raised; the headphones get their volume once they are back.
    #[test]
    fn output_that_takes_over_is_raised_too() {
        let desk = Desk::new("ear", &[("ear", EAR, 5)]);
        let mut level = Level::open(desk.clone(), file());
        level.raise();
        let ear = desk.read().unwrap().all.remove(0);
        desk.change(|outputs| {
            outputs.default = "speaker".into();
            outputs.all = vec![Output {
                name: "speaker".into(),
                place: Place::Speaker,
                volumes: vec![percent(30)],
                muted: false,
                ready: true,
            }];
        });
        level.raise();
        assert_eq!(desk.level("speaker").0, percent(80));
        level.put_back();
        assert_eq!(desk.level("speaker").0, percent(30));
        assert!(level.is_raised(), "the headphones wait");

        desk.change(|outputs| outputs.all.push(ear));
        let mut level = Level::open(desk.clone(), level.file.clone());
        level.put_back();
        assert_eq!(desk.level("ear").0, percent(5));
        assert!(!level.is_raised());
    }

    #[test]
    fn a_crash_is_put_right_unless_somebody_was_faster() {
        let desk = Desk::new("speaker", &[("speaker", Place::Speaker, 0)]);
        let crashed = |desk: &Desk| {
            let mut level = Level::open(desk.clone(), file());
            level.raise();
            level.file.clone()
        };
        let mut level = Level::open(desk.clone(), crashed(&desk));
        assert!(level.is_raised());
        level.put_back();
        assert_eq!(desk.level("speaker").0, 0);

        // Between the crash and the new start somebody set the volume.
        let mut level = Level::open(desk.clone(), crashed(&desk));
        desk.with("speaker", |speaker| speaker.volumes = vec![percent(50); 2]);
        level.put_back();
        assert_eq!(desk.level("speaker").0, percent(50));
        assert!(!level.is_raised());

        // Rings on after the crash: the volume from before it counts.
        desk.with("speaker", |speaker| speaker.volumes = vec![percent(10); 2]);
        let mut level = Level::open(desk.clone(), crashed(&desk));
        level.raise();
        assert_eq!(desk.level("speaker").0, percent(80));
        level.put_back();
        assert_eq!(desk.level("speaker").0, percent(10));
    }

    #[test]
    fn no_sound_server_still_plays() {
        let desk = Desk(Rc::new(RefCell::new(None)));
        let mut level = Level::open(desk, file());
        assert_eq!(level.raise(), PLAIN);
        level.put_back();
    }

    #[test]
    fn knows_a_speaker_from_what_may_be_in_an_ear() {
        let sink = |port: Option<&str>, properties: Value| {
            json!({
                "name": "sink",
                "mute": false,
                "channel_map": "front-left,front-right",
                "volume": {
                    "front-right": {"value": 2},
                    "front-left": {"value": 1},
                },
                "active_port": port.map(|_| "out"),
                "ports": port.map_or(json!([]), |port| json!([
                    {"name": "other", "type": "HDMI", "availability": "available"},
                    {"name": "out", "type": port, "availability": "not available"},
                ])),
                "properties": properties,
            })
        };
        let place = |port, properties| place_of(&sink(port, properties));
        let hifi = json!({"device.profile.name": "HiFi: Speaker: sink"});
        assert_eq!(place(Some("Speaker"), hifi.clone()), Place::Speaker);
        assert_eq!(place(Some("Headphones"), hifi.clone()), EAR);
        assert_eq!(place(Some("Analog"), json!({"device.bus": "usb"})), EAR);
        assert_eq!(place(Some("Earpiece"), hifi), Place::Call);
        assert_eq!(
            place(
                Some("Speaker"),
                json!({"device.profile.name": "Voice Call: Speaker: sink"})
            ),
            Place::Call
        );
        assert_eq!(
            place(Some("Speaker"), json!({"device.api": "bluez5"})),
            BUDS
        );
        assert_eq!(
            place(None, json!({"device.form_factor": "speaker"})),
            Place::Speaker
        );
        assert_eq!(place(None, json!({})), EAR);

        let outputs = outputs_of(
            &json!({"default_sink_name": "sink"}),
            &json!([sink(Some("Speaker"), json!({}))]),
        )
        .unwrap();
        assert_eq!(outputs.default, "sink");
        assert_eq!(outputs.all[0].volumes, [1, 2], "in the channels' order");
        assert!(!outputs.all[0].ready);
    }
}
