//! What `cargo xtask dev` watches: the app's sources (Rust, the Kotlin syntax's `.kt` files, manifests, resources)
//! under some directories, with the system's own file events — inotify on Linux (and Android's hosts), Windows'
//! `ReadDirectoryChangesW`, macOS's FSEvents —, else (another system, or the system's refusing: too many inotify
//! watches) by looking at the files' times and sizes twice a second. Changes come on a channel as the paths that
//! changed; [`Debounced`] gathers a burst of them (an editor's save is several events, a `git checkout` many) into
//! one rebuild.
//!
//! Not watched: build output and tools' directories (`target`, `build`, `.git`, `.gradle`, `node_modules`, any
//! hidden one), and editors' scratch files (`~` backups, `.swp`, `#…#`, `.tmp`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

/// A directory not looked into.
pub fn ignored_dir(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "target" | "build" | "node_modules" | "out" | "dist")
}

/// A file whose change isn't the sources' (an editor's scratch file).
pub fn ignored_file(name: &str) -> bool {
    name.ends_with('~')
        || name.ends_with(".swp")
        || name.ends_with(".swx")
        || name.ends_with(".tmp")
        || (name.starts_with('#') && name.ends_with('#'))
        || name.starts_with(".#")
        || name == "4913" // (vim's probe file)
}

/// Whether a changed path is one the sources' (none of its components ignored, from `roots`' on). A path named as
/// an ignored directory is one only while it is a file (a `target` directory removed — `cargo clean` — is no
/// change of the sources).
pub fn relevant(path: &Path, roots: &[PathBuf]) -> bool {
    let Some(parts) = below_root(path, roots) else { return false };
    let Some((file, dirs)) = parts.split_last() else { return false };
    !dirs.iter().any(|d| ignored_dir(d)) && !ignored_file(file) && (!ignored_dir(file) || path.is_file())
}

/// `path`'s components from the root it is under; none if it is under none.
fn below_root(path: &Path, roots: &[PathBuf]) -> Option<Vec<String>> {
    let root = roots.iter().find(|r| path.starts_with(r))?;
    let rest = path.strip_prefix(root).ok()?;
    Some(rest.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect())
}

/// What a system's event about `path` tells (where its events name directories as well as files: Windows', macOS'):
/// a file's change, the file; a directory made or moved in (`made`), the files in it — its events don't list what
/// it brought, and only a file is a change of the sources —; a directory's other events (its times, its entries
/// changing) nothing: its files' own events say what changed. A path no longer there (removed) as it is. False once
/// nobody listens.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn send_change(path: PathBuf, made: bool, roots: &[PathBuf], changes: &Sender<PathBuf>) -> bool {
    if path.is_dir() {
        let watched = below_root(&path, roots).is_some_and(|parts| !parts.iter().any(|d| ignored_dir(d)));
        if made && watched {
            for file in snapshot(std::slice::from_ref(&path)).into_keys() {
                if changes.send(file).is_err() {
                    return false;
                }
            }
        }
        return true;
    }
    changes.send(path).is_ok()
}

/// How the watcher learns of changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Backend {
    /// The system's file events.
    Events,
    /// Looking at the files twice a second.
    Polling,
}

/// Watches `roots` (each a directory, its subdirectories too), sending each relevant path that changed; the
/// system's events where it has them (`polling`: never). What it watches with.
pub fn watch(roots: Vec<PathBuf>, polling: bool, changes: Sender<PathBuf>) -> Backend {
    if !polling && system::start(&roots, &changes) {
        return Backend::Events;
    }
    std::thread::Builder::new()
        .name("kompoz-dev-poll".into())
        .spawn(move || poll(&roots, &changes))
        .expect("a thread to watch the sources on");
    Backend::Polling
}

/// The files under `dir` (not ignored ones) with their times and sizes.
fn snapshot(roots: &[PathBuf]) -> BTreeMap<PathBuf, (Option<SystemTime>, u64)> {
    let mut files = BTreeMap::new();
    let mut stack: Vec<PathBuf> = roots.to_vec();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if !ignored_dir(&name) {
                    stack.push(entry.path());
                }
            } else if !ignored_file(&name)
                && let Ok(meta) = entry.metadata()
            {
                files.insert(entry.path(), (meta.modified().ok(), meta.len()));
            }
        }
    }
    files
}

