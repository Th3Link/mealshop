//! Append-only file store. One JSON record per submission, at most one per decision and at
//! most one per withdrawal; nothing is edited or removed.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashSet},
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    ops::Bound,
    path::{Path, PathBuf},
};

/// Upper bound of one stored record; uploads are limited well below it.
const MAX_RECORD_BYTES: u64 = 1_048_576;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Recipe,
    Ingredient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    Received,
    Accepted,
    Rejected,
    Returned,
    /// Accepted and later taken out of the published data set.
    Withdrawn,
}

/// What a moderator decided about a submission.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Verdict {
    Accept,
    Reject,
    Return,
}

impl Verdict {
    pub(crate) fn status(self) -> Status {
        match self {
            Self::Accept => Status::Accepted,
            Self::Reject => Status::Rejected,
            Self::Return => Status::Returned,
        }
    }
}

/// The one decision of a submission. `content` is the moderator's corrected version of an
/// accepted upload; the original stays in the submission record. `report` is the rule report
/// of what was decided on, as it was at that moment.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Decision {
    pub(crate) schema_version: u32,
    pub(crate) submission: String,
    pub(crate) verdict: Verdict,
    pub(crate) decided_at: u64,
    pub(crate) reviewer: String,
    pub(crate) reason: Option<String>,
    pub(crate) content: Option<String>,
    pub(crate) report: Value,
    /// For an acceptance: the number of the revision it published, 1 for a new item. Absent
    /// in decisions stored before revisions existed, which all started an item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) revision: Option<u32>,
}

impl Decision {
    /// Whether a repeated request asks for what was already decided.
    fn repeats(&self, other: &Self) -> bool {
        self.verdict == other.verdict
            && self.reviewer == other.reviewer
            && self.reason == other.reason
            && self.content == other.content
    }
}

/// Takes an accepted submission out of the published data set, for good.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Withdrawal {
    pub(crate) schema_version: u32,
    pub(crate) submission: String,
    pub(crate) withdrawn_at: u64,
    pub(crate) reviewer: String,
    pub(crate) reason: String,
}

/// A submission with its decision and withdrawal, if a moderator made them.
pub(crate) struct Entry {
    pub(crate) record: Record,
    pub(crate) decision: Option<Decision>,
    pub(crate) withdrawal: Option<Withdrawal>,
}

impl Entry {
    /// The accepted decision while it is published.
    pub(crate) fn published(&self) -> Option<&Decision> {
        self.decision
            .as_ref()
            .filter(|d| d.verdict == Verdict::Accept && self.withdrawal.is_none())
    }
}

/// A buffered upload. `original` is the request body exactly as received.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    pub(crate) schema_version: u32,
    pub(crate) id: String,
    pub(crate) kind: Kind,
    pub(crate) status: Status,
    pub(crate) received_at: u64,
    pub(crate) idempotency_key: String,
    pub(crate) original: String,
}

#[derive(Debug)]
pub(crate) enum Error {
    /// The idempotency key was used for a different upload.
    Conflict,
    Full,
    Busy,
    NotFound,
    /// A different decision was already stored for this submission.
    Decided,
    /// Only an accepted submission can be withdrawn.
    NotPublished,
    Storage,
}

pub(crate) enum Outcome<T = Record> {
    Created(T),
    Replayed(T),
}

pub(crate) struct Limits {
    pub(crate) capacity: usize,
    pub(crate) uploads_per_minute: u32,
}

