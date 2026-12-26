//! Posts a notification for every SMS dmail receives, as the default SMS app
//! does on Android; dmail itself never notifies. One notification per
//! conversation, showing its newest message under the contact's name. Tapping
//! it opens Messages on that conversation, in the running Messages if there is
//! one; its "Mark as read" action marks it read in dmail, and "Copy code",
//! which only an unlocked phone shows, copies a one-time code. A conversation
//! read or deleted anywhere takes its notification away.
//!
//! What came in while nobody listened, before this program started or dmail
//! came back, is told once, without a sound. A message that could not be sent
//! or delivered is told too; it is never sent again by itself. Started at
//! login by messages-notifier.service.

use denial_look::words::tr;
use std::collections::HashMap;
use std::io::Write;
use std::pin::pin;
use std::process::{Command, ExitCode, Stdio};

use denial_contacts::Contacts;
use futures_lite::{Stream, StreamExt, future};
use messages::app::AppProxy;
use messages::detect;
use messages::dmail::{ConversationRow, MessageRow, Messages1Proxy};
use messages::session;
use zbus::Connection;
use zbus::proxy;
use zbus::zvariant::Value;

#[proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Value<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;

    fn close_notification(&self, id: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    fn action_invoked(&self, id: u32, action_key: String) -> zbus::Result<()>;

    #[zbus(signal)]
    fn activation_token(&self, id: u32, activation_token: String) -> zbus::Result<()>;

    #[zbus(signal)]
    fn notification_closed(&self, id: u32, reason: u32) -> zbus::Result<()>;
}

enum Event {
    /// dmail started, or came back.
    Started,
    Received(String),
    /// A message this phone sent has a new state.
    Changed(u64, String),
    /// The conversation with this peer was read or deleted.
    Done(String),
    Invoked(u32, String),
    Token(u32, String),
    Closed(u32),
    /// The phone was locked (true) or unlocked.
    Locked(bool),
}

/// A notification this program posted.
#[derive(Clone, Debug, PartialEq)]
struct Posted {
    /// The conversation it opens; empty where it is not known.
    peer: String,
    about: About,
}

#[derive(Clone, Debug, PartialEq)]
enum About {
    /// New messages, the newest of which holds this one-time code.
    New(Option<String>),
    /// A message that did not get through.
    Failed,
}

/// How a notification comes.
#[derive(Clone, Copy, PartialEq)]
enum Manner {
    /// With sound, over what is on the screen.
    Aloud,
    /// Over what is on the screen, without a sound.
    Quiet,
    /// Only changes the one that is there.
    Update,
}

/// The conversations with something unread that nobody was told of: `told`
/// has the newest message told in each, by its time. dmail leaves blocked
/// senders out of `rows`.
fn untold<'a>(rows: &'a [ConversationRow], told: &HashMap<String, i64>) -> Vec<&'a str> {
    // Oldest first, so that the newest ends on top.
    rows.iter()
        .rev()
        .filter(|(peer, _, time, _, unread)| {
            *unread > 0 && told.get(peer).is_none_or(|told| told < time)
        })
        .map(|(peer, ..)| peer.as_str())
        .collect()
}

/// What to say when a sent message comes to `state`; None while all is well.
fn trouble(state: &str) -> Option<&'static str> {
    match state {
        "failed" => Some("Message not sent"),
        "undelivered" | "expired" => Some("Message not delivered"),
        _ => None,
    }
}

/// Whether the message `id` is one of `rows`, sent from here.
fn sent_in(rows: &[MessageRow], id: u64) -> bool {
    rows.iter().any(|row| row.0 == id && row.1)
}

/// What a notification for new messages offers: each action's key and name.
/// A code is only for whoever unlocked the phone.
fn actions(code: bool, unlocked: bool) -> Vec<&'static str> {
    let mut actions = vec!["default", tr("Open"), "read", tr("Mark as read")];
    if code && unlocked {
        actions.extend(["code", tr("Copy code")]);
    }
    actions
}

