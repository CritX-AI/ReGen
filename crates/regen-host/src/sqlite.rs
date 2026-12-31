// SPDX-License-Identifier: Apache-2.0
use crate::{
    Limits,
    backend::{BackendResult, Failure, Store, io},
    file::{Faults, NoFaults, Pending, Root, capture, exclusive},
    storage::{Stored, decode_json, encode_json},
    time::Budget,
};
use regen_core::{Error, Result};
use regen_state::store::{Backend, Phase};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, limits::Limit};
use std::{
    fs,
    time::{Duration, Instant},
};
const SCHEMA: &str = "CREATE TABLE regen_current (singleton INTEGER PRIMARY KEY CHECK(singleton=1), envelope BLOB NOT NULL)";
fn sql(e: rusqlite::Error) -> Error {
    Error::invalid("sqlite", e.to_string())
}
pub struct Sqlite<F = NoFaults> {
    root: Root,
    faults: F,
}
impl<F> std::fmt::Debug for Sqlite<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sqlite").finish_non_exhaustive()
    }
}
impl Sqlite {
    pub fn new(root: Root) -> Self {
        Self {
            root,
            faults: NoFaults,
        }
    }
}
impl<F: Faults> Sqlite<F> {
    pub fn with_faults(root: Root, faults: F) -> Self {
        Self { root, faults }
    }
    fn connect(&self, limits: &Limits, budget: &Budget<'_>, create: bool) -> Result<Connection> {
        budget.check()?;
        let native_file_bound = limits.envelope_bytes as u64 * 2 + 1_048_576;
        for name in [
            "current.sqlite",
            "current.sqlite-journal",
            "current.sqlite-wal",
            "current.sqlite-shm",
        ] {
            let path = self.root.child(name, true)?;
            match fs::symlink_metadata(path) {
                Ok(m) if m.len() > native_file_bound => {
                    return Err(Error::limit("SQLite native file byte bound"));
                }
                Ok(_) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(io(e)),
            }
        }
        let path = self.root.child("current.sqlite", create)?;
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | if create {
                OpenFlags::SQLITE_OPEN_CREATE
            } else {
                OpenFlags::empty()
            };
        let mut db = Connection::open_with_flags(path, flags).map_err(sql)?;
        db.busy_timeout(
            budget
                .lock_remaining()?
                .min(Duration::from_millis(limits.lock_wait_ms)),
        )
        .map_err(sql)?;
        db.set_limit(
            Limit::SQLITE_LIMIT_LENGTH,
            (limits.envelope_bytes + 4096).min(i32::MAX as usize) as i32,
        )
        .map_err(sql)?;
        db.set_limit(Limit::SQLITE_LIMIT_SQL_LENGTH, 4096)
            .map_err(sql)?;
        db.set_limit(Limit::SQLITE_LIMIT_COLUMN, 16).map_err(sql)?;
        // Fixed native step deadline, derived ONCE from the original transaction deadline.
        let deadline = Instant::now() + budget.remaining()?;
        db.progress_handler(100, Some(move || Instant::now() >= deadline))
            .map_err(sql)?;
        db.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;").map_err(sql)?;
        budget.check()?;
        Ok(db)
    }
    fn version(db: &Connection) -> Result<u32> {
        db.query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(sql)
    }
    fn admit_schema(db: &Connection) -> Result<()> {
        if Self::version(db)? != 1 {
            return Err(Error::invalid(
                "migration_required",
                "explicit SQLite schema migration required",
            ));
        }
        let mut statement = db
            .prepare(
                "SELECT name,sql FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%' ORDER BY name",
            )
            .map_err(sql)?;
        let mut rows = statement.query([]).map_err(sql)?;
        let row = rows
            .next()
            .map_err(sql)?
            .ok_or_else(|| Error::invalid("sqlite_schema", "missing current-state table"))?;
        let name: String = row.get(0).map_err(sql)?;
        let definition: String = row.get(1).map_err(sql)?;
        if name != "regen_current" || definition != SCHEMA || rows.next().map_err(sql)?.is_some() {
            return Err(Error::invalid(
                "sqlite_schema",
                "unexpected schema or trigger; no automatic repair",
            ));
        }
        Ok(())
    }
    /// Only the documented empty v0 -> v1 migration exists. Unknown/occupied versions hold.
    /// Explicit quiescence is required; never erases data or upgrades destructively.
    pub fn migrate_empty_v0(
        &self,
        quiescent: bool,
        limits: &Limits,
        budget: &Budget<'_>,
    ) -> BackendResult<()> {
        if !quiescent {
            return Err(Error::invalid(
                "quiescence_required",
                "migration requires explicit quiescence",
            )
            .into());
        }
        let _lock = self.root.lock(budget)?;
        self.root.select(Backend::Sqlite, budget)?;
        if self.pending(limits, budget)?.is_some() {
            return Err(
                Error::invalid("reconciliation_required", "pending SQLite mutation").into(),
            );
        }
        let mut db = self.connect(limits, budget, true)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql)?;
        let count: i64 = tx
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'",
                [],
                |r| r.get(0),
            )
            .map_err(sql)?;
        if Self::version(&tx)? != 0 || count != 0 {
            return Err(Error::invalid(
                "migration_required",
                "only an explicitly empty version zero database can migrate",
            )
            .into());
        }
        tx.execute_batch(SCHEMA).map_err(sql)?;
        tx.pragma_update(None, "user_version", 1).map_err(sql)?;
        budget.check()?;
        tx.commit().map_err(sql)?;
        self.root.sync()?;
        Ok(())
    }
    fn load(db: &Connection, limits: &Limits, budget: &Budget<'_>) -> Result<Option<Stored>> {
        budget.check()?;
        Self::admit_schema(db)?;
        let length: Option<i64> = db
            .query_row(
                "SELECT length(envelope) FROM regen_current WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(sql)?;
        let Some(length) = length else {
            return Ok(None);
        };
        if length < 0 || length as u64 > limits.envelope_bytes as u64 {
            return Err(Error::limit("SQLite envelope byte bound"));
        }
        let bytes: Vec<u8> = db
            .query_row(
                "SELECT envelope FROM regen_current WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .map_err(sql)?;
        let stored = decode_json(&bytes, limits, budget)?;
        if stored.envelope.backend != Backend::Sqlite {
            return Err(Error::invalid(
                "backend_selection",
                "SQLite envelope selects another backend",
            ));
        }
        Ok(Some(stored))
    }
    fn pending(&self, limits: &Limits, budget: &Budget<'_>) -> Result<Option<Pending>> {
        let path = self.root.child(".regen-store.pending", true)?;
        match fs::symlink_metadata(&path) {
            Ok(_) => Ok(Some(regen_state::wire::decode_storage_limited(
                &capture(&path, limits.envelope_bytes, budget)?,
                &limits.model_limits(),
                budget,
            )?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io(e)),
        }
    }
    fn cleanup(&self, budget: &Budget<'_>) -> Result<()> {
        budget.check()?;
        self.faults.before(Phase::Cleanup)?;
        fs::remove_file(self.root.child(".regen-store.pending", false)?).map_err(io)?;
        self.root.sync()
    }
    pub fn abort_administrative(
        &self,
        locator: &str,
        expected: Option<&regen_state::store::Head>,
        quiescent: bool,
        limits: &Limits,
        budget: &Budget<'_>,
    ) -> BackendResult<()> {
        if !quiescent {
            return Err(
                Error::invalid("quiescence_required", "explicit quiescence required").into(),
            );
        }
        let _lock = self.root.lock(budget)?;
        let p = self
            .pending(limits, budget)?
            .ok_or_else(|| Error::invalid("recovery_required", "no pending candidate"))?;
        let db = self.connect(limits, budget, false)?;
        let current = Self::load(&db, limits, budget)?;
        if p.receipt.is_some()
            || !matches!(locator, "initialize" | "import")
            || p.request != locator
            || current.as_ref().map(|s| &s.envelope.head) != expected
            || p.prior.as_ref() != expected
            || current
                .as_ref()
                .is_some_and(|s| s.envelope.head == p.candidate)
        {
            return Err(Error::invalid(
                "recovery_conflict",
                "exact administrative request and unchanged prior required",
            )
            .into());
        }
        self.cleanup(budget)
            .map_err(|e| Failure::uncertain(Phase::Cleanup, e))
    }
}
impl<F: Faults> Store for Sqlite<F> {
    fn kind(&self) -> Backend {
        Backend::Sqlite
    }
    fn transaction<T>(
        &self,
        locator: &str,
        limits: &Limits,
        budget: &Budget<'_>,
        before_install: &dyn Fn() -> Result<()>,
        f: impl FnOnce(Option<&Stored>) -> Result<(Option<Stored>, T)>,
    ) -> BackendResult<T> {
        self.faults
            .before(Phase::Lock)
            .map_err(|e| Failure::uncertain(Phase::Lock, e))?;
        let _lock = self.root.lock(budget)?;
        self.root.select(Backend::Sqlite, budget)?;
        if let Some(p) = self.pending(limits, budget)? {
            return Err(Failure::pending(
                p,
                Error::invalid("reconciliation_required", "query original pending request"),
            ));
        }
        let mut db = self.connect(limits, budget, false)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql)?;
        let current = Self::load(&tx, limits, budget)?;
        let (candidate, value) = f(current.as_ref())?;
        let Some(candidate) = candidate else {
            return Ok(value);
        };
        if candidate.envelope.backend != Backend::Sqlite {
            return Err(
                Error::invalid("backend_selection", "wrong SQLite candidate backend").into(),
            );
        }
        candidate.validate(limits, budget)?;
        let bytes = encode_json(&candidate, limits)?;
        let mut p = Pending {
            request: locator.into(),
            prior: current.as_ref().map(|s| s.envelope.head.clone()),
            candidate: candidate.envelope.head.clone(),
            phase: Phase::Sync,
            receipt: candidate
                .envelope
                .receipts
                .iter()
                .find(|r| r.request_id == locator)
                .cloned(),
        };
        let mut marker_bytes = p.writer(limits)?;
        let mut marker = exclusive(&self.root.child(".regen-store.pending", true)?)?;
        let mut phase = Phase::Sync;
        let result = (|| -> Result<()> {
            let mut update =
                |marker: &mut fs::File, pending: &Pending| pending.write(marker, &mut marker_bytes);
            update(&mut marker, &p)?;
            self.root.sync()?;
            self.faults.before(phase)?;
            budget.check()?;
            tx.execute("INSERT INTO regen_current(singleton,envelope) VALUES(1,?1) ON CONFLICT(singleton) DO UPDATE SET envelope=excluded.envelope",[&bytes]).map_err(sql)?;
            phase = Phase::Replace;
            p.phase = phase;
            update(&mut marker, &p)?;
            self.faults.before(phase)?;
            budget.check()?;
            before_install()?;
            budget.check()?;
            tx.commit().map_err(sql)?;
            phase = Phase::DirectorySync;
            p.phase = phase;
            update(&mut marker, &p)?;
            self.faults.before(phase)?;
            budget.check()?;
            self.root.sync()?;
            phase = Phase::Readback;
            p.phase = phase;
            update(&mut marker, &p)?;
            self.faults.before(phase)?;
            budget.check()?;
            let readback = self.connect(limits, budget, false)?;
            let actual: Vec<u8> = readback
                .query_row(
                    "SELECT envelope FROM regen_current WHERE singleton=1",
                    [],
                    |r| r.get(0),
                )
                .map_err(sql)?;
            if actual != bytes {
                return Err(Error::invalid(
                    "readback",
                    "SQLite candidate readback differs",
                ));
            }
            phase = Phase::Cleanup;
            p.phase = phase;
            update(&mut marker, &p)?;
            drop(marker);
            self.cleanup(budget)
        })();
        result.map_err(|e| {
            let mut p = p;
            p.phase = phase;
            Failure::pending(p, e)
        })?;
        Ok(value)
    }
    fn reconcile<T>(
        &self,
        locator: &str,
        limits: &Limits,
        budget: &Budget<'_>,
        before_cleanup: &dyn Fn() -> Result<()>,
        observe: impl FnOnce(Option<&Stored>, Option<&Pending>) -> Result<T>,
    ) -> BackendResult<T> {
        let _lock = self.root.lock(budget)?;
        self.root.select(Backend::Sqlite, budget)?;
        let mut db = self.connect(limits, budget, false)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .map_err(sql)?;
        let current = Self::load(&tx, limits, budget)?;
        let pending = self.pending(limits, budget)?;
        let observed = observe(current.as_ref(), pending.as_ref())?;
        if let Some(p) = pending
            && p.request == locator
        {
            if current
                .as_ref()
                .is_none_or(|s| s.envelope.head != p.candidate)
            {
                return Err(Failure::pending(
                    p,
                    Error::invalid(
                        "reconciliation_required",
                        "same request not observed; explicit quiescent recovery required",
                    ),
                ));
            }
            before_cleanup()?;
            budget.check()?;
            self.root
                .sync()
                .map_err(|e| Failure::uncertain(Phase::DirectorySync, e))?;
            before_cleanup()?;
            budget.check()?;
            self.cleanup(budget)
                .map_err(|e| Failure::uncertain(Phase::Cleanup, e))?;
        }
        Ok(observed)
    }
    fn recover<T>(
        &self,
        locator: &str,
        limits: &Limits,
        budget: &Budget<'_>,
        before_install: &dyn Fn() -> Result<()>,
        f: impl FnOnce(Option<&Stored>) -> Result<(Stored, T)>,
    ) -> BackendResult<T> {
        let _lock = self.root.lock(budget)?;
        self.root.select(Backend::Sqlite, budget)?;
        let original = self
            .pending(limits, budget)?
            .ok_or_else(|| Error::invalid("recovery_required", "no pending mutation"))?;
        if original.request != locator {
            return Err(Failure::pending(
                original,
                Error::invalid("reconciliation_required", "original request required"),
            ));
        }
        let mut db = self.connect(limits, budget, false)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql)?;
        let current = Self::load(&tx, limits, budget)?;
        let (candidate, value) = f(current.as_ref())?;
        original.bind(current.as_ref(), &candidate)?;
        candidate.validate(limits, budget)?;
        if candidate.envelope.backend != Backend::Sqlite {
            return Err(Error::invalid("backend_selection", "recovery backend differs").into());
        }
        let bytes = encode_json(&candidate, limits)?;
        let mut p = Pending {
            request: locator.into(),
            prior: original.prior,
            candidate: candidate.envelope.head.clone(),
            phase: Phase::Sync,
            receipt: candidate.envelope.receipts.last().cloned(),
        };
        let mut marker_bytes = p.writer(limits)?;
        let mut phase = Phase::Sync;
        let result = (|| -> Result<()> {
            let mut marker = fs::OpenOptions::new()
                .write(true)
                .open(self.root.child(".regen-store.pending", false)?)
                .map_err(io)?;
            let mut update =
                |marker: &mut fs::File, pending: &Pending| pending.write(marker, &mut marker_bytes);
            update(&mut marker, &p)?;
            self.faults.before(phase)?;
            budget.check()?;
            tx.execute("INSERT INTO regen_current(singleton,envelope) VALUES(1,?1) ON CONFLICT(singleton) DO UPDATE SET envelope=excluded.envelope",[&bytes]).map_err(sql)?;
            phase = Phase::Replace;
            p.phase = phase;
            update(&mut marker, &p)?;
            self.faults.before(phase)?;
            budget.check()?;
            before_install()?;
            budget.check()?;
            tx.commit().map_err(sql)?;
            phase = Phase::DirectorySync;
            p.phase = phase;
            update(&mut marker, &p)?;
            self.faults.before(phase)?;
            budget.check()?;
            self.root.sync()?;
            phase = Phase::Readback;
            p.phase = phase;
            update(&mut marker, &p)?;
            self.faults.before(phase)?;
            let readback = self.connect(limits, budget, false)?;
            let actual: Vec<u8> = readback
                .query_row(
                    "SELECT envelope FROM regen_current WHERE singleton=1",
                    [],
                    |r| r.get(0),
                )
                .map_err(sql)?;
            if actual != bytes {
                return Err(Error::invalid(
                    "readback",
                    "reconciliation candidate differs",
                ));
            }
            phase = Phase::Cleanup;
            p.phase = phase;
            update(&mut marker, &p)?;
            drop(marker);
            self.cleanup(budget)
        })();
        result.map_err(|e| {
            p.phase = phase;
            Failure::pending(p, e)
        })?;
        Ok(value)
    }
}
