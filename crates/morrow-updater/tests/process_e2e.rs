#![cfg(windows)]
use morrow_updater::{transaction,verify_manifest,stage_verified,VerifyPolicy,Channel};
use ring::signature::{Ed25519KeyPair,KeyPair};
use sha2::{Digest,Sha256};
use serde_json::json;
use std::{fs,io::{BufRead,BufReader},path::Path,process::{Command,Stdio}};

fn sha(bytes:&[u8])->String{hex::encode(Sha256::digest(bytes))}
#[test]
fn signed_windows_executable_child_ack_or_rollback() {
    let base=Path::new(env!("CARGO_MANIFEST_DIR")).join("QA");
    fs::create_dir_all(&base).unwrap();
    let fixture=tempfile::tempdir_in(base).unwrap();
    let root=fixture.path();
    // Harmless owned test program only: no network, game, user profile, or launcher startup.
    let source=root.join("safe_fixture.rs");
    let exe=root.join("safe_fixture.exe");
    fs::write(&source,r#"#![windows_subsystem="windows"]
fn main(){
    use std::io::Write;
    let args:Vec<String>=std::env::args().collect();
    if args.get(1).map(String::as_str)==Some("fail"){return;}
    let mut out=std::io::stdout().lock();
    writeln!(out,"MORROW_HEALTH:{}:{}:{}",args[1],args[2],args[3]).unwrap();
    out.flush().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
}
"#).unwrap();
    let rustc=std::env::var_os("RUSTC").unwrap_or_else(||"rustc".into());
    let compiled=Command::new(rustc).arg(&source).arg("-o").arg(&exe).output().unwrap();
    assert!(compiled.status.success(),"{}",String::from_utf8_lossy(&compiled.stderr));
    let candidate=fs::read(&exe).unwrap();
    let old=b"old owned fixture marker"; // Never executed; oldImageHash proves rollback.
    let key=Ed25519KeyPair::from_seed_unchecked(&[61;32]).unwrap(); // disposable fixture only
    let public:[u8;32]=key.public_key().as_ref().try_into().unwrap();
    let version=semver::Version::parse("0.7.13").unwrap();
    let target_version="0.8.0-alpha.1";
    let now=1_800_000_000;
    let m=serde_json::to_vec(&json!({"schema":1,"product":"Morrow","platform":"windows-x64","channel":"alpha","version":target_version,"sequence":1,"issued_unix":now-1,"expires_unix":now+120,"asset":{"name":"Morrow-windows-x64.exe","size":candidate.len(),"sha256":sha(&candidate),"url":"https://github.com/FixtureOwner/FixtureMorrow/releases/download/v0.8.0-alpha.1/Morrow-windows-x64.exe"}})).unwrap();
    let sig=key.sign(&m);
    let verified=verify_manifest(&m,sig.as_ref(),&VerifyPolicy{key:&public,expected_repo:"FixtureOwner/FixtureMorrow",current:&version,highest_successful_sequence:0,channel:Channel::Alpha,now_unix:now}).unwrap();
    for fail in [false,true] {
        let install=root.join(if fail{"failed-candidate"}else{"healthy-candidate"});
        fs::create_dir(&install).unwrap();
        fs::write(install.join("Morrow.exe"),old).unwrap();
        fs::write(install.join("world-fixture.txt"),b"untouched").unwrap();
        let stage=stage_verified(candidate.as_slice(),&install,&verified).unwrap();
        let challenge=transaction::begin(&install,stage,&verified,transaction::State{sequence:0,version:version.to_string(),sha256:sha(old)}).unwrap();
        let mut cmd=Command::new(install.join("Morrow.exe"));
        if fail {cmd.arg("fail");} else {cmd.args([&challenge.nonce,&challenge.sequence.to_string(),&challenge.version]);}
        let mut child=cmd.stdout(Stdio::piped()).stdin(Stdio::null()).spawn().unwrap();
        let mut reply=String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut reply).unwrap();
        if fail {
            assert!(reply.is_empty());
            child.wait().unwrap();
            transaction::recover(&install).unwrap();
            assert_eq!(fs::read(install.join("Morrow.exe")).unwrap(),old);
            assert!(transaction::read_state(&install).unwrap().is_none());
        } else {
            assert_eq!(reply.trim_end(),format!("MORROW_HEALTH:{}:{}:{}",challenge.nonce,challenge.sequence,challenge.version));
            assert!(child.try_wait().unwrap().is_none());
            transaction::acknowledge(&install,&challenge).unwrap();
            child.wait().unwrap();
            assert_eq!(fs::read(install.join("Morrow.exe")).unwrap(),candidate);
            assert_eq!(transaction::read_state(&install).unwrap().unwrap().sequence,1);
        }
        assert_eq!(fs::read(install.join("world-fixture.txt")).unwrap(),b"untouched");
    }
}