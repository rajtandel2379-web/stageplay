use super::*;
use windows_sys::Win32::UI::Controls::EM_SETSEL;

pub(super) const MINI_SHOW: i32 = 264;
pub(super) const QUEUE_TOGGLE: i32 = 265;
pub(super) const QUEUE_DOCK: i32 = 266;
pub(super) const SPLITTER: i32 = 267;
pub(super) const QUEUE_SEARCH: i32 = 268;
pub(super) const WM_SPLIT: u32 = WM_APP + 8;
pub(super) const WM_QUEUE_SIZE: u32 = WM_APP + 9;
const LIVE_TOGGLE: i32 = 260;
const LIVE_STOP: i32 = 261;
const PREVIEW_TOGGLE: i32 = 262;
const PREVIEW_STOP: i32 = 263;
const MINI_LIVE: i32 = 270;
const MINI_PREVIEW: i32 = 271;
const MINI_VIDEO: i32 = 272;
pub(super) const QUEUE_IDS: [i32; 7] = [
    202,
    extra::PLAYLIST,
    extra::NEW_PLAYLIST,
    203,
    ID_CLEAR,
    QUEUE_DOCK,
    QUEUE_SEARCH,
];

pub(super) unsafe fn register_desktop() -> Result<(), String> {
    let bg = GetStockObject(NULL_BRUSH) as HBRUSH;
    register("StagePlayToast", Some(toast_proc), bg)?;
    register("StagePlayMini", Some(mini_proc), bg)?;
    register("StagePlayQueue", Some(queue_proc), bg)?;
    register("StagePlaySplitter", Some(split_proc), bg)?;
    Ok(())
}
unsafe fn window(
    class: &str,
    title: &str,
    owner: HWND,
    ex: u32,
    style: u32,
    w: i32,
    h: i32,
) -> HWND {
    CreateWindowExW(
        ex,
        wide(class).as_ptr(),
        wide(title).as_ptr(),
        style,
        0,
        0,
        w,
        h,
        owner,
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    )
}
unsafe fn aux_control(
    parent: HWND,
    class: &str,
    label: &str,
    id: i32,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    font: HFONT,
) -> HWND {
    let c = CreateWindowExW(
        0,
        wide(class).as_ptr(),
        wide(label).as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        x,
        y,
        w,
        h,
        parent,
        id as usize as HMENU,
        GetModuleHandleW(null()),
        null(),
    );
    SendMessageW(c, WM_SETFONT, font as usize, 1);
    c
}
impl State {
    pub(super) unsafe fn init_desktop(&mut self) {
        self.toast_window = window(
            "StagePlayToast",
            "",
            self.hwnd,
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            WS_POPUP,
            400,
            92,
        );
        SetWindowLongPtrW(self.toast_window, GWLP_USERDATA, self.font as isize);
        self.mini = window(
            "StagePlayMini",
            "StagePlay · Mini player",
            self.hwnd,
            WS_EX_TOOLWINDOW,
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            480,
            180,
        );
        for (class, label, id, style, x, y, w, h) in [
            ("STATIC", "Live · Idle", MINI_LIVE, 0x4000, 14, 12, 438, 24),
            (
                "BUTTON",
                "Play / Pause",
                LIVE_TOGGLE,
                0x000b,
                14,
                40,
                112,
                30,
            ),
            ("BUTTON", "Stop live", LIVE_STOP, 0x000b, 134, 40, 95, 30),
            (
                "STATIC",
                "Preview · Idle",
                MINI_PREVIEW,
                0x4000,
                14,
                80,
                438,
                24,
            ),
            (
                "BUTTON",
                "Play / Pause",
                PREVIEW_TOGGLE,
                0x000b,
                14,
                108,
                112,
                30,
            ),
            (
                "BUTTON",
                "Stop preview",
                PREVIEW_STOP,
                0x000b,
                134,
                108,
                110,
                30,
            ),
            ("STATIC", "", MINI_VIDEO, SS_BLACKRECT, 14, 148, 434, 112),
        ] {
            aux_control(self.mini, class, label, id, style, x, y, w, h, self.font);
        }
        ShowWindow(self.mini_video(), SW_HIDE);
        self.queue_window = window(
            "StagePlayQueue",
            "StagePlay · Media queue",
            self.hwnd,
            WS_EX_TOOLWINDOW,
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            340,
            560,
        );
    }
    pub(super) fn mini_video(&self) -> HWND {
        unsafe { GetDlgItem(self.mini, MINI_VIDEO) }
    }
    pub(super) fn show_mini(&self) {
        unsafe {
            if self.mini.is_null() {
                return;
            }
            let video =
                !self.preview.is_null() && self.last_preview.as_ref().is_some_and(|s| s.video);
            ShowWindow(self.mini_video(), if video { SW_SHOWNA } else { SW_HIDE });
            let height = if video { 310 } else { 180 };
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(self.mini, &mut r);
            let (x, y) = if r.left == 0 && r.top == 0 {
                let mut main: RECT = std::mem::zeroed();
                GetWindowRect(self.hwnd, &mut main);
                (main.right - 500, main.top + 90)
            } else {
                (r.left, r.top)
            };
            SetWindowPos(
                self.mini,
                HWND_TOP,
                x,
                y,
                480,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            self.update_mini();
        }
    }
    pub(super) fn update_mini(&self) {
        unsafe {
            if self.mini.is_null() {
                return;
            }
            let live = if self.live.is_null() {
                "Live · Idle".into()
            } else {
                let state = (self.v.libvlc_media_player_get_state)(self.live);
                format!(
                    "Live · {}{}{}",
                    if self
                        .last_live
                        .as_ref()
                        .is_some_and(|s| s.youtube_id.is_some())
                    {
                        "STREAMING FROM YOUTUBE · NOT DOWNLOADED · "
                    } else {
                        ""
                    },
                    self.live_name,
                    if state == 4 { " · Paused" } else { "" }
                )
            };
            let preview = if self.preview.is_null() {
                "Preview · Idle".into()
            } else {
                let state = (self.v.libvlc_media_player_get_state)(self.preview);
                format!(
                    "Preview · {}{}{}",
                    if self
                        .last_preview
                        .as_ref()
                        .is_some_and(|s| s.youtube_id.is_some())
                    {
                        "STREAMING FROM YOUTUBE · NOT DOWNLOADED · "
                    } else {
                        ""
                    },
                    self.preview_name,
                    if state == 4 { " · Paused" } else { "" }
                )
            };
            for (id, value) in [(MINI_LIVE, live), (MINI_PREVIEW, preview)] {
                let h = GetDlgItem(self.mini, id);
                if get_text(h) != value {
                    text(h, &value);
                }
            }
            ShowWindow(
                self.mini_video(),
                if !self.preview.is_null() && self.last_preview.as_ref().is_some_and(|s| s.video) {
                    SW_SHOWNA
                } else {
                    SW_HIDE
                },
            );
        }
    }
    pub(super) fn mini_command(&mut self, id: i32) -> bool {
        match id {
            MINI_SHOW => self.show_mini(),
            LIVE_TOGGLE | PREVIEW_TOGGLE => {
                let live = id == LIVE_TOGGLE;
                let p = if live { self.live } else { self.preview };
                if !p.is_null() {
                    unsafe {
                        let state = (self.v.libvlc_media_player_get_state)(p);
                        if state == 3 || state == 4 {
                            (self.v.libvlc_media_player_set_pause)(
                                p,
                                if state == 3 { 1 } else { 0 },
                            );
                        }
                    }
                } else if let Some(source) = if live {
                    self.last_live.clone()
                } else {
                    self.last_preview.clone()
                } {
                    self.start_source(source, live, false, false);
                } else {
                    self.status("No previous track to play.");
                }
                self.update_mini();
            }
            LIVE_STOP => {
                self.playback_request = self.playback_request.wrapping_add(1);
                self.stop_live_now();
                self.status("Live stopped.");
            }
            PREVIEW_STOP => {
                self.playback_request = self.playback_request.wrapping_add(1);
                self.stop_preview();
                self.status("Preview stopped.");
            }
            _ => return false,
        }
        true
    }
    pub(super) fn dock_queue(&mut self) {
        unsafe {
            self.queue_undocked = !self.queue_undocked;
            self.queue_collapsed = false;
            let parent = if self.queue_undocked {
                self.queue_window
            } else {
                self.hwnd
            };
            for id in QUEUE_IDS {
                SetParent(self.ctl(id), parent);
            }
            text(
                self.ctl(QUEUE_DOCK),
                if self.queue_undocked { "Dock" } else { "Float" },
            );
            ShowWindow(
                self.queue_window,
                if self.queue_undocked {
                    SW_SHOWNOACTIVATE
                } else {
                    SW_HIDE
                },
            );
            self.layout();
        }
    }
    pub(super) fn toggle_queue(&mut self) {
        self.queue_collapsed = !self.queue_collapsed;
        if self.queue_undocked {
            unsafe {
                ShowWindow(
                    self.queue_window,
                    if self.queue_collapsed {
                        SW_HIDE
                    } else {
                        SW_SHOWNOACTIVATE
                    },
                );
            }
        }
        self.layout();
    }
    pub(super) fn queue_layout(&self) {
        if !self.queue_undocked {
            return;
        }
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(self.queue_window, &mut r);
            self.place(202, 12, 12, r.right - 90, 24);
            self.place(QUEUE_DOCK, r.right - 72, 8, 60, 28);
            self.place(extra::PLAYLIST, 12, 42, r.right - 60, 160);
            self.place(extra::NEW_PLAYLIST, r.right - 42, 42, 30, 28);
            self.place(QUEUE_SEARCH, 12, 78, r.right - 24, 28);
            self.place(203, 12, 114, r.right - 24, r.bottom - 162);
            self.place(ID_CLEAR, 12, r.bottom - 38, 90, 28);
            RedrawWindow(
                self.queue_window,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }
    }
    pub(super) fn toast(&self, value: &str) {
        unsafe {
            if self.toast_window.is_null() {
                return;
            }
            text(self.toast_window, value);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut r);
            let mut pt = POINT {
                x: (r.right - 418).max(12),
                y: 58,
            };
            ClientToScreen(self.hwnd, &mut pt);
            SetWindowPos(
                self.toast_window,
                HWND_TOP,
                pt.x,
                pt.y,
                400,
                92,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.toast_window, null(), 1);
            self.toast_until
                .set(Some(Instant::now() + std::time::Duration::from_secs(6)));
        }
    }
}

