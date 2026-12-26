//! Filesystem operations run off the main thread: directory listing, XDG
//! Recent and Trash reading, recursive search, folder size accounting,
//! opening files through the desktop portal or `gio`, and cancellable
//! copy/move/trash/restore/delete transfers with progress.

use std::collections::{HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use denial_look::words::{fill, tr, why};
use gpui::SharedString;

use crate::model::{
    DateClock, Entry, TrashInfo, data_dir, decode_file_uri, decode_percent, shown_path, valid_name,
};

const COPY_BUF: usize = 64 * 1024;
const MAX_SEARCH_HITS: usize = 400;
const PROGRESS_STEP: Duration = Duration::from_millis(60);

/// Reads every entry in `folder`.
pub fn read_directory(folder: &Path) -> Result<Vec<Entry>, String> {
    let clock = DateClock::now();
    let dir = fs::read_dir(folder).map_err(why)?;
    let mut entries = Vec::new();
    for item in dir.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if let Some(entry) = Entry::from_path(
            item.path(),
            name,
            SharedString::default(),
            None,
            clock,
        ) {
            entries.push(entry);
        }
    }
    Ok(entries)
}

/// Reads recently used files from XDG `recently-used.xbel`, falling back to
/// the newest files in the user's common folders when XBEL is absent.
pub fn read_recent(home: &Path) -> Vec<Entry> {
    let clock = DateClock::now();
    let mut entries = Vec::new();
    let mut seen = HashSet::new();

    if let Some(data) = data_dir()
        && let Ok(xbel) = fs::read_to_string(data.join("recently-used.xbel"))
    {
        let mut records: Vec<(String, PathBuf)> = parse_xbel_bookmarks(&xbel);
        records.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, path) in records {
            if entries.len() >= 120 {
                break;
            }
            if !seen.insert(path.clone()) || !path.exists() {
                continue;
            }
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            let parent = path
                .parent()
                .map(|p| shown_path(p, home))
                .unwrap_or_default();
            if let Some(entry) = Entry::from_path(path, name, parent.into(), None, clock) {
                entries.push(entry);
            }
        }
    }

    if !entries.is_empty() {
        return entries;
    }

    // Fallback: gather recent non-hidden files from standard user folders.
    let folders = [
        home.join("Downloads"),
        home.join("Documents"),
        home.join("Pictures"),
        home.join("Pictures/Camera"),
        home.join("Desktop"),
    ];
    for folder in folders {
        let Ok(dir) = fs::read_dir(&folder) else {
            continue;
        };
        let parent_label: SharedString = shown_path(&folder, home).into();
        for item in dir.flatten() {
            let path = item.path();
            if !seen.insert(path.clone()) {
                continue;
            }
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            if let Some(entry) = Entry::from_path(path, name, parent_label.clone(), None, clock)
                && !entry.is_dir
            {
                entries.push(entry);
            }
        }
    }
    entries.sort_by_key(|e| std::cmp::Reverse(e.modified_secs));
    entries.truncate(100);
    entries
}

/// Lightweight parser for `<bookmark href="file://..." modified="..." visited="..."/>`
/// lines in FreeDesktop `recently-used.xbel`.
fn parse_xbel_bookmarks(xml: &str) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<bookmark ") {
        rest = &rest[start + 10..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        let Some(href) = xml_attr(tag, "href") else {
            continue;
        };
        if !href.starts_with("file://") {
            continue;
        }
        let stamp = xml_attr(tag, "visited")
            .or_else(|| xml_attr(tag, "modified"))
            .or_else(|| xml_attr(tag, "added"))
            .unwrap_or_default();
        let path = decode_file_uri(&unescape_xml(&href));
        out.push((stamp, path));
    }
    out
}

fn xml_attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let (_, after) = tag.split_once(&needle)?;
    let (value, _) = after.split_once('"')?;
    Some(value.to_owned())
}