pub(crate) struct Store {
    submissions: PathBuf,
    keys: PathBuf,
    decisions: PathBuf,
    withdrawals: PathBuf,
    model_checks: PathBuf,
    limits: Limits,
    /// Undecided submissions, oldest first, as `(received_at, id)`.
    pending: BTreeSet<(u64, String)>,
    window: (u64, u32),
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.strip_prefix("sub-")
        .is_some_and(|hex| hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Client-chosen replay key; restricted so that it is safe as a file name.
pub(crate) fn valid_key(key: &str) -> bool {
    (16..=128).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn new_id() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let mut id = String::from("sub-");
    for b in bytes {
        write!(&mut id, "{b:02x}").map_err(io::Error::other)?;
    }
    Ok(id)
}

fn read(path: &Path) -> io::Result<String> {
    let mut text = String::new();
    File::open(path)?
        .take(MAX_RECORD_BYTES + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > MAX_RECORD_BYTES {
        return Err(io::Error::other("record too large"));
    }
    Ok(text)
}

/// Writes a file that must not exist yet and makes it durable before returning.
fn write_new(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(content)?;
    file.sync_all()
}

/// Ids of the records in a directory, taken from the file names.
fn ids(directory: &Path) -> io::Result<HashSet<String>> {
    let mut found = HashSet::new();
    for entry in fs::read_dir(directory)? {
        if let Some(id) = entry?
            .file_name()
            .to_str()
            .and_then(|name| name.strip_suffix(".json"))
            .filter(|id| valid_id(id))
        {
            found.insert(id.to_owned());
        }
    }
    Ok(found)
}

impl Store {
    pub(crate) fn open(root: &Path, limits: Limits) -> io::Result<Self> {
        let submissions = root.join("submissions");
        let keys = root.join("keys");
        fs::create_dir_all(&submissions)?;
        let decisions = root.join("decisions");
        fs::create_dir_all(&keys)?;
        let withdrawals = root.join("withdrawals");
        fs::create_dir_all(&decisions)?;
        fs::create_dir_all(&withdrawals)?;
        let model_checks = root.join("model-checks");
        fs::create_dir_all(&model_checks)?;
        let mut store = Self {
            submissions,
            keys,
            decisions,
            withdrawals,
            model_checks,
            limits,
            pending: BTreeSet::new(),
            window: (0, 0),
        };
        let decided = ids(&store.decisions)?;
        for id in ids(&store.submissions)? {
            if decided.contains(&id) {
                continue;
            }
            // A record a crash left unreadable stays out of the queue instead of blocking the
            // start; reading it by id still reports the storage error.
            if let Ok(record) = store.load(&id) {
                store.pending.insert((record.received_at, id));
            }
        }
        Ok(store)
    }

    /// The stored result of a model stage for a submission, if that stage ran.
    pub(crate) fn model_check(&self, id: &str, stage: &str) -> Result<Option<Value>, Error> {
        if !valid_id(id) {
            return Err(Error::NotFound);
        }
        match read(&self.model_checks.join(format!("{id}.{stage}.json"))) {
            Ok(text) => serde_json::from_str(&text)
                .map(Some)
                .map_err(|_| Error::Storage),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Error::Storage),
        }
    }

    /// Stores the result of a model stage once; a second result for the same stage is not
    /// written and the first is returned.
    pub(crate) fn save_model_check(
        &mut self,
        id: &str,
        stage: &str,
        check: &Value,
    ) -> Result<Outcome<Value>, Error> {
        if let Some(stored) = self.model_check(id, stage)? {
            return Ok(Outcome::Replayed(stored));
        }
        let json = serde_json::to_vec(check).map_err(|_| Error::Storage)?;
        write_new(&self.model_checks.join(format!("{id}.{stage}.json")), &json)
            .map_err(|_| Error::Storage)?;
        Ok(Outcome::Created(check.clone()))
    }

    /// Ids of all undecided submissions, oldest first.
    pub(crate) fn undecided(&self) -> Vec<String> {
        self.pending.iter().map(|(_, id)| id.clone()).collect()
    }

    fn decision(&self, id: &str) -> Result<Option<Decision>, Error> {
        match read(&self.decisions.join(format!("{id}.json"))) {
            Ok(text) => serde_json::from_str::<Decision>(&text)
                .ok()
                .filter(|d| d.submission == id)
                .map(Some)
                .ok_or(Error::Storage),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Error::Storage),
        }
    }

    fn load(&self, id: &str) -> Result<Record, Error> {
        if !valid_id(id) {
            return Err(Error::NotFound);
        }
        let text = match read(&self.submissions.join(format!("{id}.json"))) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(Error::NotFound),
            Err(_) => return Err(Error::Storage),
        };
        serde_json::from_str::<Record>(&text)
            .ok()
            .filter(|r| r.id == id)
            .ok_or(Error::Storage)
    }

