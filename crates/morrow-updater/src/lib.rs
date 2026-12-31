// SPDX-License-Identifier: GPL-3.0-or-later
//! Morrow signed update verification, capped HTTPS transport and Windows transaction.
//! No active release target or trust key is provisioned by default.
//! Production must review origin, key custody, rollback and recovery before enabling the updater.
use ring::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

#[cfg(windows)]
pub mod transaction;

const MAX_MANIFEST: usize = 64 * 1024;
const MAX_ASSET: u64 = 256 * 1024 * 1024;
const MAX_VALIDITY: u64 = 31 * 24 * 60 * 60;
const CLOCK_TOLERANCE: u64 = 300;
const ASSET_NAME: &str = "Morrow-windows-x64.exe";

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    Alpha,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SignedManifest {
    schema: u32,
    product: String,
    platform: String,
    channel: Channel,
    version: String,
    sequence: u64,
    issued_unix: u64,
    expires_unix: u64,
    asset: Asset,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    name: String,
    size: u64,
    sha256: String,
    url: String,
}

/// Trust inputs must be supplied by a future compiled Morrow-owned release configuration.
/// Persist the high-water sequence only after verified successful health acknowledgement.
pub struct VerifyPolicy<'a> {
    pub key: &'a [u8; 32],
    pub expected_repo: &'a str,
    pub current: &'a Version,
    pub highest_successful_sequence: u64,
    pub channel: Channel,
    pub now_unix: u64,
}

#[derive(Debug)]
pub struct VerifiedUpdate {
    manifest: SignedManifest,
    version: Version,
}

impl VerifiedUpdate {
    pub fn version(&self) -> &Version {
        &self.version
    }
    pub fn sequence(&self) -> u64 {
        self.manifest.sequence
    }
    pub fn asset_url(&self) -> &str {
        &self.manifest.asset.url
    }
    pub fn asset_sha256(&self) -> &str { &self.manifest.asset.sha256 }
    pub fn asset_size(&self) -> u64 {
        self.manifest.asset.size
    }
}

// A configured repo must have exactly two case-sensitive ASCII slug components;
// no URL, dot-segments, credentials, slashes beyond owner/repo, or percent escapes.
fn valid_repo(repo: &str) -> bool {
    let mut p = repo.split('/');
    let slug = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    p.next().is_some_and(slug) && p.next().is_some_and(slug) && p.next().is_none()
}

/// The detached 64-byte Ed25519 signature covers EXACT UTF-8 manifest bytes.
/// Parse only after authentication, never trust GitHub's listing digest as a signature.
pub fn verify_manifest(
    bytes: &[u8],
    sig: &[u8],
    policy: &VerifyPolicy<'_>,
) -> Result<VerifiedUpdate, &'static str> {
    if bytes.len() > MAX_MANIFEST || bytes.is_empty() || sig.len() != 64 {
        return Err("manifest/signature size");
    }
    if !valid_repo(policy.expected_repo) {
        return Err("invalid configured release origin");
    }
    UnparsedPublicKey::new(&ED25519, policy.key)
        .verify(bytes, sig)
        .map_err(|_| "invalid signature")?;
    let m: SignedManifest =
        serde_json::from_slice(bytes).map_err(|_| "invalid manifest JSON/schema")?;
    if m.schema != 1
        || m.product != "Morrow"
        || m.platform != "windows-x64"
        || m.channel != policy.channel
    {
        return Err("wrong product, platform, schema or channel");
    }
    let version = Version::parse(&m.version).map_err(|_| "invalid version")?;
    if version.to_string() != m.version
        || !version.build.is_empty()
        || version <= *policy.current
        || m.sequence <= policy.highest_successful_sequence
    {
        return Err("noncanonical version or rollback/replay");
    }
    match m.channel {
        Channel::Stable if !version.pre.is_empty() => return Err("prerelease on stable"),
        Channel::Alpha
            if !version.pre.is_empty() && !version.pre.as_str().starts_with("alpha.") =>
        {
            return Err("unsupported prerelease");
        }
        _ => {}
    }
    if m.issued_unix > policy.now_unix.saturating_add(CLOCK_TOLERANCE)
        || m.expires_unix <= policy.now_unix
        || m.expires_unix <= m.issued_unix
        || m.expires_unix - m.issued_unix > MAX_VALIDITY
    {
        return Err("expired, future-dated, or overlong manifest");
    }
    let a = &m.asset;
    if a.size == 0
        || a.size > MAX_ASSET
        || a.name != ASSET_NAME
        || a.sha256.len() != 64
        || !a
            .sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("invalid asset identity, hash or size");
    }
    let expected = format!(
        "https://github.com/{}/releases/download/v{}/{}",
        policy.expected_repo, version, ASSET_NAME
    );
    if a.url != expected {
        return Err("asset origin/path mismatch");
    }
    Ok(VerifiedUpdate {
        manifest: m,
        version,
    })
}