fn unescape_xml(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// FreeDesktop Trash directory (`~/.local/share/Trash`).
pub fn trash_root() -> Option<PathBuf> {
    denial_trash::root()
}

pub fn trash_count() -> usize {
    let Some(root) = trash_root() else {
        return 0;
    };
    fs::read_dir(root.join("files"))
        .map(|dir| dir.flatten().count())
        .unwrap_or(0)
}

/// Reads entries in `~/.local/share/Trash/files` paired with their `.trashinfo`.
pub fn read_trash(home: &Path) -> Vec<Entry> {
    let Some(root) = trash_root() else {
        return Vec::new();
    };
    let files_dir = root.join("files");
    let info_dir = root.join("info");
    let Ok(dir) = fs::read_dir(&files_dir) else {
        return Vec::new();
    };
    let clock = DateClock::now();
    let mut entries = Vec::new();
    for item in dir.flatten() {
        let file_name = item.file_name();
        let name = file_name.to_string_lossy().into_owned();
        let mut info_name = file_name.clone();
        info_name.push(".trashinfo");
        let info_file = info_dir.join(info_name);
        let trash_info = parse_trashinfo(&info_file, home);
        let display_name = trash_info
            .as_ref()
            .and_then(|info| info.original.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(name);
        if let Some(entry) =
            Entry::from_path(item.path(), display_name, SharedString::default(), trash_info, clock)
        {
            entries.push(entry);
        }
    }
    entries.sort_by(|a, b| {
        let ad = a
            .trash
            .as_ref()
            .map(|t| t.deleted_at.as_str())
            .unwrap_or("");
        let bd = b
            .trash
            .as_ref()
            .map(|t| t.deleted_at.as_str())
            .unwrap_or("");
        bd.cmp(ad)
    });
    entries
}

fn parse_trashinfo(info_file: &Path, home: &Path) -> Option<TrashInfo> {
    let text = fs::read_to_string(info_file).ok()?;
    let mut original_raw = None;
    let mut deleted_raw = None;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("Path=") {
            original_raw = Some(value.trim().to_owned());
        } else if let Some(value) = line.strip_prefix("DeletionDate=") {
            deleted_raw = Some(value.trim().to_owned());
        }
    }
    let original_raw = original_raw?;
    let bytes = decode_percent(&original_raw);
    let decoded = PathBuf::from(<std::ffi::OsStr as OsStrExt>::from_bytes(&bytes));
    let original = if decoded.is_absolute() {
        decoded
    } else {
        home.join(decoded)
    };
    let original_display: SharedString = original
        .parent()
        .map(|parent| shown_path(parent, home))
        .unwrap_or_default()
        .into();
    let deleted_at = deleted_raw.unwrap_or_default();
    let deleted = shown_deletion(&deleted_at).into();
    Some(TrashInfo {
        original,
        original_display,
        deleted_at,
        deleted,
    })
}

/// `2026-12-20T10:00:00` of a `.trashinfo` as the user reads dates.
fn shown_deletion(at: &str) -> String {
    let parts = at.split_once('T').and_then(|(date, time)| {
        let mut date = date.splitn(3, '-');
        Some((date.next()?, date.next()?, date.next()?, time.get(..5)?))
    });
    match parts {
        Some((year, month, day, time)) => fill(
            "{year}-{month}-{day} {time}",
            &[
                ("year", year),
                ("month", month),
                ("day", day),
                ("time", time),
            ],
        ),
        None => at.to_owned(),
    }
}

/// Breadth-first recursive search under `root`, matching `query` case-insensitively.
pub fn search_recursive(
    root: &Path,
    query: &str,
    show_hidden: bool,
    cancel: &AtomicBool,
) -> Vec<Entry> {
    let needles: Vec<String> = query
        .split_whitespace()
        .map(|word| word.to_lowercase())
        .collect();
    if needles.is_empty() {
        return Vec::new();
    }
    let clock = DateClock::now();
    let mut hits = Vec::new();
    let mut queue = VecDeque::new();
    queue.push_back(root.to_path_buf());

    while let Some(dir_path) = queue.pop_front() {
        if cancel.load(Ordering::Relaxed) || hits.len() >= MAX_SEARCH_HITS {
            break;
        }
        let Ok(read) = fs::read_dir(&dir_path) else {
            continue;
        };
        let rel_parent: SharedString = dir_path
            .strip_prefix(root)
            .ok()
            .filter(|rel| !rel.as_os_str().is_empty())
            .map(|rel| rel.display().to_string())
            .unwrap_or_default()
            .into();
        for item in read.flatten() {
            if cancel.load(Ordering::Relaxed) || hits.len() >= MAX_SEARCH_HITS {
                break;
            }
            let name = item.file_name().to_string_lossy().into_owned();
            if !show_hidden && name.starts_with('.') {
                continue;
            }
            let path = item.path();
            let is_symlink = item
                .file_type()
                .map(|kind| kind.is_symlink())
                .unwrap_or(false);
            let is_dir = !is_symlink
                && item
                    .file_type()
                    .map(|kind| kind.is_dir())
                    .unwrap_or(false);
            let lower = name.to_lowercase();
            if needles.iter().all(|needle| lower.contains(needle))
                && let Some(entry) =
                    Entry::from_path(path.clone(), name, rel_parent.clone(), None, clock)
            {
                hits.push(entry);
            }
            if is_dir {
                queue.push_back(path);
            }
        }
    }
    hits
}

/// Computes recursive bytes, file count, and folder count for `root` without
/// following symlinks.
pub fn folder_stats(root: &Path, cancel: &AtomicBool) -> (u64, usize, usize) {
    let mut total_bytes = 0u64;
    let mut files = 0usize;
    let mut folders = 0usize;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        for item in read.flatten() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let Ok(meta) = fs::symlink_metadata(item.path()) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                files += 1;
            } else if meta.is_dir() {
                folders += 1;
                stack.push(item.path());
            } else {
                files += 1;
                total_bytes = total_bytes.saturating_add(meta.len());
            }
        }
    }
    (total_bytes, files, folders)
}