/// What a notification for new messages tells Denial beside its text. One
/// whose text holds a one-time code is sensitive: the lock screen says only
/// that it came.
fn hints(manner: Manner, sensitive: bool) -> HashMap<&'static str, Value<'static>> {
    let mut hints = HashMap::from([
        ("desktop-entry", Value::from(messages::app::NAME)),
        ("category", Value::from("im.received")),
    ]);
    match manner {
        Manner::Aloud => {}
        Manner::Quiet => drop(hints.insert("suppress-sound", true.into())),
        Manner::Update => drop(hints.insert("x-denial-alert", false.into())),
    }
    if sensitive {
        hints.insert("x-denial-sensitive", true.into());
    }
    hints
}

fn main() -> ExitCode {
    denial_look::words::register_chinese(messages::words::CHINESE);
    denial_look::words::register_german(messages::words::GERMAN, &[]);
    match future::block_on(run()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("messages-notifier: {error}");
            ExitCode::FAILURE
        }
    }
}

struct Notifier {
    dmail: Messages1Proxy<'static>,
    notifications: NotificationsProxy<'static>,
    app: AppProxy<'static>,
    /// What this program posted and is still there, by its id.
    posted: HashMap<u32, Posted>,
    /// The time of the newest message told in each conversation.
    told: HashMap<String, i64>,
    /// The phone is unlocked, for sure.
    unlocked: bool,
    /// There is a program to copy with.
    copies: bool,
    /// The activation token that came last, and for which notification.
    token: Option<(u32, String)>,
}

async fn run() -> zbus::Result<()> {
    let system = Connection::system().await?;
    let session = Connection::session().await?;
    let mut notifier = Notifier {
        dmail: Messages1Proxy::new(&system).await?,
        notifications: NotificationsProxy::new(&session).await?,
        app: AppProxy::new(&session).await?,
        posted: HashMap::new(),
        told: HashMap::new(),
        unlocked: false,
        copies: on_path("wl-copy"),
        token: None,
    };
    let logind = session::graphical(&system).await;
    if let Err(error) = &logind {
        eprintln!("messages-notifier: the session's lock: {error}");
    }
    let mut events = pin!(notifier.events(logind.ok()).await?);
    // What came in before anyone listened.
    notifier.catch_up().await;
    while let Some(event) = events.next().await {
        notifier.take(event).await;
    }
    Ok(())
}

impl Notifier {
    /// Everything there is to hear, as one stream.
    async fn events(
        &self,
        logind: Option<session::SessionProxy<'static>>,
    ) -> zbus::Result<impl Stream<Item = Event> + use<>> {
        let (dmail, notifications) = (&self.dmail, &self.notifications);
        let started = (dmail.inner().receive_owner_changed().await?)
            .filter_map(|owner| owner.map(|_| Event::Started));
        let received = (dmail.receive_message_received().await?)
            .filter_map(|signal| Some(Event::Received(signal.args().ok()?.peer().clone())));
        let changed = dmail.receive_message_changed().await?.filter_map(|signal| {
            let args = signal.args().ok()?;
            Some(Event::Changed(*args.id(), args.state().clone()))
        });
        let read = (dmail.receive_conversation_read().await?)
            .filter_map(|signal| Some(Event::Done(signal.args().ok()?.peer().clone())));
        let deleted = (dmail.receive_conversation_deleted().await?)
            .filter_map(|signal| Some(Event::Done(signal.args().ok()?.peer().clone())));
        let invoked = (notifications.receive_action_invoked().await?).filter_map(|signal| {
            let args = signal.args().ok()?;
            Some(Event::Invoked(*args.id(), args.action_key().clone()))
        });
        let tokens = (notifications.receive_activation_token().await?).filter_map(|signal| {
            let args = signal.args().ok()?;
            Some(Event::Token(*args.id(), args.activation_token().clone()))
        });
        let closed = (notifications.receive_notification_closed().await?)
            .filter_map(|signal| Some(Event::Closed(*signal.args().ok()?.id())));
        // Says how it is now first. Without it the phone counts as locked.
        let locked = match logind {
            Some(logind) => logind
                .receive_locked_hint_changed()
                .await
                .then(|change| async move { Event::Locked(change.get().await.unwrap_or(true)) })
                .boxed(),
            None => futures_lite::stream::pending().boxed(),
        };
        // An activation token comes just before its action.
        Ok(tokens
            .or(invoked)
            .or(locked)
            .or(started)
            .or(received)
            .or(changed)
            .or(read)
            .or(deleted)
            .or(closed))
    }

