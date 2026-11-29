// SPDX-License-Identifier: Apache-2.0
use std::borrow::Cow;

pub(super) fn ordinary_windows_path(path: &str) -> Option<Cow<'_, str>> {
    let Some(verbatim) = path.strip_prefix(r"\\?\") else {
        return Some(Cow::Borrowed(path));
    };
    if let Some(unc) = verbatim.strip_prefix(r"UNC\") {
        let mut parts = unc.split('\\');
        if parts.next()?.is_empty() || parts.next()?.is_empty() {
            return None;
        }
        return Some(Cow::Owned(format!(r"\\{unc}")));
    }
    match verbatim.as_bytes() {
        [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic() => Some(Cow::Borrowed(verbatim)),
        _ => None,
    }
}

// Keep canonical filesystem paths; only change the spelling passed to the command.
#[cfg(windows)]
pub(super) fn windows_command_path(path: &std::path::Path) -> Cow<'_, std::path::Path> {
    use std::path::{Path, PathBuf};

    match path.to_str().and_then(ordinary_windows_path) {
        Some(Cow::Borrowed(path)) => Cow::Borrowed(Path::new(path)),
        Some(Cow::Owned(path)) => Cow::Owned(PathBuf::from(path)),
        None => panic!("{path:?} has no ordinary Windows command path spelling"),
    }
}