pub(super) unsafe fn draw_queue(s: &State, d: &windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT) {
    let selected = d.itemState & 1 != 0;
    let brush = CreateSolidBrush(if selected {
        theme().border
    } else {
        theme().panel
    });
    FillRect(d.hDC, &d.rcItem, brush);
    DeleteObject(brush);
    if d.itemID == u32::MAX {
        return;
    }
    let Some(e) = s
        .entries
        .iter()
        .filter(|e| s.visible(e))
        .nth(d.itemID as usize)
    else {
        return;
    };
    SetBkMode(d.hDC, TRANSPARENT as i32);
    SetTextColor(d.hDC, theme().text);
    let r = d.rcItem;
    let mut title = RECT {
        left: r.left + 8,
        top: r.top + if e.youtube_id.is_some() { 3 } else { 0 },
        right: r.right - 6,
        bottom: if e.youtube_id.is_some() {
            r.top + 23
        } else {
            r.bottom
        },
    };
    DrawTextW(
        d.hDC,
        wide(&e.name).as_ptr(),
        -1,
        &mut title,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    if e.youtube_id.is_some() {
        let tag = RECT {
            left: r.left + 7,
            top: r.top + 24,
            right: r.right - 7,
            bottom: r.bottom - 3,
        };
        let b = CreateSolidBrush(0x002a2a78);
        FillRect(d.hDC, &tag, b);
        DeleteObject(b);
        SetTextColor(d.hDC, 0x00d6d6ff);
        let mut label = RECT {
            left: tag.left + 4,
            ..tag
        };
        DrawTextW(
            d.hDC,
            wide("YT STREAM · NOT DOWNLOADED").as_ptr(),
            -1,
            &mut label,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }
    if d.itemState & 16 != 0 {
        DrawFocusRect(d.hDC, &r);
    }
}

unsafe extern "system" fn toast_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONUP => {
            let x = (l as u32 & 0xffff) as i16 as i32;
            if x >= 360 {
                ShowWindow(h, SW_HIDE);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let font = GetWindowLongPtrW(h, GWLP_USERDATA) as HFONT;
            let old_font = if font.is_null() {
                null_mut()
            } else {
                SelectObject(dc, font)
            };
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            let b = CreateSolidBrush(theme().panel);
            FillRect(dc, &r, b);
            DeleteObject(b);
            let accent = CreateSolidBrush(theme().accent);
            FillRect(
                dc,
                &RECT {
                    left: 0,
                    top: 0,
                    right: 4,
                    bottom: r.bottom,
                },
                accent,
            );
            DeleteObject(accent);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, theme().text);
            let mut title = RECT {
                left: 16,
                top: 9,
                right: 345,
                bottom: 32,
            };
            DrawTextW(
                dc,
                wide("StagePlay by Raj Tandel").as_ptr(),
                -1,
                &mut title,
                DT_LEFT | DT_SINGLELINE,
            );
            let mut close = RECT {
                left: 358,
                top: 6,
                right: 395,
                bottom: 34,
            };
            DrawTextW(
                dc,
                wide("×").as_ptr(),
                -1,
                &mut close,
                DT_CENTER | DT_SINGLELINE,
            );
            let mut body = RECT {
                left: 16,
                top: 36,
                right: 384,
                bottom: 86,
            };
            DrawTextW(
                dc,
                wide(&get_text(h)).as_ptr(),
                -1,
                &mut body,
                DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
            );
            if !old_font.is_null() {
                SelectObject(dc, old_font);
            }
            EndPaint(h, &ps);
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
unsafe extern "system" fn mini_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_CLOSE => {
            ShowWindow(h, SW_HIDE);
            0
        }
        WM_COMMAND => {
            PostMessageW(GetWindow(h, GW_OWNER), WM_COMMAND, w, l);
            0
        }
        WM_DRAWITEM => {
            let d = &*(l as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT);
            let pressed = d.itemState & 1 != 0;
            let brush = CreateSolidBrush(if pressed {
                theme().border
            } else {
                theme().panel
            });
            let pen = CreatePen(PS_SOLID, 1, theme().border);
            let old_b = SelectObject(d.hDC, brush);
            let old_p = SelectObject(d.hDC, pen);
            let r = d.rcItem;
            RoundRect(d.hDC, r.left, r.top, r.right, r.bottom, 8, 8);
            SelectObject(d.hDC, old_b);
            SelectObject(d.hDC, old_p);
            DeleteObject(brush);
            DeleteObject(pen);
            let font = SendMessageW(d.hwndItem, WM_GETFONT, 0, 0) as HFONT;
            let old = if font.is_null() {
                null_mut()
            } else {
                SelectObject(d.hDC, font)
            };
            SetBkMode(d.hDC, TRANSPARENT as i32);
            SetTextColor(d.hDC, theme().text);
            let mut rect = r;
            DrawTextW(
                d.hDC,
                wide(&get_text(d.hwndItem)).as_ptr(),
                -1,
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            if d.itemState & 16 != 0 {
                DrawFocusRect(d.hDC, &r);
            }
            if !old.is_null() {
                SelectObject(d.hDC, old);
            }
            1
        }
        WM_CTLCOLORSTATIC => {
            SetTextColor(
                w as HDC,
                if get_text(l as HWND).contains("NOT DOWNLOADED") {
                    0x009999ff
                } else {
                    theme().text
                },
            );
            SetBkColor(w as HDC, theme().bg);
            SetDCBrushColor(w as HDC, theme().bg);
            GetStockObject(DC_BRUSH) as LRESULT
        }
        WM_ERASEBKGND => {
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            SetDCBrushColor(w as HDC, theme().bg);
            FillRect(w as HDC, &r, GetStockObject(DC_BRUSH) as HBRUSH);
            1
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
unsafe extern "system" fn queue_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let owner = GetWindow(h, GW_OWNER);
    match m {
        WM_CLOSE => {
            PostMessageW(owner, WM_COMMAND, QUEUE_DOCK as usize, 0);
            0
        }
        WM_SIZE => {
            PostMessageW(owner, WM_QUEUE_SIZE, 0, 0);
            0
        }
        WM_COMMAND | WM_CONTEXTMENU => {
            PostMessageW(owner, m, w, l);
            0
        }
        WM_DRAWITEM => SendMessageW(owner, m, w, l),
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => SendMessageW(owner, m, w, l),
        WM_ERASEBKGND => {
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            SetDCBrushColor(w as HDC, theme().bg);
            FillRect(w as HDC, &r, GetStockObject(DC_BRUSH) as HBRUSH);
            1
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
unsafe extern "system" fn split_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_LBUTTONDOWN => {
            SetCapture(h);
            0
        }
        WM_MOUSEMOVE if GetCapture() == h => {
            let parent = GetParent(h);
            let mut pt: POINT = std::mem::zeroed();
            GetCursorPos(&mut pt);
            ScreenToClient(parent, &mut pt);
            PostMessageW(parent, WM_SPLIT, pt.x as usize, 0);
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if GetCapture() == h {
                ReleaseCapture();
            }
            0
        }
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
            1
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            let b = CreateSolidBrush(theme().border);
            FillRect(dc, &r, b);
            DeleteObject(b);
            EndPaint(h, &ps);
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
pub(super) unsafe fn edit_shortcut(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN || GetKeyState(VK_CONTROL as i32) >= 0 {
        return false;
    }
    let focus = GetFocus();
    let mut class = [0u16; 32];
    GetClassNameW(focus, class.as_mut_ptr(), 32);
    if !String::from_utf16_lossy(&class)
        .trim_end_matches('\0')
        .eq_ignore_ascii_case("edit")
    {
        return false;
    }
    if msg.wParam == 65 {
        SendMessageW(focus, EM_SETSEL, 0, -1);
        return true;
    }
    false
}
