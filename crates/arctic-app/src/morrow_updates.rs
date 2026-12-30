//! Morrow-owned update entry point. Unconfigured builds never access the network or helper.
//! Native installation and interactive health qualification are mandatory before public activation.
#[cfg(all(windows,feature="morrow-signed-updates"))]
mod enabled {
    use morrow_updater::{handoff,transaction,transport::ReleaseConfig};
    use std::{path::{Path,PathBuf},process::{Command,Stdio},io::{BufRead,BufReader,Write},sync::{Mutex,OnceLock,atomic::{AtomicBool,Ordering}},time::{Duration,Instant}};
    const HELPER:&str="--morrow-update-helper";
    const HEALTH:&str="--morrow-update-health";
    static HEALTH_ACK:OnceLock<Mutex<Option<String>>>=OnceLock::new();
    static CHECKING:AtomicBool=AtomicBool::new(false);
    static LAST_CHECK:Mutex<Option<Instant>>=Mutex::new(None);
    // Separate compile-time values are intentional. A debug build is never network-enabled.
    pub fn config()->Option<ReleaseConfig>{
        #[cfg(feature="morrow-update-fixture")]
        { return fixture_root().then(ReleaseConfig::fixture); }
        if cfg!(debug_assertions) {return None;}
        ReleaseConfig::parse(option_env!("MORROW_UPDATE_REPO")?,option_env!("MORROW_UPDATE_PUBLIC_KEY_HEX")?,option_env!("MORROW_UPDATE_CHANNEL")?)
    }
    #[cfg(feature="morrow-update-fixture")]
    fn fixture_root()->bool{
        let Ok(base)=PathBuf::from(r"D:\Morrow\ReleaseInstaller\QA").canonicalize() else{return false;};
        let Some(root)=installed_root() else{return false;};
        let Some(data)=std::env::var_os("MORROW_DATA_DIR").map(PathBuf::from) else{return false;};
        root.canonicalize().ok().is_some_and(|r|r.starts_with(&base))&&data.canonicalize().ok().is_some_and(|d|d.starts_with(&base))
    }
    fn version()->Option<semver::Version>{semver::Version::parse(arctic_core::APP_VERSION).ok()}
    fn installed_root()->Option<PathBuf>{
        #[cfg(feature="morrow-update-fixture")]
        let base=PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs").join("Morrow");
        #[cfg(not(feature="morrow-update-fixture"))]
        let base=dirs::data_local_dir()?.join("Programs").join("Morrow");
        let current=std::env::current_exe().ok()?;
        if !current.parent()?.canonicalize().ok()?.eq(&base.canonicalize().ok()?) {return None;}
        if morrow_updater::install_acl::validate(&base).is_err(){return None;}
        Some(base)
    }
    fn installed_target(root:&Path)->bool{
        std::env::current_exe().ok().and_then(|p|p.canonicalize().ok()).zip(root.join("Morrow.exe").canonicalize().ok()).is_some_and(|(a,b)|a==b)
    }
    fn nonce(s:&str)->bool{s.len()==64 && s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))}
    pub fn configured()->bool{static READY:OnceLock<bool>=OnceLock::new();*READY.get_or_init(||config().is_some()&&installed_root().is_some_and(|r|installed_target(&r)))}
    /// Early route for managed helper and post-update health child; ordinary launch stays unchanged.
    pub fn early(args:&mut Vec<String>)->Option<i32>{
        #[cfg(feature="morrow-update-fixture")]
        if !fixture_root(){return Some(2);}
        if args.first().is_some_and(|s|s==HELPER){
            let (Some(cfg),Some(v),Some(root))=(config(),version(),installed_root()) else{return Some(2);};
            if installed_target(&root) || args.len()!=2 {return Some(2);}
            let Ok(pid)=args[1].parse::<u32>() else{return Some(2);};
            return Some(match helper(&root,&cfg,&v,pid){Ok(())=>0,Err(_)=>3});
        }
        if args.first().is_some_and(|s|s==HEALTH){
            if config().is_none() || args.len()!=4 || !nonce(&args[1]) || args[2].parse::<u64>().ok().is_none_or(|n|n==0) || args[3]!=arctic_core::APP_VERSION || !installed_root().is_some_and(|p|installed_target(&p)) {return Some(2);}
            let _=HEALTH_ACK.set(Mutex::new(Some(format!("{}:{}:{}",args[1],args[2],args[3]))));
            args.clear();
            return None;
        }
        if config().is_some(){
            if let Some(root)=installed_root(){
                if installed_target(&root)&&(handoff::pending(&root)||handoff::needs_recovery(&root))&&handoff::UpdateLock::acquire(&root).is_err(){
                    // The authenticated helper owns the installation and will launch the new/old app.
                    return Some(0);
                }
            }
        }
        None
    }
    pub fn startup(args:&[String],auto_install:bool)->Option<i32>{
        if HEALTH_ACK.get().is_some(){return None;}
        // A staged update takes effect next normal startup, never killing a running game or
        // interrupting the user's active window. No update on CLI/hidden/special launches.
        if !args.is_empty() {return None;}
        let (Some(cfg),Some(v),Some(root))=(config(),version(),installed_root()) else{return None;};
        if !installed_target(&root){return None;}
        let _=handoff::cleanup_helpers(&root);
        let _=handoff::cleanup_stale_handoff(&root,&cfg,&v);
        if !handoff::needs_recovery(&root)&&(!auto_install||!handoff::pending(&root)){return None;}
        match start_helper(&root) {Ok(())=>Some(0),Err(_)=>None}
    }
    pub fn tick(auto_install:bool,busy:bool){
        if cfg!(feature="morrow-update-fixture")||!auto_install||busy||HEALTH_ACK.get().is_some() {return;}
        let (Some(cfg),Some(v),Some(root))=(config(),version(),installed_root()) else{return;};
        if !installed_target(&root)||handoff::pending(&root)||handoff::needs_recovery(&root){return;}
        let Ok(mut last)=LAST_CHECK.lock() else{return;};
        if last.is_some_and(|t|t.elapsed()<Duration::from_secs(6*60*60)) {return;}
        if CHECKING.swap(true,Ordering::AcqRel){return;}
        *last=Some(Instant::now());
        let _=std::thread::spawn(move||{
            if let Err(e)=handoff::prepare(&root,&cfg,&v){log::info!("Morrow update not staged: {e}");}
            CHECKING.store(false,Ordering::Release);
        });
    }
    /// The child reports only after its real desktop UI completes a pass.
    /// The helper reads only the anonymous pipe it created for this specific child process.
    pub fn first_frame(){
        let Some(entry)=HEALTH_ACK.get()else{return;};
        if let Ok(mut lock)=entry.lock(){if let Some(value)=lock.take(){
            let mut out=std::io::stdout().lock();
            let _=writeln!(out,"MORROW_HEALTH:{value}");
            let _=out.flush();
        }}
    }
    fn read_line_deadline(stdout:impl std::io::Read+Send+'static,d:Duration)->Option<String>{
        let (tx,rx)=std::sync::mpsc::channel();
        std::thread::spawn(move||{
            let mut buf=String::new();
            // Bound the reply; a malicious or faulty child can't allocate indefinitely.
            use std::io::Read;
            let _=BufReader::new(stdout).take(256).read_line(&mut buf);
            let _=tx.send(buf.trim_end().to_owned());
        });
        rx.recv_timeout(d).ok()
    }
    fn start_helper(root:&Path)->Result<(),String>{
        use std::io::{Read,Write};
        // No arbitrary helper path or command line can be supplied by a manifest.
        let name=format!("MorrowUpdateHelper-{}-{}.exe",std::process::id(),uuid::Uuid::new_v4().simple());
        let path=root.join(&name);
        // create_new prevents clobbering any existing file.
        let src=root.join("Morrow.exe");
        let mut input=std::fs::File::open(&src).map_err(|e|e.to_string())?;
        let mut output=std::fs::OpenOptions::new().create_new(true).write(true).open(&path).map_err(|e|e.to_string())?;
        std::io::copy(&mut (&mut input).take(256*1024*1024+1),&mut output).map_err(|e|e.to_string())?;
        output.flush().map_err(|e|e.to_string())?;
        output.sync_all().map_err(|e|e.to_string())?;
        drop(output);
        let hash=transaction::hash(&src)?;
        if hash!=transaction::hash(&path)?{return Err("helper image mismatch".into());}
        handoff::record_helper(root,&name,&hash)?;
        let mut child=Command::new(&path).arg(HELPER).arg(std::process::id().to_string()).stdout(Stdio::piped()).stdin(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e|e.to_string())?;
        let ready=child.stdout.take().and_then(|o|read_line_deadline(o,Duration::from_secs(10)));
        if ready.as_deref()!=Some("MORROW_HELPER_READY"){
            let _=child.kill();let _=child.wait();return Err("helper handshake failed".into());
        }
        Ok(())
    }
    fn helper(root:&Path,cfg:&ReleaseConfig,v:&semver::Version,pid:u32)->Result<(),String>{
        use windows_sys::Win32::{Foundation::{CloseHandle,WAIT_OBJECT_0},System::Threading::{OpenProcess,QueryFullProcessImageNameW,WaitForSingleObject,PROCESS_QUERY_LIMITED_INFORMATION,PROCESS_SYNCHRONIZE}};
        let image=std::env::current_exe().map_err(|e|e.to_string())?;
        if !image.file_name().and_then(|s|s.to_str()).is_some_and(|s|handoff::helper_name(s,Some(pid))){return Err("unexpected helper path".into());}
        let lock=handoff::UpdateLock::acquire(root)?;
        let h=unsafe{OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION|PROCESS_SYNCHRONIZE,0,pid)};
        if h.is_null(){return Err("cannot authenticate original process".into());}
        struct Handle(windows_sys::Win32::Foundation::HANDLE);
        impl Drop for Handle{fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
        let parent=Handle(h);
        let mut name=vec![0u16;32768];let mut n=name.len() as u32;
        if unsafe{QueryFullProcessImageNameW(parent.0,0,name.as_mut_ptr(),&mut n)}==0{return Err("cannot verify original process image".into());}
        let image=PathBuf::from(String::from_utf16_lossy(&name[..n as usize]));
        if image.canonicalize().ok()!=root.join("Morrow.exe").canonicalize().ok(){return Err("wrong original process".into());}
        handoff::preflight(root,cfg,v,&lock)?;
        // Authenticated a real running target and hold its native HANDLE against PID reuse.
        println!("MORROW_HELPER_READY");let _=std::io::stdout().flush();
        if unsafe{WaitForSingleObject(parent.0,30_000)}!=WAIT_OBJECT_0{return Err("original process did not stop".into());}
        drop(parent);
        if handoff::needs_recovery(root) {
            handoff::recover_signed(root,cfg,&lock)?;
            let _=Command::new(root.join("Morrow.exe")).spawn(); return Ok(());
        }
        let challenge=match handoff::begin_pending(root,cfg,v,&lock){Ok(c)=>c,Err(e)=>{
            if handoff::needs_recovery(root){handoff::recover_signed(root,cfg,&lock)?;}
            let _=Command::new(root.join("Morrow.exe")).arg("--no-intro").spawn(); return Err(e);
        }};
        let mut child=match Command::new(root.join("Morrow.exe")).arg(HEALTH).arg(&challenge.nonce).arg(challenge.sequence.to_string()).arg(&challenge.version).stdout(Stdio::piped()).stderr(Stdio::null()).stdin(Stdio::null()).spawn(){
            Ok(c)=>c,Err(e)=>{transaction::recover(root)?;handoff::record_failed(root,challenge.sequence,&lock)?;handoff::consume_pending(root,&lock)?;let _=Command::new(root.join("Morrow.exe")).spawn();return Err(e.to_string());}
        };
        let expected=format!("MORROW_HEALTH:{}:{}:{}",challenge.nonce,challenge.sequence,challenge.version);
        let reply=child.stdout.take().and_then(|r|read_line_deadline(r,Duration::from_secs(90)));
        if reply.as_deref()==Some(expected.as_str())&&child.try_wait().map_err(|e|e.to_string())?.is_none(){
            transaction::acknowledge(root,&challenge)?;
            handoff::consume_pending(root,&lock)?;
            return Ok(());
        }
        // Only this helper's own newly launched child is terminated, never another user process.
        let _=child.kill();child.wait().map_err(|e|e.to_string())?;
        transaction::recover(root)?;
        // A failed signed sequence is quarantined; only a newer sequence can be staged.
        handoff::record_failed(root,challenge.sequence,&lock)?;
        handoff::consume_pending(root,&lock)?;
        let _=Command::new(root.join("Morrow.exe")).spawn();
        Err("candidate health failed; previous launcher restored".into())
    }
}
#[cfg(all(windows,feature="morrow-signed-updates"))]
pub use enabled::{configured,early,first_frame,startup,tick};
#[cfg(not(all(windows,feature="morrow-signed-updates")))]
pub fn early(args: &mut Vec<String>)->Option<i32>{args.first().filter(|s|s.as_str()=="--morrow-update-helper"||s.as_str()=="--morrow-update-health").map(|_|2)}
#[cfg(not(all(windows,feature="morrow-signed-updates")))]
pub fn first_frame(){}
#[cfg(not(all(windows,feature="morrow-signed-updates")))]
pub fn tick(_:bool,_:bool){}
#[cfg(not(all(windows,feature="morrow-signed-updates")))]
pub fn startup(_: &[String],_:bool)->Option<i32>{None}

#[cfg(not(all(windows,feature="morrow-signed-updates")))]
pub fn configured()->bool{false}
