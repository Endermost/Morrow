use crate::{Channel, VerifyPolicy, VerifiedUpdate, MAX_MANIFEST, valid_repo};
use std::io::Read;
use std::time::Duration;
use ureq::http::Uri;

#[derive(Clone)]
pub struct ReleaseConfig {
    repo: String,
    key: [u8; 32],
    pub channel: Channel,
}
impl ReleaseConfig {
    /// These are compile-time public trust inputs, never process environment or user settings.
    /// Missing, malformed or upstream configuration disables the updater.
    pub fn parse(repo: &str, hex_key: &str, channel: &str) -> Option<Self> {
        if !valid_repo(repo) || repo != "Endermost/Morrow" || hex_key.len()!=64 {
            return None;
        }
        let key: [u8;32] = hex::decode(hex_key).ok()?.try_into().ok()?;
        if key == [0;32] || hex::encode(key)=="d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a" { return None; }
        let channel = match channel { "alpha" => Channel::Alpha, "stable" => Channel::Stable, _ => return None };
        Some(Self { repo: repo.into(), key, channel })
    }
    /// Public RFC8032 test-vector identity, compiled ONLY into disposable fixture builds.
    #[cfg(feature="qa-fixture")]
    pub fn fixture()->Self{
        Self{repo:"Endermost/Morrow".into(),key:hex::decode("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a").unwrap().try_into().unwrap(),channel:Channel::Alpha}
    }
    pub fn manifest_url(&self) -> String {
        let c = match self.channel { Channel::Alpha => "alpha", Channel::Stable => "stable" };
        format!("https://github.com/{}/releases/download/update-{c}/manifest.json", self.repo)
    }
    pub fn policy<'a>(&'a self, current: &'a semver::Version, highest: u64, now: u64) -> VerifyPolicy<'a> {
        VerifyPolicy { key: &self.key, expected_repo: &self.repo, current, highest_successful_sequence: highest, channel: self.channel, now_unix: now }
    }
    pub fn signed_feed(&self) -> Result<(Vec<u8>,Vec<u8>),String> {
        let manifest_url=self.manifest_url();
        let sig_url=manifest_url.replace("/manifest.json","/manifest.ed25519");
        let bytes=read_bounded(response(&manifest_url, Duration::from_secs(30))?,MAX_MANIFEST)?;
        let sig=read_bounded(response(&sig_url,Duration::from_secs(30))?,64)?;
        Ok((bytes,sig))
    }
}
fn read_bounded(mut response: impl Read, limit: usize) -> Result<Vec<u8>,String> {
    let mut data=Vec::new();
    response.by_ref().take(limit as u64+1).read_to_end(&mut data).map_err(|e|e.to_string())?;
    if data.len()>limit { return Err("response exceeds limit".into()); }
    Ok(data)
}

fn permitted_uri(uri: &str, initial: bool) -> bool {
    let Ok(u)=uri.parse::<Uri>() else { return false; };
    if u.scheme_str()!=Some("https") || u.authority().is_none_or(|a| a.as_str().contains('@') || a.port().is_some()) {
        return false;
    }
    match u.host() {
        Some("github.com") if initial => u.path().starts_with("/Endermost/Morrow/releases/download/"),
        Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com") if !initial => true,
        _ => false,
    }
}
fn response(initial: &str, timeout: Duration) -> Result<impl Read,String> {
    if !permitted_uri(initial,true) { return Err("update origin rejected".into()); }
    let agent: ureq::Agent=ureq::Agent::config_builder()
        .max_redirects(0).https_only(true).proxy(None).timeout_global(Some(timeout)).build().into();
    let mut next=initial.to_owned();
    for _ in 0..4 {
        let result=agent.get(&next).header("Accept-Encoding","identity").call().map_err(|_|"GitHub release request failed".to_owned())?;
        if result.status().is_redirection() {
            next=result.headers().get("Location").and_then(|v|v.to_str().ok()).ok_or("missing redirect")?.to_owned();
            if !permitted_uri(&next,false) {return Err("unapproved release redirect".into());}
        } else if result.status()==200 {
            return Ok(result.into_body().into_reader());
        } else {return Err("unexpected release status".into());}
    }
    Err("too many release redirects".into())
}
pub fn download_verified(info: &VerifiedUpdate, dir: &std::path::Path) -> Result<tempfile::NamedTempFile,String> {
    crate::stage_verified(response(info.asset_url(),Duration::from_secs(15*60))?,dir,info)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn configuration_rejects_upstream_and_partial() {
        assert!(ReleaseConfig::parse("brksfrb/arctic-launcher",&"a".repeat(64),"alpha").is_none());
        assert!(ReleaseConfig::parse("Endermost/Morrow","dead","alpha").is_none());
        assert!(ReleaseConfig::parse("Endermost/Morrow",&"0".repeat(64),"alpha").is_none());
        assert!(ReleaseConfig::parse("Endermost/Morrow",&"a".repeat(64),"internal").is_none());
        assert_eq!(ReleaseConfig::parse("Endermost/Morrow",&"a".repeat(64),"alpha").unwrap().manifest_url(),"https://github.com/Endermost/Morrow/releases/download/update-alpha/manifest.json");
    }
    #[test] fn redirect_allowlist_is_exact() {
        assert!(permitted_uri("https://github.com/Endermost/Morrow/releases/download/update-alpha/manifest.json",true));
        assert!(permitted_uri("https://release-assets.githubusercontent.com/test?x=1",false));
        for bad in ["http://release-assets.githubusercontent.com/test","https://release-assets.githubusercontent.com.evil.example/test","https://evil@release-assets.githubusercontent.com/test","https://github.com/Endermost/Dusk/releases/download/update-alpha/manifest.json","https://release-assets.githubusercontent.com:443/x","https://evil.example/x"] {
            assert!(!permitted_uri(bad,false));
        }
    }
}