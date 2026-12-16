// SPDX-License-Identifier: Apache-2.0
//! Private disk backing shared by the responses of one generation.
use regen_build::host::InputSignature;
use regen_core::{Cancellation, Error, Result, StreamHasher};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

static NEXT: AtomicU64 = AtomicU64::new(0);
fn copy_io<T>(result: io::Result<T>) -> Result<T> {
    result.map_err(|error| Error::invalid("view_copy", error.to_string()))
}

/// The writer is private to admission. No installed path or writable handle is
/// handed to a response. Each in-flight request keeps its generation alive.
#[derive(Clone, Debug)]
pub(crate) struct Snapshot(Arc<Mutex<File>>);
impl Snapshot {
    pub(crate) fn new(parent: &Path) -> Result<Self> {
        let path = parent.join(format!(
            ".regen-view-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut options = OpenOptions::new();
        options.create_new(true).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0).custom_flags(0x0400_0000); // FILE_FLAG_DELETE_ON_CLOSE
        }
        let file = copy_io(options.open(&path))?;
        #[cfg(unix)]
        copy_io(std::fs::remove_file(path))?;
        Ok(Self(Arc::new(Mutex::new(file))))
    }

    pub(crate) fn append(
        &self,
        file: &mut File,
        length: u64,
        digest: &str,
        cancel: &dyn Cancellation,
    ) -> Result<(u64, Option<InputSignature>)> {
        let mut held = self
            .0
            .lock()
            .map_err(|_| Error::invalid("view_copy", "snapshot unavailable"))?;
        let start = copy_io(held.stream_position())?;
        let identity = verify(file, length, digest, cancel, &mut *held)?;
        Ok((start, identity))
    }

    pub(crate) fn unchanged(
        file: &mut File,
        length: u64,
        digest: &str,
        identity: Option<InputSignature>,
        cancel: &dyn Cancellation,
    ) -> Result<Option<InputSignature>> {
        if let Some(previous) = identity
            && let Some(current) = InputSignature::of(file, &copy_io(file.metadata())?)
            && previous.same_renamed_file(current)
        {
            return Ok(Some(current));
        }
        verify(file, length, digest, cancel, &mut io::sink())
    }

    pub(crate) fn read(&self, offset: u64, bytes: &mut [u8]) -> io::Result<()> {
        let mut file = self
            .0
            .lock()
            .map_err(|_| io::Error::other("snapshot unavailable"))?;
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(bytes)
    }
}

fn verify(
    file: &mut File,
    length: u64,
    digest: &str,
    cancel: &dyn Cancellation,
    held: &mut impl Write,
) -> Result<Option<InputSignature>> {
    let wrong = || Error::invalid("view_copy", "installed file differs from its binding");
    let metadata = copy_io(file.metadata())?;
    if metadata.len() != length {
        return Err(wrong());
    }
    let identity = InputSignature::of(file, &metadata);
    let mut hash = StreamHasher::new();
    let mut remaining = length;
    let mut buffer = [0; 16 * 1024];
    while remaining != 0 {
        if cancel.is_cancelled() {
            return Err(Error::new(
                regen_core::contracts::Disposition::Cancelled,
                "view_cancelled",
                "cancelled",
            ));
        }
        let count = usize::try_from(remaining)
            .unwrap_or(usize::MAX)
            .min(buffer.len());
        let chunk = buffer.split_at_mut(count).0;
        copy_io(file.read_exact(chunk))?;
        hash.update(chunk);
        copy_io(held.write_all(chunk))?;
        remaining -= count as u64;
    }
    if copy_io(file.read(&mut [0]))? != 0 || hash.finish() != digest {
        return Err(wrong());
    }
    let after = InputSignature::of(file, &copy_io(file.metadata())?);
    if identity != after {
        return Err(wrong());
    }
    Ok(identity)
}

#[cfg(test)]
mod tests {
    use super::NEXT;
    use crate::{Copied, Installation, Resource, Route, inventory::Plan};
    use regen_build::{DeclarationStorage, StagingSink, host::HostRoot};
    use regen_core::{
        BindingStorage, Error, NeverCancel, OutputSink, Result, contracts::Limits, sha256,
    };
    use std::{
        fs,
        path::PathBuf,
        sync::{Arc, atomic::Ordering},
    };

