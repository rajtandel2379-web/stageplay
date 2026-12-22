use crate::vlc::{self, Vlc};
use std::{
    ffi::c_void,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

fn u16le(b: &mut Vec<u8>, v: u16) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn u32le(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(tag);
    u32le(&mut b, data.len() as u32);
    b.extend_from_slice(data);
    if data.len() % 2 != 0 {
        b.push(0);
    }
    b
}
fn list(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(tag);
    b.extend_from_slice(data);
    chunk(b"LIST", &b)
}
fn avi() -> Vec<u8> {
    let mut avih = Vec::new();
    for v in [100000, 92160, 0, 0, 20, 0, 1, 9216, 64, 48, 0, 0, 0, 0] {
        u32le(&mut avih, v);
    }
    let mut strh = Vec::new();
    strh.extend_from_slice(b"vidsDIB ");
    for v in [0, 0, 0, 1, 10, 0, 20, 9216, u32::MAX, 0] {
        u32le(&mut strh, v);
    }
    for v in [0, 0, 64, 48] {
        u16le(&mut strh, v);
    }
    let mut strf = Vec::new();
    for v in [40, 64, 48] {
        u32le(&mut strf, v);
    }
    u16le(&mut strf, 1);
    u16le(&mut strf, 24);
    for v in [0, 9216, 0, 0, 0, 0] {
        u32le(&mut strf, v);
    }
    let mut strl = chunk(b"strh", &strh);
    strl.extend(chunk(b"strf", &strf));
    let mut hdrl = chunk(b"avih", &avih);
    hdrl.extend(list(b"strl", &strl));
    let mut movi = Vec::new();
    for frame in 0..20u8 {
        let mut pixels = Vec::with_capacity(9216);
        for y in 0..48u8 {
            for x in 0..64u8 {
                pixels.extend_from_slice(&[x * 3, y * 4, frame * 10]);
            }
        }
        movi.extend(chunk(b"00db", &pixels));
    }
    let mut content = Vec::new();
    content.extend_from_slice(b"AVI ");
    content.extend(list(b"hdrl", &hdrl));
    content.extend(list(b"movi", &movi));
    chunk(b"RIFF", &content)
}
#[repr(align(32))]
struct Frame {
    _pixels: [u8; 64 * 48 * 4],
}
unsafe extern "C" fn lock(_: *mut c_void, planes: *mut *mut c_void) -> *mut c_void {
    let p = Box::into_raw(Box::new(Frame {
        _pixels: [0; 64 * 48 * 4],
    }));
    *planes = p as *mut c_void;
    p as *mut c_void
}
unsafe extern "C" fn display(data: *mut c_void, p: *mut c_void) {
    if !p.is_null() {
        drop(Box::from_raw(p as *mut Frame));
    }
    if !data.is_null() {
        (*(data as *const AtomicU64)).fetch_add(1, Ordering::Relaxed);
    }
}
pub unsafe fn video_test(v: &Vlc, inst: *mut c_void) -> String {
    let path =
        std::env::temp_dir().join(format!("stageplay-video-test-{}.avi", std::process::id()));
    if std::fs::write(&path, avi()).is_err() {
        return "FAIL: could not create test AVI".into();
    }
    let result = match vlc::make_player(v, inst, &path, None, true) {
        Err(e) => format!("FAIL: {e}"),
        Ok(p) => {
            let frames = AtomicU64::new(0);
            (v.libvlc_video_set_callbacks)(
                p,
                Some(lock),
                None,
                Some(display),
                &frames as *const _ as *mut c_void,
            );
            (v.libvlc_video_set_format)(p, b"RV32\0".as_ptr() as _, 64, 48, 256);
            let started = (v.libvlc_media_player_play)(p);
            let now = Instant::now();
            while frames.load(Ordering::Relaxed) < 2 && now.elapsed() < Duration::from_secs(6) {
                if (v.libvlc_media_player_get_state)(p) == 7 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            (v.libvlc_media_player_stop)(p);
            (v.libvlc_media_player_release)(p);
            let n = frames.load(Ordering::Relaxed);
            format!(
                "{}: video decoding ({} frames)",
                if started == 0 && n >= 2 {
                    "PASS"
                } else {
                    "FAIL"
                },
                n
            )
        }
    };
    let _ = std::fs::remove_file(path);
    result
}