    async fn take(&mut self, event: Event) {
        match event {
            Event::Started => self.catch_up().await,
            Event::Received(peer) => self.tell(&peer, Manner::Aloud).await,
            Event::Changed(id, state) => {
                if let Some(title) = trouble(&state)
                    && let Err(error) = self.tell_trouble(id, title).await
                {
                    eprintln!("messages-notifier: notifying: {error}");
                }
            }
            Event::Done(peer) => {
                let done: Vec<u32> = (self.posted.iter())
                    .filter(|(_, posted)| posted.peer == peer)
                    .map(|(&id, _)| id)
                    .collect();
                for id in done {
                    self.posted.remove(&id);
                    if let Err(error) = self.notifications.close_notification(id).await {
                        eprintln!("messages-notifier: closing a notification: {error}");
                    }
                }
            }
            // Denial sends the token just before the action.
            Event::Token(id, value) => self.token = Some((id, value)),
            // Denial closes the notification after an action.
            Event::Invoked(id, action) => {
                if let Some(posted) = self.posted.remove(&id) {
                    self.invoked(id, posted, &action).await;
                }
            }
            Event::Closed(id) => {
                self.posted.remove(&id);
            }
            Event::Locked(locked) => {
                if self.unlocked == !locked {
                    return;
                }
                self.unlocked = !locked;
                // The codes' buttons come and go with it.
                let codes: Vec<String> = (self.posted.values())
                    .filter(|posted| matches!(posted.about, About::New(Some(_))))
                    .map(|posted| posted.peer.clone())
                    .collect();
                for peer in codes {
                    self.tell(&peer, Manner::Update).await;
                }
            }
        }
    }

    async fn invoked(&mut self, id: u32, posted: Posted, action: &str) {
        match (action, posted.about) {
            ("default", _) => {
                let token = self.token.take().filter(|(for_id, _)| *for_id == id);
                open_messages(&self.app, &posted.peer, token.map(|(_, token)| token)).await;
            }
            ("read", _) => {
                if let Err(error) = self.dmail.mark_read(&posted.peer).await {
                    eprintln!("messages-notifier: marking read: {error}");
                }
            }
            // Pressed as the phone locked: not for whoever holds it now.
            ("code", About::New(Some(code))) if self.unlocked => copy(code),
            _ => {}
        }
    }

    /// Tells of what is unread and nobody was told of, quietly.
    async fn catch_up(&mut self) {
        let rows = match self.dmail.list_conversations().await {
            Ok(rows) => rows,
            // It tells when it is there.
            Err(error) => return eprintln!("messages-notifier: dmail: {error}"),
        };
        for peer in untold(&rows, &self.told) {
            self.tell(peer, Manner::Quiet).await;
        }
    }

    async fn tell(&mut self, peer: &str, manner: Manner) {
        if let Err(error) = self.post(peer, manner).await {
            eprintln!("messages-notifier: notifying: {error}");
        }
    }

