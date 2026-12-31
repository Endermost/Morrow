#[cfg(not(feature="qa-fixture"))]
fn main(){panic!("fixture feed tool requires the disposable qa-fixture feature")}
#[cfg(feature="qa-fixture")]
fn main(){
    use ring::signature::{Ed25519KeyPair,KeyPair};
    use sha2::{Digest,Sha256};
    use std::{fs,io::Write,path::PathBuf,time::{SystemTime,UNIX_EPOCH}};
    let args:Vec<String>=std::env::args().collect();assert_eq!(args.len(),5,"fixture_feed <qa-root> <candidate-exe> <version> <sequence>");
    let base=PathBuf::from(r"D:\Morrow\ReleaseInstaller\QA").canonicalize().unwrap();
    let root=PathBuf::from(&args[1]).canonicalize().unwrap();
    let candidate=PathBuf::from(&args[2]).canonicalize().unwrap();
    assert!(root.starts_with(&base)&&root.ends_with("Programs\\Morrow"));
    assert!(candidate.starts_with(&base));
    let version=semver::Version::parse(&args[3]).unwrap();
    let sequence=args[4].parse::<u64>().unwrap();assert!(sequence>0);
    let data=fs::read(&candidate).unwrap();assert!(data.len()<256*1024*1024);
    // RFC 8032 test vector 1. Publicly published fixture, NOT a secret or production identity.
    let seed=hex::decode("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60").unwrap();
    let k=Ed25519KeyPair::from_seed_unchecked(&seed).unwrap();
    assert_eq!(hex::encode(k.public_key().as_ref()),"d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
    let now=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let bytes=serde_json::to_vec(&serde_json::json!({"schema":1,"product":"Morrow","platform":"windows-x64","channel":"alpha","version":version.to_string(),"sequence":sequence,"issued_unix":now-1,"expires_unix":now+3600,"asset":{"name":"Morrow-windows-x64.exe","size":data.len(),"sha256":hex::encode(Sha256::digest(&data)),"url":format!("https://github.com/Endermost/Morrow/releases/download/v{version}/Morrow-windows-x64.exe")}})).unwrap();
    let sig=k.sign(&bytes);
    let record=serde_json::to_vec(&serde_json::json!({"manifest":bytes,"signature":sig.as_ref()})).unwrap();
    for (file,bytes) in [(".morrow-update-request.json",record),(".morrow-update-payload",data)]{
        let mut f=fs::OpenOptions::new().create_new(true).write(true).open(root.join(file)).unwrap();f.write_all(&bytes).unwrap();f.sync_all().unwrap();
    }
    println!("fixture signed successfully: {version} / {sequence}");
}