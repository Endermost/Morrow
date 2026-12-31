use std::{ffi::c_void,os::windows::ffi::OsStrExt,path::Path,ptr};
use windows_sys::Win32::{Foundation::{CloseHandle,LocalFree,HANDLE},Security::{
    Authorization::{GetNamedSecurityInfoW,SE_FILE_OBJECT},
    ACCESS_ALLOWED_ACE,ACL,CreateWellKnownSid,DACL_SECURITY_INFORMATION,EqualSid,GetAce,
    GetSecurityDescriptorControl,GetTokenInformation,OWNER_SECURITY_INFORMATION,SE_DACL_PROTECTED,
    TOKEN_QUERY,TOKEN_USER,TokenUser,WinLocalSystemSid,WinBuiltinAdministratorsSid,PSID
},System::Threading::{GetCurrentProcess,OpenProcessToken}};
struct ObjectHandle(HANDLE);
impl Drop for ObjectHandle {fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
struct LocalDescriptor(*mut c_void);
impl Drop for LocalDescriptor{fn drop(&mut self){unsafe{LocalFree(self.0);}}}
type Result<T>=std::result::Result<T,&'static str>;

/// Per-user install root must belong to the calling account and have precisely a
/// protected DACL granting rights only to that account, SYSTEM and local administrators.
/// A missing or broad ACL disables updates rather than elevating or changing permissions.
pub fn validate(root:&Path)->Result<()>{
    use std::os::windows::fs::MetadataExt;
    for parent in root.ancestors(){
        let m=std::fs::symlink_metadata(parent).map_err(|_|"cannot inspect installed parent")?;
        if !m.is_dir()||m.file_attributes()&0x400!=0{return Err("unsafe install path");}
    }
    let mut token=ptr::null_mut();
    if unsafe{OpenProcessToken(GetCurrentProcess(),TOKEN_QUERY,&mut token)}==0{return Err("cannot query current user");}
    let token=ObjectHandle(token);
    let mut size=0u32;
    unsafe{GetTokenInformation(token.0,TokenUser,ptr::null_mut(),0,&mut size);}
    if size==0||size>4096{return Err("invalid token SID size");}
    let mut token_buf=vec![0usize;size.div_ceil(std::mem::size_of::<usize>() as u32) as usize];
    if unsafe{GetTokenInformation(token.0,TokenUser,token_buf.as_mut_ptr().cast(),size,&mut size)}==0{return Err("cannot read current user SID");}
    let user=unsafe{(*(token_buf.as_ptr().cast::<TOKEN_USER>())).User.Sid};
    let mut system=vec![0usize;16];let mut admin=vec![0usize;16];
    let mut sys_size=(system.len()*std::mem::size_of::<usize>()) as u32;
    let mut adm_size=sys_size;
    if unsafe{CreateWellKnownSid(WinLocalSystemSid,ptr::null_mut(),system.as_mut_ptr().cast(),&mut sys_size)}==0||
        unsafe{CreateWellKnownSid(WinBuiltinAdministratorsSid,ptr::null_mut(),admin.as_mut_ptr().cast(),&mut adm_size)}==0{
        return Err("cannot read system SIDs");
    }
    let path:Vec<u16>=root.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut owner:PSID=ptr::null_mut();let mut acl:*mut ACL=ptr::null_mut();let mut sd=ptr::null_mut();
    let status=unsafe{GetNamedSecurityInfoW(path.as_ptr(),SE_FILE_OBJECT,OWNER_SECURITY_INFORMATION|DACL_SECURITY_INFORMATION,&mut owner,ptr::null_mut(),&mut acl,ptr::null_mut(),&mut sd)};
    if status!=0||sd.is_null(){return Err("cannot query install folder ACL");}
    let sd=LocalDescriptor(sd);
    if acl.is_null()||owner.is_null()||unsafe{EqualSid(owner,user)}==0{return Err("install folder not owner-controlled");}
    let mut control=0u16;let mut revision=0u32;
    if unsafe{GetSecurityDescriptorControl(sd.0,&mut control,&mut revision)}==0||control&SE_DACL_PROTECTED==0{return Err("install folder DACL is not protected");}
    let count=unsafe{(*acl).AceCount};
    if count==0||count>64{return Err("invalid install ACL");}
    let mut found_user=false;
    for i in 0..count{
        let mut ace=ptr::null_mut();
        if unsafe{GetAce(acl,i as u32,&mut ace)}==0||ace.is_null(){return Err("invalid install access entry");}
        // Type 0 is ACCESS_ALLOWED_ACE_TYPE; reject unfamiliar/object/conditional entries.
        let allowed=unsafe{&*(ace.cast::<ACCESS_ALLOWED_ACE>())};
        if allowed.Header.AceType!=0 || (allowed.Header.AceSize as usize)<std::mem::size_of::<ACCESS_ALLOWED_ACE>(){return Err("unsupported install access entry");}
        let sid=std::ptr::addr_of!(allowed.SidStart).cast_mut().cast();
        if unsafe{EqualSid(sid,user)}!=0{found_user=true;}
        else if unsafe{EqualSid(sid,system.as_mut_ptr().cast())}==0&&unsafe{EqualSid(sid,admin.as_mut_ptr().cast())}==0{return Err("unexpected install access principal");}
    }
    if !found_user{return Err("install owner lacks explicit access");}
    Ok(())
}