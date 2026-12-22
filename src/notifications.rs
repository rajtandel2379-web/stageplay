use std::{
    mem::size_of,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::{
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};

fn copy_wide<const N: usize>(dst: &mut [u16; N], value: &str) {
    for (slot, ch) in dst
        .iter_mut()
        .take(N.saturating_sub(1))
        .zip(value.encode_utf16())
    {
        *slot = ch;
    }
}
fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = 1;
    d
}
pub fn register(hwnd: HWND) -> bool {
    unsafe {
        let mut d = data(hwnd);
        d.uFlags = NIF_ICON | NIF_TIP;
        d.hIcon = LoadIconW(GetModuleHandleW(null()), 1usize as *const u16);
        copy_wide(&mut d.szTip, "StagePlay by Raj Tandel");
        Shell_NotifyIconW(NIM_ADD, &d) != 0
    }
}
pub fn show(hwnd: HWND, title: &str, message: &str) {
    unsafe {
        let mut d = data(hwnd);
        d.uFlags = NIF_INFO;
        d.dwInfoFlags = NIIF_INFO;
        copy_wide(&mut d.szInfoTitle, title);
        copy_wide(&mut d.szInfo, message);
        Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}
pub fn remove(hwnd: HWND) {
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
    }
}
pub fn standalone(title: &str, message: &str) {
    unsafe {
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        let hwnd = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("StagePlay by Raj Tandel").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        if register(hwnd) {
            show(hwnd, title, message);
            let end = Instant::now() + Duration::from_secs(6);
            let mut msg = std::mem::zeroed();
            while Instant::now() < end {
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            remove(hwnd);
        }
        DestroyWindow(hwnd);
    }
}
pub fn background(title: &str, message: &str) {
    if let Ok(exe) = std::env::current_exe() {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new(exe)
            .args(["--notify", title, message])
            .creation_flags(0x08000000)
            .spawn();
    }
}