/// Opens `path` in the default app: tries `org.freedesktop.portal.OpenURI`
/// (`OpenFile` with a file descriptor, which uses Denial's app chooser when
/// needed), falling back to `gio open` (Denial phones carry no `xdg-utils`)
/// and finally `xdg-open`.
pub fn open_path(path: &Path) -> Result<(), String> {
    if open_via_portal(path).is_ok() {
        return Ok(());
    }
    if launch_detached("gio", &["open".as_ref(), path.as_os_str()]).is_ok() {
        return Ok(());
    }
    launch_detached("xdg-open", &[path.as_os_str()]).map_err(why)
}

fn open_via_portal(path: &Path) -> Result<(), String> {
    let file = File::open(path).map_err(why)?;
    let fd = zbus::zvariant::Fd::from(file.as_fd());
    let options: std::collections::HashMap<&str, zbus::zvariant::Value<'_>> =
        std::collections::HashMap::new();
    let bus = zbus::blocking::Connection::session().map_err(|error| error.to_string())?;
    bus.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.OpenURI"),
        "OpenFile",
        &("", fd, options),
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

/// Opens a terminal emulator in `folder` (desktop convenience).
pub fn open_terminal(folder: &Path) -> Result<(), String> {
    let candidates: &[(&str, &[&str])] = &[
        ("ghostty", &[]),
        ("alacritty", &[]),
        ("kitty", &[]),
        ("foot", &[]),
        ("wezterm", &["start", "--cwd", "."]),
        ("konsole", &[]),
        ("gnome-terminal", &[]),
        ("xterm", &[]),
    ];
    for (bin, args) in candidates {
        let mut cmd = Command::new(bin);
        cmd.args(*args)
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: setsid is async-signal-safe.
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        if cmd.spawn().is_ok() {
            return Ok(());
        }
    }
    Err(tr("No terminal app found").to_owned())
}

fn launch_detached(program: &str, args: &[&std::ffi::OsStr]) -> io::Result<()> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: setsid is async-signal-safe and detaches the launched app from our process group.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    cmd.spawn().map(|_| ())
}

pub fn create_folder(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if !valid_name(name) {
        return Err(tr("Invalid name").to_owned());
    }
    let path = parent.join(name);
    if path.exists() {
        return Err(fill("{name} already exists", &[("name", name)]));
    }
    fs::create_dir(&path).map_err(why)?;
    Ok(path)
}

pub fn create_file(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if !valid_name(name) {
        return Err(tr("Invalid name").to_owned());
    }
    let path = parent.join(name);
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                fill("{name} already exists", &[("name", name)])
            } else {
                why(error)
            }
        })?;
    Ok(path)
}

