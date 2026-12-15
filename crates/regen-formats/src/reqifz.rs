// SPDX-License-Identifier: Apache-2.0
//! A packed `ReqIF` exchange: one `ReqIF` XML document and opaque attachment files.

use crate::source::{Budget, Quantity, Refusal, check_cancel};
use flate2::{Crc, Decompress, FlushDecompress, Status};
use regen_core::{Cancellation, Error, Result, StreamHasher, contracts::Limits};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Take, Write};
use zip::{CompressionMethod, DateTime, ZipWriter, write::SimpleFileOptions};

mod directory;

const CHUNK: usize = 16 * 1024;

/// The validated path, directory index and declared uncompressed length of a regular file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Member {
    pub index: usize,
    pub name: String,
    pub size: u64,
}

/// An open exchange. Only the directory and path metadata are held in memory.
#[derive(Debug)]
pub struct Reqifz<R> {
    reader: R,
    entries: Vec<directory::Entry>,
    document: directory::Entry,
    memory: u64,
}

impl<R> Reqifz<R> {
    /// Borrow the underlying reader without duplicating its OS handle.
    #[must_use]
    pub const fn reader(&self) -> &R {
        &self.reader
    }
}

impl<R: Read + Seek> Reqifz<R> {
    /// Validate every path, entry type and ZIP extent without inflating a member.
    ///
    /// # Errors
    /// Invalid or ambiguous archives and exhausted entry or metadata budgets are refused.
    pub fn open(mut reader: R, limits: &Limits, cancel: &dyn Cancellation) -> Result<Self> {
        let mut budget = Budget::new(limits, cancel, directory::WORKING_BYTES)?;
        let (mut entries, document) = directory::read(&mut reader, &mut budget)?;
        let document = entries.remove(document);
        Ok(Self {
            reader,
            entries,
            document,
            memory: budget.charged(),
        })
    }

    /// The one regular file whose extension is `.reqif`, ignoring ASCII case.
    #[must_use]
    pub fn document(&self) -> &Member {
        &self.document.member
    }

    /// Regular files other than the document, in archive directory order.
    pub fn attachments(&self) -> impl Iterator<Item = &Member> {
        self.entries
            .iter()
            .filter(|e| !e.directory)
            .map(|e| &e.member)
    }

    /// Open a regular file by index. Consume through EOF to verify its size, DEFLATE extent and CRC.
    ///
    /// # Errors
    /// The index is not a regular file, or the input cannot be read.
    pub fn open_member(&mut self, index: usize) -> Result<impl Read + '_> {
        let document = self.document.member.index;
        let entry = if index == document {
            Some(&self.document)
        } else {
            self.entries.get(index - usize::from(index > document))
        }
        .filter(|e| !e.directory)
        .ok_or_else(|| invalid("index does not name a regular file"))?;
        self.reader
            .seek(SeekFrom::Start(entry.data.start))
            .map_err(invalid)?;
        let packed = (&mut self.reader).take(entry.packed());
        let payload = if entry.deflated {
            Payload::Deflated {
                input: BufReader::with_capacity(CHUNK, packed),
                decoder: Decompress::new(false),
                packed: entry.packed(),
                ended: false,
            }
        } else {
            Payload::Stored(packed)
        };
        Ok(MemberReader {
            payload,
            remaining: entry.member.size,
            crc: Crc::new(),
            expected_crc: entry.crc,
        })
    }

    /// Read the XML bytes under the input and accounted memory ceilings. Member declarations never
    /// determine allocation; only successfully read bytes grow the buffer.
    ///
    /// # Errors
    /// Malformed member data, cancellation or exhausted input or memory budget.
    pub fn read_document(&mut self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        let mut budget = Budget::new(limits, cancel, self.memory)?;
        let index = self.document.member.index;
        let ceiling = limits.stream_bytes.min(limits.input_resource_bytes);
        let mut reader = self.open_member(index)?.take(ceiling + 1);
        let mut bytes = Vec::new();
        let mut buffer = [0; CHUNK];
        while let Some(bytes_read) = chunk(&mut reader, &mut buffer, cancel, invalid)? {
            let n = bytes_read.len();
            let observed = bytes.len() as u64 + n as u64;
            if observed > ceiling {
                return Err(Refusal {
                    limit: if limits.input_resource_bytes < limits.stream_bytes {
                        "input_resource_bytes"
                    } else {
                        "stream_bytes"
                    },
                    what: ".reqifz document expansion",
                    observed,
                    allowed: ceiling,
                    quantity: Quantity::Bytes,
                    exact: false,
                }
                .record());
            }
            let len = bytes.len() + n;
            if len > bytes.capacity() {
                let wanted = len.max(bytes.capacity().saturating_mul(2));
                let wanted = wanted.min(usize::try_from(ceiling).unwrap_or(usize::MAX));
                budget.reserve_buffer(
                    &mut bytes,
                    wanted,
                    ".reqifz document storage",
                    ".reqifz document allocation",
                )?;
            }
            bytes.extend_from_slice(bytes_read);
        }
        Ok(bytes)
    }
}

