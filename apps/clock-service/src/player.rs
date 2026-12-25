//! Plays the tones, in a thread of its own: the daemon's loop waits for
//! other services, and an alarm must sound whatever they do.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use denial_clock::audio::synthesize_wav;
use denial_clock::model::AlarmTone;

use crate::output::{Level, Mixer, Voice};

/// How often a playing tone is looked after.
const STEP: Duration = Duration::from_millis(60);
/// How often the outputs are, as headphones come and go.
const OUTPUTS: Duration = Duration::from_secs(2);
/// The pause after a player that failed, as while PipeWire starts.
const RETRY: Duration = Duration::from_millis(500);
/// How long the daemon waits for silence.
const STOPPED: Duration = Duration::from_secs(1);
/// The pause between tries to put back the volume a crash left raised, and
/// how many there are: after a boot the outputs take a while to appear.
const PUT_BACK: Duration = Duration::from_secs(5);
const PUT_BACK_TRIES: u32 = 24;

enum Job {
    Ring {
        tone: AlarmTone,
        gradual: bool,
    },
    Preview(AlarmTone),
    /// Falls silent, puts the volume back and says so.
    Stop(Sender<()>),
}

/// The thread that plays.
pub struct Player {
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    /// Keeps the tones it makes in `tones`. `level` raises the outputs while
    /// one plays. `preview_over` is called when a preview has played.
    pub fn start<M: Mixer + Send + 'static>(
        tones: PathBuf,
        level: Level<M>,
        preview_over: impl Fn() + Send + 'static,
    ) -> Self {
        let (jobs, taken) = mpsc::channel();
        let _ = std::fs::create_dir_all(&tones);
        let desk = Desk {
            jobs: taken,
            tones,
            level,
            playing: None,
            put_back_tries: PUT_BACK_TRIES,
            preview_over: Box::new(preview_over),
        };
        let thread = std::thread::Builder::new()
            .name("alarm-sound".into())
            .spawn(move || desk.run())
            .ok();
        Self {
            jobs: Some(jobs),
            thread,
        }
    }

    /// Plays `tone` over and over until `stop`.
    pub fn ring(&self, tone: AlarmTone, gradual: bool) {
        self.give(Job::Ring { tone, gradual });
    }

    /// Plays `tone` once, as loud as it would ring.
    pub fn preview(&self, tone: AlarmTone) {
        self.give(Job::Preview(tone));
    }

    /// Returns once the volume is back, so that music that plays on does not
    /// start at the alarm's, or after `STOPPED` at the latest.
    pub fn stop(&self) {
        let (stopped, waits) = mpsc::channel();
        self.give(Job::Stop(stopped));
        let _ = waits.recv_timeout(STOPPED);
    }

    fn give(&self, job: Job) {
        if let Some(jobs) = &self.jobs
            && jobs.send(job).is_err()
        {
            eprintln!("denial-clockd: the thread that plays is gone");
        }
    }
}

impl Drop for Player {
    /// Falls silent and puts the volume back.
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// What plays now.
struct Playing {
    file: PathBuf,
    /// What plays after `file`, over and over; None for a preview.
    then: Option<PathBuf>,
    voices: Vec<Voice>,
    /// A process for each voice. The first one's end is the tone's.
    processes: Vec<Child>,
    outputs_seen: Instant,
    retry_at: Option<Instant>,
}

impl Playing {
    fn silence(&mut self) {
        for mut process in self.processes.drain(..) {
            let _ = process.kill();
            let _ = process.wait();
        }
    }

