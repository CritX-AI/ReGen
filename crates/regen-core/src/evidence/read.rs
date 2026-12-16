// SPDX-License-Identifier: Apache-2.0
//! Open a complete run record before listing, reading or publishing any of its members.
//!
//! Opening establishes three things: the archive is exactly the contract's ZIP profile within
//! its limits; every member except `manifest.json`, which has no row of its own, has the length
//! and SHA-256 of its manifest row, with none missing or extra; and the two control documents
//! keep the form rules of the contract's list (canonical closed ordered JSON, the stage grammar,
//! one run member, the operation, option names and value spelling, manifest inputs and outputs
//! equal to their run bindings, and each check's selection, checker and strictly resolved
//! pointer). Every other rule the reader applies, the layout rules included, it checks without
//! a guarantee: it refuses what they find, and that they find nothing is not a statement about
//! the record. An archive digest held outside the record
//! detects that its bytes changed; who wrote them needs authenticated provenance, which this
//! format does not carry.
use super::{
    Binding, Member, Producer, Record, Run, Stage, invalid, io_error,
    payload::{self, Listed, Payloads, report_charge},
    write::{charge, validate},
};
use crate::{
    Result, StreamHasher,
    capacity::{RUN_BYTES, RUN_ENTRIES, SiteCapacity},
    compact,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};
mod zip32;
use zip32::{Entry, directory, inflate};

/// The directories `unpack` may create below its destination.
pub const UNPACK_DIRECTORIES: u64 = 262_144;
/// The bytes a member path component may have for `unpack`, so that a common filesystem
/// takes it.
pub const UNPACK_COMPONENT_BYTES: u64 = 255;
/// The components (directories and the file name) a member path may have for `unpack`.
pub const UNPACK_DEPTH: u64 = 32;
/// Check a listing against the unpack limits on path depth and directories created, before
/// anything is created. The writer applies the same limits to what it writes.
fn unpack_bounds(members: &[ListedMember], directories: u64, depth: u64) -> Result<()> {
    super::write::path_bounds(
        members.iter().map(|m| m.path.as_str()),
        "unpack",
        directories,
        depth,
    )
}