    /// Shows the conversation's newest message, in place of its last
    /// notification, under the contact's name when the number has one.
    async fn post(&mut self, peer: &str, manner: Manner) -> zbus::Result<()> {
        let newest = self.dmail.list_messages(peer, 0, 1).await?;
        let newest = newest.first();
        let text = newest.map(|m| m.2.clone()).unwrap_or_default();
        let name = name(peer);
        // The language too: the user may have changed it since.
        denial_look::words::load();
        let code = detect::code(&text);
        // Also when there is nothing to copy it with.
        let hints = hints(manner, code.is_some());
        let code = code.filter(|_| self.copies);
        // A message with no text came with attachments (MMS): say what.
        let text = match newest {
            Some(m) if text.is_empty() => {
                let parts = self.dmail.list_parts(m.0).await.unwrap_or_default();
                if parts.iter().any(|p| p.0.starts_with("image/")) {
                    tr("Picture").to_owned()
                } else {
                    tr("Attachment").to_owned()
                }
            }
            _ => text,
        };
        let replaces = (self.posted.iter())
            .find(|(_, posted)| posted.peer == peer && posted.about != About::Failed)
            .map_or(0, |(&id, _)| id);
        let id = self
            .notifications
            .notify(
                tr("Messages"),
                replaces,
                "internet-mail",
                &name,
                &text,
                &actions(code.is_some(), self.unlocked),
                hints,
                -1,
            )
            .await?;
        self.posted.remove(&replaces);
        self.posted.insert(
            id,
            Posted {
                peer: peer.to_owned(),
                about: About::New(code),
            },
        );
        if let Some(message) = newest {
            self.told.insert(peer.to_owned(), message.3);
        }
        Ok(())
    }

    /// Says that message `id` did not get through, `title`, and to whom.
    async fn tell_trouble(&mut self, id: u64, title: &'static str) -> zbus::Result<()> {
        let peer = self.recipient(id).await.unwrap_or_default();
        denial_look::words::load();
        let to = match peer.as_str() {
            "" => tr("Open Messages to try again").to_owned(),
            peer => name(peer),
        };
        let hints = HashMap::from([
            ("desktop-entry", Value::from(messages::app::NAME)),
            ("category", Value::from("im.error")),
        ]);
        let id = self
            .notifications
            .notify(
                tr("Messages"),
                0,
                "internet-mail",
                tr(title),
                &to,
                &["default", tr("Open")],
                hints,
                -1,
            )
            .await?;
        let about = About::Failed;
        self.posted.insert(id, Posted { peer, about });
        Ok(())
    }

    /// Whom message `id` went to: dmail names only the message. It is among
    /// the newest of the conversations used last.
    async fn recipient(&self, id: u64) -> Option<String> {
        const CONVERSATIONS: usize = 10;
        const MESSAGES: u32 = 20;
        let rows = self.dmail.list_conversations().await.ok()?;
        for (peer, ..) in rows.into_iter().take(CONVERSATIONS) {
            let messages = self.dmail.list_messages(&peer, 0, MESSAGES).await;
            if messages.is_ok_and(|messages| sent_in(&messages, id)) {
                return Some(peer);
            }
        }
        None
    }
}

