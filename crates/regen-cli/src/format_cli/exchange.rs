// SPDX-License-Identifier: Apache-2.0
//! Archive custody and installation, shared by plain and evidence conversions.
use super::{Interruption, Kept};
use regen_build::host::{HostRoot, InstallObservation, validate_destinations};
use regen_core::{Cancellation, CopyBinding, Error, NeverCancel, Result, contracts::Limits};
use regen_formats::{
    reqifz::{self, Reqifz},
    source::{Budget, Holding, RunPath},
};
use std::{
    fs::{File, Metadata},
    io::{self, Read},
    path::Path,
};

enum Source {
    Plain(File),
    Archive(Reqifz<File>),
}

pub(super) struct Exchange<'a> {
    path: &'a str,
    source: Source,
    initial: Metadata,
}

pub(super) struct Installed {
    pub observation: InstallObservation,
    pub primary: CopyBinding,
    pub companion: Option<CopyBinding>,
    pub attachments: Vec<CopyBinding>,
    pub document_member: Option<CopyBinding>,
}

struct Attachment {
    index: usize,
    resource: String,
    destination: String,
    size: u64,
}

fn file_error(error: io::Error) -> Error {
    Error::invalid("host_io", error.to_string())
}

fn changed_input() -> Error {
    Error::invalid(
        "changed_source",
        "input length changed while reading; run again with a stable input file",
    )
}

fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(directory, _)| directory)
}

// Keep the same number of parent traversals and the same remaining components.
fn from_document<'a>(document: &str, member: &'a str) -> (usize, &'a str) {
    let mut parents = directory(document).split_terminator('/').peekable();
    let mut suffix = member;
    while let Some((head, tail)) = suffix.split_once('/') {
        if parents.peek() != Some(&head) {
            break;
        }
        let _ = parents.next();
        suffix = tail;
    }
    (parents.count(), suffix)
}

fn under(parent: &str, child: &str) -> String {
    if parent.is_empty() {
        child.into()
    } else {
        format!("{parent}/{child}")
    }
}

fn relocate(document: &str, destination: &str, member: &str) -> Result<String> {
    let (up, suffix) = from_document(document, member);
    let mut parent = directory(destination);
    for _ in 0..up {
        if parent.is_empty() {
            return Err(Error::invalid(
                "reqifz_destination",
                format!(
                    "archive member {member:?} needs to go up {up} directories from {destination:?}; choose a deeper --destination to keep it inside --output"
                ),
            ));
        }
        parent = directory(parent);
    }
    Ok(under(parent, suffix))
}

impl<'a> Exchange<'a> {
    fn file(&self) -> &File {
        match &self.source {
            Source::Plain(file) => file,
            Source::Archive(archive) => archive.reader(),
        }
    }

    fn archive(&self) -> Option<&Reqifz<File>> {
        match &self.source {
            Source::Plain(_) => None,
            Source::Archive(archive) => Some(archive),
        }
    }

    fn archive_mut(&mut self) -> Option<&mut Reqifz<File>> {
        match &mut self.source {
            Source::Plain(_) => None,
            Source::Archive(archive) => Some(archive),
        }
    }

    pub(super) fn open(
        root: &HostRoot,
        path: &'a str,
        packed: bool,
        limits: &Limits,
    ) -> Result<Self> {
        let file = root.open_regular_no_follow(Path::new(path))?;
        let initial = file.metadata().map_err(file_error)?;
        let source = if packed {
            Source::Archive(Reqifz::open(file, limits, &NeverCancel)?)
        } else {
            Source::Plain(file)
        };
        Ok(Self {
            path,
            source,
            initial,
        })
    }

    pub(super) fn document_name(&self) -> &str {
        if let Some(archive) = self.archive() {
            return &archive.document().name;
        }
        let basename = self.path.rsplit(['/', '\\']).next().unwrap_or(self.path);
        if reqifz::valid_document_member_name(basename) {
            basename
        } else {
            "result.reqif"
        }
    }

    pub(super) fn default_destination(&self, name: &str) -> String {
        let Some(archive) = self.archive() else {
            return name.into();
        };
        let document = &archive.document().name;
        let lift = archive
            .attachments()
            .map(|member| from_document(document, &member.name).0)
            .max()
            .unwrap_or(0);
        let parent = directory(document);
        let mut start = parent.len();
        for _ in 0..lift {
            start = parent.split_at(start).0.rfind('/').unwrap_or(0);
        }
        under(parent.split_at(start).1.trim_start_matches('/'), name)
    }

    pub(super) fn verify(&self, root: &HostRoot) -> Result<()> {
        root.verify_read(Path::new(self.path), self.file(), &self.initial)
    }