pub fn rename_entry(from: &Path, new_name: &str) -> Result<PathBuf, String> {
    let new_name = new_name.trim();
    if !valid_name(new_name) {
        return Err(tr("Invalid name").to_owned());
    }
    let Some(parent) = from.parent() else {
        return Err(tr("Cannot rename this item").to_owned());
    };
    let to = parent.join(new_name);
    if to == from {
        return Ok(to);
    }
    if to.symlink_metadata().is_ok() {
        return Err(fill("{name} already exists", &[("name", new_name)]));
    }
    fs::rename(from, &to).map_err(why)?;
    Ok(to)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferKind {
    Copy,
    Move,
    Trash,
    Restore,
    Delete,
    EmptyTrash,
}

impl TransferKind {
    pub fn title(self) -> &'static str {
        match self {
            TransferKind::Copy => tr("Copying"),
            TransferKind::Move => tr("Moving"),
            TransferKind::Trash => tr("Moving to Trash"),
            TransferKind::Restore => tr("Restoring"),
            TransferKind::Delete => tr("Deleting"),
            TransferKind::EmptyTrash => tr("Emptying Trash"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct TransferProgress {
    pub current: String,
    pub done_items: usize,
    pub total_items: usize,
    pub done_bytes: u64,
    pub total_bytes: u64,
}

impl TransferProgress {
    pub fn fraction(&self) -> f32 {
        if self.total_bytes > 0 {
            (self.done_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32
        } else if self.total_items > 0 {
            (self.done_items as f64 / self.total_items as f64).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }
}

#[derive(Clone, Debug)]
pub struct TransferOutcome {
    pub ok: bool,
    pub cancelled: bool,
    pub summary: String,
    pub created: Vec<PathBuf>,
}

struct Reporter<'a> {
    tx: &'a async_channel::Sender<TransferProgress>,
    state: TransferProgress,
    last: Instant,
}

impl<'a> Reporter<'a> {
    fn new(
        tx: &'a async_channel::Sender<TransferProgress>,
        total_items: usize,
        total_bytes: u64,
    ) -> Self {
        let reporter = Self {
            tx,
            state: TransferProgress {
                current: String::new(),
                done_items: 0,
                total_items,
                done_bytes: 0,
                total_bytes,
            },
            last: Instant::now() - PROGRESS_STEP,
        };
        let _ = reporter.tx.try_send(reporter.state.clone());
        reporter
    }

    fn tick(&mut self, current: &str, force: bool) {
        self.state.current = current.to_owned();
        let now = Instant::now();
        if force || now.duration_since(self.last) >= PROGRESS_STEP {
            self.last = now;
            let _ = self.tx.try_send(self.state.clone());
        }
    }
}

/// Executes a bulk file transfer off the main thread, streaming progress updates.
pub fn run_transfer(
    kind: TransferKind,
    sources: Vec<PathBuf>,
    destination: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
    tx: async_channel::Sender<TransferProgress>,
) -> TransferOutcome {
    if kind == TransferKind::EmptyTrash {
        return empty_trash(trash_root(), &cancel, &tx);
    }

    // Estimate totals for progress reporting.
    let (total_items, total_bytes) = if matches!(kind, TransferKind::Copy) {
        estimate_totals(&sources, &cancel)
    } else {
        (sources.len().max(1), 0)
    };
    let mut reporter = Reporter::new(&tx, total_items, total_bytes);
    let mut errors = Vec::new();
    let mut created = Vec::new();
    let mut completed = 0usize;

    for source in sources {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| source.display().to_string());
        reporter.tick(&name, true);
        let res: Result<Option<PathBuf>, String> = match kind {
            TransferKind::Copy => match destination.as_deref() {
                Some(dest_dir) => copy_into(&source, dest_dir, &cancel, &mut reporter).map(Some),
                None => Err(tr("No destination folder").to_owned()),
            },
            TransferKind::Move => match destination.as_deref() {
                Some(dest_dir) => move_into(&source, dest_dir, &cancel, &mut reporter).map(Some),
                None => Err(tr("No destination folder").to_owned()),
            },
            TransferKind::Trash => trash()
                .and_then(|trash| move_to_trash(&trash, &source, &cancel, &mut reporter))
                .map(|()| None),
            TransferKind::Restore => trash()
                .and_then(|trash| restore_from_trash(&trash, &source, &cancel, &mut reporter))
                .map(Some),
            TransferKind::Delete => delete_path(&source, &cancel).map(|()| None),
            TransferKind::EmptyTrash => Ok(None),
        };
        match res {
            Ok(Some(path)) => {
                created.push(path);
                completed += 1;
            }
            Ok(None) => completed += 1,
            Err(error) => errors.push(format!("{name}: {error}")),
        }
        if !matches!(kind, TransferKind::Copy) {
            reporter.state.done_items = completed;
            reporter.tick(&name, true);
        }
    }

    let cancelled = cancel.load(Ordering::Relaxed);
    let ok = !cancelled && errors.is_empty();
    let summary = if cancelled {
        tr("Cancelled").to_owned()
    } else if !errors.is_empty() {
        errors[0].clone()
    } else {
        match kind {
            TransferKind::Copy => fill("Copied {count} items", &[("count", &completed.to_string())]),
            TransferKind::Move => fill("Moved {count} items", &[("count", &completed.to_string())]),
            TransferKind::Trash => {
                fill("Moved {count} items to Trash", &[("count", &completed.to_string())])
            }
            TransferKind::Restore => {
                fill("Restored {count} items", &[("count", &completed.to_string())])
            }
            TransferKind::Delete => {
                fill("Deleted {count} items", &[("count", &completed.to_string())])
            }
            TransferKind::EmptyTrash => tr("Trash emptied").to_owned(),
        }
    };
    TransferOutcome {
        ok,
        cancelled,
        summary,
        created,
    }
}

fn estimate_totals(sources: &[PathBuf], cancel: &AtomicBool) -> (usize, u64) {
    let mut items = 0usize;
    let mut bytes = 0u64;
    let mut stack: Vec<PathBuf> = sources.to_vec();
    while let Some(path) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        items += 1;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if let Ok(read) = fs::read_dir(&path) {
                for entry in read.flatten() {
                    stack.push(entry.path());
                }
            }
        } else {
            bytes = bytes.saturating_add(meta.len());
        }
    }
    (items.max(1), bytes)
}

fn is_self_or_descendant(source: &Path, dest_dir: &Path) -> bool {
    let src = fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
    let dst = fs::canonicalize(dest_dir).unwrap_or_else(|_| dest_dir.to_path_buf());
    dst == src || dst.starts_with(&src)
}

pub fn unique_dest(dest_dir: &Path, name: &str) -> PathBuf {
    let candidate = dest_dir.join(name);
    if candidate.symlink_metadata().is_err() {
        return candidate;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(at) if at > 0 => name.split_at(at),
        _ => (name, ""),
    };
    for n in 1u32.. {
        let next = dest_dir.join(format!("{stem} ({n}){ext}"));
        if next.symlink_metadata().is_err() {
            return next;
        }
    }
    candidate
}

fn copy_into(
    source: &Path,
    dest_dir: &Path,
    cancel: &AtomicBool,
    reporter: &mut Reporter<'_>,
) -> Result<PathBuf, String> {
    let meta = fs::symlink_metadata(source).map_err(why)?;
    if !meta.file_type().is_symlink() && meta.is_dir() && is_self_or_descendant(source, dest_dir) {
        return Err(tr("Cannot copy a folder into itself").to_owned());
    }
    let name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| tr("Invalid name").to_owned())?;
    let target = unique_dest(dest_dir, &name);
    copy_whole(source, &target, cancel, reporter)?;
    Ok(target)
}

/// Copies `source` to `target`, which is new, or leaves nothing there: a copy
/// cut short, by a full storage or the user, is not left looking whole.
fn copy_whole(
    source: &Path,
    target: &Path,
    cancel: &AtomicBool,
    reporter: &mut Reporter<'_>,
) -> Result<(), String> {
    copy_recursive(source, target, cancel, reporter).inspect_err(|_| {
        let _ = remove(target);
    })
}

/// Copies `source` to `target` like `copy_whole`, for an original that is
/// removed next: the copy is on the disk or card itself then, not only in
/// memory. A card pulled out or a dead battery would leave neither.
fn copy_to_last(
    source: &Path,
    target: &Path,
    cancel: &AtomicBool,
    reporter: &mut Reporter<'_>,
) -> Result<(), String> {
    // Opened before the copy, to hear of all that goes wrong writing it.
    let folder = target
        .parent()
        .ok_or_else(|| tr("Invalid name").to_owned())?;
    let storage = File::open(folder).map_err(why)?;
    copy_whole(source, target, cancel, reporter)?;
    write_out(&storage).map_err(|error| {
        let _ = remove(target);
        why(error)
    })
}

/// Writes out what waits in memory for the storage `on_it` lies on, at once
/// for a whole folder: a card is slow at one small file after the other.
fn write_out(on_it: &File) -> io::Result<()> {
    #[cfg(test)]
    if tests::CARD_IS_GONE.get() {
        return Err(io::Error::from_raw_os_error(libc::EIO));
    }
    // SAFETY: the descriptor is open for as long as `on_it` lives.
    match unsafe { libc::syncfs(on_it.as_raw_fd()) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

fn copy_recursive(
    source: &Path,
    target: &Path,
    cancel: &AtomicBool,
    reporter: &mut Reporter<'_>,
) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err(tr("Cancelled").to_owned());
    }
    let meta = fs::symlink_metadata(source).map_err(why)?;
    let label = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if meta.file_type().is_symlink() {
        let link_target = fs::read_link(source).map_err(why)?;
        symlink(&link_target, target).map_err(why)?;
        reporter.state.done_items += 1;
        reporter.tick(&label, false);
        return Ok(());
    }
    if meta.is_dir() {
        fs::create_dir(target).map_err(why)?;
        let _ = fs::set_permissions(target, meta.permissions());
        reporter.state.done_items += 1;
        reporter.tick(&label, false);
        let entries: Vec<PathBuf> = fs::read_dir(source)
            .map_err(why)?
            .flatten()
            .map(|e| e.path())
            .collect();
        for child in entries {
            if let Some(child_name) = child.file_name() {
                copy_recursive(&child, &target.join(child_name), cancel, reporter)?;
            }
        }
        return Ok(());
    }
    let mut input = File::open(source).map_err(why)?;
    let mut output = File::create(target).map_err(why)?;
    let mut buf = vec![0u8; COPY_BUF];
    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(output);
            let _ = fs::remove_file(target);
            return Err(tr("Cancelled").to_owned());
        }
        let read = input.read(&mut buf).map_err(why)?;
        if read == 0 {
            break;
        }
        output.write_all(&buf[..read]).map_err(why)?;
        reporter.state.done_bytes = reporter.state.done_bytes.saturating_add(read as u64);
        reporter.tick(&label, false);
    }
    let _ = fs::set_permissions(target, meta.permissions());
    reporter.state.done_items += 1;
    reporter.tick(&label, false);
    Ok(())
}

