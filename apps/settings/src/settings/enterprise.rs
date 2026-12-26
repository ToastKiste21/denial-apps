//! The sign-in form of an 802.1X network, as Android's: the method and its
//! second phase, the check of the server's certificate and its domain, who
//! signs in and the password, or for TLS the user's certificate and key. It
//! makes a new network, or changes how a saved one signs in. Other programs
//! open it as the page `wifi-enterprise:<the name's bytes in hex>`.
//!
//! The passwords stay in their fields, and nowhere else, until Connect or
//! Save takes them out for NetworkManager, or the form is left. They never
//! show as typed: a field that shows its text tells the keyboard it holds
//! ordinary words, which a keyboard may learn.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use denial_look::mobile::TOUCH;
use denial_look::words::fill;
use denial_look_gpui::input::TextInput;
use denial_look_gpui::{Icon, color, control_radius, island, say, solid};
use gpui::{
    Context, Div, Entity, Focusable, PathPromptOptions, SharedString, Stateful, Window, div,
    prelude::*, px,
};

use super::parts::{Fill, ROW_PAD};
use super::{Dialog, Layer, Screen, Settings};
use crate::wifi::eap::{self, Authority, Cert, Eap, EapSecrets, Holds, Method};
use crate::wifi::{self, Manager, Security};

/// The kinds of 802.1X network a hidden one can be: 192-bit or not.
const SECURITIES: [(bool, &str); 2] = [
    (false, "WPA/WPA2/WPA3 Enterprise"),
    (true, "WPA3 Enterprise 192-bit"),
];

/// The network a sign-in form is for: the bytes of its name, whether it
/// is a hidden one whose name is typed, and the saved network it changes
/// when it was opened from one; else the saved network of the name is
/// looked up.
pub(super) type Target = (Vec<u8>, bool, Option<SharedString>);

/// The sign-in form's state, beside its text fields in `Settings`.
#[derive(Default)]
pub(super) struct EnterpriseForm {
    /// The network it is for; None while there is no form.
    target: Option<Target>,
    /// Read against the saved networks, once Wi-Fi is read.
    resolved: bool,
    /// The saved network it changes, by `wifi::Saved::id`; None for a new
    /// one.
    saved: Option<String>,
    /// What is picked; the typed fields are filled in at Connect.
    eap: Eap,
    /// The saved network has a password, kept while no new one is typed.
    password_kept: bool,
    /// Why the last try failed.
    error: Option<&'static str>,
    /// Signing in or saving, until it is done.
    busy: bool,
}

/// What a file is chosen for.
#[derive(Clone, Copy)]
enum Wanted {
    Authority,
    Certificate,
    Key,
}

impl Wanted {
    fn title(self) -> &'static str {
        match self {
            Wanted::Authority => "Choose a CA certificate file",
            Wanted::Certificate | Wanted::Key => "Choose a user certificate and its private key",
        }
    }
}

/// The CA certificate choices, as the picker lists them.
#[derive(Clone, Copy, PartialEq)]
enum Check {
    System,
    File,
    Unchecked,
    Embedded,
}

impl Check {
    fn of(authority: &Authority) -> Check {
        match authority {
            Authority::System => Check::System,
            Authority::File(_) => Check::File,
            Authority::Unchecked => Check::Unchecked,
            Authority::Embedded => Check::Embedded,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Check::System => "Use system certificates",
            Check::File => "Certificate file",
            Check::Unchecked => "Do not validate",
            Check::Embedded => "Embedded certificate",
        }
    }
}

/// What the form and the network's page say where the server's
/// certificate is checked, but not its name.
pub(super) const NAME_UNCHECKED: &str = "Without a domain, the server's name is not checked.";

/// The anonymous identity to take for `identity`: anonymous at its realm,
/// so the network still finds the sign-in server.
fn anonymous_for(identity: &str) -> String {
    match identity.trim().rsplit_once('@') {
        Some((_, realm)) if !realm.is_empty() && !realm.chars().any(char::is_whitespace) => {
            format!("anonymous@{realm}")
        }
        _ => "anonymous".to_owned(),
    }
}