fn invalid(why: impl std::fmt::Display) -> Error {
    Error::invalid("reqifz_archive", format!("invalid .reqifz archive: {why}"))
}

fn bad_path(path: impl std::fmt::Debug) -> Error {
    Error::invalid(
        "reqifz_path",
        format!("nonportable .reqifz member path {path:?}"),
    )
}

fn check_path(path: &str) -> Result<()> {
    fn device(part: &str) -> bool {
        let stem = part.split('.').next().unwrap_or_default();
        ["con", "prn", "aux", "nul"]
            .iter()
            .any(|d| stem.eq_ignore_ascii_case(d))
            || stem.as_bytes().split_last().is_some_and(|(n, p)| {
                n.is_ascii_digit()
                    && (p.eq_ignore_ascii_case(b"com") || p.eq_ignore_ascii_case(b"lpt"))
            })
    }
    if regen_core::portable_path(path)
        && path
            .split('/')
            .all(|part| part.len() <= 255 && !part.ends_with('.') && !device(part))
    {
        Ok(())
    } else {
        Err(bad_path(path))
    }
}

fn is_reqif(name: &str) -> bool {
    name.rsplit('/')
        .next()
        .and_then(|part| part.rsplit_once('.'))
        .is_some_and(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case("reqif"))
}

/// Whether the path can name a document member of a packed `ReqIF` exchange.
#[must_use]
pub fn valid_document_member_name(name: &str) -> bool {
    is_reqif(name) && check_path(name).is_ok()
}

fn io_malformed(why: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

enum Payload<R> {
    Stored(Take<R>),
    Deflated {
        input: BufReader<Take<R>>,
        decoder: Decompress,
        packed: u64,
        ended: bool,
    },
}

impl<R: Read> Read for Payload<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Stored(input) => input.read(buf),
            Self::Deflated {
                input,
                decoder,
                packed,
                ended,
            } => {
                if *ended {
                    return Ok(0);
                }
                loop {
                    let compressed = input.fill_buf()?;
                    let before_in = decoder.total_in();
                    let before_out = decoder.total_out();
                    let status = decoder
                        .decompress(compressed, buf, FlushDecompress::None)
                        .map_err(io_malformed)?;
                    let used =
                        usize::try_from(decoder.total_in() - before_in).map_err(io_malformed)?;
                    let got =
                        usize::try_from(decoder.total_out() - before_out).map_err(io_malformed)?;
                    input.consume(used);
                    if status == Status::StreamEnd {
                        if decoder.total_in() != *packed {
                            return Err(io_malformed("surplus bytes after DEFLATE stream"));
                        }
                        *ended = true;
                        return Ok(got);
                    }
                    if got != 0 {
                        return Ok(got);
                    }
                    if used == 0 {
                        return Err(io_malformed("truncated DEFLATE stream"));
                    }
                }
            }
        }
    }
}

struct MemberReader<R> {
    payload: Payload<R>,
    remaining: u64,
    crc: Crc,
    expected_crc: u32,
}

impl<R: Read> Read for MemberReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let limit = usize::try_from(self.remaining.saturating_add(1))
            .unwrap_or(usize::MAX)
            .min(buf.len());
        let got = self.payload.read(buf.split_at_mut(limit).0)?;
        if got == 0 {
            if self.remaining != 0 {
                return Err(io_malformed("member shorter than its declared length"));
            }
            if self.crc.sum() != self.expected_crc {
                return Err(io_malformed("member CRC mismatch"));
            }
        } else {
            self.remaining = self
                .remaining
                .checked_sub(got as u64)
                .ok_or_else(|| io_malformed("member longer than its declared length"))?;
            self.crc.update(buf.split_at(got).0);
        }
        Ok(got)
    }
}

/// An attachment actually written to a packed exchange, with its logical length and SHA-256.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackedMember {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

