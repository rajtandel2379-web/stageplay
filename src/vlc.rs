use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    path::Path,
};
use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW, SetDllDirectoryW};

#[repr(C)]
pub struct Device {
    pub next: *mut Device,
    pub id: *mut c_char,
    pub description: *mut c_char,
}
macro_rules! api {
    ($($name:ident ($($arg:ty),*) -> $ret:ty;)*) => {
        pub struct Vlc { pub module: isize, $(pub $name: unsafe extern "C" fn($($arg),*) -> $ret,)* }
        impl Vlc {
            pub unsafe fn load(dir: &Path) -> Result<Self,String> {
                let wide = |p: &Path| { use std::os::windows::ffi::OsStrExt; p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>() };
                std::env::set_var("VLC_PLUGIN_PATH", dir.join("plugins"));
                SetDllDirectoryW(wide(dir).as_ptr());
                let module = LoadLibraryW(wide(&dir.join("libvlc.dll")).as_ptr());
                if module.is_null() { return Err(format!("Cannot load VLC from {}. Run build.ps1 or restore vendor/vlc.",dir.display())); }
                $(let $name = {
                    let address = GetProcAddress(module, concat!(stringify!($name),"\0").as_ptr());
                    match address { Some(p) => std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "C" fn($($arg),*) -> $ret>(p),
                        None => { FreeLibrary(module); return Err(concat!("Missing VLC function: ", stringify!($name)).into()); } }
                };)*
                Ok(Self { module: module as isize, $($name,)* })
            }
        }
    }
}
#[allow(non_snake_case)]
mod api_names {}
api! {
libvlc_new(c_int,*const *const c_char) -> *mut c_void;
libvlc_release(*mut c_void) -> ();
libvlc_media_new_path(*mut c_void,*const c_char) -> *mut c_void;
libvlc_media_new_location(*mut c_void,*const c_char) -> *mut c_void;
libvlc_media_add_option(*mut c_void,*const c_char) -> ();
libvlc_media_release(*mut c_void) -> ();
libvlc_media_player_new(*mut c_void) -> *mut c_void;
libvlc_media_player_release(*mut c_void) -> ();
libvlc_media_player_set_media(*mut c_void,*mut c_void) -> ();
libvlc_media_player_play(*mut c_void) -> c_int;
libvlc_media_player_set_pause(*mut c_void,c_int) -> ();
libvlc_media_player_stop(*mut c_void) -> ();
libvlc_media_player_get_state(*mut c_void) -> c_int;
libvlc_media_player_get_time(*mut c_void) -> i64;
libvlc_media_player_get_length(*mut c_void) -> i64;
libvlc_media_player_set_time(*mut c_void,i64) -> ();
libvlc_media_player_set_hwnd(*mut c_void,*mut c_void) -> ();
libvlc_media_player_set_video_title_display(*mut c_void,c_int,u32) -> ();
libvlc_video_set_mouse_input(*mut c_void,u32) -> ();
libvlc_video_set_key_input(*mut c_void,u32) -> ();
libvlc_video_set_callbacks(*mut c_void,Option<unsafe extern "C" fn(*mut c_void,*mut *mut c_void)->*mut c_void>,Option<unsafe extern "C" fn(*mut c_void,*mut c_void,*const *mut c_void)>,Option<unsafe extern "C" fn(*mut c_void,*mut c_void)>,*mut c_void) -> ();
libvlc_video_set_format(*mut c_void,*const c_char,u32,u32,u32) -> ();
libvlc_audio_set_volume(*mut c_void,c_int) -> c_int;
libvlc_audio_output_device_enum(*mut c_void) -> *mut Device;
libvlc_audio_output_device_list_release(*mut Device) -> ();
libvlc_audio_output_device_set(*mut c_void,*const c_char,*const c_char) -> ();
libvlc_media_player_set_rate(*mut c_void,f32) -> c_int;
libvlc_audio_set_callbacks(*mut c_void,Option<unsafe extern "C" fn(*mut c_void,*const c_void,u32,i64)>,Option<unsafe extern "C" fn(*mut c_void,i64)>,Option<unsafe extern "C" fn(*mut c_void,i64)>,Option<unsafe extern "C" fn(*mut c_void,i64)>,Option<unsafe extern "C" fn(*mut c_void)>,*mut c_void) -> ();
libvlc_audio_set_format(*mut c_void,*const c_char,u32,u32) -> ();
}
impl Drop for Vlc {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.module as _);
        }
    }
}
pub unsafe fn path_string(p: &Path) -> Result<CString, String> {
    CString::new(p.to_string_lossy().as_bytes()).map_err(|_| "Invalid file path".into())
}
pub unsafe fn make_player(
    v: &Vlc,
    instance: *mut c_void,
    path: &Path,
    start: Option<i64>,
    video: bool,
) -> Result<*mut c_void, String> {
    let p = path_string(path)?;
    let media = (v.libvlc_media_new_path)(instance, p.as_ptr());
    if media.is_null() {
        return Err("Unable to open media".into());
    }
    if !video {
        (v.libvlc_media_add_option)(media, b":no-video\0".as_ptr() as _);
    }
    if let Some(ms) = start {
        if let Ok(option) = CString::new(format!(":start-time={:.3}", ms.max(0) as f64 / 1000.0)) {
            (v.libvlc_media_add_option)(media, option.as_ptr());
        }
    }
    let player = (v.libvlc_media_player_new)(instance);
    if player.is_null() {
        (v.libvlc_media_release)(media);
        return Err("Unable to create player".into());
    }
    (v.libvlc_media_player_set_media)(player, media);
    (v.libvlc_media_release)(media);
    Ok(player)
}
pub unsafe fn make_stream_player(
    v: &Vlc,
    instance: *mut c_void,
    url: &str,
    video: bool,
) -> Result<*mut c_void, String> {
    let url = CString::new(url).map_err(|_| "Invalid stream address")?;
    let media = (v.libvlc_media_new_location)(instance, url.as_ptr());
    if media.is_null() {
        return Err("Unable to open stream".into());
    }
    if !video {
        (v.libvlc_media_add_option)(media, b":no-video\0".as_ptr() as _);
    }
    let player = (v.libvlc_media_player_new)(instance);
    if player.is_null() {
        (v.libvlc_media_release)(media);
        return Err("Unable to create player".into());
    }
    (v.libvlc_media_player_set_media)(player, media);
    (v.libvlc_media_release)(media);
    Ok(player)
}
pub unsafe fn devices(v: &Vlc, p: *mut c_void) -> Vec<(String, String)> {
    let head = (v.libvlc_audio_output_device_enum)(p);
    let mut cur = head;
    let mut out = vec![("".into(), "System default".into())];
    while !cur.is_null() {
        let d = &*cur;
        if !d.id.is_null() && !d.description.is_null() {
            out.push((
                CStr::from_ptr(d.id).to_string_lossy().into_owned(),
                CStr::from_ptr(d.description).to_string_lossy().into_owned(),
            ));
        }
        cur = d.next;
    }
    if !head.is_null() {
        (v.libvlc_audio_output_device_list_release)(head);
    }
    out
}