/// One logical member. The unlisted manifest has the synthetic role `manifest` in `main`.
#[derive(Debug, Serialize)]
pub struct ListedMember {
    pub bytes: u64,
    pub path: String,
    pub role: String,
    pub sha256: String,
    pub stage: String,
}
/// One member row of the manifest, exactly as it is written.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    bytes: u64,
    path: String,
    role: String,
    sha256: String,
    stage: String,
}
impl From<Row> for ListedMember {
    fn from(r: Row) -> Self {
        Self {
            bytes: r.bytes,
            path: r.path,
            role: r.role,
            sha256: r.sha256,
            stage: r.stage,
        }
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    evidence: String,
    format: String,
    inputs: Vec<Binding>,
    #[serde(deserialize_with = "listed")]
    members: Vec<Row>,
    operation: String,
    outputs: Vec<Binding>,
    producer: Producer,
}
fn listed<'de, D: serde::Deserializer<'de>>(de: D) -> std::result::Result<Vec<Row>, D::Error> {
    Ok(compact::Limited::<Row, { RUN_ENTRIES - 1 }>::deserialize(de)?.0)
}
fn json_error(e: &serde_json::Error) -> crate::Error {
    invalid(&e.to_string())
}
fn control<'a, T: Deserialize<'a> + Serialize>(raw: &'a [u8]) -> Result<T> {
    struct Compare<'a>(&'a [u8]);
    impl Write for Compare<'_> {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .strip_prefix(b)
                .ok_or_else(|| io::Error::other("noncanonical control"))?;
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    if raw.starts_with(b"\xef\xbb\xbf") {
        return Err(invalid("noncanonical control"));
    }
    payload::reserved_keys(raw, "a control document")?;
    let value: T = serde_json::from_slice(raw).map_err(|e| json_error(&e))?;
    let mut check = Compare(raw);
    serde_json::to_writer(&mut check, &value).map_err(|e| json_error(&e))?;
    if !check.0.is_empty() {
        return Err(invalid("noncanonical control"));
    }
    Ok(value)
}
/// A private spool in the temporary directory, never reopened by path. On Unix its name is
/// removed at once; on Windows nobody else may open it and the system deletes it when the
/// handle closes, also when the process ends abruptly. Elsewhere it is removed on drop.
fn scratch() -> Result<(Option<Stage>, File)> {
    let (mut stage, file) = Stage::create_in(&std::env::temp_dir(), true)?;
    let named = if cfg!(unix) {
        std::fs::remove_file(&stage.0).map_err(io_error)?;
        stage.1 = false;
        None
    } else if cfg!(windows) {
        stage.1 = false;
        None
    } else {
        Some(stage)
    };
    Ok((named, file))
}
/// Refuse duplicate names and case or file/directory collisions; the members by exact name.
fn names(entries: &[Entry]) -> Result<Vec<usize>> {
    let name = |i: usize| entries.get(i).map_or("", |e| e.name.as_str());
    let mut by_name: Vec<_> = (0..entries.len()).collect();
    by_name.sort_unstable_by(|&x, &y| super::write::components_cmp(name(x), name(y)));
    for pair in by_name.windows(2) {
        let (first, second) = match pair {
            [x, y] => (name(*x), name(*y)),
            _ => continue,
        };
        if first == second {
            return Err(invalid("duplicate name"));
        }
        if first
            .split('/')
            .zip(second.split('/'))
            .take_while(|(x, y)| x.eq_ignore_ascii_case(y))
            .any(|(x, y)| x != y)
            || second
                .strip_prefix(first)
                .is_some_and(|rest| rest.starts_with('/'))
        {
            return Err(invalid("path collision"));
        }
    }
    by_name.sort_unstable_by(|&x, &y| name(x).cmp(name(y)));
    Ok(by_name)
}
/// Inflate every member once into the private spool, checking each digest; the offsets.
fn spool(
    input: &mut (impl Read + Seek),
    members: &[ListedMember],
    entries: &[Entry],
    manifest: &[u8],
    run: &[u8],
) -> Result<(Option<Stage>, File, Vec<u64>)> {
    let (scratch, mut file) = scratch()?;
    let mut offsets = Vec::with_capacity(entries.len());
    let mut pos = 0;
    for (m, e) in members.iter().zip(entries) {
        offsets.push(pos);
        pos += m.bytes;
        if m.role == "manifest" && m.path == "manifest.json" {
            file.write_all(manifest).map_err(io_error)?;
        } else if m.role == "run" {
            if crate::sha256(run) != m.sha256 {
                return Err(invalid("member digest"));
            }
            file.write_all(run).map_err(io_error)?;
        } else if inflate(input, e, &mut file)? != m.sha256 {
            return Err(invalid("member digest"));
        }
    }
    Ok((scratch, file, offsets))
}
/// The run and manifest, read under the admission charges the writer made before its first
/// archive byte, and the working memory the payload checks start from.
struct Controls {
    run_raw: Vec<u8>,
    run: Run,
    cap: SiteCapacity,
    working: u64,
    manifest_raw: Vec<u8>,
}
fn controls(input: &mut (impl Read + Seek), entries: &[Entry], base: u64) -> Result<Controls> {
    #[derive(Deserialize)]
    struct Prefix<'a> {
        #[serde(borrow)]
        selection: Capacity<'a>,
    }
    #[derive(Deserialize)]
    struct Capacity<'a> {
        capacity: &'a str,
    }
    let run_entry = entries
        .iter()
        .find(|e| e.name == "run.json")
        .ok_or_else(|| invalid("missing run member"))?;
    let large = SiteCapacity::LargeV1;
    charge(
        "run",
        u64::from(run_entry.packed),
        large.report_bytes(),
        Some(large),
    )?;
    let run_raw = blob(input, run_entry, base, SiteCapacity::BoundedV1, 2)?;
    let cap = run_capacity(
        serde_json::from_slice::<Prefix<'_>>(&run_raw)
            .map_err(|e| json_error(&e))?
            .selection
            .capacity,
    )?;
    let manifest_entry = entries.first().ok_or_else(|| invalid("missing manifest"))?;
    let working = payload::control_admission(
        cap,
        entries.len() as u64,
        entries.iter().map(|e| e.name.len() as u64).sum(),
        u64::from(run_entry.size),
        u64::from(manifest_entry.size),
    )?;
    charge(
        "run",
        u64::from(run_entry.packed),
        cap.report_bytes(),
        Some(cap),
    )?;
    let run: Run = control(&run_raw)?;
    charge(
        "manifest",
        u64::from(manifest_entry.packed),
        cap.report_bytes(),
        Some(cap),
    )?;
    let manifest_raw = blob(input, manifest_entry, base, cap, 0)?;
    Ok(Controls {
        run_raw,
        run,
        cap,
        working,
        manifest_raw,
    })
}
/// The run document's capacity: a name it states that is not a capacity breaks a rule of the run
/// document, refused as such.
fn run_capacity(name: &str) -> Result<SiteCapacity> {
    crate::capacity::run_capacity(name)
        .map_err(|e| invalid(&format!("run selection capacity: {}", e.message)))
}
fn blob(
    r: &mut (impl Read + Seek),
    e: &Entry,
    working: u64,
    cap: SiteCapacity,
    factor: u64,
) -> Result<Vec<u8>> {
    charge(
        "control working memory",
        working + factor * u64::from(e.size),
        cap.memory_bytes(),
        Some(cap),
    )?;
    let mut raw = Vec::with_capacity(e.size as usize);
    inflate(r, e, &mut raw)?;
    Ok(raw)
}

