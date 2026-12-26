//! The camera without a window, for a program that shows the picture itself:
//! Denial's shell reads a Wi-Fi network's QR code with it, also in the setup
//! of a new phone, where no app has a window. The network is joined from
//! here, so that its password is never handed on.
//!
//! What it says on standard output are records: a letter, the length of the
//! rest in four bytes, little-endian, and the rest.
//!
//! - `P` a picture: its width and height in two bytes each, then BGRA rows
//! - `N` a network, by name; the camera rests until it is asked something
//! - `X` the same, but for a network that cannot be joined with its code
//! - `O` a code that is of no network
//! - `J` the network is joined, and this is over
//! - `R` it is not, and why
//! - `F` the camera failed, and why
//! - `T` no one showed a network in time, and this is over
//!
//! On standard input it takes the lines `join`, for the network last said,
//! and `again`, to look for another; when that closes, this is over.

use std::io::{self, BufRead, Write};
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
use futures_lite::FutureExt;

use crate::codes::{Code, Join};
use crate::engine::{self, Command, Commands, Event};
use crate::wifi::{self, Refused};

/// The camera is not left on for longer when it shows no network.
const LOOK_FOR: Duration = Duration::from_secs(120);
/// Pictures are said this often at most,
const PICTURE_EVERY: Duration = Duration::from_millis(66);
/// and are made smaller until no side is longer.
const LONGEST: usize = 640;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Asked {
    Join,
    Again,
}

type Network = (String, Option<String>, Join);
type Joined = Receiver<Result<(), Refused>>;

enum Next {
    Camera(Event),
    Asked(Asked),
    Joined(Result<(), Refused>),
    Late,
    Over,
}

/// Reads codes until a network is joined or no one asks any more.
pub fn run() {
    let (commands, inbox) = engine::commands();
    let (sender, events) = async_channel::bounded(1);
    let (_recycle, recycled) = async_channel::bounded(1);
    let camera = std::thread::Builder::new()
        .name("camera".into())
        .spawn(move || engine::run(inbox, sender, recycled, true))
        .expect("camera thread");
    let (asks, asked) = async_channel::bounded(4);
    std::thread::Builder::new()
        .name("asked".into())
        .spawn(move || listen(io::stdin().lock(), &asks))
        .expect("asking thread");
    let join = |(name, password, join): Network| wifi::join(name, password, join);
    if let Err(error) = serve(io::stdout().lock(), &events, &asked, &commands, join, LOOK_FOR) {
        eprintln!("camera: no one takes what is read: {error}");
    }
    // Nothing more is taken from the camera thread, which must not wait.
    events.close();
    engine::end(&commands, camera, wifi::finish);
}

fn listen(input: impl BufRead, asks: &Sender<Asked>) {
    for line in input.lines().map_while(Result::ok) {
        let ask = match line.trim() {
            "join" => Asked::Join,
            "again" => Asked::Again,
            _ => continue,
        };
        if asks.send_blocking(ask).is_err() {
            return;
        }
    }
    asks.close();
}

