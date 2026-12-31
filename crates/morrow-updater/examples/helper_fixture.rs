#![windows_subsystem="windows"]
#[cfg(not(all(windows,feature="morrow-update-fixture")))]
fn main(){panic!("Windows QA only")}
#[cfg(all(windows,feature="morrow-update-fixture"))]
extern crate self as arctic_core;
#[cfg(all(windows,feature="morrow-update-fixture"))]
pub const APP_VERSION:&str=env!("MORROW_FIXTURE_VERSION");
#[cfg(all(windows,feature="morrow-update-fixture"))]
#[path="../../arctic-app/src/morrow_updates.rs"]
mod updater;
#[cfg(all(windows,feature="morrow-update-fixture"))]
fn main(){
    let root=std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
    if let Err(err)=morrow_updater::install_acl::validate(&root){
        std::fs::write(root.join("fixture-validation.txt"),err.to_string()).unwrap();
    }
    let mut args:Vec<_>=std::env::args().skip(1).collect();
    if let Some(code)=updater::early(&mut args){std::process::exit(code)}
    assert!(updater::configured());
    if let Some(code)=updater::startup(&args,std::env::var_os("QA_OPT_OUT").is_none()){std::process::exit(code)}
    if option_env!("QA_FAIL_HEALTH").is_some(){return;}
    updater::first_frame();
    std::thread::sleep(std::time::Duration::from_secs(2));
}