/// Write the converted XML as DEFLATE, then store attachments in path order with fixed metadata.
/// The writer belongs to the caller's private stage; install it only after this function succeeds.
///
/// # Errors
/// Invalid document path, cancellation, corrupt attachments, or failure of the staged I/O.
/// An archive source always keeps its original document path so relative references still resolve.
pub fn pack<W: Write, R: Read + Seek>(
    writer: W,
    archive: Option<&mut Reqifz<R>>,
    document_name: &str,
    mut document: impl Read,
    cancel: &dyn Cancellation,
) -> Result<(W, Vec<PackedMember>)> {
    check_cancel(cancel)?;
    check_path(document_name)?;
    if !is_reqif(document_name)
        || archive
            .as_ref()
            .is_some_and(|a| a.document().name != document_name)
    {
        return Err(bad_path(document_name));
    }
    let mut zip = ZipWriter::new_stream(writer);
    let options = SimpleFileOptions::default()
        .last_modified_time(DateTime::DEFAULT)
        .unix_permissions(0o644);
    // The converted document is a reader, so its final length is not known at the header.
    zip.start_file(
        document_name,
        options
            .compression_method(CompressionMethod::Deflated)
            .large_file(true),
    )
    .map_err(write_error)?;
    let mut buf = [0; CHUNK];
    while let Some(bytes) = chunk(&mut document, &mut buf, cancel, write_error)? {
        zip.write_all(bytes).map_err(write_error)?;
    }
    let mut bindings = Vec::new();
    if let Some(archive) = archive {
        let mut members: Vec<_> = archive.attachments().cloned().collect();
        members.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        bindings.reserve_exact(members.len());
        for Member { index, name, size } in members {
            check_cancel(cancel)?;
            zip.start_file(
                &name,
                options
                    .compression_method(CompressionMethod::Stored)
                    .large_file(size >= u64::from(u32::MAX)),
            )
            .map_err(write_error)?;
            let mut reader = archive.open_member(index)?;
            let mut hash = StreamHasher::new();
            while let Some(bytes) = chunk(&mut reader, &mut buf, cancel, |error| {
                invalid(format_args!("member {name:?}: {error}"))
            })? {
                zip.write_all(bytes).map_err(write_error)?;
                hash.update(bytes);
            }
            // EOF checked the bytes actually observed against the declared size.
            bindings.push(PackedMember {
                name,
                size,
                sha256: hash.finish(),
            });
        }
    }
    check_cancel(cancel)?;
    let writer = zip.finish().map_err(write_error)?.into_inner();
    Ok((writer, bindings))
}

fn chunk<'a>(
    reader: &mut impl Read,
    buffer: &'a mut [u8],
    cancel: &dyn Cancellation,
    error: impl Fn(io::Error) -> Error,
) -> Result<Option<&'a [u8]>> {
    loop {
        check_cancel(cancel)?;
        match reader.read(buffer) {
            Ok(0) => return Ok(None),
            Ok(n) => return Ok(Some(buffer.split_at(n).0)),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => (),
            Err(e) => return Err(error(e)),
        }
    }
}

fn write_error(why: impl std::fmt::Display) -> Error {
    use regen_core::contracts::{DiagnosticPhase, Disposition};
    Error::new(
        Disposition::ProviderError,
        "reqifz_output",
        format!("cannot write staged .reqifz archive: {why}"),
    )
    .in_phase(DiagnosticPhase::Output)
}

#[cfg(test)]
#[test]
fn reqifz_document_name_checks_the_member_extension_and_component_length() {
    let stem = "a".repeat(249);
    assert!(valid_document_member_name(&format!("{stem}.REQIF")));
    assert!(!valid_document_member_name(&format!("{stem}a.reqif")));
    assert!(!valid_document_member_name(".reqif"));
    assert!(!valid_document_member_name("con.reqif"));
}

#[cfg(test)]
#[test]
fn reqifz_reader_borrows_underlying_reader() -> Result<()> {
    let (cursor, _) = pack(
        io::Cursor::new(Vec::new()),
        None::<&mut Reqifz<io::Cursor<Vec<u8>>>>,
        "main.reqif",
        b"<REQ-IF/>".as_slice(),
        &regen_core::NeverCancel,
    )?;
    let bytes = cursor.into_inner();
    let len = bytes.len();
    let archive = Reqifz::open(
        io::Cursor::new(bytes),
        &Limits::bounded(),
        &regen_core::NeverCancel,
    )?;
    assert_eq!(archive.reader().get_ref().len(), len);
    Ok(())
}