fn serve(
    mut out: impl Write,
    events: &Receiver<Event>,
    asked: &Receiver<Asked>,
    commands: &Commands,
    join: impl Fn(Network) -> Joined,
    look_for: Duration,
) -> io::Result<()> {
    // Codes are read only while photos could be taken.
    let _ = commands.try_send(Command::Photos(true));
    let mut until = Some(Instant::now() + look_for);
    let mut last: Option<Instant> = None;
    // A network was said, or is being joined: codes seen meanwhile are not it.
    let mut found = false;
    let mut network: Option<Network> = None;
    let mut joining: Option<Joined> = None;
    loop {
        let next = futures_lite::future::block_on(
            async { asked.recv().await.map_or(Next::Over, Next::Asked) }
                .or(async {
                    match &joining {
                        Some(joined) => Next::Joined(joined.recv().await.unwrap_or(Err(wifi::NOT_TAKEN))),
                        None => std::future::pending().await,
                    }
                })
                .or(async {
                    match until {
                        Some(until) => {
                            async_io::Timer::at(until).await;
                            Next::Late
                        }
                        None => std::future::pending().await,
                    }
                })
                .or(async { events.recv().await.map_or(Next::Over, Next::Camera) }),
        );
        match next {
            Next::Over => return Ok(()),
            Next::Late => return say(&mut out, b'T', &[]),
            Next::Joined(Ok(())) => return say(&mut out, b'J', &[]),
            Next::Joined(Err(Refused(why))) => {
                joining = None;
                say(&mut out, b'R', denial_look::words::tr(why).as_bytes())?;
            }
            // One join at a time; it ends by itself.
            Next::Asked(_) if joining.is_some() => {}
            Next::Asked(Asked::Join) => {
                if let Some(network) = network.clone() {
                    joining = Some(join(network));
                }
            }
            Next::Asked(Asked::Again) => {
                (found, network) = (false, None);
                until = Some(Instant::now() + look_for);
                let _ = commands.try_send(Command::Hide(false));
            }
            Next::Camera(Event::Preview(picture)) if !found => {
                if last.is_none_or(|last| last.elapsed() >= PICTURE_EVERY) {
                    last = Some(Instant::now());
                    let size = picture.size(0);
                    if let Some(bgra) = picture.as_bytes(0) {
                        let (width, height) = (i32::from(size.width) as usize, i32::from(size.height) as usize);
                        say(&mut out, b'P', &smaller(bgra, width, height))?;
                    }
                }
            }
            Next::Camera(Event::Code(code)) if !found => match code {
                Code::Wifi { name, password, join } => {
                    found = true;
                    until = None;
                    let _ = commands.try_send(Command::Hide(true));
                    say(&mut out, if join.is_some() { b'N' } else { b'X' }, name.as_bytes())?;
                    network = join.map(|join| (name, password, join));
                }
                Code::Link { .. } | Code::Text(_) => say(&mut out, b'O', &[])?,
            },
            Next::Camera(Event::Failed(why)) if !found => say(&mut out, b'F', why.as_bytes())?,
            Next::Camera(_) => {}
        }
    }
}

fn say(out: &mut impl Write, kind: u8, rest: &[u8]) -> io::Result<()> {
    out.write_all(&[kind])?;
    out.write_all(&(rest.len() as u32).to_le_bytes())?;
    out.write_all(rest)?;
    out.flush()
}