    pub(super) fn read_document(
        &mut self,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        let file = match &mut self.source {
            Source::Archive(archive) => return archive.read_document(limits, cancel),
            Source::Plain(file) => file,
        };
        let length = self.initial.len();
        if let Some(ceiling) = Holding::Tree.ceilings(RunPath::Plain, limits).input {
            ceiling.admit(length, "input bytes")?;
        }
        let budget = Budget::new(limits, cancel, length)?;
        let size = usize::try_from(length).map_err(|error| Error::limit(error.to_string()))?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size)
            .map_err(|error| Error::limit(error.to_string()))?;
        for count in (0..size).step_by(64 * 1024) {
            budget.cancelled()?;
            let end = size.min(count.saturating_add(64 * 1024));
            bytes.resize(end, 0);
            file.read_exact(bytes.split_at_mut(count).1)
                .map_err(|error| {
                    if error.kind() == io::ErrorKind::UnexpectedEof {
                        changed_input()
                    } else {
                        file_error(error)
                    }
                })?;
        }
        if file.read(&mut [0]).map_err(file_error)? != 0 {
            return Err(changed_input());
        }
        Ok(bytes)
    }

    fn attachments(&self, destination: &str) -> Result<Vec<Attachment>> {
        let Some(archive) = self.archive() else {
            return Ok(Vec::new());
        };
        let document = &archive.document().name;
        archive
            .attachments()
            .map(|member| {
                Ok(Attachment {
                    index: member.index,
                    resource: member.name.clone(),
                    destination: relocate(document, destination, &member.name)?,
                    size: member.size,
                })
            })
            .collect()
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one installation uses the caller's root, selection and budgets"
    )]
    pub(super) fn install(
        &mut self,
        root: &HostRoot,
        output: &str,
        destination: &str,
        primary: &[u8],
        companion: Option<&Kept>,
        packed: bool,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Installed> {
        let plan = if packed {
            Vec::new()
        } else {
            self.attachments(destination)?
        };
        let mut destinations = vec![("result".into(), destination.into())];
        if let Some(kept) = companion {
            destinations.push(("evidence".into(), kept.name.into()));
        }
        destinations.extend(
            plan.iter()
                .enumerate()
                .map(|(index, member)| (format!("attachment-{index}"), member.destination.clone())),
        );
        validate_destinations(&destinations)?;
        drop(destinations);
        // Exchange holds 1 OS source handle (plain or packed .reqifz), and pre-commit
        // `verify_read` (`open_regular_no_follow`) transiently holds 2 handles (parent
        // dir + source) while CopyStage holds its workspace lock. Reserving 2 streams
        // (1 held source + 1 extra transient handle above CopyStage's lock + 1 stream
        // slot) admits installs at `open_streams >= 4`.
        let reserved_handles: u64 = 2;
        if limits.open_streams < reserved_handles + 2 {
            return Err(Error::limit(format!(
                "{destination}: exchange staging: open_streams: observed {}, allowed {}; allow the source, verification, workspace lock and destination stream handles",
                reserved_handles.saturating_add(2),
                limits.open_streams,
            )));
        }
        let stage_limits = Limits {
            open_streams: limits.open_streams - reserved_handles,
            ..*limits
        };
        let mut stage = root.stage_copies_from(output, self.path, &stage_limits)?;
        let mut attachments = Vec::with_capacity(plan.len());
        let mut document_member = None;
        let primary = if packed {
            let document_name = self.document_name().to_owned();
            let mut members = Vec::new();
            let product = stage.stage_stream(destination, destination, None, cancel, |out| {
                let (_, packed_members) =
                    reqifz::pack(out, self.archive_mut(), &document_name, primary, cancel)?;
                members = packed_members;
                Ok(())
            })?;
            document_member = Some(CopyBinding::new(
                document_name.clone(),
                primary.len() as u64,
                regen_core::sha256(primary),
                document_name,
            )?);
            attachments = members
                .into_iter()
                .map(|member| {
                    CopyBinding::new(member.name.clone(), member.size, member.sha256, member.name)
                })
                .collect::<Result<_>>()?;
            product
        } else {
            stage.stage_stream(
                destination,
                destination,
                Some(primary.len() as u64),
                cancel,
                |out| out.write_all(primary).map_err(file_error),
            )?
        };
        if let Some(archive) = self.archive_mut() {
            for member in plan {
                let mut source = archive.open_member(member.index)?;
                let binding = stage.stage_stream(
                    &member.resource,
                    &member.destination,
                    Some(member.size),
                    cancel,
                    |out| {
                        io::copy(&mut source, out).map_err(|error| {
                            Error::invalid(
                                "reqifz_archive",
                                format!("cannot read member {:?}: {error}", member.resource),
                            )
                        })?;
                        Ok(())
                    },
                )?;
                attachments.push(binding);
            }
        }
        let companion = companion
            .map(|kept| {
                stage.stage_stream(
                    kept.name,
                    kept.name,
                    Some(kept.bytes.len() as u64),
                    cancel,
                    |out| out.write_all(&kept.bytes).map_err(file_error),
                )
            })
            .transpose()?;
        self.verify(root)?;
        let observation = stage.install_streams(cancel, &Interruption, &|| self.verify(root))?;
        Ok(Installed {
            observation,
            primary,
            companion,
            attachments,
            document_member,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Exchange, relocate};
    use regen_build::host::HostRoot;
    use regen_core::{
        NeverCancel,
        contracts::{Disposition, Limits},
    };
    use regen_formats::reqifz;
    use std::{fs, path::PathBuf};

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn relative_references_survive_a_nested_document_rename() -> regen_core::Result<()> {
        let document = "old/top/section/main.reqif";
        let destination = "out/moved/result.json";
        assert_eq!(
            relocate(document, destination, "old/top/section/images/icon.png")?,
            "out/moved/images/icon.png"
        );
        assert_eq!(
            relocate(document, destination, "old/shared/icon.png")?,
            "shared/icon.png"
        );
        assert!(relocate(document, destination, "unrelated/icon.png").is_err());
        Ok(())
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffff_u32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }

    fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for &(name, data) in entries {
            let offset = out.len() as u32;
            let crc = crc32(data);
            let len = data.len() as u32;
            let name_bytes = name.as_bytes();
            let name_len = name_bytes.len() as u16;
            // Local file header
            out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
            out.extend_from_slice(&20_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(data);
            // Central directory header
            central.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
            central.extend_from_slice(&20_u16.to_le_bytes());
            central.extend_from_slice(&20_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&len.to_le_bytes());
            central.extend_from_slice(&len.to_le_bytes());
            central.extend_from_slice(&name_len.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let cd_offset = out.len() as u32;
        let cd_size = central.len() as u32;
        let count = entries.len() as u16;
        out.extend_from_slice(&central);
        // End of central directory
        out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out
    }

    #[test]
    fn reqifz_unpack_enforces_remaining_open_streams() -> Result<(), Box<dyn std::error::Error>> {
        let dir = Temp(
            std::env::temp_dir().join(format!("regen-cli-reqifz-streams-{}", std::process::id())),
        );
        fs::create_dir(&dir.0)?;
        let archive_path = dir.0.join("bundle.reqifz");
        fs::write(
            &archive_path,
            stored_zip(&[
                ("doc/main.reqif", b"<REQ-IF/>"),
                ("doc/images/icon.png", b"png-bytes"),
            ]),
        )?;
        let host = HostRoot::authorize(&dir.0)?;
        let bounded = Limits::bounded();
        let mut exchange = Exchange::open(&host, "bundle.reqifz", true, &bounded)?;
        assert_eq!(exchange.document_name(), "doc/main.reqif");
        assert!(reqifz::valid_document_member_name("main.reqif"));
        // Single descriptor: Exchange borrows the File inside Reqifz instead of cloning it.
        assert!(std::ptr::eq(
            exchange.file(),
            exchange
                .archive()
                .ok_or("expected packed ReqIFz archive")?
                .reader()
        ));

        // Exchange holds 1 source handle and pre-commit verify_read needs up to 2 transient
        // handles while CopyStage holds its lock (minimum 4 streams total).
        for too_tight in [1, 2, 3] {
            let limits = Limits {
                open_streams: too_tight,
                ..bounded
            };
            let err = exchange
                .install(
                    &host,
                    "out-tight",
                    "doc/result.json",
                    b"{}",
                    None,
                    false,
                    &limits,
                    &NeverCancel,
                )
                .err()
                .ok_or_else(|| format!("reqifz unpack succeeded with open_streams={too_tight}"))?;
            assert_eq!(err.disposition, Disposition::LimitExceeded, "{err}");
            assert!(err.message.contains("open_streams"), "{err}");
            assert!(!dir.0.join("out-tight").exists());
            assert!(
                !dir.0
                    .join(".regen/locks/copies/out-tight/.copies.lock")
                    .exists()
            );
        }

        // At open_streams == 4, unpacked and packed installs both succeed end to end.
        let exact = Limits {
            open_streams: 4,
            ..bounded
        };
        let installed = exchange.install(
            &host,
            "out-exact",
            "doc/result.json",
            b"{}",
            None,
            false,
            &exact,
            &NeverCancel,
        )?;
        assert!(installed.observation.synchronized);
        assert_eq!(installed.attachments.len(), 1);
        assert_eq!(fs::read(dir.0.join("out-exact/doc/result.json"))?, b"{}");
        assert_eq!(
            fs::read(dir.0.join("out-exact/doc/images/icon.png"))?,
            b"png-bytes"
        );

        let packed_installed = exchange.install(
            &host,
            "out-packed",
            "bundle.reqifz",
            b"<REQ-IF/>",
            None,
            true,
            &exact,
            &NeverCancel,
        )?;
        assert!(packed_installed.observation.synchronized);
        assert_eq!(packed_installed.attachments.len(), 1);
        assert!(dir.0.join("out-packed/bundle.reqifz").is_file());
        Ok(())
    }
}