fn move_into(
    source: &Path,
    dest_dir: &Path,
    cancel: &AtomicBool,
    reporter: &mut Reporter<'_>,
) -> Result<PathBuf, String> {
    if source.parent() == Some(dest_dir) {
        return Ok(source.to_path_buf());
    }
    let meta = fs::symlink_metadata(source).map_err(why)?;
    if !meta.file_type().is_symlink() && meta.is_dir() && is_self_or_descendant(source, dest_dir) {
        return Err(tr("Cannot move a folder into itself").to_owned());
    }
    let name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| tr("Invalid name").to_owned())?;
    let target = unique_dest(dest_dir, &name);
    match fs::rename(source, &target) {
        Ok(()) => Ok(target),
        Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
            copy_to_last(source, &target, cancel, reporter)?;
            remove(source).map_err(why)?;
            Ok(target)
        }
        Err(error) => Err(why(error)),
    }
}

/// The user's Trash, or what to say without one.
fn trash() -> Result<PathBuf, String> {
    trash_root().ok_or_else(|| tr("Trash is unavailable").to_owned())
}

fn move_to_trash(
    trash: &Path,
    source: &Path,
    cancel: &AtomicBool,
    reporter: &mut Reporter<'_>,
) -> Result<(), String> {
    fs::symlink_metadata(source).map_err(why)?;
    let place = denial_trash::reserve(trash, source).map_err(|error| match error.kind() {
        io::ErrorKind::InvalidInput => tr("Invalid name").to_owned(),
        io::ErrorKind::AlreadyExists => tr("Could not reserve space in Trash").to_owned(),
        _ => why(error),
    })?;
    match fs::rename(source, &place.file) {
        Ok(()) => Ok(()),
        Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
            if let Err(error) = copy_to_last(source, &place.file, cancel, reporter) {
                place.give_up();
                return Err(error);
            }
            // The copy is whole. When removing the original stops half way,
            // the copy is all there is, so it stays in Trash.
            remove(source).map_err(why)
        }
        Err(error) => {
            place.give_up();
            Err(why(error))
        }
    }
}