    fn sound(&mut self) {
        self.silence();
        self.processes = self
            .voices
            .iter()
            .filter_map(|voice| play(&self.file, voice))
            .collect();
        self.retry_at = self.processes.is_empty().then(|| Instant::now() + RETRY);
    }
}

struct Desk<M> {
    jobs: Receiver<Job>,
    tones: PathBuf,
    level: Level<M>,
    playing: Option<Playing>,
    put_back_tries: u32,
    preview_over: Box<dyn Fn() + Send>,
}

impl<M: Mixer> Desk<M> {
    fn run(mut self) {
        loop {
            let job = if self.playing.is_some() {
                self.jobs.recv_timeout(STEP)
            } else if self.level.is_raised() && self.put_back_tries > 0 {
                self.jobs.recv_timeout(PUT_BACK)
            } else {
                self.jobs.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match job {
                Ok(Job::Ring { tone, gradual }) => {
                    let steady = self.tone(tone, false, false);
                    let rising = gradual.then(|| self.tone(tone, true, false)).flatten();
                    if let Some(steady) = steady {
                        self.begin(rising.unwrap_or_else(|| steady.clone()), Some(steady));
                    }
                }
                Ok(Job::Preview(tone)) => match self.tone(tone, false, true) {
                    Some(tone) => self.begin(tone, None),
                    None => (self.preview_over)(),
                },
                Ok(Job::Stop(stopped)) => {
                    self.end();
                    let _ = stopped.send(());
                }
                Err(RecvTimeoutError::Timeout) if self.playing.is_some() => self.step(),
                Err(RecvTimeoutError::Timeout) => {
                    self.put_back_tries -= 1;
                    self.level.put_back();
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.end();
                    return;
                }
            }
        }
    }

    fn begin(&mut self, file: PathBuf, then: Option<PathBuf>) {
        if let Some(mut before) = self.playing.take() {
            before.silence();
        }
        let mut playing = Playing {
            file,
            then,
            voices: self.level.raise(),
            processes: Vec::new(),
            outputs_seen: Instant::now(),
            retry_at: None,
        };
        playing.sound();
        self.playing = Some(playing);
    }

    fn end(&mut self) {
        if let Some(mut playing) = self.playing.take() {
            playing.silence();
            self.level.put_back();
        }
    }

    fn step(&mut self) {
        let Some(playing) = self.playing.as_mut() else {
            return;
        };
        let now = Instant::now();
        if now.duration_since(playing.outputs_seen) >= OUTPUTS {
            playing.outputs_seen = now;
            let voices = self.level.raise();
            if voices != playing.voices {
                playing.voices = voices;
                playing.sound();
                return;
            }
        }
        if let Some(at) = playing.retry_at {
            if now >= at {
                playing.sound();
            }
            return;
        }
        let ended = match playing.processes.first_mut().map(Child::try_wait) {
            Some(Ok(None)) => return,
            Some(Ok(Some(status))) => status.success(),
            Some(Err(_)) | None => false,
        };
        if !ended {
            playing.silence();
            playing.retry_at = Some(now + RETRY);
        } else if let Some(then) = &playing.then {
            playing.file = then.clone();
            playing.sound();
        } else {
            self.end();
            (self.preview_over)();
        }
    }

    /// The file of `tone`, made on first use.
    fn tone(&self, tone: AlarmTone, gradual: bool, preview: bool) -> Option<PathBuf> {
        let kind = if preview {
            "preview"
        } else if gradual {
            "ramp"
        } else {
            "full"
        };
        let path = self.tones.join(format!("{}-{kind}.wav", tone.id()));
        if !path.exists() {
            let wav = synthesize_wav(tone, gradual, preview);
            let tmp = path.with_extension("wav.tmp");
            let made = std::fs::write(&tmp, &wav).and_then(|()| std::fs::rename(&tmp, &path));
            if let Err(error) = made {
                eprintln!("denial-clockd: writing {}: {error}", path.display());
                return None;
            }
        }
        Some(path)
    }
}

/// Starts playing `file`, with whatever plays sound here.
fn play(file: &Path, voice: &Voice) -> Option<Child> {
    let quiet = |command: &mut Command| {
        command
            .arg(file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    };
    // PipeWire's own player. WirePlumber remembers volume, mute and output of
    // every kind of stream; one alarm somebody turned down or muted must not
    // decide about the next.
    let mut command = Command::new("pw-play");
    command
        .args(["--media-role=Alarm", "-P"])
        .arg(concat!(
            r#"{ "application.name": "Clock", "application.id": "org.denialwm.Clock","#,
            r#" "media.name": "Alarm", "state.restore-props": "false","#,
            r#" "state.restore-target": "false" }"#
        ))
        .arg(format!("--volume={:.4}", voice.gain));
    if let Some(output) = &voice.output {
        command.arg(format!("--target={output}"));
    }
    if let Ok(child) = quiet(&mut command) {
        return Some(child);
    }
    // PulseAudio's player, whose volume is the cube root of the amplitude.
    let mut command = Command::new("paplay");
    command
        .args(["--property=media.role=alarm", "--client-name=Clock"])
        .arg(format!(
            "--volume={}",
            (voice.gain.cbrt() * 65_536.0) as u32
        ));
    if let Some(output) = &voice.output {
        command.arg(format!("--device={output}"));
    }
    if let Ok(child) = quiet(&mut command) {
        return Some(child);
    }
    // ALSA's, which only knows one output.
    if voice.output.is_some() {
        return None;
    }
    quiet(Command::new("aplay").arg("-q")).ok()
}
