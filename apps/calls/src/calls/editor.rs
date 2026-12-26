//! Bringing contacts in: the vCard files in Downloads and Documents to take
//! one from, and the screen that makes a contact or changes one. The cards
//! are written by `denial_contacts`; the list rereads their folder after.

use denial_look::words::{fill, tr};
use std::path::PathBuf;
use std::time::{Instant, UNIX_EPOCH};

use denial_contacts::{Contact, Draft, Failure, Imported, Kind, Offered, Phone};
use denial_look::INSET;
use denial_look::mobile::{CONTENT_EDGE, ISLAND_GAP, TOUCH};
use denial_look_gpui::input::{TextInput, press_anywhere};
use denial_look_gpui::{Icon, control_fill, control_radius, icon, island, solid};
use gpui::{AnyElement, Context, Div, Entity, Focusable, FontWeight, Window, div, prelude::*, px};

use super::parts::{Face, Fill, ICON, ROW_GAP, ROW_PAD, place};
use super::{Calls, Confirm, Layer, Overlay, Screen, Who};
use crate::data;

/// A sheet's list scrolls past this height.
const LIST: f32 = 320.0;

/// The contact being made or changed.
pub(super) struct Editor {
    /// As it was read; none for a new one.
    was: Option<Contact>,
    /// What the fields held at first, to know whether Back would lose any.
    first: Draft,
    name: Entity<TextInput>,
    phones: Vec<(Entity<TextInput>, Kind)>,
    /// It is being written.
    saving: bool,
}

impl Editor {
    fn draft(&self, cx: &gpui::App) -> Draft {
        Draft {
            name: self.name.read(cx).text().to_owned(),
            phones: self
                .phones
                .iter()
                .map(|(number, kind)| Phone {
                    number: number.read(cx).text().to_owned(),
                    kind: *kind,
                })
                .collect(),
        }
    }

    /// The fields hold something that is not saved.
    pub(super) fn changed(&self, cx: &gpui::App) -> bool {
        self.draft(cx) != self.first
    }

    /// The contact is there already, and changes.
    pub(super) fn changes(&self) -> bool {
        self.was.is_some()
    }

    pub(super) fn fields(&self) -> impl Iterator<Item = &Entity<TextInput>> {
        [&self.name]
            .into_iter()
            .chain(self.phones.iter().map(|(number, _)| number))
    }
}

/// Why nothing was taken in or saved, for a note.
fn failed(failure: &Failure) -> &'static str {
    match failure {
        Failure::TooLarge => "This file is too large for contacts",
        Failure::NoContacts => "There are no contacts in this file",
        Failure::NoName => "A contact needs a name",
        Failure::Number => "Not a phone number",
        Failure::Changed => "This contact changed meanwhile. Open it again.",
        Failure::Io(_) => "The contacts could not be saved",
    }
}

/// What a file brought, for a note.
fn brought(imported: &Imported) -> String {
    let count = imported.contacts.to_string();
    let mut said = if imported.contacts == 1 {
        tr("1 contact taken in").to_owned()
    } else {
        fill("{count} contacts taken in", &[("count", &count)])
    };
    if imported.left_out > 0 {
        said.push_str(" · ");
        said.push_str(&fill(
            "left out: {count}, no name or cut off",
            &[("count", &imported.left_out.to_string())],
        ));
    }
    if imported.deleted > 0 {
        said.push_str(" · ");
        said.push_str(&fill(
            "deleted here before: {count}",
            &[("count", &imported.deleted.to_string())],
        ));
    }
    said
}

impl Calls {
    /// Lists the files contacts can be taken from.
    pub(super) fn offer_files(&mut self, cx: &mut Context<Self>) {
        self.overlay = None;
        cx.notify();
        let files = cx.background_spawn(async { denial_contacts::offered() });
        cx.spawn(async move |this, cx| {
            let files = files.await;
            this.update(cx, |view, cx| view.show(Overlay::Files(files), cx))
                .ok();
        })
        .detach();
    }

