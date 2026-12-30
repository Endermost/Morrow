// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows-only offline transaction. Does not launch processes or fetch anything.
//! A production helper must enforce the installed Morrow location, run only after
//! the original process exits, bind health receipt to the actual launched PID and nonce,
//! and offer a recovery UI on ambiguous state instead of guessing.
use super::{MAX_ASSET, VerifiedUpdate};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
const TARGET: &str = "Morrow.exe";
const STAGE: &str = ".morrow-update-stage";
const BACKUP: &str = ".morrow-update-backup";
const FAILED: &str = ".morrow-update-failed";
const JOURNAL: &str = ".morrow-update-journal.json";
const STATE: &str = ".morrow-update-state.json";
const LIMIT: u64 = 4096;
type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub sequence: u64,
    pub version: String,
    pub sha256: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    previous: State,
    candidate: State,
    nonce: String,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Recovery {
    NotPending,
    RolledBack,
    Committed,
}
#[derive(Debug)]
pub struct HealthChallenge {
    pub nonce: String,
    pub sequence: u64,
    pub version: String,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn sha_valid(x: &str) -> bool {
    x.len() == 64
        && x.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn root_safe(root: &Path) -> Result<PathBuf> {
    // Refuse junctions/reparse points in the entire existing path.
    for p in root.ancestors() {
        let m = fs::symlink_metadata(p).map_err(err)?;
        if !m.is_dir() || m.file_attributes() & 0x400 != 0 {
            return Err("unsafe update directory".into());
        }
    }
    root.canonicalize().map_err(err)
}
pub fn hash(path: &Path) -> Result<String> {
    let m = fs::symlink_metadata(path).map_err(err)?;
    if !m.is_file() || m.file_attributes() & 0x400 != 0 || m.len() > MAX_ASSET {
        return Err("unsafe/oversize update file".into());
    }
    let mut f = File::open(path).map_err(err)?;
    let mut h = Sha256::new();
    let mut b = [0u8; 65536];
    let mut n = 0u64;
    loop {
        let k = f.read(&mut b).map_err(err)?;
        if k == 0 {
            break;
        }
        n += k as u64;
        if n > MAX_ASSET {
            return Err("file grew beyond cap".into());
        }
        h.update(&b[..k]);
    }
    Ok(hex::encode(h.finalize()))
}
fn absent(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Ok(_) => Ok(false),
        Err(e) => Err(err(e)),
    }
}
fn match_optional(path: &Path, expected: &str) -> Result<bool> {
    if absent(path)? {
        Ok(false)
    } else {
        Ok(hash(path)? == expected)
    }
}
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let m = fs::symlink_metadata(path).map_err(err)?;
    if !m.is_file() || m.file_attributes() & 0x400 != 0 || m.len() > LIMIT {
        return Err("unsafe/oversize update state".into());
    }
    let mut b = Vec::new();
    File::open(path)
        .map_err(err)?
        .take(LIMIT + 1)
        .read_to_end(&mut b)
        .map_err(err)?;
    if b.len() as u64 > LIMIT {
        return Err("oversize update state".into());
    }
    serde_json::from_slice(&b).map_err(err)
}
fn write_new_json<T: Serialize>(path: &Path, data: &T) -> Result<()> {
    let dir = path.parent().ok_or("no parent")?;
    let mut file = NamedTempFile::new_in(dir).map_err(err)?;
    serde_json::to_writer(file.as_file_mut(), data).map_err(err)?;
    file.as_file().sync_all().map_err(err)?;
    file.persist_noclobber(path).map_err(err)?;
    Ok(())
}
fn commit_state(root: &Path, state: &State) -> Result<()> {
    let mut file = NamedTempFile::new_in(root).map_err(err)?;
    serde_json::to_writer(file.as_file_mut(), state).map_err(err)?;
    file.as_file().sync_all().map_err(err)?;
    let p = root.join(STATE);
    if !absent(&p)? {
        let _: State = read_json(&p)?;
    }
    file.persist(p).map_err(err)?;
    Ok(())
}
fn safe_remove(path: &Path, expected: &str) -> Result<()> {
    if absent(path)? {
        return Ok(());
    }
    if hash(path)? != expected {
        return Err("unexpected recovery file hash; left untouched".into());
    }
    fs::remove_file(path).map_err(err)
}
fn replace(target: &Path, new: &Path, backup: &Path) -> Result<()> {
    if target.parent() != new.parent() || target.parent() != backup.parent() || !absent(backup)? {
        return Err("unsafe replacement destination".into());
    }
    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain(Some(0)).collect()
    }
    let t = wide(target);
    let n = wide(new);
    let b = wide(backup);
    let ok = unsafe {
        ReplaceFileW(
            t.as_ptr(),
            n.as_ptr(),
            b.as_ptr(),
            0,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if ok == 0 {
        return Err(format!(
            "replacement failed; recovery required: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}
fn valid_state(s: &State) -> bool {
    sha_valid(&s.sha256)
        && semver::Version::parse(&s.version)
            .is_ok_and(|v| v.to_string() == s.version && v.build.is_empty())
}
fn read_journal(r: &Path) -> Result<Journal> {
    let j: Journal = read_json(&r.join(JOURNAL))?;
    if !valid_state(&j.previous)
        || !valid_state(&j.candidate)
        || j.candidate.sequence <= j.previous.sequence
        || semver::Version::parse(&j.candidate.version).unwrap()
            <= semver::Version::parse(&j.previous.version).unwrap()
        || j.previous.sha256 == j.candidate.sha256
        || !sha_valid(&j.nonce)
    {
        return Err("invalid update journal; recovery files left untouched".into());
    }
    Ok(j)
}
pub fn pending_states(root: &Path) -> Result<Option<(State,State)>> {
    let r=root_safe(root)?;
    if absent(&r.join(JOURNAL))? { return Ok(None); }
    let j=read_journal(&r)?;Ok(Some((j.previous,j.candidate)))
}
pub fn read_state(root: &Path) -> Result<Option<State>> {
    let r = root_safe(root)?;
    let p = r.join(STATE);
    if absent(&p)? {
        return Ok(None);
    }
    let s = read_json(&p)?;
    if !valid_state(&s) {
        return Err("invalid update state".into());
    }
    Ok(Some(s))
}

/// Commit a verified staged update, retaining the old binary and durable recovery
/// intent before attempting Windows' same-volume ReplaceFileW. Only the filename
/// Morrow.exe and dedicated update files are used. Stage is rechecked before swap.
pub fn begin(
    root: &Path,
    stage: NamedTempFile,
    info: &VerifiedUpdate,
    previous: State,
) -> Result<HealthChallenge> {
    let r = root_safe(root)?;
    if !valid_state(&previous)
        || info.sequence() <= previous.sequence
        || info.version() <= &semver::Version::parse(&previous.version).unwrap()
    {
        return Err("bad previous or non-monotonic update".into());
    }
    if let Some(s) = read_state(&r)? {
        if s != previous {
            return Err("persisted state mismatch".into());
        }
    }
    let target = r.join(TARGET);
    let new_hash = info.manifest.asset.sha256.clone();
    if new_hash == previous.sha256 || hash(&target)? != previous.sha256 {
        return Err("current binary hash mismatch or identical update".into());
    }
    if stage
        .path()
        .parent()
        .ok_or("stage parent")?
        .canonicalize()
        .map_err(err)?
        != r
        || hash(stage.path())? != new_hash
        || stage.as_file().metadata().map_err(err)?.len() != info.asset_size()
    {
        return Err("stage identity changed".into());
    }
    for name in [STAGE, BACKUP, FAILED, JOURNAL] {
        if !absent(&r.join(name))? {
            return Err("recover pending update before starting another".into());
        }
    }
    let mut nonce = [0u8; 32];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| "nonce generation failed")?;
    let journal = Journal {
        previous,
        candidate: State {
            sequence: info.sequence(),
            version: info.version().to_string(),
            sha256: new_hash,
        },
        nonce: hex::encode(nonce),
    };
    // Journal first. If a crash leaves only the journal, recovery sees unchanged old target.
    write_new_json(&r.join(JOURNAL), &journal)?;
    stage.persist_noclobber(r.join(STAGE)).map_err(err)?;
    replace(&target, &r.join(STAGE), &r.join(BACKUP))?;
    if hash(&target)? != journal.candidate.sha256
        || hash(&r.join(BACKUP))? != journal.previous.sha256
    {
        return Err("post-swap hashes unexpected; recovery files retained".into());
    }
    Ok(HealthChallenge {
        nonce: journal.nonce,
        sequence: journal.candidate.sequence,
        version: journal.candidate.version,
    })
}

/// This records an authenticated *process health* receipt supplied by a future
/// trusted helper, not merely a process spawn. The durable state is written first,
/// so interrupted cleanup is recognized as committed on the next launch.
pub fn acknowledge(root: &Path, challenge: &HealthChallenge) -> Result<()> {
    let r = root_safe(root)?;
    let j = read_journal(&r)?;
    if j.nonce != challenge.nonce
        || j.candidate.sequence != challenge.sequence
        || j.candidate.version != challenge.version
    {
        return Err("wrong health receipt".into());
    }
    if hash(&r.join(TARGET))? != j.candidate.sha256 || hash(&r.join(BACKUP))? != j.previous.sha256 {
        return Err("candidate/backup changed; no health commit".into());
    }
    if read_state(&r)?
        .as_ref()
        .is_some_and(|s| s != &j.previous && s != &j.candidate)
    {
        return Err("persisted state disagrees with pending journal".into());
    }
    commit_state(&r, &j.candidate)?;
    safe_remove(&r.join(BACKUP), &j.previous.sha256)?;
    fs::remove_file(r.join(JOURNAL)).map_err(err)
}

/// Run on the next helper start after the health timeout/crash. If a durable
/// health commit exists, finish cleanup; otherwise rollback only when both hashes
/// exactly match. Ambiguous or tampered state is left untouched for recovery.
pub fn recover(root: &Path) -> Result<Recovery> {
    let r = root_safe(root)?;
    let p = r.join(JOURNAL);
    if absent(&p)? {
        return Ok(Recovery::NotPending);
    }
    let j = read_journal(&r)?;
    let t = r.join(TARGET);
    let b = r.join(BACKUP);
    let n = r.join(STAGE);
    let f = r.join(FAILED);
    let current = hash(&t)?;
    let state = read_state(&r)?;
    if state
        .as_ref()
        .is_some_and(|s| s != &j.previous && s != &j.candidate)
    {
        return Err("persisted state disagrees with pending journal".into());
    }
    if state.as_ref() == Some(&j.candidate) {
        if current != j.candidate.sha256 {
            return Err("committed state mismatch; leave recovery files".into());
        }
        safe_remove(&b, &j.previous.sha256)?;
        safe_remove(&n, &j.candidate.sha256)?;
        safe_remove(&f, &j.candidate.sha256)?;
        fs::remove_file(p).map_err(err)?;
        return Ok(Recovery::Committed);
    }
    if current == j.candidate.sha256 && match_optional(&b, &j.previous.sha256)? && absent(&f)? {
        replace(&t, &b, &f)?;
        if hash(&t)? != j.previous.sha256 {
            return Err("rollback hash mismatch; retain recovery data".into());
        }
    } else if current != j.previous.sha256 || !absent(&b)? {
        return Err("ambiguous update state; leave all files untouched".into());
    }
    safe_remove(&n, &j.candidate.sha256)?;
    safe_remove(&f, &j.candidate.sha256)?;
    fs::remove_file(p).map_err(err)?;
    Ok(Recovery::RolledBack)
}
#[cfg(test)]
mod interruption_tests {
    use super::*;
    fn make() -> (tempfile::TempDir, Journal) {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("QA");
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::tempdir_in(base).unwrap();
        fs::write(dir.path().join(TARGET), b"old dummy").unwrap();
        let previous = State {
            sequence: 1,
            version: "0.1.0-alpha.1".into(),
            sha256: hex::encode(Sha256::digest(b"old dummy")),
        };
        let candidate = State {
            sequence: 2,
            version: "0.1.0-alpha.2".into(),
            sha256: hex::encode(Sha256::digest(b"new dummy")),
        };
        let j = Journal {
            previous,
            candidate,
            nonce: "a".repeat(64),
        };
        (dir, j)
    }
    #[test]
    fn crash_before_swap_recovers_old_target_without_persisting_new_state() {
        let (d, j) = make();
        let r = d.path();
        write_new_json(&r.join(JOURNAL), &j).unwrap();
        assert_eq!(recover(r).unwrap(), Recovery::RolledBack);
        assert_eq!(fs::read(r.join(TARGET)).unwrap(), b"old dummy");
        assert!(read_state(r).unwrap().is_none());
        assert!(!r.join(JOURNAL).exists());
    }
    #[test]
    fn crash_after_durable_health_commit_finishes_cleanup_without_rollback() {
        let (d, j) = make();
        let r = d.path();
        write_new_json(&r.join(JOURNAL), &j).unwrap();
        fs::write(r.join(STAGE), b"new dummy").unwrap();
        replace(&r.join(TARGET), &r.join(STAGE), &r.join(BACKUP)).unwrap();
        commit_state(r, &j.candidate).unwrap();
        assert_eq!(recover(r).unwrap(), Recovery::Committed);
        assert_eq!(fs::read(r.join(TARGET)).unwrap(), b"new dummy");
        assert_eq!(read_state(r).unwrap().unwrap(), j.candidate);
        assert!(!r.join(BACKUP).exists() && !r.join(JOURNAL).exists());
    }
    #[test]
    fn crash_after_rollback_but_before_cleanup_keeps_old_binary() {
        let (d, j) = make();
        let r = d.path();
        write_new_json(&r.join(JOURNAL), &j).unwrap();
        fs::write(r.join(STAGE), b"new dummy").unwrap();
        replace(&r.join(TARGET), &r.join(STAGE), &r.join(BACKUP)).unwrap();
        replace(&r.join(TARGET), &r.join(BACKUP), &r.join(FAILED)).unwrap();
        assert_eq!(recover(r).unwrap(), Recovery::RolledBack);
        assert_eq!(fs::read(r.join(TARGET)).unwrap(), b"old dummy");
        assert!(!r.join(FAILED).exists() && !r.join(JOURNAL).exists());
    }
}