fn restore_from_trash(
    trash: &Path,
    trashed_file: &Path,
    cancel: &AtomicBool,
    reporter: &mut Reporter<'_>,
) -> Result<PathBuf, String> {
    let mut info_name = trashed_file
        .file_name()
        .ok_or_else(|| tr("Invalid name").to_owned())?
        .to_os_string();
    info_name.push(".trashinfo");
    let info_file = trash.join("info").join(info_name);
    let home = crate::model::home_dir();
    let info = parse_trashinfo(&info_file, &home)
        .ok_or_else(|| tr("Original location is unknown").to_owned())?;
    let dest_dir = info
        .original
        .parent()
        .ok_or_else(|| tr("Original location is unknown").to_owned())?;
    fs::create_dir_all(dest_dir).map_err(why)?;
    let orig_name = info
        .original
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| tr("Invalid name").to_owned())?;
    let target = unique_dest(dest_dir, &orig_name);
    match fs::rename(trashed_file, &target) {
        Ok(()) => {}
        Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
            copy_to_last(trashed_file, &target, cancel, reporter)?;
            remove(trashed_file).map_err(why)?;
        }
        Err(error) => return Err(why(error)),
    }
    let _ = fs::remove_file(&info_file);
    Ok(target)
}

/// Removes `path` from the disk, a folder with all in it.
fn remove(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Deletes what lies in Trash for good. Anything else goes to Trash first,
/// so nothing that is not there is ever deleted here.
fn delete_path(path: &Path, cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err(tr("Cancelled").to_owned());
    }
    delete_from(&trash()?, path)
}

fn delete_from(trash: &Path, path: &Path) -> Result<(), String> {
    let Some(file_name) = path
        .file_name()
        .filter(|_| path.parent() == Some(trash.join("files").as_path()))
    else {
        return Err(tr("Only things in Trash are deleted permanently").to_owned());
    };
    remove(path).map_err(why)?;
    let mut info_name = file_name.to_os_string();
    info_name.push(".trashinfo");
    let _ = fs::remove_file(trash.join("info").join(info_name));
    Ok(())
}

/// What `trash` says of things that no longer lie in it.
fn orphans(trash: &Path) -> Vec<PathBuf> {
    let read = fs::read_dir(trash.join("info"));
    let infos = read.into_iter().flatten().flatten().map(|item| item.path());
    infos.filter(|info| is_orphan(trash, info)).collect()
}

fn is_orphan(trash: &Path, info: &Path) -> bool {
    info.extension().is_some_and(|ending| ending == "trashinfo")
        && info.file_stem().is_some_and(|name| {
            let file = fs::symlink_metadata(trash.join("files").join(name));
            file.is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        })
}