/// The last part of a path: what a row shows of a file.
fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// How the server's certificate is checked, for the network's page.
pub(super) fn validation(eap: &Eap) -> String {
    match &eap.authority {
        Authority::System if eap.domain.is_empty() => say("Use system certificates").to_string(),
        Authority::System => fill("System certificates, {domain}", &[("domain", &eap.domain)]),
        Authority::File(path) => fill("Certificate file {name}", &[("name", &file_name(path))]),
        Authority::Embedded => say("Embedded certificate").to_string(),
        Authority::Unchecked => say("Not validated").to_string(),
    }
}

impl Settings {
    /// Opens the sign-in form of the network named `ssid`, or of a hidden
    /// one whose name is typed there; `saved` is the saved network it
    /// changes, `from` the saved network's screen Back goes to, `error` why
    /// the last try failed.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn open_enterprise(
        &mut self,
        ssid: Vec<u8>,
        hidden: bool,
        saved: Option<SharedString>,
        from: Option<SharedString>,
        error: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = (ssid.clone(), hidden, saved.clone());
        if self.enterprise.target.as_ref() != Some(&target) {
            self.start_enterprise(target, cx);
        }
        self.enterprise.error = error;
        let screen = Screen::Enterprise {
            ssid,
            hidden,
            saved,
            from,
        };
        self.open(screen, window, cx);
        cx.notify();
    }

    /// A fresh form for `target`, its fields empty; a hidden network's name
    /// stays as the hidden network dialog left it.
    fn start_enterprise(&mut self, target: Target, cx: &mut Context<Self>) {
        self.enterprise = EnterpriseForm {
            target: Some(target),
            ..EnterpriseForm::default()
        };
        self.clear_enterprise_secrets(cx);
        for field in [&self.eap_identity, &self.eap_anonymous, &self.eap_domain] {
            field.update(cx, |input, cx| input.clear(cx));
        }
        self.settle_enterprise(cx);
    }

    /// Follows the shown screen: a form for the network it shows, and none,
    /// its passwords gone, once it is left.
    pub(super) fn follow_enterprise(&mut self, cx: &mut Context<Self>) {
        let shown = match &self.screen {
            Screen::Enterprise {
                ssid,
                hidden,
                saved,
                ..
            } => Some((ssid.clone(), *hidden, saved.clone())),
            _ => None,
        };
        match shown {
            Some(target) if self.enterprise.target.as_ref() != Some(&target) => {
                self.start_enterprise(target, cx)
            }
            Some(_) => self.settle_enterprise(cx),
            None if self.enterprise.target.is_some() => {
                self.enterprise = EnterpriseForm::default();
                self.clear_enterprise_secrets(cx);
            }
            None => {}
        }
    }

    /// Reads the form's network against Wi-Fi once Wi-Fi is read: the saved
    /// network it was opened from is changed, or else the saved network of
    /// its name, the one the phone is on first; else a new one made,
    /// 192-bit when its access point offers nothing else.
    pub(super) fn settle_enterprise(&mut self, cx: &mut Context<Self>) {
        let Some((ssid, hidden, wanted)) = self.enterprise.target.clone() else {
            return;
        };
        if self.enterprise.resolved || !self.wifi.read {
            return;
        }
        let state = &self.wifi.state;
        let named = |saved: &&wifi::Saved| {
            !hidden && saved.ssid == ssid && saved.security == Security::Enterprise
        };
        let current = state
            .current
            .as_ref()
            .and_then(|current| current.saved.as_deref());
        let saved = wanted
            .and_then(|id| state.saved(&id))
            .filter(named)
            .or_else(|| {
                state
                    .saved
                    .iter()
                    .filter(named)
                    .find(|saved| Some(saved.id.as_str()) == current)
            })
            .or_else(|| state.saved.iter().find(named));
        let form = &mut self.enterprise;
        form.resolved = true;
        let (password, key) = match saved {
            Some(saved) => {
                form.saved = Some(saved.id.clone());
                form.eap = saved.eap.clone().unwrap_or_default();
                form.password_kept = form.eap.password_kept;
                let password = if form.password_kept {
                    "Unchanged"
                } else {
                    "Password"
                };
                let key = if form.eap.key_locked {
                    "Unchanged"
                } else {
                    "Optional"
                };
                (password, key)
            }
            None => {
                form.saved = None;
                form.eap = Eap::default();
                form.eap.set_suite_b(
                    !hidden
                        && state.networks.iter().any(|network| {
                            network.ssid == ssid
                                && network.security == Security::Enterprise
                                && network.suite_b_only
                        }),
                );
                form.password_kept = false;
                ("Password", "Optional")
            }
        };
        let eap = form.eap.clone();
        for (field, text) in [
            (&self.eap_identity, eap.identity),
            (&self.eap_anonymous, eap.anonymous),
            (&self.eap_domain, eap.domain),
        ] {
            field.update(cx, |input, cx| input.set_text(text, cx));
        }
        self.eap_password
            .update(cx, |input, cx| input.set_placeholder(password, cx));
        self.eap_key_password
            .update(cx, |input, cx| input.set_placeholder(key, cx));
        cx.notify();
    }

    /// Empties the form's password fields, which stay hidden.
    pub(super) fn clear_enterprise_secrets(&mut self, cx: &mut Context<Self>) {
        for field in [&self.eap_password, &self.eap_key_password] {
            field.update(cx, |input, cx| {
                input.clear(cx);
                input.set_secret(true, cx);
            });
        }
    }

    /// The screen's title: the network's name, as the saved network the
    /// form changes has it.
    pub(super) fn enterprise_title(&self, ssid: &[u8], hidden: bool) -> SharedString {
        if hidden {
            return "Hidden network".into();
        }
        let state = &self.wifi.state;
        self.enterprise
            .saved
            .as_deref()
            .and_then(|id| state.saved(id))
            .filter(|saved| saved.ssid == ssid)
            .map_or_else(
                || String::from_utf8_lossy(ssid).into_owned(),
                |saved| saved.name.clone(),
            )
            .into()
    }

    /// What is picked, with what the text fields hold.
    fn typed_eap(&self, cx: &Context<Self>) -> Eap {
        let mut eap = self.enterprise.eap.clone();
        eap.identity = self.eap_identity.read(cx).text().to_owned();
        eap.anonymous = self.eap_anonymous.read(cx).text().trim().to_owned();
        eap.domain = self.eap_domain.read(cx).text().trim().to_owned();
        eap
    }

    /// What the form still needs before it can sign in, the first of it.
    fn enterprise_missing(&self, cx: &Context<Self>) -> Option<&'static str> {
        let form = &self.enterprise;
        let hidden = form.target.as_ref().is_some_and(|(_, hidden, _)| *hidden);
        let name = hidden.then(|| self.hidden_name.read(cx).text());
        let password = !self.eap_password.read(cx).text().is_empty();
        eap::missing(&self.typed_eap(cx), password, form.password_kept, name)
    }

    /// The form's screen: the network, the method, the server's check, who
    /// signs in, and Cancel with Connect or Save.
    pub(super) fn enterprise_screen(&self, layer: Layer, cx: &mut Context<Self>) -> Vec<Div> {
        let wifi = &self.wifi;
        if !wifi.read {
            return Vec::new();
        }
        if wifi.link.as_ref().map(wifi::Link::manager) != Some(Manager::NetworkManager) {
            return vec![self.missing(
                Icon::Lock,
                "Enterprise sign-in",
                wifi::Failure::NeedsNetworkManager.label(),
            )];
        }
        let form = &self.enterprise;
        if !form.resolved {
            return Vec::new();
        }
        let live = layer.live() && !form.busy;
        vec![
            self.enterprise_network(live, cx),
            self.enterprise_method(live, cx),
            self.enterprise_server(live, cx),
            self.enterprise_person(live, cx),
            self.enterprise_answers(layer.live(), cx),
        ]
    }

    /// The network and its kind: a hidden one's name and kind to type and
    /// pick. Why the last try failed under them.
    fn enterprise_network(&self, live: bool, cx: &mut Context<Self>) -> Div {
        let form = &self.enterprise;
        let hidden = form.target.as_ref().is_some_and(|(_, hidden, _)| *hidden);
        let kind = SECURITIES[usize::from(form.eap.suite_b)].1;
        let part = if hidden {
            let picked = usize::from(form.eap.suite_b);
            let security = self
                .row("eap-security", None, "Security", None, (false, true))
                .child(self.value(kind))
                .child(self.chevron());
            let security = self.live(security, live, cx, move |this, _, cx| {
                this.show(
                    Dialog::Pick {
                        title: "Security".into(),
                        options: SECURITIES
                            .iter()
                            .map(|(_, label)| (*label).into())
                            .collect(),
                        picked,
                        pick: Rc::new(|this, option, _, cx| {
                            this.enterprise.eap.set_suite_b(SECURITIES[option].0);
                            cx.notify();
                        }),
                    },
                    cx,
                )
            });
            island(&self.look)
                .child(self.enterprise_entry("Network name", &self.hidden_name, None))
                .child(self.separator(ROW_PAD))
                .child(security)
        } else {
            island(&self.look).child(self.row(
                "eap-network",
                Some(Icon::Lock),
                "Enterprise sign-in",
                Some(kind.into()),
                (true, true),
            ))
        };
        part.children(form.error.map(|error| self.enterprise_line(error, true)))
    }

    /// The method and, for PEAP and TTLS, its second phase.
    fn enterprise_method(&self, live: bool, cx: &mut Context<Self>) -> Div {
        let eap = &self.enterprise.eap;
        let fixed = eap.suite_b || eap.method == Method::Other;
        let tunnel = eap.method.tunnel();
        let method = self
            .row("eap-method", None, "EAP method", None, (true, !tunnel))
            .child(self.value(eap.method.label()));
        let method = if fixed {
            method
        } else {
            let picked = Method::OFFERED
                .iter()
                .position(|method| *method == eap.method)
                .unwrap_or(0);
            self.live(
                method.child(self.chevron()),
                live,
                cx,
                move |this, _, cx| {
                    this.show(
                        Dialog::Pick {
                            title: "EAP method".into(),
                            options: Method::OFFERED
                                .iter()
                                .map(|method| method.label().into())
                                .collect(),
                            picked,
                            pick: Rc::new(|this, option, _, cx| {
                                this.enterprise.eap.set_method(Method::OFFERED[option]);
                                cx.notify();
                            }),
                        },
                        cx,
                    )
                },
            )
        };
        let inner = tunnel.then(|| {
            let inners = eap.method.inners();
            let picked = inners
                .iter()
                .position(|inner| *inner == eap.inner)
                .unwrap_or(0);
            let row = self
                .row(
                    "eap-inner",
                    None,
                    "Phase 2 authentication",
                    None,
                    (false, true),
                )
                .child(self.value(eap.inner_label(eap.inner)))
                .child(self.chevron());
            let options: Vec<SharedString> = inners
                .iter()
                .map(|inner| eap.inner_label(*inner).into())
                .collect();
            self.live(row, live, cx, move |this, _, cx| {
                this.show(
                    Dialog::Pick {
                        title: "Phase 2 authentication".into(),
                        options: options.clone(),
                        picked,
                        pick: Rc::new(move |this, option, _, cx| {
                            this.enterprise.eap.inner = inners[option];
                            cx.notify();
                        }),
                    },
                    cx,
                )
            })
        });
        island(&self.look)
            .child(method)
            .children(inner.map(|inner| div().child(self.separator(ROW_PAD)).child(inner)))
    }

    /// The check of the server's certificate: what against, and the domain
    /// its name has to end in. Not checking it stays in sight as a warning.
    fn enterprise_server(&self, live: bool, cx: &mut Context<Self>) -> Div {
        let eap = &self.enterprise.eap;
        let check = Check::of(&eap.authority);
        let row = self
            .row("eap-ca", None, "CA certificate", None, (true, false))
            .child(self.value(check.label()));
        let row = if eap.method == Method::Other {
            row
        } else {
            self.live(row.child(self.chevron()), live, cx, |this, _, cx| {
                this.pick_authority(cx)
            })
        };
        let file = match &eap.authority {
            Authority::File(path) => Some(self.certificate_row(
                "eap-ca-file",
                "Certificate file",
                Some(&Cert::Path(path.clone())),
                Wanted::Authority,
                live,
                cx,
            )),
            _ => None,
        };
        if check == Check::Unchecked {
            return island(&self.look).child(row).child(self.enterprise_line(
                "The server is not validated. Your password is not safe.",
                true,
            ));
        }
        // The system's authorities sign for anyone's name: the domain is
        // the check there. Elsewhere it is left out only in plain sight.
        let required = eap.domain_required();
        let detail = if required {
            "Required with system certificates"
        } else {
            "Recommended"
        };
        let unnamed = !required && self.eap_domain.read(cx).text().trim().is_empty();
        island(&self.look)
            .child(row)
            .children(file.map(|file| div().child(self.separator(ROW_PAD)).child(file)))
            .child(self.separator(ROW_PAD))
            .child(self.enterprise_entry("Domain", &self.eap_domain, Some(say(detail))))
            .children(unnamed.then(|| self.enterprise_line(NAME_UNCHECKED, true).pt_0()))
    }

    /// Who signs in: the identity, and the password inside the tunnel, or
    /// the user's certificate and its key.
    fn enterprise_person(&self, live: bool, cx: &mut Context<Self>) -> Div {
        let form = &self.enterprise;
        let eap = &form.eap;
        let mut person =
            island(&self.look).child(self.enterprise_entry("Identity", &self.eap_identity, None));
        if eap.method.tunnel() {
            // Before the tunnel the network sees the anonymous identity, or
            // without one the real identity: the form says so, and what to
            // take, as eduroam asks it.
            let hint = self
                .eap_anonymous
                .read(cx)
                .text()
                .trim()
                .is_empty()
                .then(|| {
                    let anonymous = anonymous_for(self.eap_identity.read(cx).text());
                    SharedString::from(fill(
                        "Without it, the network sees your identity. Recommended: {anonymous}",
                        &[("anonymous", &anonymous)],
                    ))
                });
            person = person
                .child(self.separator(ROW_PAD))
                .child(self.enterprise_entry("Anonymous identity", &self.eap_anonymous, hint))
                .child(self.separator(ROW_PAD))
                .child(self.enterprise_entry("Password", &self.eap_password, None));
        } else if eap.method == Method::Tls {
            let certificate = self.certificate_row(
                "eap-certificate",
                "User certificate",
                eap.certificate.as_ref(),
                Wanted::Certificate,
                live,
                cx,
            );
            let key = if eap.bundled() {
                self.row("eap-key", None, "Private key", None, (false, false))
                    .child(self.value("In the certificate file"))
            } else {
                self.certificate_row(
                    "eap-key",
                    "Private key",
                    eap.key.as_ref(),
                    Wanted::Key,
                    live,
                    cx,
                )
            };
            person = person
                .child(self.separator(ROW_PAD))
                .child(certificate)
                .child(self.separator(ROW_PAD))
                .child(key)
                .child(self.separator(ROW_PAD))
                .child(self.enterprise_entry("Private key password", &self.eap_key_password, None));
        }
        person
    }

    /// What the form still needs, or that it signs in, over Cancel and
    /// Connect, or Save for a saved network.
    fn enterprise_answers(&self, live: bool, cx: &mut Context<Self>) -> Div {
        let form = &self.enterprise;
        let missing = self.enterprise_missing(cx);
        let said = if form.busy {
            Some("Signing in…")
        } else {
            missing
        };
        let action = if form.saved.is_some() {
            "Save"
        } else {
            "Connect"
        };
        let ready = live && !form.busy && missing.is_none();
        island(&self.look)
            .px(px(ROW_PAD))
            .pb(px(ROW_PAD))
            .pt(px(if said.is_some() { 4. } else { ROW_PAD }))
            .children(said.map(|said| self.enterprise_line(said, false).px_0()))
            .child(self.buttons([
                self.button(
                    "eap-cancel",
                    "Cancel",
                    Fill::Control,
                    live,
                    cx,
                    |this, window, cx| {
                        let parent = Self::parent(&this.screen);
                        this.open_at(parent, true, window, cx);
                    },
                ),
                self.button(
                    "eap-answer",
                    action,
                    Fill::Accent,
                    ready,
                    cx,
                    |this, window, cx| this.submit_enterprise(window, cx),
                ),
            ]))
    }

    /// A line of the form that says how things stand; in the error colour
    /// when it says what went wrong.
    fn enterprise_line(&self, said: &'static str, wrong: bool) -> Div {
        let ink = if wrong {
            self.look.palette.error
        } else {
            self.look.palette.secondary
        };
        div()
            .px(px(ROW_PAD))
            .py(px(12.))
            .text_size(px(14.))
            .text_color(solid(ink))
            .child(say(said))
    }

    /// A text field of the form under its label, `detail` under it.
    fn enterprise_entry(
        &self,
        label: &'static str,
        input: &Entity<TextInput>,
        detail: Option<SharedString>,
    ) -> Div {
        div()
            .px(px(ROW_PAD))
            .py(px(10.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(solid(self.look.palette.secondary))
                    .child(say(label)),
            )
            .child(
                div()
                    .h(px(TOUCH))
                    .flex()
                    .items_center()
                    .px(px(14.))
                    .rounded(control_radius(&self.look))
                    .bg(color(
                        self.look.palette.foreground,
                        denial_look::CONTROL_FILL,
                    ))
                    .child(div().flex_1().min_w_0().child(input.clone())),
            )
            .children(detail.map(|detail| {
                div()
                    .text_size(px(13.))
                    .text_color(solid(self.look.palette.secondary))
                    .child(detail)
            }))
    }

    /// A row for a certificate or key file: its name, or that none is
    /// chosen. A tap chooses one.
    fn certificate_row(
        &self,
        id: &'static str,
        title: &'static str,
        cert: Option<&Cert>,
        wanted: Wanted,
        live: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (value, detail) = match cert {
            Some(Cert::Path(path)) => (
                SharedString::from(file_name(path)),
                Some(say("The file has to stay where it is")),
            ),
            Some(Cert::Embedded) => (say("Embedded certificate"), None),
            None => (say("Not chosen"), None),
        };
        let row = self
            .row(id, None, title, detail, (false, false))
            .child(self.value(value))
            .child(self.chevron());
        self.live(row, live, cx, move |this, window, cx| {
            this.choose_certificate(wanted, window, cx)
        })
    }

    /// Picks what the server's certificate is checked against: a file is
    /// chosen at once, and not checking it is confirmed first.
    fn pick_authority(&mut self, cx: &mut Context<Self>) {
        let eap = &self.enterprise.eap;
        let mut checks = vec![Check::System, Check::File];
        if !eap.suite_b {
            checks.push(Check::Unchecked);
        }
        let now = Check::of(&eap.authority);
        if now == Check::Embedded {
            checks.push(Check::Embedded);
        }
        let picked = checks.iter().position(|check| *check == now).unwrap_or(0);
        self.show(
            Dialog::Pick {
                title: "CA certificate".into(),
                options: checks.iter().map(|check| check.label().into()).collect(),
                picked,
                pick: Rc::new(move |this, option, window, cx| match checks[option] {
                    Check::System => {
                        this.enterprise.eap.authority = Authority::System;
                        cx.notify();
                    }
                    Check::File => this.choose_certificate(Wanted::Authority, window, cx),
                    Check::Unchecked => this.ask_unchecked(cx),
                    Check::Embedded => {}
                }),
            },
            cx,
        );
    }

    /// Asks before the server goes unchecked; Cancel keeps the check.
    fn ask_unchecked(&mut self, cx: &mut Context<Self>) {
        if self.enterprise.eap.authority == Authority::Unchecked {
            return;
        }
        self.show(
            Dialog::Confirm {
                title: "Do not validate the server?".into(),
                consequence: "Without validation, any network with this name can pretend to be yours and capture your password."
                    .into(),
                action: "Do not validate",
                confirm: Rc::new(|this, _, cx| {
                    this.enterprise.eap.authority = Authority::Unchecked;
                    cx.notify();
                }),
            },
            cx,
        );
    }

    /// Chooses a certificate or key file with the system's file chooser;
    /// without one, its path is typed.
    fn choose_certificate(&mut self, wanted: Wanted, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(say(wanted.title())),
        });
        cx.spawn_in(window, async move |this, cx| {
            let path = match prompt.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) => return,
                _ => {
                    let _ = this.update_in(cx, |view, window, cx| {
                        view.note("Could not open the file picker", cx);
                        view.ask_certificate_path(wanted, window, cx);
                    });
                    return;
                }
            };
            if let Some(path) = path {
                let _ = this.update(cx, |view, cx| view.take_certificate(wanted, path, cx));
            }
        })
        .detach();
    }

    /// Asks for the path of a certificate or key file, where no file
    /// chooser answers.
    fn ask_certificate_path(
        &mut self,
        wanted: Wanted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.screen, Screen::Enterprise { .. }) {
            return;
        }
        let eap = &self.enterprise.eap;
        let path = |cert: &Option<Cert>| match cert {
            Some(Cert::Path(path)) => path.clone(),
            _ => String::new(),
        };
        let now = match wanted {
            Wanted::Authority => match &eap.authority {
                Authority::File(path) => path.clone(),
                _ => String::new(),
            },
            Wanted::Certificate => path(&eap.certificate),
            Wanted::Key => path(&eap.key),
        };
        self.output_field
            .update(cx, |field, cx| field.set_text(now, cx));
        self.show(
            Dialog::TextEdit {
                title: "File path".into(),
                detail: wanted.title(),
                valid: Rc::new(|text| Path::new(text.trim()).is_absolute()),
                save: Rc::new(move |this, text, cx| {
                    this.take_certificate(wanted, PathBuf::from(text.trim()), cx)
                }),
            },
            cx,
        );
        window.focus(&self.output_field.focus_handle(cx), cx);
    }

    /// Takes the file at `path` once a look at its start finds a
    /// certificate or key in it; only its path goes to NetworkManager. A CA
    /// file of the system's is taken as the system's certificates, which
    /// ask for the domain.
    fn take_certificate(&mut self, wanted: Wanted, path: PathBuf, cx: &mut Context<Self>) {
        let target = self.enterprise.target.clone();
        cx.spawn(async move |this, cx| {
            let looked = path.clone();
            let holds = cx
                .background_spawn(async move {
                    let holds = eap::certificate_file(&looked)?;
                    let authority = match wanted {
                        Wanted::Authority => Some(eap::authority_file(&looked)?),
                        Wanted::Certificate | Wanted::Key => None,
                    };
                    Ok::<_, &'static str>((holds, authority))
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.enterprise.target != target {
                    return;
                }
                // A path that is no text never gets here: the look at the
                // file turns it down.
                let ((holds, authority), path) = match (holds, path.to_str()) {
                    (Ok(found), Some(path)) => (found, path.to_owned()),
                    (Err(why), _) => return view.note(why, cx),
                    (Ok(_), None) => return view.note("The file cannot be read", cx),
                };
                let eap = &mut view.enterprise.eap;
                match wanted {
                    Wanted::Authority => eap.authority = authority.unwrap_or(Authority::File(path)),
                    Wanted::Certificate => {
                        let bundled = eap.bundled();
                        eap.certificate = Some(Cert::Path(path.clone()));
                        if holds == Holds::Pkcs12 {
                            eap.key = Some(Cert::Path(path));
                        } else if bundled {
                            eap.key = None;
                        }
                    }
                    Wanted::Key => eap.key = Some(Cert::Path(path)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Connect, or Save: the form's sign-in goes to NetworkManager, the
    /// passwords leave their fields, and the form waits for the outcome.
    /// Joined, it goes back; failed, it says why and keeps all but the
    /// passwords.
    pub(super) fn submit_enterprise(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.screen, Screen::Enterprise { .. }) || self.dialog.is_open() {
            return;
        }
        let form = &self.enterprise;
        let Some((ssid, hidden, _)) = form.target.clone() else {
            return;
        };
        if form.busy || !form.resolved || self.enterprise_missing(cx).is_some() {
            return;
        }
        let Some((link, device)) = self.wifi_link() else {
            return;
        };
        let mut eap = self.typed_eap(cx);
        eap.identity = eap::identity(&eap.identity).unwrap_or_default();
        eap.domain = eap::domain(&eap.domain).unwrap_or_default();
        let tls = eap.method == Method::Tls;
        let typed = |input: &Entity<TextInput>, wanted: bool| {
            let text = input.read(cx).text();
            (wanted && !text.is_empty()).then(|| text.to_owned())
        };
        let secrets = EapSecrets {
            password: typed(&self.eap_password, eap.method.tunnel()),
            key_password: typed(&self.eap_key_password, tls),
        };
        self.clear_enterprise_secrets(cx);
        let ssid = if hidden {
            self.hidden_name.read(cx).text().trim().as_bytes().to_vec()
        } else {
            ssid
        };
        let state = &self.wifi.state;
        let saved = self
            .enterprise
            .saved
            .as_deref()
            .and_then(|id| state.saved(id))
            .cloned();
        let network = match &saved {
            Some(saved) => state.in_range(&saved.id).cloned(),
            None => state
                .networks
                .iter()
                .find(|network| network.ssid == ssid && network.security == Security::Enterprise)
                .cloned(),
        };
        let current = saved.as_ref().is_some_and(|saved| {
            state.enabled
                && state
                    .current
                    .as_ref()
                    .is_some_and(|current| current.saved.as_deref() == Some(saved.id.as_str()))
        });
        let target = self.enterprise.target.clone();
        self.enterprise.busy = true;
        self.enterprise.error = None;
        self.wifi.failed.remove(&ssid);
        self.wifi.joining = Some(ssid.clone());
        // The keyboard goes, so the outcome shows.
        window.focus(&self.focus_handle, cx);
        let name = ssid.clone();
        // A new one is written to disk or deleted only once it is known how
        // it went, which must happen without the window too.
        let joined = wifi::to_its_end(async move {
            match &saved {
                Some(saved) => {
                    link.edit_enterprise(&device, saved, network.as_ref(), current, &eap, secrets)
                        .await
                }
                None => {
                    link.join_enterprise(&device, network.as_ref(), &name, hidden, &eap, secrets)
                        .await
                }
            }
        });
        self._joining = cx.spawn_in(window, async move |this, cx| {
            let Ok(joined) = joined.recv().await else {
                return;
            };
            let _ = this.update_in(cx, |view, window, cx| {
                view.enterprise_done(target, ssid, joined, window, cx)
            });
        });
        cx.notify();
    }

    /// The outcome of Connect or Save: back where the form came from, or
    /// why not, on the form while it shows, else in a note.
    fn enterprise_done(
        &mut self,
        target: Option<Target>,
        ssid: Vec<u8>,
        joined: Result<(), wifi::Failure>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wifi.joining = None;
        let here =
            self.enterprise.target == target && matches!(self.screen, Screen::Enterprise { .. });
        if here {
            self.enterprise.busy = false;
        }
        match joined {
            Ok(()) if here => {
                if target.is_some_and(|(_, hidden, _)| hidden) {
                    self.hidden_name.update(cx, |input, cx| input.clear(cx));
                }
                let parent = Self::parent(&self.screen);
                self.open_at(parent, true, window, cx);
            }
            Ok(()) => {}
            Err(failure) => {
                if here {
                    self.enterprise.error = Some(failure.label());
                } else {
                    let name = String::from_utf8_lossy(&ssid);
                    self.note(format!("{}: {}", name, say(failure.label())), cx);
                }
                self.wifi.failed.insert(ssid, failure.label());
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_anonymous_identity_keeps_the_realm() {
        assert_eq!(anonymous_for(" ich@uni.example "), "anonymous@uni.example");
        assert_eq!(anonymous_for("a@b@uni.example"), "anonymous@uni.example");
        assert_eq!(anonymous_for("ich"), "anonymous");
        assert_eq!(anonymous_for("ich@"), "anonymous");
        assert_eq!(anonymous_for(""), "anonymous");
        assert_eq!(anonymous_for("DOMAENE\\ich"), "anonymous");
    }

    #[test]
    fn the_page_says_how_the_server_is_checked() {
        let mut eap = Eap::default();
        assert_eq!(validation(&eap), "Use system certificates");
        eap.domain = "example.org".into();
        assert_eq!(validation(&eap), "System certificates, example.org");
        eap.authority = Authority::File("/home/ich/uni-ca.pem".into());
        assert_eq!(validation(&eap), "Certificate file uni-ca.pem");
        eap.authority = Authority::Unchecked;
        assert_eq!(validation(&eap), "Not validated");
    }
}