/// Verify size and SHA256 while writing a unique, non-executable staging file.
/// Never commit/overwrite the target in this function. NamedTempFile drops partial content on error.
/// A future transport may only request the verified HTTPS URL, explicitly allow-list GitHub's
/// release-asset CDN redirect and revalidate HTTPS on every bounded redirect.
pub fn stage_verified<R: Read>(
    mut reader: R,
    dir: &Path,
    info: &VerifiedUpdate,
) -> Result<NamedTempFile, String> {
    let mut out = NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        total = total.checked_add(n as u64).ok_or("byte count overflow")?;
        if total > info.asset_size() {
            return Err("download exceeded signed size".into());
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
    }
    if total != info.asset_size() || hex::encode(hash.finalize()) != info.manifest.asset.sha256 {
        return Err("download size/hash mismatch".into());
    }
    out.as_file().sync_all().map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::{Value, json};
    use std::fs;
    // Publicly known test-only deterministic fixture seed. NOT a release signing key.
    const TEST_SEED: [u8; 32] = [28; 32];
    const NOW: u64 = 1_800_000_000;
    const PAYLOAD: &[u8] = b"new fixture payload, never executable";
    const REPO: &str = "FixtureOwner/FixtureMorrow";
    fn key() -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&TEST_SEED).unwrap()
    }
    fn data() -> Value {
        json!({"schema":1,"product":"Morrow","platform":"windows-x64","channel":"alpha","version":"0.1.0-alpha.2",
               "sequence":2,"issued_unix":NOW-10,"expires_unix":NOW+86400,
               "asset":{"name":ASSET_NAME,"size":PAYLOAD.len(),"sha256":hex::encode(Sha256::digest(PAYLOAD)),
               "url":format!("https://github.com/{REPO}/releases/download/v0.1.0-alpha.2/{ASSET_NAME}")}})
    }
    fn policy<'a>(key: &'a [u8; 32], current: &'a Version) -> VerifyPolicy<'a> {
        VerifyPolicy {
            key,
            expected_repo: REPO,
            current,
            highest_successful_sequence: 1,
            channel: Channel::Alpha,
            now_unix: NOW,
        }
    }
    fn signed(v: &Value) -> (Vec<u8>, Vec<u8>) {
        let b = serde_json::to_vec(v).unwrap();
        let sig = key().sign(&b).as_ref().to_vec();
        (b, sig)
    }
    fn valid() -> VerifiedUpdate {
        let p = key();
        let pk = p.public_key().as_ref().try_into().unwrap();
        let ver = Version::parse("0.1.0-alpha.1").unwrap();
        let (b, s) = signed(&data());
        verify_manifest(&b, &s, &policy(pk, &ver)).unwrap()
    }
    fn verify(v: &Value) -> Result<VerifiedUpdate, &'static str> {
        let p = key();
        let pk = p.public_key().as_ref().try_into().unwrap();
        let ver = Version::parse("0.1.0-alpha.1").unwrap();
        let (b, s) = signed(v);
        verify_manifest(&b, &s, &policy(pk, &ver))
    }
    fn fixture() -> tempfile::TempDir {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("QA");
        fs::create_dir_all(&base).unwrap();
        tempfile::tempdir_in(base).unwrap()
    }
    #[test]
    fn accepts_valid_manifest() {
        let v = valid();
        assert_eq!(v.sequence(), 2);
        assert_eq!(v.asset_size(), PAYLOAD.len() as u64);
    }
    #[test]
    fn tamper_and_wrong_key_rejected() {
        let p = key();
        let pk = p.public_key().as_ref().try_into().unwrap();
        let ver = Version::parse("0.1.0-alpha.1").unwrap();
        let (mut b, s) = signed(&data());
        b.push(b' ');
        assert_eq!(
            verify_manifest(&b, &s, &policy(pk, &ver)).unwrap_err(),
            "invalid signature"
        );
        let (b, s) = signed(&data());
        let other = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let pk = other.public_key().as_ref().try_into().unwrap();
        assert_eq!(
            verify_manifest(&b, &s, &policy(pk, &ver)).unwrap_err(),
            "invalid signature"
        );
    }
    #[test]
    fn rejects_wrong_origin_downgrade_replay_and_channel() {
        let mut v = data();
        v["asset"]["url"] = json!("https://evil.invalid/Morrow.exe");
        assert!(verify(&v).is_err());
        let mut v = data();
        v["version"] = json!("0.1.0-alpha.1");
        assert!(verify(&v).is_err());
        let mut v = data();
        v["sequence"] = json!(1);
        assert!(verify(&v).is_err());
        let mut v = data();
        v["channel"] = json!("stable");
        assert!(verify(&v).is_err());
        let mut v = data();
        v["platform"] = json!("linux-x64");
        assert!(verify(&v).is_err());
    }
    #[test]
    fn rejects_time_and_schema_and_bad_asset() {
        let mut v = data();
        v["expires_unix"] = json!(NOW);
        assert!(verify(&v).is_err());
        let mut v = data();
        v["issued_unix"] = json!(NOW + 600);
        assert!(verify(&v).is_err());
        let mut v = data();
        v["surprise"] = json!(1);
        assert!(verify(&v).is_err());
        let mut v = data();
        v["asset"]["size"] = json!(MAX_ASSET + 1);
        assert!(verify(&v).is_err());
        let mut v = data();
        v["asset"]["sha256"] = json!("ff");
        assert!(verify(&v).is_err());
    }
    #[test]
    fn staged_payload_hash_size_and_cleanup() {
        let f = fixture();
        let info = valid();
        let out = stage_verified(PAYLOAD, f.path(), &info).unwrap();
        assert_eq!(fs::read(out.path()).unwrap(), PAYLOAD);
        drop(out);
        assert!(stage_verified(b"short".as_slice(), f.path(), &info).is_err());
        assert!(stage_verified(vec![0; PAYLOAD.len()].as_slice(), f.path(), &info).is_err());
        let mut big = PAYLOAD.to_vec();
        big.push(1);
        assert!(stage_verified(&big[..], f.path(), &info).is_err());
        assert_eq!(fs::read_dir(f.path()).unwrap().count(), 0);
    }
    #[cfg(windows)]
    #[test]
    fn actual_windows_atomic_swap_and_rollback_of_disposable_data() {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
        // This test deliberately only writes benign data files in its fresh QA fixture.
        fn wide(p: &Path) -> Vec<u16> {
            p.as_os_str().encode_wide().chain(Some(0)).collect()
        }
        fn replace(target: &Path, new: &Path, backup: &Path) {
            assert_eq!(target.parent(), new.parent());
            assert_eq!(target.parent(), backup.parent());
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
            assert_ne!(ok, 0, "{}", std::io::Error::last_os_error());
        }
        let f = fixture();
        let p = f.path();
        let target = p.join("current.fixture");
        let new = p.join("new.fixture");
        let backup = p.join("backup.fixture");
        let failed = p.join("failed.fixture");
        fs::write(&target, b"working old fixture").unwrap();
        let info = valid();
        let staged = stage_verified(PAYLOAD, p, &info).unwrap();
        staged.persist_noclobber(&new).unwrap();
        replace(&target, &new, &backup);
        assert_eq!(fs::read(&target).unwrap(), PAYLOAD);
        assert_eq!(fs::read(&backup).unwrap(), b"working old fixture");
        replace(&target, &backup, &failed);
        assert_eq!(fs::read(&target).unwrap(), b"working old fixture");
        assert_eq!(fs::read(&failed).unwrap(), PAYLOAD);
    }
    #[cfg(windows)]
    #[test]
    fn journal_recovers_after_unacknowledged_candidate_and_preserves_data() {
        let f = fixture();
        let root = f.path();
        let old = b"last working dummy launcher";
        fs::write(root.join("Morrow.exe"), old).unwrap();
        fs::write(root.join("worlds-not-owned-by-updater.txt"), b"keep data").unwrap();
        let previous = transaction::State {
            sequence: 1,
            version: "0.1.0-alpha.1".into(),
            sha256: hex::encode(Sha256::digest(old)),
        };
        let info = valid();
        let s = stage_verified(PAYLOAD, root, &info).unwrap();
        let _challenge = transaction::begin(root, s, &info, previous).unwrap();
        assert_eq!(fs::read(root.join("Morrow.exe")).unwrap(), PAYLOAD);
        assert_eq!(
            transaction::recover(root).unwrap(),
            transaction::Recovery::RolledBack
        );
        assert_eq!(fs::read(root.join("Morrow.exe")).unwrap(), old);
        assert_eq!(
            fs::read(root.join("worlds-not-owned-by-updater.txt")).unwrap(),
            b"keep data"
        );
        assert_eq!(
            transaction::recover(root).unwrap(),
            transaction::Recovery::NotPending
        );
    }
    #[cfg(windows)]
    #[test]
    fn signed_candidate_commits_only_correct_health_nonce_and_persists_sequence() {
        let f = fixture();
        let root = f.path();
        let old = b"last working dummy launcher";
        fs::write(root.join("Morrow.exe"), old).unwrap();
        fs::write(root.join("worlds-not-owned-by-updater.txt"), b"keep data").unwrap();
        let previous = transaction::State {
            sequence: 1,
            version: "0.1.0-alpha.1".into(),
            sha256: hex::encode(Sha256::digest(old)),
        };
        let info = valid();
        let s = stage_verified(PAYLOAD, root, &info).unwrap();
        let challenge = transaction::begin(root, s, &info, previous).unwrap();
        let wrong = transaction::HealthChallenge {
            nonce: "bad".into(),
            sequence: challenge.sequence,
            version: challenge.version.clone(),
        };
        assert!(transaction::acknowledge(root, &wrong).is_err());
        assert!(root.join(".morrow-update-backup").is_file());
        assert!(transaction::read_state(root).unwrap().is_none());
        transaction::acknowledge(root, &challenge).unwrap();
        assert!(!root.join(".morrow-update-backup").exists());
        let state = transaction::read_state(root).unwrap().unwrap();
        assert_eq!(state.sequence, 2);
        assert_eq!(state.sha256, hex::encode(Sha256::digest(PAYLOAD)));
        assert_eq!(fs::read(root.join("Morrow.exe")).unwrap(), PAYLOAD);
        assert_eq!(
            fs::read(root.join("worlds-not-owned-by-updater.txt")).unwrap(),
            b"keep data"
        );
        assert_eq!(
            transaction::recover(root).unwrap(),
            transaction::Recovery::NotPending
        );
    }
    #[cfg(windows)]
    #[test]
    fn tampered_backup_is_never_used_for_rollback() {
        let f = fixture();
        let root = f.path();
        let old = b"last working dummy launcher";
        fs::write(root.join("Morrow.exe"), old).unwrap();
        let previous = transaction::State {
            sequence: 1,
            version: "0.1.0-alpha.1".into(),
            sha256: hex::encode(Sha256::digest(old)),
        };
        let info = valid();
        let s = stage_verified(PAYLOAD, root, &info).unwrap();
        transaction::begin(root, s, &info, previous).unwrap();
        fs::write(root.join(".morrow-update-backup"), b"tampered data").unwrap();
        assert!(transaction::recover(root).is_err());
        assert_eq!(fs::read(root.join("Morrow.exe")).unwrap(), PAYLOAD);
        assert_eq!(
            fs::read(root.join(".morrow-update-backup")).unwrap(),
            b"tampered data"
        );
        assert!(root.join(".morrow-update-journal.json").exists());
    }
}

 pub mod transport;

#[cfg(windows)]
pub mod handoff;

#[cfg(windows)]
pub mod install_acl;