/// Polling: the snapshots compared, what differs sent, until nobody listens.
fn poll(roots: &[PathBuf], changes: &Sender<PathBuf>) {
    let mut before = snapshot(roots);
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let now = snapshot(roots);
        let changed = now.iter().filter(|(p, v)| before.get(*p) != Some(v)).map(|(p, _)| p);
        let removed = before.keys().filter(|p| !now.contains_key(*p));
        for path in changed.chain(removed) {
            if changes.send(path.clone()).is_err() {
                return;
            }
        }
        before = now;
    }
}

/// A burst of changes gathered: what [`Debounced::next`] returns once they have stopped coming for `quiet`.
pub struct Debounced {
    changes: Receiver<PathBuf>,
    quiet: Duration,
    /// However long changes keep coming, a rebuild at most this long after the first.
    longest: Duration,
}

impl Debounced {
    pub fn new(changes: Receiver<PathBuf>, quiet: Duration) -> Debounced {
        Debounced { changes, quiet, longest: quiet * 10 }
    }

    /// The next burst's paths (sorted, each once), waiting at most `timeout` for its first (none: nothing came,
    /// or the watcher is gone — `Err`).
    pub fn next(&self, timeout: Duration) -> Result<Option<Vec<PathBuf>>, ()> {
        let first = match self.changes.recv_timeout(timeout) {
            Ok(path) => path,
            Err(RecvTimeoutError::Timeout) => return Ok(None),
            Err(RecvTimeoutError::Disconnected) => return Err(()),
        };
        let started = Instant::now();
        let mut paths = vec![first];
        loop {
            let left = self.longest.saturating_sub(started.elapsed());
            if left.is_zero() {
                break;
            }
            match self.changes.recv_timeout(self.quiet.min(left)) {
                Ok(path) => paths.push(path),
                Err(_) => break,
            }
        }
        paths.sort();
        paths.dedup();
        Ok(Some(paths))
    }
}

/// A watcher of `roots` and its debouncer, the paths it sends filtered (`relevant`).
pub fn watcher(roots: &[PathBuf], polling: bool, quiet: Duration) -> (Debounced, Backend) {
    let (raw_tx, raw_rx) = mpsc::channel::<PathBuf>();
    let backend = watch(roots.to_vec(), polling, raw_tx);
    let (tx, rx) = mpsc::channel();
    let roots = roots.to_vec();
    std::thread::Builder::new()
        .name("kompoz-dev-filter".into())
        .spawn(move || {
            for path in raw_rx {
                if relevant(&path, &roots) && tx.send(path).is_err() {
                    return;
                }
            }
        })
        .expect("a thread to filter the changes on");
    (Debounced::new(rx, quiet), backend)
}

// ---- The systems' own events ----

#[cfg(any(target_os = "linux", target_os = "android"))]
mod system {
    //! inotify: a watch on every directory (inotify isn't recursive), one added for each directory made since.

    use super::ignored_dir;
    use std::collections::HashMap;
    use std::ffi::{CString, OsStr};
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::Sender;

    const MASK: u32 = libc::IN_CREATE
        | libc::IN_CLOSE_WRITE
        | libc::IN_MODIFY
        | libc::IN_MOVED_FROM
        | libc::IN_MOVED_TO
        | libc::IN_DELETE
        | libc::IN_ATTRIB;

    struct Inotify {
        fd: i32,
        dirs: HashMap<i32, PathBuf>,
    }

