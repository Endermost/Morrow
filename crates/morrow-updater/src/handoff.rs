use crate::{transport::{ReleaseConfig,download_verified}, transaction::{self, State, HealthChallenge}, verify_manifest, stage_verified};
use std::{fs::{self,File,OpenOptions}, io::Read, os::windows::fs::{MetadataExt,OpenOptionsExt}, path::Path, time::{SystemTime,UNIX_EPOCH}};
use serde::{Deserialize,Serialize};

const REQUEST:&str=".morrow-update-request.json";
const PAYLOAD:&str=".morrow-update-payload";
const LOCK:&str=".morrow-update-lock";
const FAILED:&str=".morrow-update-failed-sequence";
const MAX_RECORD:u64=512*1024;
type Result<T>=std::result::Result<T,String>;
fn err(e:impl std::fmt::Display)->String{e.to_string()}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    manifest: Vec<u8>,
    signature: Vec<u8>,
}
pub struct UpdateLock(#[allow(dead_code)] File);
impl UpdateLock {
    pub fn acquire(root:&Path)->Result<Self> {
        for p in root.ancestors(){
            let m=fs::symlink_metadata(p).map_err(err)?;
            if !m.is_dir() || m.file_attributes() & 0x400 != 0 {return Err("unsafe install location".into());}
        }
        let p=root.join(LOCK);
        if let Ok(m)=fs::symlink_metadata(&p) {
            if !m.is_file() || m.file_attributes() & 0x400 != 0 {return Err("unsafe lock".into());}
        }
        let file=OpenOptions::new().create(true).truncate(false).read(true).write(true).share_mode(0).open(p).map_err(err)?;
        Ok(Self(file))
    }
}
fn now()->Result<u64>{Ok(SystemTime::now().duration_since(UNIX_EPOCH).map_err(err)?.as_secs())}
fn current_state(root:&Path,version:&semver::Version)->Result<State> {
    let hash=transaction::hash(&root.join("Morrow.exe"))?;
    if let Some(s)=transaction::read_state(root)? {
        if s.version!=version.to_string() || s.sha256!=hash {return Err("installed version does not match update state".into());}
        return Ok(s);
    }
    Ok(State{sequence:0,version:version.to_string(),sha256:hash})
}
fn failed_sequence(root:&Path)->Result<u64>{
    let p=root.join(FAILED);
    if !p.exists(){return Ok(0);}
    let b=safe_read(&p,32)?;
    std::str::from_utf8(&b).map_err(err)?.parse::<u64>().map_err(err)
}
/// Quarantine the rejected signed sequence without affecting accepted state or user data.
pub fn record_failed(root:&Path,sequence:u64,_lock:&UpdateLock)->Result<()>{
    let high=failed_sequence(root)?.max(sequence);
    let mut f=tempfile::NamedTempFile::new_in(root).map_err(err)?;
    use std::io::Write;
    write!(f,"{high}").map_err(err)?; f.as_file().sync_all().map_err(err)?;
    f.persist(root.join(FAILED)).map_err(err)?; Ok(())
}
fn safe_read(path:&Path,max:u64)->Result<Vec<u8>>{
    let m=fs::symlink_metadata(path).map_err(err)?;
    if !m.is_file() || m.file_attributes() & 0x400 != 0 || m.len()>max {return Err("unsafe handoff record".into());}
    let mut data=Vec::new(); File::open(path).map_err(err)?.take(max+1).read_to_end(&mut data).map_err(err)?;
    if data.len() as u64>max{return Err("handoff record too large".into());} Ok(data)
}
pub fn pending(root:&Path)->bool{root.join(REQUEST).is_file() && root.join(PAYLOAD).is_file()}
const HELPER_PREFIX:&str="MorrowUpdateHelper-";
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct HelperRecord{file:String,sha256:String}
pub fn helper_name(name:&str,pid:Option<u32>)->bool{
    let Some(t)=name.strip_prefix(HELPER_PREFIX).and_then(|x|x.strip_suffix(".exe"))else{return false;};
    let Some((p,nonce))=t.split_once('-')else{return false;};
    p.parse::<u32>().ok().is_some_and(|n|pid.is_none_or(|want|n==want))&&nonce.len()==32&&nonce.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))
}
/// Record only the exact helper copy that the launcher owns. No arbitrary path is stored.
pub fn record_helper(root:&Path,name:&str,sha256:&str)->Result<()>{
    if !helper_name(name,None)||sha256.len()!=64||!sha256.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)){return Err("invalid helper record".into());}
    let _lock=UpdateLock::acquire(root)?;
    let record=HelperRecord{file:name.into(),sha256:sha256.into()};
    let mut f=tempfile::NamedTempFile::new_in(root).map_err(err)?;
    serde_json::to_writer(f.as_file_mut(),&record).map_err(err)?;
    f.as_file().sync_all().map_err(err)?;
    f.persist_noclobber(root.join(format!("{name}.json"))).map_err(err)?;
    Ok(())
}
/// Remove only a previously recorded exact helper image, never unknown or in-use files.
/// A partial/mismatched artifact is intentionally left for diagnostics.
pub fn cleanup_helpers(root:&Path)->Result<usize>{
    let _lock=UpdateLock::acquire(root)?;
    let mut removed=0;
    for e in fs::read_dir(root).map_err(err)?.flatten().take(2048){
        let name=e.file_name();let Some(name)=name.to_str()else{continue;};
        let Some(file)=name.strip_suffix(".json")else{continue;};
        if !helper_name(file,None){continue;}
        let Ok(bytes)=safe_read(&e.path(),1024)else{continue;};
        let Ok(r)=serde_json::from_slice::<HelperRecord>(&bytes)else{continue;};
        if r.file!=file{continue;}
        let binary=root.join(file);
        if !binary.exists(){let _=fs::remove_file(e.path());continue;}
        if transaction::hash(&binary).ok().as_deref()!=Some(r.sha256.as_str()){continue;}
        if fs::remove_file(binary).is_ok(){let _=fs::remove_file(e.path());removed+=1;}
    }
    Ok(removed)
}
pub fn needs_recovery(root:&Path)->bool {
    root.join(".morrow-update-journal.json").exists()
}
fn load_request(root:&Path)->Result<Request>{
    serde_json::from_slice(&safe_read(&root.join(REQUEST),MAX_RECORD)?).map_err(err)
}
/// Authenticate historical identity only for cleanup or rollback, never for a new install.
/// A bounded untrusted parse yields a candidate timestamp; signature + full schema validation
/// still happen before any filesystem action. This allows safe rollback even after expiry.
fn historical(record:&Request,config:&ReleaseConfig,prior:&semver::Version,sequence:u64)->Result<crate::VerifiedUpdate>{
    let t=serde_json::from_slice::<serde_json::Value>(&record.manifest).map_err(err)?
        .get("issued_unix").and_then(|v|v.as_u64()).ok_or("signed identity has no timestamp")?;
    verify_manifest(&record.manifest,&record.signature,&config.policy(prior,sequence,t)).map_err(err)
}
pub fn cleanup_stale_handoff(root:&Path,config:&ReleaseConfig,version:&semver::Version)->Result<()>{
    let lock=UpdateLock::acquire(root)?;
    if needs_recovery(root)||!root.join(REQUEST).exists(){return Ok(());}
    let record=load_request(root)?;
    let min=semver::Version::new(0,0,0);
    let identity=historical(&record,config,&min,0)?;
    if !root.join(PAYLOAD).exists(){
        // Record first, payload second: a cut-short staging job has no payload to execute.
        fs::remove_file(root.join(REQUEST)).map_err(err)?;
        return Ok(());
    }
    let state=current_state(root,version)?;
    let obsolete=identity.version()<=version||identity.sequence()<=state.sequence.max(failed_sequence(root)?)
        || verify_manifest(&record.manifest,&record.signature,&config.policy(&min,0,now()?)).is_err();
    if obsolete && transaction::hash(&root.join(PAYLOAD))?==identity.asset_sha256(){
        consume_pending(root,&lock)?;
    }
    Ok(())
}
fn checked_pending(root:&Path,config:&ReleaseConfig,version:&semver::Version)->Result<crate::VerifiedUpdate>{
    let state=current_state(root,version)?;
    let record=load_request(root)?;
    let update=verify_manifest(&record.manifest,&record.signature,&config.policy(version,state.sequence.max(failed_sequence(root)?),now()?)).map_err(err)?;
    let p=root.join(PAYLOAD);
    let m=fs::symlink_metadata(&p).map_err(err)?;
    if !m.is_file() || m.file_attributes() & 0x400 != 0 || m.len()!=update.asset_size() || transaction::hash(&p)?!=update.asset_sha256(){return Err("pending payload mismatch".into());}
    Ok(update)
}
/// Validate the entire signed payload while the old process is still alive. No mutation.
pub fn preflight(root:&Path,config:&ReleaseConfig,version:&semver::Version,_lock:&UpdateLock)->Result<()>{
    if needs_recovery(root) {
        recovery_identity(root,config)?;
        return Ok(());
    }
    checked_pending(root,config,version)?;
    Ok(())
}
fn recovery_identity(root:&Path,config:&ReleaseConfig)->Result<(State,State)>{
    let (previous,candidate)=transaction::pending_states(root)?.ok_or("no pending transaction")?;
    let prior=semver::Version::parse(&previous.version).map_err(err)?;
    let record=load_request(root)?;
    // Recover an interrupted transaction only against a valid signed record identifying the
    // exact candidate and existing journal. Ambiguous records are held for manual repair.
    let update=historical(&record,config,&prior,previous.sequence)?;
    if update.sequence()!=candidate.sequence || update.version().to_string()!=candidate.version || update.asset_sha256()!=candidate.sha256 {
        return Err("journal disagrees with signed update".into());
    }
    let live=transaction::hash(&root.join("Morrow.exe"))?;
    if live!=previous.sha256 && live!=candidate.sha256{return Err("unsafe interrupted install state".into());}
    Ok((previous,candidate))
}
pub fn recover_signed(root:&Path,config:&ReleaseConfig,lock:&UpdateLock)->Result<transaction::Recovery>{
    let (_,candidate)=recovery_identity(root,config)?;
    let result=transaction::recover(root)?;
    if result==transaction::Recovery::RolledBack{record_failed(root,candidate.sequence,lock)?;}
    // Clean only a payload that can still be matched to the signed candidate. Keep any
    // tampered file for diagnosis rather than deleting an unknown item.
    if root.join(PAYLOAD).exists()&&transaction::hash(&root.join(PAYLOAD))?==candidate.sha256 {
        consume_pending(root,lock)?;
    }
    Ok(result)
}
/// Fetch the signed, bounded Morrow-owned feed, stage into fixed reserved names, then close the lock.
/// No install occurs here. A second helper re-verifies the exact stored manifest and payload.
pub fn prepare(root:&Path,config:&ReleaseConfig,version:&semver::Version)->Result<()>{
    let _lock=UpdateLock::acquire(root)?;
    if needs_recovery(root)||root.join(REQUEST).exists() || root.join(PAYLOAD).exists(){return Err("pending update or incomplete handoff".into());}
    let state=current_state(root,version)?;
    let (manifest,signature)=config.signed_feed()?;
    let update=verify_manifest(&manifest,&signature,&config.policy(version,state.sequence.max(failed_sequence(root)?),now()?)).map_err(err)?;
    let data=download_verified(&update,root)?;
    let request=Request{manifest,signature};
    let mut record=tempfile::NamedTempFile::new_in(root).map_err(err)?;
    serde_json::to_writer(record.as_file_mut(),&request).map_err(err)?;
    record.as_file().sync_all().map_err(err)?;
    record.persist_noclobber(root.join(REQUEST)).map_err(err)?;
    data.persist_noclobber(root.join(PAYLOAD)).map_err(err)?;
    Ok(())
}
/// Requires the caller to hold an exclusive installation lock until commit/rollback.
/// The stage is copied by streaming and cryptographically reverified; never trust a path from a request.
pub fn begin_pending(root:&Path,config:&ReleaseConfig,version:&semver::Version,_lock:&UpdateLock)->Result<HealthChallenge>{
    let state=current_state(root,version)?;
    let record:Request=serde_json::from_slice(&safe_read(&root.join(REQUEST),MAX_RECORD)?).map_err(err)?;
    let update=verify_manifest(&record.manifest,&record.signature,&config.policy(version,state.sequence.max(failed_sequence(root)?),now()?)).map_err(err)?;
    let p=root.join(PAYLOAD);
    let m=fs::symlink_metadata(&p).map_err(err)?;
    if !m.is_file() || m.file_attributes() & 0x400 != 0 || m.len()!=update.asset_size(){return Err("invalid pending payload".into());}
    let stage=stage_verified(File::open(&p).map_err(err)?,root,&update)?;
    transaction::begin(root,stage,&update,state)
}
/// Delete the dedicated records only once their exact bytes and signed size can be checked by
/// begin_pending. Call only immediately after successful begin_pending while still holding lock.
pub fn consume_pending(root:&Path,_lock:&UpdateLock)->Result<()>{
    for name in [REQUEST,PAYLOAD] {
        let p=root.join(name);
        let m=fs::symlink_metadata(&p).map_err(err)?;
        if !m.is_file() || m.file_attributes() & 0x400 != 0 {return Err("unsafe handoff cleanup".into());}
        fs::remove_file(p).map_err(err)?;
    } Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair,KeyPair};
    use sha2::{Digest,Sha256};
    use serde_json::json;
    fn fixture()->(tempfile::TempDir,ReleaseConfig){
        let base=Path::new(env!("CARGO_MANIFEST_DIR")).join("QA");
        fs::create_dir_all(&base).unwrap();
        let dir=tempfile::tempdir_in(base).unwrap();
        let root=dir.path();
        let old=b"not executable old";
        let payload=b"not executable pending";
        fs::write(root.join("Morrow.exe"),old).unwrap();
        fs::write(root.join("world-fixture.txt"),b"preserve").unwrap();
        // Public deterministic test fixture; never a production key.
        let k=Ed25519KeyPair::from_seed_unchecked(&[13;32]).unwrap();
        let cfg=ReleaseConfig::parse("Endermost/Morrow",&hex::encode(k.public_key().as_ref()),"alpha").unwrap();
        let t=now().unwrap();
        let m=json!({"schema":1,"product":"Morrow","platform":"windows-x64","channel":"alpha","version":"0.8.0-alpha.1","sequence":1,"issued_unix":t-1,"expires_unix":t+120,"asset":{"name":"Morrow-windows-x64.exe","size":payload.len(),"sha256":hex::encode(Sha256::digest(payload)),"url":"https://github.com/Endermost/Morrow/releases/download/v0.8.0-alpha.1/Morrow-windows-x64.exe"}});
        let manifest=serde_json::to_vec(&m).unwrap();
        let request=Request{signature:k.sign(&manifest).as_ref().to_vec(),manifest};
        fs::write(root.join(REQUEST),serde_json::to_vec(&request).unwrap()).unwrap();
        fs::write(root.join(PAYLOAD),payload).unwrap();
        (dir,cfg)
    }
    #[test] fn pending_signed_data_round_trip_and_exclusive_lock(){
        let (dir,cfg)=fixture(); let root=dir.path();
        assert!(pending(root));
        let lock=UpdateLock::acquire(root).unwrap();
        assert!(UpdateLock::acquire(root).is_err());
        let challenge=begin_pending(root,&cfg,&semver::Version::parse("0.7.13").unwrap(),&lock).unwrap();
        assert_eq!(fs::read(root.join("Morrow.exe")).unwrap(),b"not executable pending");
        transaction::acknowledge(root,&challenge).unwrap();
        consume_pending(root,&lock).unwrap();
        assert!(!pending(root));
        assert_eq!(transaction::read_state(root).unwrap().unwrap().sequence,1);
        assert_eq!(fs::read(root.join("world-fixture.txt")).unwrap(),b"preserve");
    }
    #[test] fn quarantined_sequence_is_not_reapplied(){
        let (dir,cfg)=fixture();let root=dir.path();
        let lock=UpdateLock::acquire(root).unwrap();
        record_failed(root,1,&lock).unwrap();
        assert!(begin_pending(root,&cfg,&semver::Version::parse("0.7.13").unwrap(),&lock).is_err());
        assert_eq!(fs::read(root.join("Morrow.exe")).unwrap(),b"not executable old");
    }
    #[test] fn interrupted_real_handoff_reverified_then_rolled_back(){
        let (dir,cfg)=fixture();let root=dir.path();let lock=UpdateLock::acquire(root).unwrap();
        begin_pending(root,&cfg,&semver::Version::parse("0.7.13").unwrap(),&lock).unwrap();
        assert!(needs_recovery(root));
        preflight(root,&cfg,&semver::Version::parse("0.8.0-alpha.1").unwrap(),&lock).unwrap();
        assert_eq!(recover_signed(root,&cfg,&lock).unwrap(),transaction::Recovery::RolledBack);
        assert_eq!(fs::read(root.join("Morrow.exe")).unwrap(),b"not executable old");
        assert_eq!(failed_sequence(root).unwrap(),1);
        assert!(!pending(root));
        assert_eq!(fs::read(root.join("world-fixture.txt")).unwrap(),b"preserve");
    }
    #[test] fn tampered_recovery_manifest_is_never_used(){
        let (dir,cfg)=fixture();let root=dir.path();let lock=UpdateLock::acquire(root).unwrap();
        begin_pending(root,&cfg,&semver::Version::parse("0.7.13").unwrap(),&lock).unwrap();
        fs::write(root.join(REQUEST),b"tampered").unwrap();
        assert!(recover_signed(root,&cfg,&lock).is_err());
        assert!(needs_recovery(root));
        assert_eq!(fs::read(root.join("Morrow.exe")).unwrap(),b"not executable pending");
    }
    #[test] fn orphan_helper_cleanup_matches_only_recorded_hash(){
        let (dir,_)=fixture();let root=dir.path();
        let name="MorrowUpdateHelper-12-0123456789abcdef0123456789abcdef.exe";
        let path=root.join(name);fs::write(&path,b"known helper").unwrap();
        let hash=transaction::hash(&path).unwrap();
        record_helper(root,name,&hash).unwrap();
        fs::write(root.join("unrelated.exe"),b"keep").unwrap();
        assert_eq!(cleanup_helpers(root).unwrap(),1);
        assert!(!path.exists());
        assert_eq!(fs::read(root.join("unrelated.exe")).unwrap(),b"keep");
    }
    #[test] fn interrupted_staging_cleans_only_authenticated_record(){
        let (dir,cfg)=fixture();let root=dir.path();
        fs::remove_file(root.join(PAYLOAD)).unwrap();
        cleanup_stale_handoff(root,&cfg,&semver::Version::parse("0.7.13").unwrap()).unwrap();
        assert!(!root.join(REQUEST).exists());
        assert_eq!(fs::read(root.join("world-fixture.txt")).unwrap(),b"preserve");
    }
    #[test] fn leftover_committed_request_can_be_cleaned(){
        let (dir,cfg)=fixture();let root=dir.path();let lock=UpdateLock::acquire(root).unwrap();
        let challenge=begin_pending(root,&cfg,&semver::Version::parse("0.7.13").unwrap(),&lock).unwrap();
        transaction::acknowledge(root,&challenge).unwrap();drop(lock);
        cleanup_stale_handoff(root,&cfg,&semver::Version::parse("0.8.0-alpha.1").unwrap()).unwrap();
        assert!(!pending(root));
        assert_eq!(transaction::read_state(root).unwrap().unwrap().sequence,1);
    }
    #[test] fn handoff_tamper_never_swaps(){
        let (dir,cfg)=fixture();let root=dir.path();
        fs::write(root.join(PAYLOAD),b"corrupt").unwrap();
        let lock=UpdateLock::acquire(root).unwrap();
        assert!(begin_pending(root,&cfg,&semver::Version::parse("0.7.13").unwrap(),&lock).is_err());
        assert_eq!(fs::read(root.join("Morrow.exe")).unwrap(),b"not executable old");
        assert_eq!(fs::read(root.join("world-fixture.txt")).unwrap(),b"preserve");
    }
}