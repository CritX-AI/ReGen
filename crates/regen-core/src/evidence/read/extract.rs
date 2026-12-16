// SPDX-License-Identifier: Apache-2.0
//! Unpack through directory handles.
//!
//! Resolve the caller's parent once, then create each member relative to a held
//! directory. Publish the stage only when every member matches its binding.
use super::{Archive, Result, invalid, io_error};
use rustix::{
    fd::{AsFd, OwnedFd},
    fs::{self, AtFlags, FileType, Mode, OFlags, RenameFlags, Stat},
    io::Errno,
};
use std::{
    fs::File,
    path::{Component, Path},
    sync::atomic::{AtomicU64, Ordering},
};
const DIR: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
static ID: AtomicU64 = AtomicU64::new(0);
#[cfg(test)]
type Hook = std::cell::RefCell<Option<Box<dyn FnMut(&str)>>>;
#[cfg(test)]
thread_local! {
    /// Called with the stage's name in the parent before it is checked and published.
    pub(super) static BEFORE_PUBLISH: Hook = std::cell::RefCell::new(None);
    /// Staging directories this thread has created.
    pub(super) static STAGED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// A member index at which writing into the stage fails.
    pub(super) static FAIL_AT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    /// A step after the stage exists that fails: `fstat`, `check` (cleanup's identity check) or
    /// `clear` (cleanup's removal of what was written).
    pub(super) static FAULT: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}