/// The contact's name when `peer` has one. Read afresh each time: messages
/// are rare and the folder can change.
fn name(peer: &str) -> String {
    let contacts = Contacts::folder().map(|folder| Contacts::load(&folder));
    contacts
        .as_ref()
        .and_then(|contacts| Some(contacts.all()[contacts.find(peer)?].name.clone()))
        .unwrap_or_else(|| peer.to_owned())
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// Puts `code` on the clipboard. wl-copy leaves a process behind that holds
/// it until something else is copied.
fn copy(code: String) {
    let copying = Command::new("wl-copy")
        .args(["--type", "text/plain;charset=utf-8"])
        .stdin(Stdio::piped())
        .spawn();
    match copying {
        // Reaped on its own thread so it never lingers as a zombie.
        Ok(mut child) => drop(std::thread::spawn(move || {
            if let Some(mut input) = child.stdin.take() {
                let _ = input.write_all(code.as_bytes());
            }
            child.wait()
        })),
        Err(error) => eprintln!("messages-notifier: copying: {error}"),
    }
}

/// Shows the conversation with `peer` in the running Messages, or starts
/// Messages next to this program on it. Either way the activation token
/// raises the window.
async fn open_messages(app: &AppProxy<'_>, peer: &str, token: Option<String>) {
    let token = token.unwrap_or_default();
    match app.open(peer, &token).await {
        Ok(()) => return,
        Err(zbus::Error::MethodError(name, ..))
            if name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown" => {}
        Err(error) => return eprintln!("messages-notifier: opening Messages: {error}"),
    }
    let app = match std::env::current_exe() {
        Ok(exe) => exe.with_file_name("messages"),
        Err(error) => return eprintln!("messages-notifier: {error}"),
    };
    let mut command = Command::new(&app);
    if !peer.is_empty() {
        command.arg(peer);
    }
    if !token.is_empty() {
        command.env("XDG_ACTIVATION_TOKEN", token);
    }
    match command.spawn() {
        // Reaped on its own thread so it never lingers as a zombie.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(error) => eprintln!("messages-notifier: {}: {error}", app.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(peer: &str, time: i64, unread: u32) -> ConversationRow {
        (peer.to_owned(), "Hello".to_owned(), time, false, unread)
    }

    #[test]
    fn what_came_unheard_is_told_once() {
        let rows = [row("3", 30, 1), row("2", 20, 0), row("1", 10, 2)];
        let mut told = HashMap::new();
        assert_eq!(untold(&rows, &told), ["1", "3"], "oldest first");
        // Told, also when swiped away since: not again when dmail restarts.
        told.insert("3".to_owned(), 30);
        assert_eq!(untold(&rows, &told), ["1"]);
        // A newer one is news.
        told.insert("3".to_owned(), 29);
        assert_eq!(untold(&rows, &told), ["1", "3"]);
    }

    #[test]
    fn only_what_did_not_get_through_is_trouble() {
        assert_eq!(trouble("failed"), Some("Message not sent"));
        assert_eq!(trouble("undelivered"), Some("Message not delivered"));
        assert_eq!(trouble("expired"), Some("Message not delivered"));
        for fine in ["sending", "sent", "delivered", "received"] {
            assert_eq!(trouble(fine), None);
        }
    }

    #[test]
    fn a_message_belongs_where_it_was_sent() {
        let message = |id, outgoing| (id, outgoing, String::new(), 0, String::new());
        let rows = [message(7, true), message(6, false)];
        assert!(sent_in(&rows, 7));
        assert!(!sent_in(&rows, 6));
        assert!(!sent_in(&rows, 5));
    }

    #[test]
    fn a_code_is_copied_from_an_unlocked_phone_only() {
        assert!(actions(true, true).contains(&"code"));
        assert!(!actions(true, false).contains(&"code"));
        assert!(!actions(false, true).contains(&"code"));
    }

    #[test]
    fn a_code_is_sensitive_however_it_comes() {
        for manner in [Manner::Aloud, Manner::Quiet, Manner::Update] {
            let code = hints(manner, true);
            assert_eq!(code.get("x-denial-sensitive"), Some(&Value::from(true)));
            assert!(!hints(manner, false).contains_key("x-denial-sensitive"));
            assert_eq!(code.get("category"), Some(&Value::from("im.received")));
        }
        assert!(hints(Manner::Quiet, true).contains_key("suppress-sound"));
        assert!(hints(Manner::Update, true).contains_key("x-denial-alert"));
    }

    #[test]
    fn its_words_are_in_both_tables() {
        for said in [
            "Copy code",
            "Message not sent",
            "Message not delivered",
            "Open Messages to try again",
        ] {
            for table in [messages::words::GERMAN, messages::words::CHINESE] {
                assert!(table.iter().any(|(each, _)| *each == said), "{said}");
            }
        }
    }
}
