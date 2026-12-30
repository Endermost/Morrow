//! Explicitly selected local owned game files. No game downloads, no account data.
use std::{fs,path::{Path,PathBuf}};
use crate::{Error,Progress,ProgressInfo,Result,net::DownloadJob,storage::{DataDirs,load_json,save_json},versions::{VersionEntry,VersionJson,RuleEnv}};
use super::files;
fn choice(d:&DataDirs)->PathBuf{d.root().join("owned-game-installation.json")}
fn layout(p:&Path)->bool{["versions","libraries","assets"].iter().all(|n|p.join(n).is_dir())}
pub fn discover()->Option<PathBuf>{
    let p=if cfg!(windows){dirs::config_dir()?.join(".minecraft")}else if cfg!(target_os="macos"){dirs::data_dir()?.join("minecraft")}else{dirs::home_dir()?.join(".minecraft")};
    layout(&p).then_some(p)
}
pub fn selected(d:&DataDirs)->Option<PathBuf>{load_json(&choice(d)).ok().flatten()}
pub fn clear(d:&DataDirs)->Result<()>{match fs::remove_file(choice(d)){Ok(())=>Ok(()),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(()),Err(e)=>Err(Error::io(choice(d),e))}}
pub fn select(d:&DataDirs,p:&Path)->Result<PathBuf>{
    let root=if layout(p){p.to_path_buf()}else if layout(&p.join("meta")){p.join("meta")}else{return Err(Error::Other("Choose your owned Minecraft installation folder containing versions, libraries and assets.".into()));};
    let root=fs::canonicalize(&root).map_err(|e|Error::io(&root,e))?;
    let own=fs::canonicalize(d.root()).map_err(|e|Error::io(d.root(),e))?;
    if root.starts_with(&own)||own.starts_with(&root){return Err(Error::Other("Choose an existing installation outside Morrow.".into()));}
    save_json(&choice(d),&root)?;Ok(root)
}
fn safe_rel(p:&Path)->bool{!p.as_os_str().is_empty()&&p.components().all(|c|matches!(c,std::path::Component::Normal(_)))}
fn plain(p:&Path)->bool{fs::symlink_metadata(p).is_ok_and(|m|{
    #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if m.file_attributes()&0x400!=0{return false;}}
    !m.file_type().is_symlink()
})}
fn safe_source(root:&Path,p:&Path)->bool{
    let Ok(rel)=p.strip_prefix(root)else{return false;};if !safe_rel(rel){return false;}
    let mut cur=root.to_path_buf();if !plain(&cur){return false;}
    for part in rel.components(){cur.push(part);if !plain(&cur){return false;}}p.is_file()
}
fn matches(job:&DownloadJob,p:&Path)->bool{
    let Some(sha)=job.sha1.as_ref().filter(|h|h.len()==40&&h.bytes().all(|b|b.is_ascii_hexdigit()))else{return false;};
    fs::metadata(p).is_ok_and(|m|m.is_file()&&job.size.is_none_or(|n|m.len()==n))&&crate::net::sha1_file(p).is_ok_and(|h|h.eq_ignore_ascii_case(sha))
}
fn safe_dest(d:&DataDirs,p:&Path)->bool{
    let shared=d.shared();let Ok(rel)=p.strip_prefix(&shared)else{return false;};if !safe_rel(rel){return false;}
    let mut cur=shared;
    if fs::symlink_metadata(&cur).is_ok()&&!plain(&cur){return false;}
    for part in rel.components(){
        cur.push(part);if fs::symlink_metadata(&cur).is_ok()&&!plain(&cur){return false;}
    }
    true
}
fn transfer(root:&Path,d:&DataDirs,job:&DownloadJob,candidates:impl IntoIterator<Item=PathBuf>)->Result<bool>{
    if !safe_dest(d,&job.dest){return Err(Error::Other("Unsafe Morrow cache destination. Check your storage settings.".into()));}
    if matches(job,&job.dest){return Ok(true);}
    if fs::symlink_metadata(&job.dest).is_ok(){return Ok(false);}
    for source in candidates{
        if !safe_source(root,&source)||!matches(job,&source){continue;}
        let parent=job.dest.parent().ok_or(Error::LocalGameRequired)?;
        fs::create_dir_all(parent).map_err(|e|Error::io(parent,e))?;
        let mut temp=tempfile::NamedTempFile::new_in(parent).map_err(|e|Error::io(parent,e))?;
        let mut input=fs::File::open(&source).map_err(|e|Error::io(&source,e))?;
        std::io::copy(&mut input,temp.as_file_mut()).map_err(|e|Error::io(temp.path(),e))?;
        if !matches(job,temp.path()){continue;}
        match temp.persist_noclobber(&job.dest){Ok(_)=>return Ok(true),Err(e)if e.error.kind()==std::io::ErrorKind::AlreadyExists=>return Ok(matches(job,&job.dest)),Err(e)=>return Err(Error::io(&job.dest,e.error))}
    }Ok(false)
}
fn versions(root:&Path,id:&str,ext:&str)->Vec<PathBuf>{
    if !safe_rel(Path::new(id))||Path::new(id).components().count()!=1{return Vec::new();}
    let dir=root.join("versions");let mut names=vec![id.to_owned()];
    if plain(&dir){if let Ok(children)=fs::read_dir(&dir){names.extend(children.flatten().filter_map(|d|d.file_name().into_string().ok()).filter(|n|n.starts_with(&format!("{id}-"))&&safe_rel(Path::new(n))));}}
    names.into_iter().map(|n|dir.join(&n).join(format!("{n}.{ext}"))).collect()
}
/// Directory names only: discovery, not proof that all files are complete.
pub fn candidate_versions(root:&Path,manifest:&crate::versions::VersionManifest)->Vec<String>{
    let path=root.join("versions");
    if !plain(&path){return Vec::new();}
    let names:Vec<_>=fs::read_dir(path).into_iter().flatten().flatten().filter_map(|x|x.file_name().into_string().ok()).collect();
    manifest.versions.iter().filter(|e|names.iter().any(|n| n==&e.id||n.starts_with(&format!("{}-",e.id)))).map(|e|e.id.clone()).collect()
}
fn import_job(root:&Path,d:&DataDirs,j:&DownloadJob)->Result<bool>{
    let Ok(rel)=j.dest.strip_prefix(d.shared())else{return Ok(false);};if !safe_rel(rel){return Ok(false);}
    let mut paths=vec![root.join(rel)];if let Ok(rest)=rel.strip_prefix("assets/log_configs"){paths.push(root.join("log_configs").join(rest));}
    transfer(root,d,j,paths)
}
pub(super) fn import(d:&DataDirs,e:&VersionEntry,game:&Path,root:&Path,progress:Progress)->Result<Option<PathBuf>>{

    if !layout(root)||!plain(root)||!safe_rel(Path::new(&e.id))||Path::new(&e.id).components().count()!=1||e.sha1.len()!=40||!e.sha1.bytes().all(|b|b.is_ascii_hexdigit()){return Err(Error::LocalGameRequired);}
    let own=fs::canonicalize(d.root()).map_err(|err|Error::io(d.root(),err))?;
    let source=fs::canonicalize(root).map_err(|err|Error::io(root,err))?;
    if source.starts_with(&own)||own.starts_with(&source){return Err(Error::LocalGameRequired);}
    progress(ProgressInfo::stage("Checking existing Minecraft installation"));
    let meta=DownloadJob{url:e.url.clone(),dest:d.version_dir(&e.id).join(format!("{}.json",e.id)),sha1:Some(e.sha1.clone()),size:None,lzma:None,md5:None};
    if !transfer(root,d,&meta,versions(root,&e.id,"json"))?{
        // Some authorized launchers store merged metadata. Only obtain the freely
        // public vanilla JSON metadata, never a game client or asset.
        let local_candidate=versions(root,&e.id,"jar").into_iter().any(|p|safe_source(root,&p));
        let public_metadata=e.url.starts_with("https://piston-meta.mojang.com/v1/packages/")||e.url.starts_with("https://launchermeta.mojang.com/v1/packages/");
        if !local_candidate||!public_metadata||fs::symlink_metadata(&meta.dest).is_ok(){return Err(Error::Other("Original version metadata is missing. Launch this owned vanilla version once in your authorized Minecraft launcher, then retry.".into()));}
        crate::net::download_all("Fetching public version metadata",vec![meta.clone()],progress)?;
        if !matches(&meta,&meta.dest){return Err(Error::LocalGameRequired);}
    }
    let _offline=crate::net::offline::OfflineLaunch::cached_only();
    let v=crate::versions::load_version(d,e,&|_|{})?;
    if !transfer(root,d,&files::client_job(d,&v)?,versions(root,&e.id,"jar"))?{return Err(Error::Other("The existing client is missing or does not match the published checksum. Launch that owned version once in your authorized launcher, then retry.".into()));}
    let i=v.asset_index.as_ref().ok_or(Error::LocalGameRequired)?;
    let index=DownloadJob{url:i.url.clone(),dest:d.assets().join("indexes").join(format!("{}.json",i.id)),sha1:Some(i.sha1.clone()),size:Some(i.size),lzma:None,md5:None};
    if !import_job(root,d,&index)?{return Err(Error::LocalGameRequired);}
    let assets=files::plan_assets(d,&v,game)?;
    let libs=files::resolve_libraries(d,&v,&RuleEnv::for_version(&v));
    let logging=files::logging_job(d,&v);
    let jobs=libs.jobs.iter().chain(assets.jobs.iter()).chain(assets.later.iter()).chain(logging.iter().map(|(j,_)|j));
    let total=libs.jobs.len()+assets.jobs.len()+assets.later.len()+logging.iter().count();
    for (n,j) in jobs.enumerate(){if !import_job(root,d,j)?&&!(j.sha1.is_none()&&j.is_satisfied()){return Err(Error::LocalGameRequired);}
        if n%32==0||n+1==total{progress(ProgressInfo{stage:"Importing verified local game files",done:(n+1)as u64,total:total as u64,..Default::default()});}}
    Ok(find_java(root,&v))
}
fn find_java(root:&Path,v:&VersionJson)->Option<PathBuf>{
    let major=v.java_version.as_ref().map_or(8,|j|j.major_version);
    fn walk(root:&Path,dir:&Path,depth:u8,major:u32)->Option<PathBuf>{
        if depth==0||!plain(dir)||!dir.is_dir(){return None;}
        let release=dir.join("release");let exe=crate::java::java_executable(dir);
        if safe_source(root,&release)&&safe_source(root,&exe){
            let text=fs::read_to_string(&release).ok()?;
            let found=text.lines().find_map(|l|l.strip_prefix("JAVA_VERSION=")).map(|v|v.trim_matches('"')).and_then(|v|v.strip_prefix("1.").unwrap_or(v).split('.').next()?.parse::<u32>().ok());
            if found==Some(major){return Some(exe);}
        }
        for entry in fs::read_dir(dir).ok()?.flatten().take(100){if let Some(java)=walk(root,&entry.path(),depth-1,major){return Some(java);}}None
    }
    for n in ["runtime","java_versions","runtimes"]{if let Some(j)=walk(root,&root.join(n),6,major){return Some(j);}}None
}
