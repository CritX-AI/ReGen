// SPDX-License-Identifier: Apache-2.0
use super::{
    BTreeSet, Cancellation, CopyIndex, Error, FileEntry, Journal, Layout, Limits, NeverCancel,
    Path, Renames, Result, fs, io_error, snapshot,
};

fn find<'a>(tree: &'a [FileEntry], path: &str) -> Option<&'a FileEntry> {
    tree.binary_search_by(|e| e.path.as_str().cmp(path))
        .ok()
        .and_then(|i| tree.get(i))
}

impl Journal {
    pub(super) fn validate_moves(&self) -> Result<()> {
        let mut sources = BTreeSet::new();
        let old = self.before.as_deref().unwrap_or_default();
        for (to, from) in &self.moves {
            let pair = find(old, from).zip(find(&self.after, to));
            if self.format != "regen.installation/4"
                || !sources.insert(from)
                || !pair.is_some_and(|(a, b)| {
                    a.kind == super::EntryKind::File
                        && b.kind == super::EntryKind::File
                        && a.sha256 == b.sha256
                        && a.bytes == b.bytes
                        && ((a.copy.is_some() && b.copy.is_some())
                            || (from == to && b.artifact.is_some() && b.identity.is_some()))
                })
            {
                return Err(Error::invalid(
                    "recovery_move",
                    format!("unbound or repeated move from {from} to {to}"),
                ));
            }
        }
        Ok(())
    }

    /// Reassemble the old tree before exchanging it back. A changed reused
    /// file cannot restore old bytes: refuse without moving any such member.
    #[cfg(target_os = "linux")]
    pub(super) fn return_installed_moves(&self, layout: &Layout, limits: &Limits) -> Result<()> {
        if self.moves.is_empty() {
            return Ok(());
        }
        let current = snapshot(
            &layout.output_path,
            limits,
            &CopyIndex::from_entries(&self.after),
            &NeverCancel,
        )?;
        let old = self.before.as_deref().unwrap_or_default();
        let absent: BTreeSet<_> = self.moves.values().map(String::as_str).collect();
        verify_remaining(
            &layout.backup_path,
            old,
            &CopyIndex::from_entries(old),
            limits,
            &NeverCancel,
            |p| absent.contains(p),
        )?;
        for to in self.moves.keys() {
            if find(&current, to) != find(&self.after, to) {
                return Err(Error::invalid(
                    "output_changed",
                    format!("{to}: cannot restore changed installed file"),
                ));
            }
        }
        let mut renames = Renames::default();
        for (to, from) in &self.moves {
            renames.rename(&layout.output_path.join(to), &layout.backup_path.join(from))?;
        }
        renames.sync(|_| false)
    }

    pub(super) fn remaining_backup(
        &self,
        layout: &Layout,
        index: &CopyIndex<'_>,
        limits: &Limits,
    ) -> Result<()> {
        let absent: BTreeSet<_> = self.moves.values().map(String::as_str).collect();
        verify_remaining(
            &layout.backup_path,
            self.before.as_deref().unwrap_or_default(),
            index,
            limits,
            &NeverCancel,
            |p| absent.contains(p),
        )?;
        fs::remove_dir_all(&layout.backup_path).map_err(io_error)
    }

    /// In the rename window each reused file is on exactly one side. Validate
    /// both partial trees by bytes before moving anything; the same rule admits
    /// an interruption of recovery itself. Never supply an absent fresh slot.
    pub(super) fn recover_moves(
        &self,
        layout: &Layout,
        limits: &Limits,
        finish: bool,
    ) -> Result<()> {
        if self.moves.is_empty() {
            return Ok(());
        }
        let old = self.before.as_deref().unwrap_or_default();
        let backup = snapshot(
            &layout.backup_path,
            limits,
            &CopyIndex::from_entries(old),
            &NeverCancel,
        )?;
        let stage = snapshot(
            &layout.stage_path,
            limits,
            &CopyIndex::from_entries(&self.after),
            &NeverCancel,
        )?;
        let mut missing_old = BTreeSet::new();
        let mut missing_new = BTreeSet::new();
        for (to, from) in &self.moves {
            match (find(&stage, to), find(&backup, from)) {
                (Some(_), None) => {
                    missing_old.insert(from.as_str());
                }
                (None, Some(_)) => {
                    missing_new.insert(to.as_str());
                }
                _ => {
                    return Err(Error::invalid(
                        "recovery_move",
                        format!("expected one verified copy between {from} and {to}"),
                    ));
                }
            }
        }
        if !backup.iter().eq(old
            .iter()
            .filter(|e| !missing_old.contains(e.path.as_str())))
            || !stage.iter().eq(self
                .after
                .iter()
                .filter(|e| !missing_new.contains(e.path.as_str())))
        {
            return Err(Error::invalid(
                "recovery_move",
                "divergent stage or backup; no files moved",
            ));
        }
        let mut renames = Renames::default();
        for (to, from) in &self.moves {
            renames.parents(&layout.backup_path.join(from), &layout.stage_path.join(to))?;
            let (src, dst) = if finish && missing_new.contains(to.as_str()) {
                (layout.backup_path.join(from), layout.stage_path.join(to))
            } else if !finish && missing_old.contains(from.as_str()) {
                (layout.stage_path.join(to), layout.backup_path.join(from))
            } else {
                continue;
            };
            renames.rename(&src, &dst)?;
        }
        // Before the caller renames the completed side into place.
        renames.sync(|_| false)
    }
}

pub(super) fn verify_remaining(
    root: &Path,
    expected: &[FileEntry],
    index: &CopyIndex<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    absent: impl Fn(&str) -> bool,
) -> Result<Vec<FileEntry>> {
    let actual = snapshot(root, limits, index, cancel)?;
    let mut wanted = expected.iter().filter(|e| !absent(&e.path));
    let mut found = actual.iter();
    loop {
        match (wanted.next(), found.next()) {
            (None, None) => return Ok(actual),
            (Some(a), Some(b)) if a == b => (),
            (a, b) => {
                let path = match (a, b) {
                    (Some(a), Some(b)) => a.path.as_str().min(b.path.as_str()),
                    (Some(e), None) | (None, Some(e)) => e.path.as_str(),
                    (None, None) => "",
                };
                return Err(Error::invalid(
                    "inventory_readback",
                    format!("{path}: staged or backup tree differs from the journaled inventory"),
                ));
            }
        }
    }
}