/// A temporary file in `dir` that never has a name (`O_TMPFILE`), for a caller that keeps its own
/// copy of a record while it reads it. `None` where the platform has no such file; an error where
/// the filesystem of `dir` refuses one.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[must_use]
pub fn anonymous_file(dir: &Path) -> Option<io::Result<File>> {
    use rustix::fs::{Mode, OFlags};
    Some(
        rustix::fs::open(
            dir,
            OFlags::TMPFILE | OFlags::RDWR | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map(File::from)
        .map_err(io::Error::from),
    )
}
/// A temporary file in `dir` that never has a name: this platform has none.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
#[must_use]
pub fn anonymous_file(dir: &Path) -> Option<io::Result<File>> {
    let _ = dir;
    None
}

/// The private spool contains exactly the bytes checked at open, not a path to reopen later.
pub struct Archive {
    file: File,
    _scratch: Option<Stage>,
    members: Vec<ListedMember>,
    offsets: Vec<u64>,
    by_name: Vec<usize>,
    total: u64,
    emitted: u64,
    working: u64,
    capacity: SiteCapacity,
}
impl std::fmt::Debug for Archive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Archive")
            .field("members", &self.members.len())
            .field("bytes", &self.total)
            .finish_non_exhaustive()
    }
}
impl Archive {
    /// Check the ZIP profile and limits, every member but the manifest against its manifest row,
    /// and the guaranteed form rules of the control documents; then apply every other rule,
    /// the layout rules included, which it checks without a guarantee (see the module
    /// documentation for what this does and does not establish).
    /// # Errors
    /// Refuses a non-profile container, inconsistent controls or native references,
    /// invalid compact rows, exhausted capacity, or a source or spool I/O failure.
    pub fn open(mut input: impl Read + Seek) -> Result<Self> {
        let (entries, total, base) = directory(&mut input)?;
        let by_name = names(&entries)?;
        let Controls {
            run_raw,
            run,
            cap,
            working,
            manifest_raw,
        } = controls(&mut input, &entries, base)?;
        let manifest: Manifest = control(&manifest_raw)?;
        if manifest.evidence != "complete" || manifest.format != "regen.run-evidence/1" {
            return Err(invalid("manifest tag or level mismatch"));
        }
        match (manifest.members.len() + 1).cmp(&entries.len()) {
            std::cmp::Ordering::Less => return Err(invalid("extra member")),
            std::cmp::Ordering::Greater => return Err(invalid("missing member")),
            std::cmp::Ordering::Equal => (),
        }
        let record = Record {
            operation: &manifest.operation,
            producer: &manifest.producer,
            inputs: &manifest.inputs,
            outputs: &manifest.outputs,
        };
        let layout: Vec<_> = manifest
            .members
            .iter()
            .map(|m| Member {
                bytes: Some(m.bytes),
                path: &m.path,
                stage: &m.stage,
                role: &m.role,
            })
            .collect();
        validate(record, &run, &layout)?;
        drop(layout);
        let mut site = 0;
        for (m, e) in manifest.members.iter().zip(entries.iter().skip(1)) {
            if m.path != e.name {
                return Err(invalid("archive member order"));
            }
            if m.bytes != u64::from(e.size) {
                return Err(invalid("member length"));
            }
            report_charge(&m.role, u64::from(e.packed), &mut site, cap)?;
        }
        let mut members = Vec::with_capacity(entries.len());
        members.push(ListedMember {
            stage: "main".into(),
            role: "manifest".into(),
            path: "manifest.json".into(),
            bytes: manifest_raw.len() as u64,
            sha256: crate::sha256(&manifest_raw),
        });
        members.extend(manifest.members.into_iter().map(ListedMember::from));
        let (scratch, file, offsets) =
            spool(&mut input, &members, &entries, &manifest_raw, &run_raw)?;
        drop(entries);
        drop(manifest_raw);
        drop(run_raw);
        let mut archive = Self {
            file,
            _scratch: scratch,
            members,
            offsets,
            by_name,
            total,
            emitted: 0,
            working,
            capacity: cap,
        };
        payload::verify(&mut archive, &run, record)?;
        Ok(archive)
    }
    /// ZIP order, including the control manifest.
    #[must_use]
    pub fn members(&self) -> &[ListedMember] {
        &self.members
    }
    fn index(&self, path: &str) -> Result<usize> {
        self.by_name
            .binary_search_by(|&i| {
                self.members
                    .get(i)
                    .map_or("", |m| m.path.as_str())
                    .cmp(path)
            })
            .ok()
            .and_then(|i| self.by_name.get(i).copied())
            .ok_or_else(|| invalid("no member with that exact path; list the record first"))
    }
    fn copy(&mut self, i: usize, out: &mut dyn Write) -> Result<()> {
        let (Some(&at), Some(n)) = (self.offsets.get(i), self.members.get(i).map(|m| m.bytes))
        else {
            return Err(invalid(
                "no member with that exact path; list the record first",
            ));
        };
        self.file.seek(SeekFrom::Start(at)).map_err(io_error)?;
        if io::copy(&mut (&mut self.file).take(n), out).map_err(io_error)? != n {
            return Err(io_error("short private spool"));
        }
        Ok(())
    }
    /// Write exactly the member's bytes. Every member but `manifest.json`, which has no row of
    /// its own, was checked against its manifest row at open. No archive path is interpreted as
    /// a filesystem path.
    /// # Errors
    /// The name must match a listed member; the private spool and sink must remain usable.
    pub fn read(&mut self, path: &str, out: &mut dyn Write) -> Result<()> {
        self.copy(self.index(path)?, out)
    }
    fn bytes(&mut self, i: usize) -> Result<Vec<u8>> {
        let len = self.members.get(i).map_or(0, |m| m.bytes);
        let mut b = Vec::with_capacity(usize::try_from(len).map_err(io_error)?);
        self.copy(i, &mut b)?;
        Ok(b)
    }
    /// Finish the bounded expansion privately before the first write to `out`.
    /// # Errors
    /// Refuses other roles, exhausted expansion capacity and I/O errors.
    pub fn expand(&mut self, path: &str, out: &mut dyn Write) -> Result<()> {
        let i = self.index(path)?;
        let (role, len) = self
            .members
            .get(i)
            .map_or(("", 0), |m| (m.role.as_str(), m.bytes));
        let role = match role {
            "source-unit-table" => 0,
            "output-unit-table" => 1,
            "dispositions" => 2,
            "provenance" => 3,
            _ => return Err(invalid("this member has no expanded form; omit --expand")),
        };
        let (_stage, mut file) = scratch()?;
        let mut sink = Expanded {
            out: io::BufWriter::new(&mut file),
            remaining: RUN_BYTES - self.total - self.emitted,
        };
        if role < 2 {
            charge(
                "unit table working memory",
                self.working + 12 * len,
                self.capacity.memory_bytes(),
                Some(self.capacity),
            )?;
            let raw = self.bytes(i)?;
            let mut limits = self.capacity.format_limits();
            limits.report_bytes = RUN_BYTES;
            let table = if role == 0 {
                compact::SOURCE_UNITS_ROLE
            } else {
                compact::OUTPUT_UNITS_ROLE
            };
            let parsed = compact::UnitTable::parse(&raw, &limits).map_err(|mut e| {
                if e.code == "limit_exceeded" {
                    e.message = e.message.replacen("unit table", table, 1);
                }
                e
            })?;
            compact::expand_units(&parsed, &mut sink)?;
        } else {
            payload::with_stage(self, i, role == 2, role == 3, |t, d, p, l| {
                if role == 2 {
                    compact::expand_dispositions(d, t, l, &mut sink)
                } else {
                    compact::expand_provenance(p, t, l, &mut sink)
                }
            })?;
        }
        sink.flush().map_err(io_error)?;
        self.emitted = RUN_BYTES - self.total - sink.remaining;
        drop(sink);
        file.rewind().map_err(io_error)?;
        io::copy(&mut file, out).map_err(io_error)?;
        Ok(())
    }
    /// Extract only regular files in a private, fresh sibling and publish it under the new name.
    ///
    /// Supply a trusted parent directory. Extraction follows the path to that parent,
    /// then opens members relative to directory handles without following links.
    /// The final rename refuses any existing entry. Staging is
    /// charged against its own limit, the logical total that `open` admitted, and the listing
    /// against [`UNPACK_COMPONENT_BYTES`], [`UNPACK_DEPTH`] and [`UNPACK_DIRECTORIES`] before
    /// anything is created; the filesystem's own allocation for files and directories is not
    /// otherwise bounded. When it fails after creating the stage, it removes the stage, and the
    /// error says so where it cannot.
    /// # Errors
    /// Refuses an existing or linked destination name, a replaced stage, links, staging
    /// overflow, a component longer, a path deeper or a listing with more directories than the
    /// limits, and I/O errors.
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    pub fn unpack(&mut self, dest: &Path) -> Result<()> {
        charge("unpack staging", self.total, RUN_BYTES, None)?;
        unpack_bounds(&self.members, UNPACK_DIRECTORIES, UNPACK_DEPTH)?;
        extract::unpack(self, dest)
    }
    /// This build has no link-safe extraction: `open` the record, then read the members.
    /// # Errors
    /// Always `unpack_unavailable`.
    #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
    pub fn unpack(&mut self, dest: &Path) -> Result<()> {
        let _ = dest;
        Err(crate::Error::new(
            crate::contracts::Disposition::Unsupported,
            "unpack_unavailable",
            "unpack is not available on this platform: read the members one by one, or extract the ZIP with any archive tool, which does not check them against the manifest",
        ))
    }
}
impl Payloads for Archive {
    fn count(&self) -> usize {
        self.members.len()
    }
    fn listed(&self, i: usize) -> Listed<'_> {
        let m = self.members.get(i);
        Listed {
            stage: m.map_or("", |m| &m.stage),
            role: m.map_or("", |m| &m.role),
            path: m.map_or("", |m| &m.path),
            bytes: m.map_or(0, |m| m.bytes),
            sha256: m.map_or("", |m| &m.sha256),
        }
    }
    fn find(&self, path: &str) -> Option<usize> {
        self.index(path).ok()
    }
    fn load(&mut self, i: usize) -> Result<Vec<u8>> {
        self.bytes(i)
    }
    fn working(&self) -> u64 {
        self.working
    }
    fn capacity(&self) -> SiteCapacity {
        self.capacity
    }
}
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
mod extract;
struct Expanded<W> {
    out: W,
    remaining: u64,
}
impl<W: Write> Write for Expanded<W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if b.len() as u64 > self.remaining {
            return Err(io::Error::other(format!(
                "complete/expanded needs at least {} bytes; limit {RUN_BYTES}; split the run",
                RUN_BYTES - self.remaining + b.len() as u64
            )));
        }
        let n = self.out.write(b)?;
        self.remaining -= n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PIN: &[u8] = include_bytes!("../../contracts/fixtures/run/s.zip");
    #[test]
    fn reports_and_site_family_admit_the_last_byte_only() -> Result<()> {
        for cap in SiteCapacity::ALL {
            report_charge("provenance", cap.report_bytes(), &mut 0, cap)?;
            assert!(report_charge("provenance", cap.report_bytes() + 1, &mut 0, cap).is_err());
            let mut site = 0;
            report_charge("site-report", cap.report_bytes() - 1, &mut site, cap)?;
            report_charge("page-report", 1, &mut site, cap)?;
            assert!(report_charge("page-report", 1, &mut site, cap).is_err());
            assert_eq!(site, cap.report_bytes());
        }
        Ok(())
    }
    /// A private directory for one test, owned by this process with mode 0700.
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    fn private_dir() -> Result<std::path::PathBuf> {
        use std::os::unix::fs::PermissionsExt;
        let (stage, file) = Stage::create_in(&std::env::temp_dir(), true)?;
        drop(file);
        std::fs::remove_file(&stage.0).map_err(io_error)?;
        let dir = stage.0.clone();
        std::fs::create_dir(&dir).map_err(io_error)?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).map_err(io_error)?;
        Ok(dir)
    }
    /// Synthetic accounting at the staging boundary, with the small pinned record: the charge
    /// is the admitted logical total against its own maximum, not shared with the spool. This
    /// is not an extraction of 2 GiB.
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    #[test]
    fn unpack_charges_staging_against_its_own_limit() -> Result<()> {
        let dir = private_dir()?;
        let mut a = Archive::open(io::Cursor::new(PIN))?;
        a.total = RUN_BYTES;
        let result = a.unpack(&dir.join("full"));
        a.total = RUN_BYTES + 1;
        let over = a.unpack(&dir.join("over")).err().map(|e| e.code);
        let over_exists = dir.join("over").exists();
        std::fs::remove_dir_all(&dir).map_err(io_error)?;
        result?;
        assert_eq!(over, Some("limit_exceeded"));
        assert!(!over_exists);
        Ok(())
    }
    /// The depth and directory limits hold exactly at their values and are checked from the
    /// listing, a shared ancestor counted once: a listing over either is refused before unpack
    /// creates its staging directory (counted at its creation), and an accepted one reaches it.
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    #[test]
    fn unpack_bounds_depth_and_directories_before_creating_anything() -> Result<()> {
        let row = |path: String| ListedMember {
            bytes: 0,
            path,
            role: "primary".into(),
            sha256: crate::sha256(b""),
            stage: "main".into(),
        };
        let chain = |top: usize, n: u64| {
            std::iter::once(format!("t{top}"))
                .chain((1..n).map(|i| i.to_string()))
                .collect::<Vec<_>>()
                .join("/")
        };
        let refused = |r: Result<()>| r.err().map(|e| e.code) == Some("limit_exceeded");
        // Component: 255 bytes pass, 256 are refused.
        unpack_bounds(&[row(format!("d/{}", "x".repeat(255)))], 1, UNPACK_DEPTH)?;
        let long = vec![row(format!("d/{}", "x".repeat(256)))];
        assert!(refused(unpack_bounds(&long, u64::MAX, UNPACK_DEPTH)));
        // Depth: 32 components pass, 33 are refused.
        unpack_bounds(&[row(chain(0, UNPACK_DEPTH))], UNPACK_DEPTH, UNPACK_DEPTH)?;
        let deep = vec![row(chain(0, UNPACK_DEPTH + 1))];
        assert!(refused(unpack_bounds(&deep, u64::MAX, UNPACK_DEPTH)));
        // Disjoint chains: one of 32 components makes 31 directories; 8,456 of them and one of
        // 9 components (8 directories) make exactly the limit, and one more is refused.
        let per = UNPACK_DEPTH - 1;
        let full =
            usize::try_from(UNPACK_DIRECTORIES / per).map_err(|e| invalid(&e.to_string()))?;
        let rest = UNPACK_DIRECTORIES % per;
        let mut chains: Vec<_> = (0..full).map(|t| row(chain(t, UNPACK_DEPTH))).collect();
        chains.push(row(chain(full, rest + 1)));
        unpack_bounds(&chains, UNPACK_DIRECTORIES, UNPACK_DEPTH)?;
        chains.push(row(chain(full + 1, 2)));
        assert!(refused(unpack_bounds(
            &chains,
            UNPACK_DIRECTORIES,
            UNPACK_DEPTH
        )));
        // Shared ancestors: `s`, 511 directories below it and 512 below each of those make
        // 1 + 511 + 261,632 = 262,144; further members in those directories add none, and one
        // more directory below a shared one is refused.
        let mut shared = vec![row("s/f".into()), row("s/t000/u000/g".into())];
        for j in 0..511 {
            for k in 0..512 {
                shared.push(row(format!("s/t{j:03}/u{k:03}/f")));
            }
        }
        unpack_bounds(&shared, UNPACK_DIRECTORIES, UNPACK_DEPTH)?;
        shared.push(row("s/t000/u000/v/f".into()));
        assert!(refused(unpack_bounds(
            &shared,
            UNPACK_DIRECTORIES,
            UNPACK_DEPTH
        )));
        // Through `unpack`: none of the four refused listings reaches the staging directory.
        let dir = private_dir()?;
        extract::STAGED.with(|n| n.set(0));
        let mut codes = Vec::new();
        for (name, extra) in [
            ("long", long),
            ("deep", deep),
            ("chains", chains),
            ("shared", shared),
        ] {
            let mut a = Archive::open(io::Cursor::new(PIN))?;
            a.members.extend(extra);
            codes.push(a.unpack(&dir.join(name)).err().map(|e| e.code));
        }
        let staged = extract::STAGED.with(std::cell::Cell::get);
        // The pinned record, within both limits, is staged once and published.
        let accepted = Archive::open(io::Cursor::new(PIN))?.unpack(&dir.join("pinned"));
        let staged_after = extract::STAGED.with(std::cell::Cell::get);
        let names: Vec<_> = std::fs::read_dir(&dir)
            .map_err(io_error)?
            .filter_map(|e| e.ok().map(|e| e.file_name()))
            .collect();
        std::fs::remove_dir_all(&dir).map_err(io_error)?;
        accepted?;
        assert_eq!(codes, [Some("limit_exceeded"); 4]);
        assert_eq!((staged, staged_after), (0, 1));
        assert_eq!(names, [std::ffi::OsString::from("pinned")]);
        Ok(())
    }
    /// Every failure after the stage exists goes through one cleanup, and the error says what is
    /// true about the stage: a failed metadata call and a failed member write leave nothing and
    /// say nothing more; a refused identity check during cleanup is reported as such and the
    /// stage is not counted as removed; a stage whose children cannot be cleared but which is
    /// empty is removed and reported as nothing left.
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    #[test]
    fn a_failed_unpack_reports_what_became_of_its_staging_directory() -> Result<()> {
        let names = |dir: &Path| -> Result<Vec<String>> {
            Ok(std::fs::read_dir(dir)
                .map_err(io_error)?
                .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
                .collect())
        };
        let run =
            |fault: Option<&'static str>, at: Option<usize>| -> Result<(String, Vec<String>)> {
                let dir = private_dir()?;
                let mut a = Archive::open(io::Cursor::new(PIN))?;
                extract::FAULT.with(|f| f.set(fault));
                extract::FAIL_AT.with(|n| n.set(at));
                let failed = a.unpack(&dir.join("out"));
                extract::FAULT.with(|f| f.set(None));
                extract::FAIL_AT.with(|n| n.set(None));
                let left = names(&dir)?;
                std::fs::remove_dir_all(&dir).map_err(io_error)?;
                let e = failed
                    .err()
                    .ok_or_else(|| invalid("the failing unpack succeeded"))?;
                Ok((e.message, left))
            };
        let quiet = |m: &str| !m.contains("remains");
        // The first metadata call after the stage is created.
        let (message, left) = run(Some("fstat"), None)?;
        assert!(quiet(&message) && left.is_empty(), "{message} {left:?}");
        // A member write inside the stage.
        let (message, left) = run(None, Some(3))?;
        assert!(
            message.contains("write failed in the stage (test)") && quiet(&message),
            "{message}"
        );
        assert!(left.is_empty(), "{left:?}");
        // Cleanup cannot check the stage: reported as unknown, the stage is left in place.
        let (message, left) = run(Some("check"), Some(3))?;
        assert!(
            message.contains("whether the staging directory")
                && message.contains("could not be established"),
            "{message}"
        );
        assert!(
            left.len() == 1 && left.iter().all(|n| n.starts_with(".regen-unpack-")),
            "{left:?}"
        );
        // Clearing the children fails, but nothing was written: the stage is removed.
        let (message, left) = run(Some("clear"), Some(0))?;
        assert!(quiet(&message) && left.is_empty(), "{message} {left:?}");
        Ok(())
    }
    /// The stage's name is replaced before publication, by a link and by another directory:
    /// nothing is published, and nothing that is not this process's own is removed.
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    #[test]
    fn a_replaced_stage_is_neither_published_nor_removed() -> Result<()> {
        let dir = private_dir()?;
        let mut a = Archive::open(io::Cursor::new(PIN))?;
        let foreign = dir.join("foreign");
        std::fs::create_dir(&foreign).map_err(io_error)?;
        std::fs::write(foreign.join("keep"), b"not ours").map_err(io_error)?;
        let mut outcomes = Vec::new();
        for by_link in [true, false] {
            let hook_dir = dir.clone();
            let hook_foreign = foreign.clone();
            extract::BEFORE_PUBLISH.with(|hook| {
                *hook.borrow_mut() = Some(Box::new(move |stage: &str| {
                    let named = hook_dir.join(stage);
                    let _ = std::fs::rename(&named, hook_dir.join(format!("moved-{by_link}")));
                    if by_link {
                        let _ = std::os::unix::fs::symlink(&hook_foreign, &named);
                    } else {
                        let _ = std::fs::create_dir(&named);
                        let _ = std::fs::write(named.join("keep"), b"not ours");
                    }
                }));
            });
            let dest = dir.join(format!("record-{by_link}"));
            let result = a.unpack(&dest);
            extract::BEFORE_PUBLISH.with(|hook| *hook.borrow_mut() = None);
            outcomes.push((by_link, result.err().map(|e| e.message), dest.exists()));
        }
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .map_err(io_error)?
            .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
            .collect();
        names.sort();
        let foreign_kept = std::fs::read(foreign.join("keep")).map_err(io_error)?;
        let staged: Vec<_> = names
            .iter()
            .filter(|n| n.starts_with(".regen-unpack-"))
            .map(|n| {
                let p = dir.join(n);
                let link = p
                    .symlink_metadata()
                    .is_ok_and(|m| m.file_type().is_symlink());
                (link, std::fs::read(p.join("keep")).ok())
            })
            .collect();
        let moved_empty = ["moved-true", "moved-false"]
            .iter()
            .all(|n| std::fs::read_dir(dir.join(n)).is_ok_and(|mut d| d.next().is_none()));
        std::fs::remove_dir_all(&dir).map_err(io_error)?;
        for (by_link, refused, published) in outcomes {
            assert!(
                refused.as_deref().is_some_and(|m| m.contains("replaced")),
                "{by_link}: {refused:?}"
            );
            assert!(!published, "{by_link}");
        }
        assert_eq!(foreign_kept, b"not ours");
        assert_eq!(staged.len(), 2, "{names:?}");
        assert!(
            staged
                .iter()
                .all(|(_, keep)| keep.as_deref() == Some(&b"not ours"[..]))
        );
        assert!(moved_empty, "{names:?}");
        Ok(())
    }
    /// A capacity name the run document states that is not a capacity is refused as a rule of
    /// the run document, for its reason; the two capacities are taken.
    #[test]
    fn an_unknown_capacity_is_a_run_record_refusal() -> Result<()> {
        for name in ["huge", "", "Bounded", "regen.site-capacity.bounded/3"] {
            let e = run_capacity(name)
                .err()
                .ok_or_else(|| invalid("an unknown capacity was taken"))?;
            assert_eq!(e.code, "run_record", "{name}");
            assert!(
                e.message.contains("run selection capacity"),
                "{name}: {}",
                e.message
            );
            assert!(e.message.contains(name), "{name}: {}", e.message);
            assert!(
                e.message
                    .contains("read it with a ReGen release that knows it")
            );
        }
        assert_eq!(run_capacity("bounded")?, SiteCapacity::BoundedV1);
        assert_eq!(run_capacity("large")?, SiteCapacity::LargeV1);
        Ok(())
    }
    /// Where the platform has a file without a name, the accessor gives one that is readable and
    /// writable and leaves no entry in its directory.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    #[test]
    fn the_anonymous_file_has_no_name() -> Result<()> {
        let dir = private_dir()?;
        let made = anonymous_file(&dir).ok_or_else(|| invalid("no anonymous file"))?;
        let mut file = made.map_err(io_error)?;
        file.write_all(b"copy").map_err(io_error)?;
        file.rewind().map_err(io_error)?;
        let mut back = Vec::new();
        file.read_to_end(&mut back).map_err(io_error)?;
        let entries = std::fs::read_dir(&dir).map_err(io_error)?.count();
        std::fs::remove_dir_all(&dir).map_err(io_error)?;
        assert_eq!((back.as_slice(), entries), (&b"copy"[..], 0));
        Ok(())
    }
    #[test]
    fn last_expanded_byte_is_charged_before_publication() -> Result<()> {
        let mut a = Archive::open(io::Cursor::new(PIN))?;
        a.emitted = RUN_BYTES - a.total - 40_330;
        let mut accepted = Vec::new();
        a.expand("format-dispositions.json", &mut accepted)?;
        assert_eq!(accepted.len(), 40_330);
        a.emitted = RUN_BYTES - a.total - 40_329;
        let mut dest = b"previous".to_vec();
        assert_eq!(
            a.expand("format-dispositions.json", &mut dest)
                .err()
                .map(|e| e.code),
            Some("limit_exceeded")
        );
        assert_eq!(dest, b"previous");
        Ok(())
    }
}