    struct Temp(PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reuse_of_unchanged_copies_releases_previous_spill() -> Result<(), Box<dyn std::error::Error>>
    {
        let path = std::env::temp_dir().join(format!(
            "regen-dev-spill-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        let temp = Temp(path);
        fs::create_dir(temp.0.join("installed"))?;
        let host = HostRoot::authorize(&temp.0)?;
        let limits = Limits::bounded();
        let declarations = [DeclarationStorage::new(
            "page",
            "primary",
            "text/html",
            BindingStorage::new(
                "asset-inventory-and-opaque-copy",
                "1.0.0",
                regen_build::PROFILES_SHA256,
            )?,
            3,
        )?];
        let routes = [Route {
            artifact_id: "page".into(),
            destination: "index.html".into(),
            path: "index.html".into(),
        }];
        let destinations = [("page".into(), "index.html".into())];
        let copies = [Copied {
            path: "copy.bin".into(),
            destination: "copy.bin".into(),
            media_type: "application/octet-stream".into(),
            bytes: 4,
            sha256: sha256(b"clip"),
        }];

        let mut previous = None;
        for id in ["one", "two", "six"] {
            let mut sink = StagingSink::new(&declarations, &limits)?;
            declarations
                .iter()
                .try_for_each(|declaration| {
                    declaration.with_view(|d| {
                        let stream = sink.begin(d)?;
                        sink.write(stream, id.as_bytes())?;
                        sink.end(stream)
                    })
                })
                .map_err(|error| {
                    Error::invalid("fixture", format!("stage test page: {error:?}"))
                })?;
            let accepted = sink.finish(id)?;
            let output = format!("installed/{id}");
            let receipt = host.install(&accepted, &destinations, &output, &limits)?;
            host.recover(&output, regen_build::host::RecoveryAction::Cleanup, &limits)?;
            fs::write(temp.0.join(&output).join("copy.bin"), b"clip")?;
            let plan = Plan::new(
                id,
                &accepted,
                &routes,
                copies.as_slice().into(),
                &NeverCancel,
            )?;
            let admitted = plan.admit(
                Installation {
                    host: &host,
                    output: &output,
                    receipt: &receipt,
                },
                1,
                true,
                previous.as_ref(),
                &NeverCancel,
            )?;
            let mut page = [0; 3];
            admitted
                .resources()
                .first()
                .and_then(Resource::file)
                .ok_or("page did not spill")?
                .read_exact_at(0, &mut page)?;
            assert_eq!(page.as_slice(), id.as_bytes());
            if let Some(old) = previous.replace(admitted) {
                let old_page = old
                    .resources()
                    .first()
                    .and_then(Resource::file)
                    .ok_or("previous page did not spill")?;
                let old_copy = &old.files.first().ok_or("previous copy missing")?.file;
                let page = Arc::downgrade(&old_page.snapshot.0);
                let copy = Arc::downgrade(&old_copy.snapshot.0);
                drop(old);
                assert!(page.upgrade().is_none(), "dead spilled page still held");
                assert!(copy.upgrade().is_some(), "unchanged copy was not reused");
            }
        }
        Ok(())
    }

    #[test]
    fn unchanged_recognizes_renamed_file_without_reading_bytes_and_catches_mutations()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::io::Seek;

        let mut bases = vec![std::env::temp_dir()];
        if let Some(extra) = std::env::var_os("REGEN_IDENTITY_TEST_ROOTS") {
            bases.extend(std::env::split_paths(&extra));
        }
        let payload = b"unchanged-copy-bytes";
        let digest = sha256(payload);
        let length = payload.len() as u64;

        for base in bases {
            let path = base.join(format!(
                "regen-dev-rename-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path)?;
            let temp = Temp(path);
            let snapshot = super::Snapshot::new(&temp.0)?;
            let original = temp.0.join("copy.bin");
            fs::write(&original, payload)?;
            let mut file = fs::File::open(&original)?;
            let trusted = regen_build::host::trusts_file_identity(&file);
            let (_, initial) = snapshot.append(&mut file, length, &digest, &NeverCancel)?;
            assert_eq!(initial.is_some(), trusted);
            drop(file);

            // Rename updates ctime on POSIX while keeping device, inode, length and mtime.
            std::thread::sleep(std::time::Duration::from_millis(20));
            let moved = temp.0.join("moved.bin");
            fs::rename(&original, &moved)?;
            let mut renamed = fs::File::open(&moved)?;
            let observed =
                super::Snapshot::unchanged(&mut renamed, length, &digest, initial, &NeverCancel)?;
            if trusted {
                assert_eq!(
                    renamed.stream_position()?,
                    0,
                    "trusted renamed copy must not re-read its bytes"
                );
                assert!(observed.is_some());
                assert_ne!(observed, initial, "rename should record updated ctime");
            } else {
                assert_eq!(
                    renamed.stream_position()?,
                    length,
                    "untrusted filesystem must fall back to full byte verification"
                );
                assert!(observed.is_none());
            }
            drop(renamed);

            // In-place same-length content edit must be rejected.
            std::thread::sleep(std::time::Duration::from_millis(20));
            fs::write(&moved, b"mutated-copy-payload")?;
            let mut edited = fs::File::open(&moved)?;
            let err =
                super::Snapshot::unchanged(&mut edited, length, &digest, observed, &NeverCancel)
                    .err()
                    .ok_or("same-length content edit was accepted")?;
            assert_eq!(err.code, "view_copy");
            drop(edited);

            // Inode replacement with identical bytes must re-verify bytes and return the new identity.
            let replacement = temp.0.join("replacement.bin");
            fs::write(&replacement, payload)?;
            fs::rename(&replacement, &moved)?;
            let mut replaced = fs::File::open(&moved)?;
            let refreshed =
                super::Snapshot::unchanged(&mut replaced, length, &digest, observed, &NeverCancel)?;
            assert_eq!(
                replaced.stream_position()?,
                length,
                "inode replacement must fall back to byte verification"
            );
            assert_eq!(refreshed.is_some(), trusted);
            if trusted {
                assert_ne!(refreshed, observed);
            }
            drop(replaced);

            // Inode replacement with different bytes must be rejected.
            let tampered = temp.0.join("tampered.bin");
            fs::write(&tampered, b"tampered-copy-bytes!")?;
            fs::rename(&tampered, &moved)?;
            let mut bad = fs::File::open(&moved)?;
            let err =
                super::Snapshot::unchanged(&mut bad, length, &digest, refreshed, &NeverCancel)
                    .err()
                    .ok_or("replaced file with different bytes was accepted")?;
            assert_eq!(err.code, "view_copy");
        }
        Ok(())
    }
}