fn descend(root: impl AsFd, path: &Path, create: bool) -> Result<OwnedFd> {
    let mut fd = rustix::io::dup(root).map_err(io_error)?;
    for c in path.components() {
        match c {
            Component::CurDir => (),
            Component::Normal(name) => {
                if create {
                    match fs::mkdirat(&fd, name, Mode::RWXU) {
                        Ok(()) | Err(Errno::EXIST) => (),
                        Err(e) => return Err(io_error(e)),
                    }
                }
                fd = fs::openat(&fd, name, DIR, Mode::empty()).map_err(|e| {
                    invalid(&format!(
                        "cannot open a directory without following links: {e}"
                    ))
                })?;
            }
            _ => return Err(invalid("choose a path without parent traversal")),
        }
    }
    Ok(fd)
}
/// Follow the parent as named. Refuse an existing destination, including a link.
fn parent(dest: &Path) -> Result<OwnedFd> {
    let name = dest
        .file_name()
        .ok_or_else(|| invalid("choose a new destination directory"))?;
    let named = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = fs::open(
        named,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io_error)?;
    match fs::statat(&parent, name, AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => Ok(parent),
        Err(e) => Err(io_error(e)),
        Ok(st) if FileType::from_raw_mode(st.st_mode) == FileType::Symlink => Err(invalid(
            "the destination name is a symbolic link, which unpack does not follow; name a new directory, or name the link's target itself",
        )),
        Ok(_) => Err(invalid("choose a new destination directory")),
    }
}
/// Whether `name` in `parent` still denotes the directory `held`, without following a link.
#[cfg(test)]
fn fault(step: &str) -> bool {
    FAULT.with(|f| f.get() == Some(step))
}
#[cfg(not(test))]
const fn fault(_: &str) -> bool {
    false
}
/// Whether the entry named `name` in the parent is a directory, and, where its identity is
/// known, the held stage itself. An error while checking is returned as such.
fn ours(parent: &OwnedFd, name: &str, held: Option<&Stat>) -> std::result::Result<bool, Errno> {
    let st = fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
    Ok(FileType::from_raw_mode(st.st_mode) == FileType::Directory
        && held.is_none_or(|h| st.st_dev == h.st_dev && st.st_ino == h.st_ino))
}
/// The stage is still the held directory, before writing and before publishing.
fn same(parent: &OwnedFd, name: &str, held: &Stat) -> Result<()> {
    match ours(parent, name, Some(held)) {
        Ok(true) => Ok(()),
        Ok(false) => Err(replaced()),
        Err(e) => Err(io_error(format!(
            "the staging directory {name} could not be checked: {e}"
        ))),
    }
}
/// What cleanup found after a failure: the stage is gone, it remains (and why), or whether it
/// remains could not be established (and why).
enum Cleanup {
    Removed,
    Remains(String),
    Unknown(String),
}
/// Remove what was written and then the stage itself, by its name in the parent and only while
/// that name is still the held stage; the outcome is decided by the stage, not by the children.
fn cleanup(
    a: &Archive,
    parent: &OwnedFd,
    stage: &str,
    root: Option<&OwnedFd>,
    held: Option<&Stat>,
) -> Cleanup {
    if let Some(root) = root {
        // A child that cannot be removed shows as a stage that cannot be removed below.
        let _ = if fault("clear") {
            Err(io_error("clear refused (test)"))
        } else {
            clear(a, root)
        };
    }
    let checked = if fault("check") {
        Err(Errno::IO)
    } else {
        ours(parent, stage, held)
    };
    match checked {
        Err(e) => Cleanup::Unknown(e.to_string()),
        Ok(false) => Cleanup::Remains("another entry now has its name and was left alone".into()),
        Ok(true) => match fs::unlinkat(parent, stage, AtFlags::REMOVEDIR) {
            Ok(()) => Cleanup::Removed,
            Err(e) => Cleanup::Remains(e.to_string()),
        },
    }
}
/// A failure after the stage exists: clean up and say what is true about the stage.
fn after(
    a: &Archive,
    parent: &OwnedFd,
    stage: &str,
    root: Option<&OwnedFd>,
    held: Option<&Stat>,
    mut e: crate::Error,
) -> crate::Error {
    match cleanup(a, parent, stage, root, held) {
        Cleanup::Removed => (),
        Cleanup::Remains(why) => {
            e.message = format!(
                "{}; the staging directory {stage} beside the destination remains: {why}",
                e.message
            );
        }
        Cleanup::Unknown(why) => {
            e.message = format!(
                "{}; whether the staging directory {stage} beside the destination remains could not be established: {why}",
                e.message
            );
        }
    }
    e
}
fn replaced() -> crate::Error {
    invalid(
        "the staged directory was replaced while unpacking; nothing was published or removed by name",
    )
}
/// Remove what this process wrote, through the held stage handle only.
/// Remove what was written below the stage, as far as it can: every entry is tried, and the
/// first failure is returned after the rest.
fn clear(a: &Archive, root: &OwnedFd) -> Result<()> {
    let mut first = Ok(());
    for m in a.members.iter().rev() {
        let mut path = Path::new(&m.path);
        let mut flags = AtFlags::empty();
        while let (Some(p), Some(n)) = (path.parent(), path.file_name()) {
            if let Ok(fd) = descend(root, p, false) {
                match fs::unlinkat(&fd, n, flags) {
                    Ok(()) | Err(Errno::NOENT | Errno::NOTEMPTY | Errno::NAMETOOLONG) => (),
                    Err(e) => {
                        if first.is_ok() {
                            first = Err(io_error(e));
                        }
                    }
                }
            }
            path = p;
            flags = AtFlags::REMOVEDIR;
        }
    }
    first
}
fn write(a: &mut Archive, root: &OwnedFd) -> Result<()> {
    for i in 0..a.members.len() {
        #[cfg(test)]
        if FAIL_AT.with(std::cell::Cell::get) == Some(i) {
            return Err(io_error("write failed in the stage (test)"));
        }
        let path = a
            .members
            .get(i)
            .map(|m| m.path.clone())
            .ok_or_else(|| invalid("member index"))?;
        let path = Path::new(&path);
        let dir = descend(root, path.parent().unwrap_or(Path::new("")), true)?;
        let file = fs::openat(
            &dir,
            path.file_name()
                .ok_or_else(|| invalid("empty member path"))?,
            OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o644),
        )
        .map_err(io_error)?;
        a.copy(i, &mut File::from(file))?;
    }
    Ok(())
}
pub(super) fn unpack(a: &mut Archive, dest: &Path) -> Result<()> {
    let parent = parent(dest)?;
    let name = dest
        .file_name()
        .ok_or_else(|| invalid("choose a new destination directory"))?;
    let stage = loop {
        let s = format!(
            ".regen-unpack-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        );
        if name == s.as_str() {
            continue;
        }
        match fs::mkdirat(&parent, &s, Mode::RWXU) {
            Ok(()) => {
                #[cfg(test)]
                STAGED.with(|n| n.set(n.get() + 1));
                break s;
            }
            Err(Errno::EXIST) => (),
            Err(e) => return Err(io_error(e)),
        }
    };
    // The stage exists from here on: every failure goes through `after`.
    let root = match fs::openat(&parent, &stage, DIR, Mode::empty()) {
        Ok(root) => root,
        Err(e) => return Err(after(a, &parent, &stage, None, None, io_error(e))),
    };
    let held = match if fault("fstat") {
        Err(Errno::IO)
    } else {
        fs::fstat(&root)
    } {
        Ok(held) => held,
        Err(e) => return Err(after(a, &parent, &stage, Some(&root), None, io_error(e))),
    };
    let result = same(&parent, &stage, &held)
        .and_then(|()| write(a, &root))
        .and_then(|()| {
            #[cfg(test)]
            BEFORE_PUBLISH.with(|hook| {
                if let Some(f) = hook.borrow_mut().as_mut() {
                    f(&stage);
                }
            });
            same(&parent, &stage, &held)?;
            fs::renameat_with(&parent, &stage, &parent, name, RenameFlags::NOREPLACE).map_err(|e| {
                if e == Errno::EXIST || e == Errno::NOTEMPTY {
                    invalid("choose a new destination directory")
                } else {
                    io_error(e)
                }
            })
        });
    result.map_err(|e| after(a, &parent, &stage, Some(&root), Some(&held), e))
}
