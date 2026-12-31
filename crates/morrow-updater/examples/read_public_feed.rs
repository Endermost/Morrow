use morrow_updater::{transport::ReleaseConfig,verify_manifest};
fn main(){
let c=ReleaseConfig::parse("Endermost/Morrow","9640c91df0713abd46ec573d45f6414f5cb1a63dbbaeba7069490369b8a927bb","alpha").unwrap();
let (b,s)=c.signed_feed().expect("public Morrow feed");
let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
let a=verify_manifest(&b,&s,&c.policy(&"0.1.0-alpha.1".parse().unwrap(),1,now)).unwrap();
assert_eq!(a.version().to_string(),"0.1.0-alpha.2");
assert_eq!(a.asset_size(),57149440);
assert_eq!(a.asset_sha256(),"897bb0f6adb0d1ba472a8e80b5dd2cf77fa629e9dbd51dd1a40a06ef225bc2b9");
println!("{} {} {} {}",a.version(),a.sequence(),a.asset_size(),a.asset_sha256());
assert!(verify_manifest(&b,&s,&c.policy(&"0.1.0-alpha.2".parse().unwrap(),2,now)).is_err());
println!("Replay refused");
}