/// The rest of a `P`: every so many pixels of a picture.
fn smaller(bgra: &[u8], width: usize, height: usize) -> Vec<u8> {
    let step = width.max(height).div_ceil(LONGEST).max(1);
    let (across, down) = (width / step, height / step);
    let mut rest = Vec::with_capacity(4 + across * down * 4);
    rest.extend((across as u16).to_le_bytes());
    rest.extend((down as u16).to_le_bytes());
    let pixels = bgra.as_chunks::<4>().0;
    for row in pixels.chunks_exact(width.max(1)).step_by(step).take(down) {
        rest.extend(row.iter().step_by(step).take(across).flatten());
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::Key;

    /// Has `serve` take `events` and what is `asked`, and gives what it said
    /// and the networks it joined.
    fn said(codes: &[&str], asked: &[Asked], answer: Result<(), Refused>) -> (Vec<(u8, String)>, Vec<Network>) {
        let (commands, _inbox) = engine::commands();
        let (events, taken) = async_channel::unbounded();
        let (asks, takes) = async_channel::unbounded();
        let joins = std::sync::Mutex::new(Vec::new());
        let mut out = Vec::new();
        std::thread::scope(|scope| {
            let serving = scope.spawn(|| {
                let join = |network: Network| {
                    joins.lock().unwrap().push(network);
                    let (done, joined) = async_channel::bounded(1);
                    done.try_send(answer).unwrap();
                    joined
                };
                serve(&mut out, &taken, &takes, &commands, join, Duration::from_secs(20)).unwrap();
            });
            for code in codes {
                events.send_blocking(Event::Code(Code::of(code))).unwrap();
            }
            for ask in asked {
                while !taken.is_empty() || !takes.is_empty() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                std::thread::sleep(Duration::from_millis(30));
                let _ = asks.send_blocking(*ask);
            }
            std::thread::sleep(Duration::from_millis(60));
            asks.close();
            serving.join().unwrap();
        });
        (records(&out), joins.into_inner().unwrap())
    }

    fn records(mut out: &[u8]) -> Vec<(u8, String)> {
        let mut records = Vec::new();
        while let [kind, a, b, c, d, rest @ ..] = out {
            let (text, more) = rest.split_at(u32::from_le_bytes([*a, *b, *c, *d]) as usize);
            records.push((*kind, String::from_utf8(text.to_vec()).unwrap()));
            out = more;
        }
        assert!(out.is_empty());
        records
    }

    const GUESTS: &str = "WIFI:T:WPA;S:Guests;P:long word;;";

    #[test]
    fn a_network_is_joined_once_asked_and_its_password_stays_here() {
        let (records, joins) = said(&["https://example.org", GUESTS, "WIFI:T:WPA;S:Other;P:long word;;"], &[], Ok(()));
        assert_eq!(records, [(b'O', String::new()), (b'N', "Guests".into())]);
        assert!(joins.is_empty());
        let (records, joins) = said(&[GUESTS], &[Asked::Join], Ok(()));
        assert_eq!(records, [(b'N', "Guests".into()), (b'J', String::new())]);
        let join = Join { key: Key::Psk, hidden: false };
        assert_eq!(joins, [("Guests".into(), Some("long word".into()), join)]);
    }

    #[test]
    fn a_refused_network_can_be_tried_again_and_another_looked_for() {
        let (records, joins) = said(&[GUESTS], &[Asked::Join, Asked::Join], Err(Refused("the password is wrong")));
        let kinds: Vec<u8> = records.iter().map(|(kind, _)| *kind).collect();
        assert_eq!((kinds.as_slice(), joins.len()), (b"NRR".as_slice(), 2));
        // Nothing is joined after `again`, before another is seen.
        let (_, joins) = said(&[GUESTS], &[Asked::Again, Asked::Join], Ok(()));
        assert!(joins.is_empty());
    }

    #[test]
    fn a_network_that_cannot_be_joined_is_said_as_such() {
        let (records, joins) = said(&["WIFI:T:WEP;S:Old;P:12345;;"], &[Asked::Join], Ok(()));
        assert_eq!(records, [(b'X', "Old".into())]);
        assert!(joins.is_empty());
    }

    #[test]
    fn the_camera_is_not_left_on() {
        let (commands, _inbox) = engine::commands();
        let (_events, taken) = async_channel::unbounded();
        let (_asks, takes) = async_channel::unbounded();
        let mut out = Vec::new();
        let never = |_: Network| unreachable!();
        serve(&mut out, &taken, &takes, &commands, never, Duration::from_millis(20)).unwrap();
        assert_eq!(records(&out), [(b'T', String::new())]);
    }

    #[test]
    fn only_what_is_known_is_heard() {
        let (asks, asked) = async_channel::unbounded();
        listen(io::Cursor::new("join\nnonsense\nagain\n"), &asks);
        assert_eq!(asked.recv_blocking(), Ok(Asked::Join));
        assert_eq!(asked.recv_blocking(), Ok(Asked::Again));
        assert!(asked.recv_blocking().is_err());
    }

    #[test]
    fn pictures_are_made_smaller() {
        let picture: Vec<u8> = (0..1000 * 700).flat_map(|at: u32| at.to_le_bytes()).collect();
        let rest = smaller(&picture, 1000, 700);
        assert_eq!(rest[..4], [500u16.to_le_bytes(), 350u16.to_le_bytes()].concat());
        assert_eq!(rest.len(), 4 + 500 * 350 * 4);
        // The second pixel of the second row said.
        assert_eq!(rest[4 + 501 * 4..][..4], 2002u32.to_le_bytes());
        assert_eq!(smaller(&picture[..32], 4, 2).len(), 36);
    }
}