    fn take_in(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        self.dismiss(cx);
        let Some(folder) = self.folder.clone() else {
            return;
        };
        let taken = cx.background_spawn(async move { denial_contacts::import(&file, &folder) });
        cx.spawn(async move |this, cx| {
            let taken = taken.await;
            this.update(cx, |view, cx| match taken {
                Ok(imported) => {
                    view.reread_people(cx);
                    view.note(brought(&imported), cx);
                }
                Err(failure) => {
                    eprintln!("calls: taking contacts in: {failure:?}");
                    view.note(tr(failed(&failure)), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Opens the editor on contact `index`.
    pub(super) fn edit_contact(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let contact = self.people.all()[index].clone();
        let draft = Draft {
            name: contact.name.clone(),
            phones: contact.phones.clone(),
        };
        self.open_editor(Some(contact), draft, window, cx);
    }

    /// Opens the editor on a new contact, with `number` when there is one.
    pub(super) fn new_contact(
        &mut self,
        number: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = Draft {
            name: String::new(),
            phones: vec![Phone {
                number: number.to_owned(),
                kind: Kind::Mobile,
            }],
        };
        self.open_editor(None, draft, window, cx);
        if let Some(editor) = &self.editor {
            window.focus(&editor.name.focus_handle(cx), cx);
        }
    }

    fn open_editor(
        &mut self,
        was: Option<Contact>,
        first: Draft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.input(tr("Name"), &first.name, cx);
        let phones = first
            .phones
            .iter()
            .map(|phone| (self.input(tr("Number"), &phone.number, cx), phone.kind))
            .collect();
        self.editor = Some(Editor {
            was,
            first,
            name,
            phones,
            saving: false,
        });
        self.open(Screen::Edit, window, cx);
    }

    fn input(&self, says: &'static str, text: &str, cx: &mut Context<Self>) -> Entity<TextInput> {
        let look = &self.look;
        cx.new(|cx| {
            let mut input = TextInput::new(says, look, 1, cx);
            input.set_text(text.to_owned(), cx);
            input
        })
    }

    fn save_contact(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(editor), Some(folder)) = (&mut self.editor, self.folder.clone()) else {
            return;
        };
        if editor.saving {
            return;
        }
        editor.saving = true;
        let (draft, was) = (editor.draft(cx), editor.was.clone());
        let before = was
            .as_ref()
            .map(|was| was.uid.clone().unwrap_or_else(|| was.name.clone()));
        let saved = cx.background_spawn(async move {
            match was {
                None => denial_contacts::create(&folder, &draft),
                // Known by its UID, else by its name.
                Some(was) => denial_contacts::change(&folder, &was, &draft)
                    .map(|()| was.uid.unwrap_or_else(|| draft.name.trim().to_owned())),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let saved = saved.await;
            this.update_in(cx, |view, window, cx| {
                if let Some(editor) = &mut view.editor {
                    editor.saving = false;
                }
                match saved {
                    Ok(key) => view.saved(before, key, window, cx),
                    Err(failure) => {
                        eprintln!("calls: saving a contact: {failure:?}");
                        view.note(tr(failed(&failure)), cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Deletes the contact in the editor, after the dialog.
    pub(super) fn delete_contact(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(editor), Some(folder)) = (&mut self.editor, self.folder.clone()) else {
            return;
        };
        let Some(was) = editor.was.clone().filter(|_| !editor.saving) else {
            return;
        };
        editor.saving = true;
        let key = was.uid.clone().unwrap_or_else(|| was.name.clone());
        let deleted = cx.background_spawn(async move { denial_contacts::delete(&folder, &was) });
        cx.spawn_in(window, async move |this, cx| {
            let deleted = deleted.await;
            this.update_in(cx, |view, window, cx| {
                if let Some(editor) = &mut view.editor {
                    editor.saving = false;
                }
                match deleted {
                    Ok(()) => view.deleted(&key, window, cx),
                    Err(failure) => {
                        eprintln!("calls: deleting a contact: {failure:?}");
                        view.note(
                            match failure {
                                Failure::Changed => tr(failed(&failure)),
                                _ => tr("Not deleted"),
                            },
                            cx,
                        );
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// The contact known as `key` is gone, and so are the screens about it.
    fn deleted(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.reread_people(cx);
        self.favourites.set(key, false);
        let about =
            |screen: &Screen| matches!(screen, Screen::Person(Who::Contact(who)) if who == key);
        self.trail
            .retain(|screen| *screen != Screen::Edit && !about(screen));
        if self.screen == Screen::Edit {
            self.go_back(window, cx);
        }
        self.note(tr("Contact deleted"), cx);
    }

    /// The contact known as `key` is written; it was known as `before`.
    fn saved(
        &mut self,
        before: Option<String>,
        key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reread_people(cx);
        if let Some(before) = before.filter(|before| *before != key)
            && self.favourites.contains(&before)
        {
            self.favourites.set(&before, false);
            self.favourites.set(&key, true);
        }
        // The detail it was opened from, a number's too, is the contact's now.
        let under = self
            .trail
            .iter_mut()
            .rfind(|screen| matches!(screen, Screen::Person(_)));
        if let Some(under) = under {
            *under = Screen::Person(Who::Contact(key));
        }
        self.note(tr("Contact saved"), cx);
        if self.screen == Screen::Edit {
            self.go_back(window, cx);
        } else {
            // A call came over it meanwhile.
            self.trail.retain(|screen| *screen != Screen::Edit);
        }
    }

    /// The editor's top group: Back, what it does, and Save.
    pub(super) fn editor_top(&self, layer: Layer, cx: &mut Context<Self>) -> Div {
        let title = if self.editor.as_ref().is_some_and(Editor::changes) {
            tr("Edit contact")
        } else {
            tr("New contact")
        };
        self.titled_top(title, layer, cx).child(self.button(
            "save",
            Face::Label(tr("Save")),
            Fill::Clear,
            layer.live(),
            cx,
            |this, window, cx| this.save_contact(window, cx),
        ))
    }

    /// The name, then the numbers with what each is for.
    pub(super) fn editor_screen(
        &self,
        layer: Layer,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(editor) = &self.editor else {
            return div().into_any_element();
        };
        let live = layer.live();
        let name = island(&self.look)
            .child(self.island_label(tr("Name")))
            .child(
                div()
                    .px(px(ROW_PAD))
                    .pb(px(14.))
                    .child(self.field(&editor.name)),
            );
        let mut numbers = island(&self.look)
            .pb(px(14.))
            .child(self.island_label(tr("Phone")));
        for (ix, (number, kind)) in editor.phones.iter().enumerate() {
            numbers = numbers.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(ROW_PAD))
                    .pr(px(8.))
                    .py(px(4.))
                    .child(self.field(number))
                    .child(self.button(
                        ("kind", ix),
                        Face::Label(tr(kind.label())),
                        Fill::Control,
                        live,
                        cx,
                        move |this, _, cx| this.show(Overlay::Kinds(ix), cx),
                    ))
                    .child(self.button(
                        ("remove-number", ix),
                        Face::Icon(Icon::Close),
                        Fill::Clear,
                        live,
                        cx,
                        move |this, _, cx| {
                            if let Some(editor) = &mut this.editor
                                && ix < editor.phones.len()
                            {
                                editor.phones.remove(ix);
                                cx.notify();
                            }
                        },
                    )),
            );
        }
        numbers = numbers.child(div().px(px(ROW_PAD)).pt(px(6.)).flex().child(self.button(
            "add-number",
            Face::Both(Icon::Plus, tr("Add number")),
            Fill::Control,
            live,
            cx,
            |this, window, cx| {
                let input = this.input(tr("Number"), "", cx);
                if let Some(editor) = &mut this.editor {
                    window.focus(&input.focus_handle(cx), cx);
                    editor.phones.push((input, Kind::Mobile));
                    cx.notify();
                }
            },
        )));
        // Last, where no finger comes by on the way to a number.
        let delete = editor.changes().then(|| {
            div().flex().justify_center().child(self.button(
                "delete-contact",
                Face::Both(Icon::Delete, tr("Delete contact")),
                Fill::Danger,
                live,
                cx,
                |this, _, cx| this.show(Overlay::Confirm(Confirm::DeleteContact), cx),
            ))
        });
        div()
            .id("editor")
            .size_full()
            .overflow_y_scroll()
            .px(px(CONTENT_EDGE))
            .pt(px(self.screen_top()))
            .pb(px(self.bottom_padding(&Screen::Edit, now)))
            .flex()
            .flex_col()
            .gap(px(ISLAND_GAP))
            .children(
                [name, numbers]
                    .into_iter()
                    .chain(delete)
                    .enumerate()
                    .map(|(ix, part)| place(part, self.item_motion(layer, ix, false, now))),
            )
            .into_any_element()
    }

    /// The box around a text field.
    fn field(&self, input: &Entity<TextInput>) -> Div {
        press_anywhere(div(), input)
            .flex_1()
            .min_w_0()
            .h(px(TOUCH))
            .flex()
            .items_center()
            .px(px(12.))
            .rounded(control_radius(&self.look))
            .bg(control_fill(&self.look))
            .child(div().flex_1().min_w_0().child(input.clone()))
    }

    /// The files contacts can be taken from, or where to put one.
    pub(super) fn files_dialog(&self, files: &[Offered], cx: &mut Context<Self>) -> Div {
        let secondary = solid(self.look.palette.secondary);
        let dialog = self.sheet_title(tr("Contacts from a file"));
        if files.is_empty() {
            return dialog.child(div().px(px(20.)).text_color(secondary).child(tr(
                "There is no vCard file (.vcf) in Downloads or Documents. Google, iCloud and Nextcloud export contacts as one.",
            )));
        }
        let now = data::now();
        let rows = files.iter().enumerate().map(|(ix, file)| {
            let name = file.path.file_name().unwrap_or_default().to_string_lossy();
            let folder = file.path.parent().and_then(|folder| folder.file_name());
            let folder = folder.unwrap_or_default().to_string_lossy();
            let time = file
                .modified
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs() as i64);
            let path = file.path.clone();
            self.sheet_row(("file", ix), cx, move |this, _, cx| {
                this.take_in(path.clone(), cx)
            })
            .child(icon(
                Icon::Document,
                px(ICON),
                solid(self.look.palette.foreground),
            ))
            .child(
                self.row_text(
                    name.into_owned(),
                    None,
                    div()
                        .truncate()
                        .child(format!("{folder} · {}", data::day(time, now))),
                ),
            )
        });
        dialog.child(
            div()
                .id("files")
                .max_h(px(LIST))
                .overflow_y_scroll()
                .children(rows),
        )
    }

    /// What number `ix` can be for.
    pub(super) fn kinds_dialog(&self, ix: usize, cx: &mut Context<Self>) -> Div {
        let current = self
            .editor
            .as_ref()
            .and_then(|editor| editor.phones.get(ix))
            .map(|(_, kind)| *kind);
        let rows = Kind::ALL.into_iter().enumerate().map(|(at, kind)| {
            let ink = if current == Some(kind) {
                self.look.accent_text
            } else {
                self.look.palette.foreground
            };
            self.sheet_row(("kind-choice", at), cx, move |this, _, cx| {
                if let Some(editor) = &mut this.editor
                    && let Some((_, now)) = editor.phones.get_mut(ix)
                {
                    *now = kind;
                }
                this.dismiss(cx);
            })
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(solid(ink))
            .child(tr(kind.label()))
        });
        self.sheet_title(tr("Kind of number")).child(
            div()
                .id("kinds")
                .max_h(px(LIST))
                .overflow_y_scroll()
                .children(rows),
        )
    }

    fn sheet_title(&self, title: &'static str) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(7.))
            .pt(px(21.))
            .pb(px(INSET))
            .child(
                div()
                    .px(px(20.))
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
    }

    fn sheet_row(
        &self,
        id: impl Into<gpui::ElementId>,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<Div> {
        let row = div()
            .id(id)
            .min_h(px(TOUCH))
            .flex()
            .items_center()
            .gap(px(ROW_GAP))
            .px(px(20.))
            .py(px(8.))
            .rounded(control_radius(&self.look));
        self.press(row, Fill::Clear)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                action(this, window, cx)
            }))
    }

    /// Back on the editor: asks first when that loses something.
    pub(super) fn leave_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.as_ref();
        if editor.is_some_and(|editor| editor.changed(cx) && !editor.saving) {
            // The question takes the keyboard's place.
            window.focus(&self.focus_handle, cx);
            self.show(Overlay::Confirm(Confirm::LeaveEditor), cx);
        } else {
            self.go_back(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_says_what_it_brought() {
        let said = |contacts, left_out| {
            brought(&Imported {
                contacts,
                left_out,
                deleted: 0,
            })
        };
        assert_eq!(said(1, 0), "1 contact taken in");
        assert_eq!(said(12, 0), "12 contacts taken in");
        assert_eq!(
            said(12, 3),
            "12 contacts taken in · left out: 3, no name or cut off"
        );
    }

    #[test]
    fn every_failure_is_said_in_german() {
        let failures = [
            Failure::TooLarge,
            Failure::NoContacts,
            Failure::NoName,
            Failure::Number,
            Failure::Changed,
            Failure::Io(std::io::Error::other("x")),
        ];
        for failure in &failures {
            let said = failed(failure);
            for table in [crate::words::GERMAN, crate::words::CHINESE] {
                assert!(table.iter().any(|(en, _)| *en == said), "{said}");
            }
        }
    }
}