    fn withdrawal(&self, id: &str) -> Result<Option<Withdrawal>, Error> {
        match read(&self.withdrawals.join(format!("{id}.json"))) {
            Ok(text) => serde_json::from_str::<Withdrawal>(&text)
                .ok()
                .filter(|w| w.submission == id)
                .map(Some)
                .ok_or(Error::Storage),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Error::Storage),
        }
    }

    /// A submission with its current status, decision and withdrawal.
    pub(crate) fn get(&self, id: &str) -> Result<Entry, Error> {
        let mut record = self.load(id)?;
        let decision = self.decision(id)?;
        let withdrawal = self.withdrawal(id)?;
        if let Some(decision) = &decision {
            record.status = decision.verdict.status();
        }
        if withdrawal.is_some() {
            record.status = Status::Withdrawn;
        }
        Ok(Entry {
            record,
            decision,
            withdrawal,
        })
    }

    /// Calls `each` for every accepted submission and whether it is still published (not
    /// withdrawn). Records a crash left unreadable are skipped; they stay reachable by id and
    /// report the storage error there.
    pub(crate) fn published(
        &self,
        each: &mut dyn FnMut(&Record, &Decision, bool),
    ) -> io::Result<()> {
        for id in ids(&self.decisions)? {
            if let Ok(entry) = self.get(&id)
                && let Some(decision) = &entry.decision
                && decision.verdict == Verdict::Accept
            {
                each(&entry.record, decision, entry.withdrawal.is_none());
            }
        }
        Ok(())
    }

    /// Calls `each` for every readable submission, decided or not.
    pub(crate) fn submissions(&self, each: &mut dyn FnMut(&Record)) -> io::Result<()> {
        for id in ids(&self.submissions)? {
            if let Ok(record) = self.load(&id) {
                each(&record);
            }
        }
        Ok(())
    }

    /// Withdraws an accepted submission once; a repeat returns the stored withdrawal.
    pub(crate) fn withdraw(
        &mut self,
        withdrawal: Withdrawal,
    ) -> Result<Outcome<Withdrawal>, Error> {
        let entry = self.get(&withdrawal.submission)?;
        if let Some(stored) = entry.withdrawal {
            return Ok(Outcome::Replayed(stored));
        }
        if entry.published().is_none() {
            return Err(Error::NotPublished);
        }
        let json = serde_json::to_vec(&withdrawal).map_err(|_| Error::Storage)?;
        write_new(
            &self.withdrawals.join(format!("{}.json", entry.record.id)),
            &json,
        )
        .map_err(|_| Error::Storage)?;
        Ok(Outcome::Created(withdrawal))
    }

    pub(crate) fn pending(&self) -> usize {
        self.pending.len()
    }

    /// Up to `limit` undecided submissions, oldest first, after the submission with id `after`
    /// (which may have been decided since). The flag tells whether more follow.
    pub(crate) fn queue(
        &self,
        kind: Option<Kind>,
        after: Option<&str>,
        limit: usize,
    ) -> Result<(Vec<Record>, bool), Error> {
        let start = match after {
            Some(after) => {
                let record = self.load(after)?;
                Bound::Excluded((record.received_at, record.id))
            }
            None => Bound::Unbounded,
        };
        let mut page = Vec::new();
        for (_, id) in self.pending.range((start, Bound::Unbounded)) {
            let record = self.load(id)?;
            if kind.is_some_and(|kind| kind != record.kind) {
                continue;
            }
            if page.len() == limit {
                return Ok((page, true));
            }
            page.push(record);
        }
        Ok((page, false))
    }

    /// Stores the decision of a submission once. Repeating the same decision returns the
    /// stored one; a different one is refused.
    pub(crate) fn decide(&mut self, decision: Decision) -> Result<Outcome<Decision>, Error> {
        let record = self.load(&decision.submission)?;
        if let Some(stored) = self.decision(&record.id)? {
            return if stored.repeats(&decision) {
                Ok(Outcome::Replayed(stored))
            } else {
                Err(Error::Decided)
            };
        }
        let json = serde_json::to_vec(&decision).map_err(|_| Error::Storage)?;
        write_new(&self.decisions.join(format!("{}.json", record.id)), &json)
            .map_err(|_| Error::Storage)?;
        self.pending.remove(&(record.received_at, record.id));
        Ok(Outcome::Created(decision))
    }

    /// Stores an upload once. The same key with the same kind and body returns the first
    /// record; replays are not counted against the rate limit or capacity.
    pub(crate) fn submit(
        &mut self,
        kind: Kind,
        key: &str,
        original: &str,
        now: u64,
    ) -> Result<Outcome, Error> {
        let key_path = self.keys.join(key);
        match read(&key_path) {
            Ok(id) => {
                let record = self.get(id.trim())?.record;
                return if record.kind == kind && record.original == original {
                    Ok(Outcome::Replayed(record))
                } else {
                    Err(Error::Conflict)
                };
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(Error::Storage),
        }
        if self.pending.len() >= self.limits.capacity {
            return Err(Error::Full);
        }
        let minute = now / 60;
        if self.window.0 != minute {
            self.window = (minute, 0);
        }
        if self.window.1 >= self.limits.uploads_per_minute {
            return Err(Error::Busy);
        }
        let record = Record {
            schema_version: 1,
            id: new_id().map_err(|_| Error::Storage)?,
            kind,
            status: Status::Received,
            received_at: now,
            idempotency_key: key.to_owned(),
            original: original.to_owned(),
        };
        let json = serde_json::to_vec(&record).map_err(|_| Error::Storage)?;
        // The record is written before its key: a crash in between leaves an unreferenced
        // record, never a key that points at nothing.
        write_new(&self.submissions.join(format!("{}.json", record.id)), &json)
            .and_then(|()| write_new(&key_path, record.id.as_bytes()))
            .map_err(|_| Error::Storage)?;
        self.pending.insert((record.received_at, record.id.clone()));
        self.window.1 += 1;
        Ok(Outcome::Created(record))
    }
}
