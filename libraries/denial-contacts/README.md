# denial-contacts

The phone's contacts, a folder of vCard files:
`$XDG_DATA_HOME/contacts`, else `~/.local/share/contacts`. Messages names its
conversations with them, Calls shows and writes them, and vdirsyncer can sync
the folder with a CardDAV server later.

- `Contacts::load` reads every `.vcf` file in the folder, vCard 3.0 and 4.0,
  and the 2.1 in quoted-printable that Android exports:
  FN (else N), each TEL with its type, and PHOTO inline in base64 or from a
  `file:` URI. Several cards per file are fine. Subfolders one level down
  are read too, as vdirsyncer keeps one collection per subfolder; a contact
  in two collections, by UID, is taken once.
- `offered` lists the vCard files in the user's Downloads and Documents, and
  `import` takes one in, to `import/` under its own name. A file of the same
  name again brings the contacts in it up to date, by UID, and leaves those
  only the earlier one had: two address books can both be `contacts.vcf`. So a
  contact deleted where the file comes from stays here, and one changed there
  that has no UID is here twice. It takes whole cards with a name, up to
  32 MiB, and gives a card without a UID one made from what is in it.
- `create` makes a contact, in a file of its own. `change` changes one in the
  file its card is in and leaves every line alone that does not say the name or
  a number; REV goes. One from `import/` moves to a file of its own, which
  counts before the imported one. Files are 0600, folders 0700, and a file is
  written whole or not at all.
- `delete` takes a contact's card out of every file it is in and leaves the
  others alone. One that was taken in is noted in `import/.deleted`, by a hash
  of its UID, and stays away when its file is taken in again; a file with
  nothing but deleted contacts brings them back.
- `Contacts::find` gives the contact a number reaches. `same_number` is the
  rule, the one dmail files conversations by: the last 9 digits match, or the
  whole numbers when either has fewer than 7. `dialable` turns a written
  number into the form dmail takes.
- `Contacts::extend` adds cards that are in no file, such as an app's
  samples, in name order with the rest.
- `Watch` follows the folder and its collections with inotify, their creation
  and removal too, and wakes once per burst of changes, so a sync rereads the
  folder once.

No dependency parses vCards: the subset above is about 450 lines in
`src/vcard.rs`. `async-io` drives the inotify descriptor, so `Watch` works
under GPUI's executors and under `futures_lite::future::block_on`.