fn empty_trash(
    trash: Option<PathBuf>,
    cancel: &AtomicBool,
    tx: &async_channel::Sender<TransferProgress>,
) -> TransferOutcome {
    let Some(root) = trash else {
        return TransferOutcome {
            ok: false,
            cancelled: false,
            summary: tr("Trash is unavailable").to_owned(),
            created: Vec::new(),
        };
    };
    // Looked for before anything goes: what another app puts in Trash
    // meanwhile has its `.trashinfo` a moment before it is there itself.
    let orphans = orphans(&root);
    let entries: Vec<PathBuf> = fs::read_dir(root.join("files"))
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    let mut reporter = Reporter::new(tx, entries.len().max(1), 0);
    let mut errors = Vec::new();
    for (idx, path) in entries.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        reporter.tick(&name, true);
        if let Err(error) = delete_from(&root, &path) {
            errors.push(format!("{name}: {error}"));
        }
        reporter.state.done_items = idx + 1;
        reporter.tick(&name, true);
    }
    // What could not be deleted keeps its place of origin.
    if !cancel.load(Ordering::Relaxed) {
        for info in orphans.iter().filter(|info| is_orphan(&root, info)) {
            let _ = fs::remove_file(info);
        }
    }
    let cancelled = cancel.load(Ordering::Relaxed);
    TransferOutcome {
        ok: !cancelled && errors.is_empty(),
        cancelled,
        summary: if cancelled {
            tr("Cancelled").to_owned()
        } else if let Some(first) = errors.first() {
            first.clone()
        } else {
            tr("Trash emptied").to_owned()
        },
        created: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    thread_local! {
        /// Writing out to the card fails, on this thread.
        pub(super) static CARD_IS_GONE: Cell<bool> = const { Cell::new(false) };
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "denial-files-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn create_rename_copy_move_and_search_work() {
        let root = temp_dir("ops");
        let sub = create_folder(&root, "Notes").unwrap();
        let file = create_file(&sub, "todo.txt").unwrap();
        fs::write(&file, b"hello denial").unwrap();
        let renamed = rename_entry(&file, "tasks.txt").unwrap();
        assert!(renamed.ends_with("tasks.txt"));

        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, _rx) = async_channel::unbounded();
        // Copy in the same folder produces a unique name.
        let copy = run_transfer(
            TransferKind::Copy,
            vec![renamed.clone()],
            Some(sub.clone()),
            cancel.clone(),
            tx.clone(),
        );
        assert!(copy.ok);
        assert_eq!(copy.created.len(), 1);
        assert!(copy.created[0].ends_with("tasks (1).txt"));
        assert_eq!(fs::read(&copy.created[0]).unwrap(), b"hello denial");

        // Copying a folder into itself is refused cleanly.
        let nested = run_transfer(
            TransferKind::Copy,
            vec![sub.clone()],
            Some(sub.clone()),
            cancel.clone(),
            tx.clone(),
        );
        assert!(!nested.ok);

        // Recursive search finds both files.
        let hits = search_recursive(&root, "tasks", false, &cancel);
        assert_eq!(hits.len(), 2);

        // Move to root and delete.
        let moved = run_transfer(
            TransferKind::Move,
            vec![copy.created[0].clone()],
            Some(root.clone()),
            cancel.clone(),
            tx.clone(),
        );
        assert!(moved.ok);
        assert!(root.join("tasks (1).txt").exists());

        let (bytes, files, folders) = folder_stats(&root, &cancel);
        assert_eq!(bytes, 24);
        assert_eq!(files, 2);
        assert_eq!(folders, 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn only_things_in_trash_are_deleted() {
        let dir = temp_dir("guard");
        let trash = dir.join("Trash");
        fs::create_dir_all(trash.join("files/old")).unwrap();
        fs::create_dir_all(trash.join("info")).unwrap();
        fs::write(trash.join("info/old.trashinfo"), b"[Trash Info]").unwrap();
        let kept = dir.join("letter.txt");
        fs::write(&kept, b"dear").unwrap();
        assert!(delete_from(&trash, &kept).is_err());
        assert!(delete_from(&trash, &trash.join("files/../../letter.txt")).is_err());
        assert_eq!(fs::read(&kept).unwrap(), b"dear");
        delete_from(&trash, &trash.join("files/old")).unwrap();
        assert!(!trash.join("files/old").exists());
        assert!(!trash.join("info/old.trashinfo").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_copy_cut_short_leaves_nothing() {
        let dir = temp_dir("short");
        let (from, to) = (dir.join("from"), dir.join("to"));
        fs::create_dir_all(from.join("sub")).unwrap();
        fs::write(from.join("a"), b"a").unwrap();
        // Not a file that can be read to its end: the copy fails on it.
        fs::write(from.join("sub/b"), b"b").unwrap();
        std::os::unix::net::UnixListener::bind(from.join("sub/socket")).unwrap();
        let (tx, _rx) = async_channel::unbounded();
        let mut reporter = Reporter::new(&tx, 1, 0);
        let cancel = AtomicBool::new(false);
        assert!(copy_whole(&from, &to, &cancel, &mut reporter).is_err());
        assert!(!to.exists());
        assert!(from.join("sub/b").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Between two storages the original goes only once its copy is written
    /// out: by moving, to Trash and back.
    #[test]
    fn the_original_stays_until_the_copy_is_written_out() {
        let here = temp_dir("card");
        let card = Path::new("/dev/shm").join(here.file_name().unwrap());
        if fs::create_dir(&card).is_err()
            || fs::metadata(&card).unwrap().dev() == fs::metadata(&here).unwrap().dev()
        {
            eprintln!("skipped: no second storage here");
            return;
        }
        let trash = here.join("Trash");
        let photos = card.join("photos");
        fs::create_dir(&photos).unwrap();
        fs::write(photos.join("a.jpg"), b"photo").unwrap();
        let (tx, _rx) = async_channel::unbounded();
        let mut reporter = Reporter::new(&tx, 1, 0);
        let cancel = AtomicBool::new(false);
        let count = |folder: &Path| fs::read_dir(folder).unwrap().count();

        CARD_IS_GONE.set(true);
        assert!(move_into(&photos, &here, &cancel, &mut reporter).is_err());
        assert!(!here.join("photos").exists());
        assert!(move_to_trash(&trash, &photos, &cancel, &mut reporter).is_err());
        assert_eq!(count(&trash.join("files")) + count(&trash.join("info")), 0);
        assert_eq!(fs::read(photos.join("a.jpg")).unwrap(), b"photo");
        CARD_IS_GONE.set(false);
        move_to_trash(&trash, &photos, &cancel, &mut reporter).unwrap();
        assert!(!photos.exists());

        let trashed = trash.join("files/photos");
        CARD_IS_GONE.set(true);
        assert!(restore_from_trash(&trash, &trashed, &cancel, &mut reporter).is_err());
        assert!(!photos.exists() && trash.join("info/photos.trashinfo").exists());
        assert_eq!(fs::read(trashed.join("a.jpg")).unwrap(), b"photo");
        CARD_IS_GONE.set(false);
        restore_from_trash(&trash, &trashed, &cancel, &mut reporter).unwrap();
        let moved = move_into(&photos, &here, &cancel, &mut reporter).unwrap();
        assert_eq!(fs::read(moved.join("a.jpg")).unwrap(), b"photo");
        assert!(!photos.exists());
        fs::remove_dir_all(&card).unwrap();
        fs::remove_dir_all(&here).unwrap();
    }

    #[test]
    fn what_stays_in_trash_keeps_its_origin() {
        let trash = temp_dir("empty").join("Trash");
        fs::create_dir_all(trash.join("files/stuck/sub")).unwrap();
        fs::create_dir_all(trash.join("info")).unwrap();
        fs::write(trash.join("files/stuck/sub/a"), b"a").unwrap();
        fs::write(trash.join("files/old"), b"old").unwrap();
        for name in ["stuck", "old", "orphan"] {
            fs::write(
                trash.join(format!("info/{name}.trashinfo")),
                b"[Trash Info]",
            )
            .unwrap();
        }
        let sub = trash.join("files/stuck/sub");
        let allow = |mode| fs::set_permissions(&sub, fs::Permissions::from_mode(mode)).unwrap();
        allow(0o500);
        let info = |name: &str| trash.join(format!("info/{name}.trashinfo")).exists();
        let (tx, _rx) = async_channel::unbounded();
        let empty = || empty_trash(Some(trash.clone()), &AtomicBool::new(false), &tx);
        // Root may delete it all the same.
        if fs::write(sub.join("b"), b"").is_err() {
            assert!(!empty().ok);
            assert!(sub.join("a").exists() && info("stuck"));
            assert!(!info("old") && !info("orphan"));
        }
        allow(0o700);
        assert!(empty().ok);
        assert!(!trash.join("files/stuck").exists() && !info("stuck"));
        fs::remove_dir_all(trash.parent().unwrap()).unwrap();
    }

    /// Something another app puts in Trash while it is emptied: told of
    /// before it is there itself.
    #[test]
    fn what_comes_while_trash_is_emptied_keeps_its_origin() {
        let trash = temp_dir("meanwhile").join("Trash");
        fs::create_dir_all(trash.join("files")).unwrap();
        fs::create_dir_all(trash.join("info")).unwrap();
        let before = orphans(&trash);
        let info = trash.join("info/photo.jpg.trashinfo");
        fs::write(&info, b"[Trash Info]").unwrap();
        assert!(is_orphan(&trash, &info));
        assert!(before.is_empty(), "so it is not among those that go");
        fs::write(trash.join("files/photo.jpg"), b"photo").unwrap();
        assert!(!is_orphan(&trash, &info));
        fs::remove_dir_all(trash.parent().unwrap()).unwrap();
    }

    #[test]
    fn dates_of_the_trash_are_shown_the_users_way() {
        assert_eq!(shown_deletion("2026-12-20T10:07:33"), "2026-12-20 10:07");
        assert_eq!(shown_deletion("yesterday"), "yesterday");
    }

    #[test]
    fn xbel_bookmark_parser_extracts_file_uris() {
        let xml = r#"<xbel><bookmark href="file:///home/me/a%20b.txt" added="2026-12-20T10:00:00Z" modified="2026-12-21T12:00:00Z" visited="2026-12-22T09:00:00Z"/></xbel>"#;
        let parsed = parse_xbel_bookmarks(xml);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].0, "2026-12-22T09:00:00Z");
        assert_eq!(parsed[0].1, PathBuf::from("/home/me/a b.txt"));
    }
}