    impl Inotify {
        /// `dir` and the directories under it watched; false if the system refused one (its watches used up).
        fn add_tree(&mut self, dir: &Path) -> bool {
            let Ok(c) = CString::new(dir.as_os_str().as_bytes()) else { return true };
            // SAFETY: `fd` is the inotify instance's, `c` a NUL-terminated path.
            let wd = unsafe { libc::inotify_add_watch(self.fd, c.as_ptr(), MASK) };
            if wd < 0 {
                // (gone since: fine; out of watches: not)
                return std::io::Error::last_os_error().raw_os_error() != Some(libc::ENOSPC);
            }
            self.dirs.insert(wd, dir.to_path_buf());
            let Ok(entries) = std::fs::read_dir(dir) else { return true };
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|t| t.is_dir())
                    && !ignored_dir(&entry.file_name().to_string_lossy())
                    && !self.add_tree(&entry.path())
                {
                    return false;
                }
            }
            true
        }
    }

    pub(super) fn start(roots: &[PathBuf], changes: &Sender<PathBuf>) -> bool {
        // SAFETY: no arguments but flags; a new descriptor or -1.
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if fd < 0 {
            return false;
        }
        let mut inotify = Inotify { fd, dirs: HashMap::new() };
        for root in roots {
            if !inotify.add_tree(root) {
                // SAFETY: our descriptor, closed once.
                unsafe { libc::close(fd) };
                return false;
            }
        }
        let changes = changes.clone();
        std::thread::Builder::new().name("kompoz-dev-inotify".into()).spawn(move || read(inotify, changes)).is_ok()
    }

    fn read(mut inotify: Inotify, changes: Sender<PathBuf>) {
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            // SAFETY: reads at most the buffer's length into it.
            let n = unsafe { libc::read(inotify.fd, buffer.as_mut_ptr().cast(), buffer.len()) };
            if n <= 0 {
                if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return;
            }
            let mut at = 0usize;
            let header = std::mem::size_of::<libc::inotify_event>();
            while at + header <= n as usize {
                // SAFETY: the kernel wrote whole events: a header, then `len` bytes of name; read unaligned.
                let event: libc::inotify_event = unsafe { std::ptr::read_unaligned(buffer.as_ptr().add(at).cast()) };
                let name_bytes = &buffer[at + header..at + header + event.len as usize];
                let name = name_bytes.split(|b| *b == 0).next().unwrap_or_default();
                at += header + event.len as usize;
                let Some(dir) = inotify.dirs.get(&event.wd).cloned() else { continue };
                let path = if name.is_empty() { dir } else { dir.join(OsStr::from_bytes(name)) };
                if event.mask & libc::IN_ISDIR != 0 {
                    if event.mask & (libc::IN_CREATE | libc::IN_MOVED_TO) != 0
                        && !ignored_dir(&String::from_utf8_lossy(name))
                    {
                        inotify.add_tree(&path);
                        // (what was made in it before its watch: its files are changes too)
                        for file in super::snapshot(std::slice::from_ref(&path)).into_keys() {
                            let _ = changes.send(file);
                        }
                    }
                    continue;
                }
                if changes.send(path).is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(windows)]
mod system {
    //! `ReadDirectoryChangesW` on each root, its subtree with it: a thread each, blocking in the call.

    use std::path::PathBuf;
    use std::sync::mpsc::Sender;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ACTION_ADDED, FILE_ACTION_RENAMED_NEW_NAME, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY,
        FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
        FILE_NOTIFY_CHANGE_SIZE, FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING, ReadDirectoryChangesW,
    };
    use windows::core::HSTRING;

    /// A directory's handle, sent to its thread.
    struct Dir(HANDLE);
    // SAFETY: a kernel handle, used by one thread at a time (moved to the watching thread).
    unsafe impl Send for Dir {}

    pub(super) fn start(roots: &[PathBuf], changes: &Sender<PathBuf>) -> bool {
        let mut handles = Vec::new();
        for root in roots {
            // SAFETY: a path as a wide string; the directory opened for listing its changes.
            let handle = unsafe {
                CreateFileW(
                    &HSTRING::from(root.as_os_str()),
                    FILE_LIST_DIRECTORY.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS,
                    None,
                )
            };
            match handle {
                Ok(h) => handles.push((root.clone(), Dir(h))),
                Err(_) => {
                    for (_, Dir(h)) in handles {
                        // SAFETY: handles opened above, closed once.
                        unsafe {
                            let _ = CloseHandle(h);
                        }
                    }
                    return false;
                }
            }
        }
        for (root, dir) in handles {
            let changes = changes.clone();
            let spawned =
                std::thread::Builder::new().name("kompoz-dev-rdcw".into()).spawn(move || read(root, dir, changes));
            if spawned.is_err() {
                return false;
            }
        }
        true
    }

    fn read(root: PathBuf, dir: Dir, changes: Sender<PathBuf>) {
        // (DWORD-aligned, as the call wants)
        let mut buffer = vec![0u32; 16 * 1024];
        loop {
            let mut written = 0u32;
            // SAFETY: the buffer's bytes for the call to fill, synchronously; `written` what it did.
            let read = unsafe {
                ReadDirectoryChangesW(
                    dir.0,
                    buffer.as_mut_ptr().cast(),
                    (buffer.len() * 4) as u32,
                    true,
                    FILE_NOTIFY_CHANGE_FILE_NAME
                        | FILE_NOTIFY_CHANGE_DIR_NAME
                        | FILE_NOTIFY_CHANGE_LAST_WRITE
                        | FILE_NOTIFY_CHANGE_SIZE,
                    Some(&mut written),
                    None,
                    None,
                )
            };
            if read.is_err() {
                // SAFETY: our handle, closed once.
                unsafe {
                    let _ = CloseHandle(dir.0);
                }
                return;
            }
            // (0 written: more changed than the buffer holds, which files unknown: all the root's, a rebuild)
            if written == 0 {
                if !super::send_change(root.clone(), true, std::slice::from_ref(&root), &changes) {
                    return;
                }
                continue;
            }
            let bytes = buffer.as_ptr().cast::<u8>();
            let mut at = 0usize;
            loop {
                // SAFETY: the call wrote a chain of FILE_NOTIFY_INFORMATION records from the start, each at its
                // predecessor's NextEntryOffset, DWORD-aligned, the name `FileNameLength` bytes of UTF-16 after
                // its header.
                let info = unsafe { &*bytes.add(at).cast::<FILE_NOTIFY_INFORMATION>() };
                let name =
                    unsafe { std::slice::from_raw_parts(info.FileName.as_ptr(), info.FileNameLength as usize / 2) };
                let path = root.join(String::from_utf16_lossy(name));
                // (its subtree's directories reported too: FILE_NOTIFY_CHANGE_DIR_NAME, a directory's entries
                // written; one made or moved in is its files)
                let made = info.Action == FILE_ACTION_ADDED || info.Action == FILE_ACTION_RENAMED_NEW_NAME;
                if !super::send_change(path, made, std::slice::from_ref(&root), &changes) {
                    return;
                }
                if info.NextEntryOffset == 0 {
                    break;
                }
                at += info.NextEntryOffset as usize;
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    //! FSEvents (CoreServices): a stream of the roots' file-level events on a dispatch queue of its own.

    use std::ffi::{CStr, c_char, c_void};
    use std::path::PathBuf;
    use std::sync::mpsc::Sender;

    type CFAllocatorRef = *const c_void;
    type CFArrayRef = *const c_void;
    type CFStringRef = *const c_void;
    type FSEventStreamRef = *mut c_void;
    type DispatchQueue = *mut c_void;

    #[repr(C)]
    struct FSEventStreamContext {
        version: isize,
        info: *mut c_void,
        retain: *const c_void,
        release: *const c_void,
        copy_description: *const c_void,
    }

    type Callback = extern "C" fn(FSEventStreamRef, *mut c_void, usize, *mut c_void, *const u32, *const u64);

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const SINCE_NOW: u64 = u64::MAX;
    const NO_DEFER: u32 = 0x02;
    const FILE_EVENTS: u32 = 0x10;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithBytes(
            alloc: CFAllocatorRef,
            bytes: *const u8,
            length: isize,
            encoding: u32,
            external: u8,
        ) -> CFStringRef;
        fn CFArrayCreate(
            alloc: CFAllocatorRef,
            values: *const *const c_void,
            count: isize,
            callbacks: *const c_void,
        ) -> CFArrayRef;
        static kCFTypeArrayCallBacks: c_void;
    }

    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn FSEventStreamCreate(
            alloc: CFAllocatorRef,
            callback: Callback,
            context: *const FSEventStreamContext,
            paths: CFArrayRef,
            since: u64,
            latency: f64,
            flags: u32,
        ) -> FSEventStreamRef;
        fn FSEventStreamSetDispatchQueue(stream: FSEventStreamRef, queue: DispatchQueue);
        fn FSEventStreamStart(stream: FSEventStreamRef) -> u8;
    }

    unsafe extern "C" {
        fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> DispatchQueue;
    }

    /// An event's flags: the item made, renamed (moved in or out), or the directory's events lost (rescan it).
    const ITEM_CREATED: u32 = 0x100;
    const ITEM_RENAMED: u32 = 0x800;
    const MUST_SCAN_SUB_DIRS: u32 = 0x1;

    /// What the stream's callback is given: where the changes go, and the roots watched.
    type Context = (Sender<PathBuf>, Vec<PathBuf>);

    /// The paths of a batch of events (`paths`: C strings, the stream made without kFSEventStreamCreateFlagUseCFTypes)
    /// with their flags: with file events (kFSEventStreamCreateFlagFileEvents) a directory's own are told too.
    extern "C" fn events(
        _: FSEventStreamRef,
        info: *mut c_void,
        count: usize,
        paths: *mut c_void,
        flags: *const u32,
        _: *const u64,
    ) {
        // SAFETY: `info` is the context the stream was made with (leaked: the stream lives as long as the program);
        // `paths` holds `count` NUL-terminated paths, `flags` `count` flags.
        let (changes, roots) = unsafe { &*(info as *const Context) };
        let paths = paths as *const *const c_char;
        for i in 0..count {
            let (path, flags) = unsafe { (CStr::from_ptr(*paths.add(i)), *flags.add(i)) };
            let path = PathBuf::from(path.to_string_lossy().into_owned());
            let made = flags & (ITEM_CREATED | ITEM_RENAMED | MUST_SCAN_SUB_DIRS) != 0;
            if !super::send_change(path, made, roots, changes) {
                return;
            }
        }
    }

    pub(super) fn start(roots: &[PathBuf], changes: &Sender<PathBuf>) -> bool {
        // SAFETY: CoreFoundation's and FSEvents' calls as documented; the strings and array kept by the stream (it
        // retains them), the context leaked for the stream's callback.
        unsafe {
            let strings: Vec<CFStringRef> = roots
                .iter()
                .map(|r| {
                    let bytes = r.to_string_lossy().into_owned();
                    CFStringCreateWithBytes(
                        std::ptr::null(),
                        bytes.as_ptr(),
                        bytes.len() as isize,
                        K_CF_STRING_ENCODING_UTF8,
                        0,
                    )
                })
                .collect();
            if strings.iter().any(|s| s.is_null()) {
                return false;
            }
            let array = CFArrayCreate(
                std::ptr::null(),
                strings.as_ptr(),
                strings.len() as isize,
                &raw const kCFTypeArrayCallBacks,
            );
            let context: *mut Context = Box::into_raw(Box::new((changes.clone(), roots.to_vec())));
            let context = FSEventStreamContext {
                version: 0,
                info: context.cast(),
                retain: std::ptr::null(),
                release: std::ptr::null(),
                copy_description: std::ptr::null(),
            };
            let stream =
                FSEventStreamCreate(std::ptr::null(), events, &context, array, SINCE_NOW, 0.05, NO_DEFER | FILE_EVENTS);
            if stream.is_null() {
                return false;
            }
            let queue = dispatch_queue_create(c"kompoz-dev-fsevents".as_ptr(), std::ptr::null());
            FSEventStreamSetDispatchQueue(stream, queue);
            FSEventStreamStart(stream) != 0
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android", windows, target_os = "macos")))]
mod system {
    use std::path::PathBuf;
    use std::sync::mpsc::Sender;

    /// No events of the system's here: polling.
    pub(super) fn start(_: &[PathBuf], _: &Sender<PathBuf>) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::current_dir()
            .unwrap()
            .join("../target/xtask-tests")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        dir.canonicalize().unwrap()
    }

    /// What a watcher of `root` sees of an edit, a new file in a new directory, a scratch file and build output.
    fn sees(root: &Path, polling: bool) {
        let roots = vec![root.to_path_buf()];
        let (debounced, backend) = watcher(&roots, polling, Duration::from_millis(300));
        assert_eq!(backend, if polling { Backend::Polling } else { Backend::Events });
        // (the poller's first look before the edits)
        std::thread::sleep(Duration::from_millis(700));
        std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(root.join("src/main.rs~"), "backup").unwrap();
        std::fs::create_dir_all(root.join("target/debug")).unwrap();
        std::fs::write(root.join("target/debug/app"), "built").unwrap();
        std::fs::create_dir_all(root.join("src/screens")).unwrap();
        std::fs::write(root.join("src/screens/home.kt"), "fun Home() {}").unwrap();
        let mut seen = Vec::new();
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until
            && !(seen.contains(&root.join("src/main.rs")) && seen.contains(&root.join("src/screens/home.kt")))
        {
            if let Ok(Some(paths)) = debounced.next(Duration::from_millis(500)) {
                seen.extend(paths);
            }
        }
        assert!(seen.contains(&root.join("src/main.rs")), "{seen:?}");
        assert!(seen.contains(&root.join("src/screens/home.kt")), "{seen:?}");
        assert!(!seen.iter().any(|p| p.ends_with("main.rs~") || p.starts_with(root.join("target"))), "{seen:?}");
    }

    #[test]
    fn the_system_s_events_see_the_sources_change() {
        let root = temp("events");
        sees(&root, false);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn polling_sees_the_sources_change() {
        let root = temp("polling");
        sees(&root, true);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The margins are wide on purpose: a shared CI runner (macOS' especially) can stretch a 50 ms sleep past a
    /// tight quiet time and split the burst, so the quiet time is twenty gaps long and the later change comes three
    /// quiet times after the burst.
    #[test]
    fn a_burst_is_one_rebuild() {
        let (tx, rx) = mpsc::channel();
        let debounced = Debounced::new(rx, Duration::from_secs(1));
        let sender = std::thread::spawn(move || {
            for i in 0..5 {
                tx.send(PathBuf::from(format!("/src/{}.rs", i % 3))).unwrap();
                std::thread::sleep(Duration::from_millis(50));
            }
            std::thread::sleep(Duration::from_secs(3));
            tx.send(PathBuf::from("/src/later.rs")).unwrap();
        });
        let first = debounced.next(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(first, [PathBuf::from("/src/0.rs"), PathBuf::from("/src/1.rs"), PathBuf::from("/src/2.rs")]);
        let second = debounced.next(Duration::from_secs(10)).unwrap().unwrap();
        assert_eq!(second, [PathBuf::from("/src/later.rs")]);
        sender.join().unwrap();
        assert!(debounced.next(Duration::from_millis(100)).is_err());
    }

    /// What an event naming a directory tells (Windows' and macOS' events name them): one made, its files; one
    /// changed, nothing; an ignored one, nothing; a file, itself.
    #[test]
    fn a_directory_s_event_is_its_files() {
        let root = temp("directories");
        std::fs::create_dir_all(root.join("src/screens")).unwrap();
        std::fs::write(root.join("src/screens/home.kt"), "").unwrap();
        std::fs::write(root.join("src/screens/home.kt~"), "").unwrap();
        std::fs::create_dir_all(root.join("target/debug")).unwrap();
        std::fs::write(root.join("target/debug/app"), "").unwrap();
        let roots = vec![root.clone()];
        let told = |path: PathBuf, made: bool| {
            let (tx, rx) = mpsc::channel();
            assert!(send_change(path, made, &roots, &tx));
            drop(tx);
            rx.into_iter().collect::<Vec<_>>()
        };
        let home = root.join("src").join("screens").join("home.kt");
        assert_eq!(told(root.join("src").join("screens"), true), vec![home.clone()]);
        assert_eq!(told(root.join("src"), false), Vec::<PathBuf>::new());
        assert_eq!(told(root.join("target"), true), Vec::<PathBuf>::new());
        assert_eq!(told(home.clone(), false), vec![home.clone()]);
        // (the root itself, a lost batch's: all its files)
        assert_eq!(told(root.clone(), true), [home]);
        // A removed directory named as an ignored one: no change of the sources.
        std::fs::remove_dir_all(root.join("target")).unwrap();
        assert!(!relevant(&root.join("target"), &roots));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn what_is_watched() {
        let roots = [PathBuf::from("/app")];
        assert!(relevant(Path::new("/app/src/lib.rs"), &roots));
        assert!(relevant(Path::new("/app/kompozResources/values/strings.xml"), &roots));
        assert!(!relevant(Path::new("/app/target/debug/app"), &roots));
        assert!(!relevant(Path::new("/app/.git/index"), &roots));
        assert!(!relevant(Path::new("/app/src/.main.rs.swp"), &roots));
        assert!(!relevant(Path::new("/app/src/#main.rs#"), &roots));
        assert!(!relevant(Path::new("/elsewhere/src/lib.rs"), &roots));
    }
}
