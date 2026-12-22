use super::*;
use std::{cell::Cell, sync::atomic::AtomicUsize};
pub const THEME_NAMES: [&str; 4] = ["Cyan", "Mint", "Amber", "Violet"];
pub struct Palette {
    pub bg: u32,
    pub panel: u32,
    pub border: u32,
    pub muted: u32,
    pub text: u32,
    pub accent: u32,
}
static THEMES: [Palette; 4] = [
    Palette {
        bg: 0x00202020,
        panel: 0x002b2b2b,
        border: 0x003d3d3d,
        muted: 0x00c5c5c5,
        text: 0x00f5f5f5,
        accent: 0x00ffcd60,
    },
    Palette {
        bg: 0x00202020,
        panel: 0x002b2b2b,
        border: 0x003d3d3d,
        muted: 0x00c5c5c5,
        text: 0x00f5f5f5,
        accent: 0x00a8e59d,
    },
    Palette {
        bg: 0x00202020,
        panel: 0x002b2b2b,
        border: 0x003d3d3d,
        muted: 0x00c5c5c5,
        text: 0x00f5f5f5,
        accent: 0x0070c7ff,
    },
    Palette {
        bg: 0x00202020,
        panel: 0x002b2b2b,
        border: 0x003d3d3d,
        muted: 0x00c5c5c5,
        text: 0x00f5f5f5,
        accent: 0x00f1a7c9,
    },
];
static CURRENT: AtomicUsize = AtomicUsize::new(0);
pub fn theme() -> &'static Palette {
    &THEMES[CURRENT.load(Ordering::Relaxed).min(3)]
}
pub fn set_theme(n: usize) {
    CURRENT.store(n.min(3), Ordering::Relaxed);
}
pub const WM_KNOB: u32 = WM_APP + 2;
pub const MASTER: i32 = 401;
pub const FADEIN: i32 = 402;
pub const FADEOUT: i32 = 403;
pub const VOLUME: i32 = 404;
pub fn knob_max(id: i32) -> i32 {
    if id == FADEIN || id == FADEOUT {
        30000
    } else {
        100
    }
}
pub unsafe fn set_knob(h: HWND, value: i32) {
    SetWindowLongPtrW(h, GWLP_USERDATA, value.max(0) as isize + 1);
    InvalidateRect(h, null(), 1);
}
thread_local! {static DRAG:Cell<Option<(usize,i32,i32)>>=const {Cell::new(None)};}
fn knob_value(h: HWND) -> i32 {
    unsafe { (GetWindowLongPtrW(h, GWLP_USERDATA) as i32 - 1).max(0) }
}
unsafe fn change(h: HWND, n: i32) {
    let id = GetDlgCtrlID(h);
    let n = n.clamp(0, knob_max(id));
    if n != knob_value(h) {
        set_knob(h, n);
        SendMessageW(GetParent(h), WM_KNOB, id as usize, n as isize);
    }
}
pub unsafe extern "system" fn knob_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_LBUTTONDOWN => {
            SetFocus(h);
            SetCapture(h);
            let y = ((l >> 16) & 0xffff) as i16 as i32;
            DRAG.with(|d| d.set(Some((h as usize, y, knob_value(h)))));
            0
        }
        WM_MOUSEMOVE => {
            DRAG.with(|d| {
                if let Some((id, y, v)) = d.get() {
                    if id == h as usize && GetCapture() == h {
                        let cy = ((l >> 16) & 0xffff) as i16 as i32;
                        change(h, v + (y - cy) * knob_max(GetDlgCtrlID(h)) / 120);
                    }
                }
            });
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            DRAG.with(|d| d.set(None));
            if GetCapture() == h {
                ReleaseCapture();
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((w >> 16) & 0xffff) as i16 as i32;
            change(
                h,
                knob_value(h) + delta.signum() * (knob_max(GetDlgCtrlID(h)) / 100).max(1),
            );
            0
        }
        WM_KEYDOWN if matches!(w, 37 | 38 | 39 | 40) => {
            let step = (knob_max(GetDlgCtrlID(h)) / 100).max(1);
            change(
                h,
                knob_value(h) + if matches!(w, 38 | 39) { step } else { -step },
            );
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            let bg = CreateSolidBrush(theme().bg);
            FillRect(dc, &r, bg);
            DeleteObject(bg);
            let id = GetDlgCtrlID(h);
            let value = knob_value(h);
            let max = knob_max(id);
            let cx = r.right / 2;
            let cy = (r.bottom - 23) / 2;
            let radius = (cx.min(cy) - 8).max(5);
            let pen = CreatePen(PS_SOLID, 5, theme().border);
            let fill = CreateSolidBrush(theme().panel);
            let op = SelectObject(dc, pen);
            let ob = SelectObject(dc, fill);
            Ellipse(dc, cx - radius, cy - radius, cx + radius, cy + radius);
            SelectObject(dc, op);
            SelectObject(dc, ob);
            DeleteObject(pen);
            DeleteObject(fill);
            let angle = (135.0 + 270.0 * value as f64 / max as f64).to_radians();
            let pen = CreatePen(PS_SOLID, 3, theme().accent);
            let old = SelectObject(dc, pen);
            MoveToEx(
                dc,
                cx + (angle.cos() * radius as f64 * 0.43) as i32,
                cy + (angle.sin() * radius as f64 * 0.43) as i32,
                null_mut(),
            );
            LineTo(
                dc,
                cx + (angle.cos() * radius as f64 * 0.86) as i32,
                cy + (angle.sin() * radius as f64 * 0.86) as i32,
            );
            SelectObject(dc, old);
            DeleteObject(pen);
            let label = if max == 30000 {
                format!("{} ms", value)
            } else {
                format!("{}%", value)
            };
            let mut rect = RECT {
                left: 0,
                top: r.bottom - 22,
                right: r.right,
                bottom: r.bottom,
            };
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, theme().text);
            DrawTextW(
                dc,
                wide(&label).as_ptr(),
                -1,
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            EndPaint(h, &ps);
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
pub unsafe extern "system" fn logo_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            let brush = CreateSolidBrush(theme().bg);
            FillRect(dc, &r, brush);
            DeleteObject(brush);
            draw_logo(dc, r.right, r.bottom);
            EndPaint(h, &ps);
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
unsafe fn draw_logo(dc: HDC, w: i32, h: i32) {
    let size = w.min(h).max(10);
    let x = (w - size) / 2;
    let y = (h - size) / 2;
    let icon = LoadIconW(GetModuleHandleW(null()), 1usize as *const u16);
    if !icon.is_null() && DrawIconEx(dc, x, y, icon, size, size, 0, null_mut(), DI_NORMAL) != 0 {
        return;
    }
    let font = CreateFontW(
        -(size * 65 / 100),
        0,
        0,
        0,
        FW_HEAVY as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        DEFAULT_PITCH as u32,
        wide("Segoe UI").as_ptr(),
    );
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, theme().accent);
    let mut r = RECT {
        left: x,
        top: y - 2,
        right: x + size * 58 / 100,
        bottom: y + size * 88 / 100,
    };
    DrawTextW(
        dc,
        wide("S").as_ptr(),
        -1,
        &mut r,
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
    );
    SetTextColor(dc, theme().text);
    let mut r = RECT {
        left: x + size * 52 / 100,
        top: y - 2,
        right: x + size,
        bottom: y + size * 88 / 100,
    };
    DrawTextW(
        dc,
        wide("P").as_ptr(),
        -1,
        &mut r,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let b = CreateSolidBrush(theme().accent);
    let p = CreatePen(PS_SOLID, 1, theme().accent);
    let ob = SelectObject(dc, b);
    let op = SelectObject(dc, p);
    let pts = [
        POINT {
            x: x + size * 66 / 100,
            y: y + size * 31 / 100,
        },
        POINT {
            x: x + size * 79 / 100,
            y: y + size * 40 / 100,
        },
        POINT {
            x: x + size * 66 / 100,
            y: y + size * 48 / 100,
        },
    ];
    Polygon(dc, pts.as_ptr(), 3);
    Rectangle(
        dc,
        x + size / 10,
        y + size * 82 / 100,
        x + size * 92 / 100,
        y + size * 88 / 100,
    );
    SelectObject(dc, ob);
    SelectObject(dc, op);
    SelectObject(dc, old);
    DeleteObject(b);
    DeleteObject(p);
    DeleteObject(font);
}
pub unsafe extern "system" fn intro_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_TIMER => {
            let n = GetWindowLongPtrW(h, GWLP_USERDATA) + 1;
            SetWindowLongPtrW(h, GWLP_USERDATA, n);
            if n >= 100 {
                DestroyWindow(h);
                return 0;
            }
            let alpha = if n < 12 {
                (n * 255 / 12) as u8
            } else if n > 83 {
                ((100 - n) * 255 / 17) as u8
            } else {
                255
            };
            SetLayeredWindowAttributes(h, 0, alpha, LWA_ALPHA);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            let b = CreateSolidBrush(theme().bg);
            FillRect(dc, &r, b);
            DeleteObject(b);
            let mut logo = CreateCompatibleDC(dc);
            let _ = &mut logo;
            DeleteDC(logo);
            // Draw the mark in a square area using a viewport offset.
            let saved = SaveDC(dc);
            SetViewportOrgEx(dc, 190, 12, null_mut());
            draw_logo(dc, 90, 90);
            RestoreDC(dc, saved);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, theme().text);
            let font = CreateFontW(
                -26,
                0,
                0,
                0,
                FW_SEMIBOLD as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32,
                DEFAULT_PITCH as u32,
                wide("Segoe UI").as_ptr(),
            );
            let old = SelectObject(dc, font);
            let mut a = RECT {
                left: 0,
                top: 105,
                right: r.right,
                bottom: 142,
            };
            DrawTextW(
                dc,
                wide("STAGE PLAY").as_ptr(),
                -1,
                &mut a,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            SelectObject(dc, old);
            DeleteObject(font);
            let mut a = RECT {
                left: 0,
                top: 145,
                right: r.right,
                bottom: 170,
            };
            SetTextColor(dc, theme().muted);
            DrawTextW(
                dc,
                wide("by Raj Tandel").as_ptr(),
                -1,
                &mut a,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            let mut a = RECT {
                left: 0,
                top: 178,
                right: r.right,
                bottom: 200,
            };
            DrawTextW(
                dc,
                wide("All Rights Reserved 2026").as_ptr(),
                -1,
                &mut a,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            EndPaint(h, &ps);
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
pub unsafe fn show_intro(parent: HWND) {
    let mut r: RECT = std::mem::zeroed();
    GetWindowRect(parent, &mut r);
    let h = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        wide("StagePlayIntro").as_ptr(),
        wide("StagePlay").as_ptr(),
        WS_POPUP,
        r.left + (r.right - r.left - 470) / 2,
        r.top + (r.bottom - r.top - 220) / 2,
        470,
        220,
        parent,
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if !h.is_null() {
        SetLayeredWindowAttributes(h, 0, 0, LWA_ALPHA);
        ShowWindow(h, SW_SHOWNOACTIVATE);
        SetTimer(h, 1, 16, None);
    }
}
use windows_sys::Win32::{System::Com::*, UI::Shell::*};
fn hex(s: &str) -> String {
    s.as_bytes().iter().map(|b| format!("{:02x}", b)).collect()
}
fn unhex(s: &str) -> Option<String> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    let bytes = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(bytes).ok()
}
pub const ALL: &str = "All files";
pub const WM_FILES: u32 = WM_APP + 3;
pub const NEW_PLAYLIST: i32 = 215;
pub const FOLDER: i32 = 216;
pub const PLAYLIST: i32 = 214;
pub const LOGO: i32 = 200;
pub const TEXTMODE: i32 = 318;
pub const THEME: i32 = 320;
impl State {
    pub fn save_library(&self) {
        let mut out = String::new();
        for p in &self.playlists {
            out.push_str(&format!("P|{}\n", hex(p)));
        }
        for e in &self.entries {
            if let Some(id) = &e.youtube_id {
                out.push_str(&format!(
                    "Y|{}|{}|{}|{}\n",
                    id,
                    hex(&e.name),
                    e.video as u8,
                    e.playlists
                        .iter()
                        .map(|p| hex(p))
                        .collect::<Vec<_>>()
                        .join(",")
                ));
                continue;
            }
            out.push_str(&format!(
                "F|{}|{}|{}|{}\n",
                hex(&e.path.to_string_lossy()),
                hex(&e.name),
                e.video as u8,
                e.playlists
                    .iter()
                    .map(|p| hex(p))
                    .collect::<Vec<_>>()
                    .join(",")
            ));
        }
        if let Err(e) = std::fs::write(&self.library_path, out) {
            self.status(&format!("Library save failed: {e}"));
        }
    }
    pub fn load_library(&mut self) {
        let Ok(data) = std::fs::read_to_string(&self.library_path) else {
            return;
        };
        for line in data.lines() {
            let a: Vec<_> = line.split('|').collect();
            match a.as_slice() {
                ["P", p] => {
                    if let Some(p) = unhex(p) {
                        if p != ALL && !self.playlists.contains(&p) {
                            self.playlists.push(p);
                        }
                    }
                }
                ["F", p, n, v, lists] => {
                    if let (Some(p), Some(name)) = (unhex(p), unhex(n)) {
                        self.entries.push(Entry {
                            path: PathBuf::from(p),
                            name,
                            video: *v == "1",
                            playlists: lists.split(',').filter_map(unhex).collect(),
                            stream_url: None,
                            youtube_id: None,
                        });
                    }
                }
                ["Y", id, n, v, lists] if crate::catalog::valid_id(id) => {
                    if let Some(name) = unhex(n) {
                        self.entries.push(Entry {
                            path: PathBuf::from(format!("YouTube {id}")),
                            name,
                            video: *v == "1",
                            playlists: lists.split(',').filter_map(unhex).collect(),
                            stream_url: None,
                            youtube_id: Some((*id).into()),
                        });
                    }
                }
                _ => (),
            }
        }
    }
    pub fn fill_playlists(&self) {
        unsafe {
            SendMessageW(self.ctl(PLAYLIST), CB_RESETCONTENT, 0, 0);
            for p in &self.playlists {
                SendMessageW(
                    self.ctl(PLAYLIST),
                    CB_ADDSTRING,
                    0,
                    wide(p).as_ptr() as LPARAM,
                );
            }
            let n = self
                .playlists
                .iter()
                .position(|p| p == &self.current_playlist)
                .unwrap_or(0);
            SendMessageW(self.ctl(PLAYLIST), CB_SETCURSEL, n, 0);
        }
    }
    pub fn add_paths(&mut self, paths: Vec<PathBuf>) {
        let mut count = 0;
        for p in paths {
            if p.is_file() && supported(&p) && !self.entries.iter().any(|e| e.path == p) {
                let name = p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let video = is_video(&p);
                let playlists = if self.current_playlist == ALL {
                    vec![]
                } else {
                    vec![self.current_playlist.clone()]
                };
                self.entries.push(Entry {
                    path: p,
                    name,
                    video,
                    playlists,
                    stream_url: None,
                    youtube_id: None,
                });
                count += 1;
            }
        }
        self.refresh_list();
        self.save_library();
        self.status(&format!("Added {count} media files."));
    }
    pub fn create_playlist(&mut self) {
        if let Some(name) = prompt(self.hwnd, "New playlist", "Playlist name", "") {
            let name = name.trim().to_string();
            if name.is_empty() || self.playlists.iter().any(|p| p.eq_ignore_ascii_case(&name)) {
                self.status("Choose a unique playlist name.");
                return;
            }
            if let Some(i) = self.selected {
                self.entries[i].playlists.push(name.clone());
            }
            self.playlists.push(name.clone());
            self.current_playlist = name;
            self.fill_playlists();
            self.selected = None;
            self.cancel_wave();
            self.refresh_list();
            self.save_library();
            self.status("Playlist created.");
        }
    }
    pub fn cancel_wave(&mut self) {
        if let Some(w) = self.wave.take() {
            if !self
                .preview_wave
                .as_ref()
                .is_some_and(|preview| Arc::ptr_eq(preview, &w))
                && !self
                    .live_wave
                    .as_ref()
                    .is_some_and(|live| Arc::ptr_eq(live, &w))
            {
                w.cancel.store(true, Ordering::Relaxed);
            }
        }
    }
    pub fn change_playlist(&mut self) {
        let n = unsafe { SendMessageW(self.ctl(PLAYLIST), CB_GETCURSEL, 0, 0) };
        if n < 0 {
            return;
        }
        if let Some(p) = self.playlists.get(n as usize) {
            self.current_playlist = p.clone();
        }
        self.selected = None;
        self.cancel_wave();
        self.refresh_list();
        text(self.ctl(205), "Select a file to prepare it.");
    }
    pub fn visible(&self, e: &Entry) -> bool {
        e.video == self.mode_video
            && (self.current_playlist == ALL || e.playlists.contains(&self.current_playlist))
            && (self.queue_query.is_empty() || e.name.to_lowercase().contains(&self.queue_query))
    }
    pub fn context_menu(&mut self, point: LPARAM) {
        unsafe {
            let mut pt: POINT = std::mem::zeroed();
            if point == -1 {
                GetCursorPos(&mut pt);
            } else {
                pt.x = (point & 0xffff) as i16 as i32;
                pt.y = ((point >> 16) & 0xffff) as i16 as i32;
            }
            let mut client = pt;
            ScreenToClient(self.ctl(203), &mut client);
            let pos = SendMessageW(
                self.ctl(203),
                LB_ITEMFROMPOINT,
                0,
                ((client.y as u16 as usize) << 16 | client.x as u16 as usize) as LPARAM,
            );
            let hit = (pos >> 16) == 0
                && !self
                    .entries
                    .iter()
                    .filter(|e| self.visible(e))
                    .collect::<Vec<_>>()
                    .is_empty();
            if hit {
                SendMessageW(self.ctl(203), LB_SETCURSEL, (pos & 0xffff) as usize, 0);
                self.select();
            }
            let menu = CreatePopupMenu();
            let sub = CreatePopupMenu();
            AppendMenuW(menu, MF_STRING, 610, wide("Add files").as_ptr());
            AppendMenuW(menu, MF_STRING, 611, wide("Add folder").as_ptr());
            AppendMenuW(menu, MF_STRING, 612, wide("New playlist").as_ptr());
            if hit && self.selected.is_some() {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                let stream = self
                    .selected
                    .is_some_and(|i| self.entries[i].youtube_id.is_some());
                if stream {
                    AppendMenuW(menu, MF_STRING, 616, wide("Download to library…").as_ptr());
                } else {
                    AppendMenuW(menu, MF_STRING, 613, wide("Rename file").as_ptr());
                }
                AppendMenuW(menu, MF_STRING, 614, wide("Remove from library").as_ptr());
                if !stream {
                    AppendMenuW(menu, MF_STRING, 615, wide("Delete file from disk").as_ptr());
                }
                for (i, p) in self
                    .playlists
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.as_str() != ALL)
                {
                    AppendMenuW(sub, MF_STRING, 700 + i, wide(p).as_ptr());
                }
                AppendMenuW(
                    menu,
                    MF_POPUP,
                    sub as usize,
                    wide("Add to playlist").as_ptr(),
                );
            } else {
                DestroyMenu(sub);
            }
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                null(),
            ) as i32;
            DestroyMenu(menu);
            match cmd {
                610 => self.command(ID_ADD, 0),
                611 => self.open_folder(),
                612 => self.create_playlist(),
                613 => self.rename_file(),
                614 => self.remove_file(false),
                615 => self.remove_file(true),
                616 => self.download_queued(),
                n if n >= 700 => {
                    let i = (n - 700) as usize;
                    if let (Some(idx), Some(p)) = (self.selected, self.playlists.get(i)) {
                        if !self.entries[idx].playlists.contains(p) {
                            self.entries[idx].playlists.push(p.clone());
                            self.save_library();
                            self.status("Added to playlist.");
                        }
                    }
                }
                _ => (),
            }
        }
    }
    fn file_in_use(&self, idx: usize) -> bool {
        let path = &self.entries[idx].path;
        (!self.live.is_null() && self.last_live.as_ref().is_some_and(|s| &s.path == path))
            || (!self.preview.is_null()
                && self.last_preview.as_ref().is_some_and(|s| &s.path == path))
    }
    fn rename_file(&mut self) {
        let Some(i) = self.selected else { return };
        if self.entries[i].youtube_id.is_some() {
            self.status("YouTube streams cannot be renamed. Download the file first.");
            return;
        }
        if self.file_in_use(i) {
            self.status("Stop live playback before renaming this file.");
            return;
        }
        let old = self.entries[i].path.clone();
        let initial = old.file_name().unwrap_or_default().to_string_lossy();
        let Some(name) = prompt(self.hwnd, "Rename file", "File name", &initial) else {
            return;
        };
        let name = name.trim();
        if name.is_empty()
            || name == "."
            || name == ".."
            || name.chars().any(|c| "<>:\"/\\|?*".contains(c))
        {
            self.status("Invalid file name.");
            return;
        }
        let dest = old.with_file_name(name);
        if dest == old {
            return;
        }
        if dest.exists() {
            self.status("A file with that name already exists.");
            return;
        }
        self.cancel_wave();
        match std::fs::rename(&old, &dest) {
            Ok(()) => {
                self.entries[i].path = dest;
                self.entries[i].name = name.into();
                self.refresh_list();
                self.save_library();
                self.status("File renamed.");
            }
            Err(e) => self.status(&format!("Rename failed: {e}")),
        }
    }
    fn remove_file(&mut self, disk: bool) {
        let Some(i) = self.selected else { return };
        if disk && self.entries[i].youtube_id.is_some() {
            self.status("This stream has no local file to delete.");
            return;
        }
        if disk {
            if self.file_in_use(i) {
                self.status("Stop live playback before deleting this file.");
                return;
            }
            let msg = format!(
                "Permanently delete this file from disk?\n\n{}",
                self.entries[i].path.display()
            );
            if unsafe {
                MessageBoxW(
                    self.hwnd,
                    wide(&msg).as_ptr(),
                    wide("Delete file").as_ptr(),
                    MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                )
            } != IDYES
            {
                return;
            }
        }
        self.cancel_wave();
        if disk {
            if let Err(e) = std::fs::remove_file(&self.entries[i].path) {
                self.status(&format!("Delete failed: {e}"));
                return;
            }
        }
        self.entries.remove(i);
        self.selected = None;
        self.refresh_list();
        self.save_library();
        text(self.ctl(205), "Select a file to prepare it.");
        self.status(if disk {
            "File deleted."
        } else {
            "Removed from library."
        });
    }
    pub fn open_folder(&mut self) {
        unsafe {
            let init = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
            let title = wide("Choose a folder of audio and video files");
            let mut bi: BROWSEINFOW = std::mem::zeroed();
            bi.hwndOwner = self.hwnd;
            bi.lpszTitle = title.as_ptr();
            bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
            let pidl = SHBrowseForFolderW(&bi);
            let mut path = [0u16; 32768];
            let ok = if pidl.is_null() {
                0
            } else {
                SHGetPathFromIDListW(pidl, path.as_mut_ptr())
            };
            if !pidl.is_null() {
                CoTaskMemFree(pidl as _);
            }
            if init >= 0 {
                CoUninitialize();
            }
            if ok == 0 {
                return;
            }
            let n = path.iter().position(|c| *c == 0).unwrap_or(path.len());
            let dir = PathBuf::from(String::from_utf16_lossy(&path[..n]));
            let hwnd = self.hwnd as usize;
            self.status("Scanning folder…");
            std::thread::spawn(move || {
                let mut todo = vec![dir];
                let mut files = Vec::new();
                while let Some(dir) = todo.pop() {
                    if let Ok(items) = std::fs::read_dir(dir) {
                        for item in items.flatten() {
                            let Ok(ty) = item.file_type() else { continue };
                            let p = item.path();
                            if ty.is_dir() && !ty.is_symlink() {
                                todo.push(p)
                            } else if ty.is_file() && supported(&p) {
                                files.push(p)
                            }
                        }
                    }
                }
                files.sort();
                let ptr = Box::into_raw(Box::new(files));
                if PostMessageW(hwnd as HWND, WM_FILES, 0, ptr as LPARAM) == 0 {
                    drop(Box::from_raw(ptr));
                }
            });
        }
    }
}
fn supported(p: &Path) -> bool {
    is_video(p)
        || matches!(
            p.extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "mp3"
                | "wav"
                | "flac"
                | "aac"
                | "m4a"
                | "ogg"
                | "opus"
                | "aiff"
                | "aif"
                | "wma"
                | "alac"
                | "ape"
                | "ac3"
                | "a52"
                | "dts"
                | "mka"
        )
}
struct Prompt {
    edit: HWND,
    result: Option<String>,
    done: bool,
}
pub unsafe extern "system" fn prompt_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Prompt;
    if !p.is_null() {
        match m {
            WM_COMMAND if (w & 0xffff) == 1 => {
                (*p).result = Some(get_text((*p).edit));
                (*p).done = true;
                DestroyWindow(h);
                return 0;
            }
            WM_COMMAND if (w & 0xffff) == 2 => {
                (*p).done = true;
                DestroyWindow(h);
                return 0;
            }
            WM_CLOSE => {
                (*p).done = true;
                DestroyWindow(h);
                return 0;
            }
            _ => (),
        }
    }
    DefWindowProcW(h, m, w, l)
}
fn prompt(parent: HWND, title: &str, label: &str, initial: &str) -> Option<String> {
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(parent, &mut r);
        let h = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            wide("StagePlayPrompt").as_ptr(),
            wide(title).as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            r.left + (r.right - r.left - 380) / 2,
            r.top + (r.bottom - r.top - 155) / 2,
            380,
            155,
            parent,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if h.is_null() {
            return None;
        }
        let make =
            |class: &str, s: &str, style: u32, x: i32, y: i32, w: i32, ht: i32, id: usize| {
                let c = CreateWindowExW(
                    0,
                    wide(class).as_ptr(),
                    wide(s).as_ptr(),
                    WS_CHILD | WS_VISIBLE | style,
                    x,
                    y,
                    w,
                    ht,
                    h,
                    id as HMENU,
                    GetModuleHandleW(null()),
                    null(),
                );
                SendMessageW(c, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as usize, 1);
                c
            };
        make("STATIC", label, 0, 16, 10, 340, 20, 0);
        let edit = make(
            "EDIT",
            initial,
            WS_BORDER | ES_AUTOHSCROLL | WS_TABSTOP,
            16,
            34,
            340,
            25,
            3,
        );
        make(
            "BUTTON",
            "OK",
            BS_DEFPUSHBUTTON | WS_TABSTOP,
            194,
            72,
            76,
            27,
            1,
        );
        make("BUTTON", "Cancel", WS_TABSTOP, 278, 72, 78, 27, 2);
        let mut p = Prompt {
            edit,
            result: None,
            done: false,
        };
        SetWindowLongPtrW(h, GWLP_USERDATA, &mut p as *mut _ as isize);
        EnableWindow(parent, 0);
        ShowWindow(h, SW_SHOW);
        SetFocus(edit);
        SendMessageW(edit, windows_sys::Win32::UI::Controls::EM_SETSEL, 0, -1);
        let mut msg: MSG = std::mem::zeroed();
        while !p.done && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if desktop::edit_shortcut(&msg) {
                continue;
            }
            if msg.message == WM_KEYDOWN && (msg.wParam == 13 || msg.wParam == 27) {
                SendMessageW(h, WM_COMMAND, if msg.wParam == 13 { 1 } else { 2 }, 0);
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        EnableWindow(parent, 1);
        SetActiveWindow(parent);
        p.result
    }
}

impl State {
    pub fn apply_theme(&mut self) {
        unsafe {
            set_theme(self.settings.theme);
            let old_bg = self.bg;
            let old_panel = self.panel;
            self.bg = CreateSolidBrush(theme().bg);
            self.panel = CreateSolidBrush(theme().panel);
            SetClassLongPtrW(self.hwnd, GCLP_HBRBACKGROUND, self.bg as isize);
            SetClassLongPtrW(self.ctl(207), GCLP_HBRBACKGROUND, self.bg as isize);
            SetClassLongPtrW(self.ctl(LOGO), GCLP_HBRBACKGROUND, self.bg as isize);
            SetClassLongPtrW(self.ctl(MASTER), GCLP_HBRBACKGROUND, self.bg as isize);
            self.retired_brushes.push(old_bg);
            DeleteObject(old_panel);
            RedrawWindow(
                self.hwnd,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }
    }
    pub fn master_volume(&mut self, n: i32) {
        self.settings.master = n.clamp(0, 100);
        unsafe {
            set_knob(self.ctl(MASTER), self.settings.master);
            set_knob(self.ctl(406), self.settings.master);
        }
        text(self.ctl(321), &self.settings.master.to_string());
    }
    pub fn jump(&mut self, delta: i64) {
        unsafe {
            let player = if !self.live.is_null() {
                self.live
            } else {
                self.preview
            };
            if !player.is_null() {
                let t = (self.v.libvlc_media_player_get_time)(player);
                let len = (self.v.libvlc_media_player_get_length)(player);
                let target = (t + delta).max(0);
                let target = if len > 0 {
                    target.min(len.saturating_sub(1))
                } else {
                    target
                };
                (self.v.libvlc_media_player_set_time)(player, target);
            } else if self.selected.is_some() {
                let t = parse_time(&get_text(self.ctl(209))).unwrap_or(0);
                let len = self
                    .wave
                    .as_ref()
                    .map(|w| w.length.load(Ordering::Relaxed))
                    .unwrap_or(0);
                let target = (t + delta).max(0);
                let target = if len > 0 { target.min(len) } else { target };
                text(self.ctl(209), &format_time(target));
            }
            InvalidateRect(self.ctl(207), null(), 0);
        }
    }
}

pub const WM_UPDATE: u32 = WM_APP + 4;
pub const WM_DOWNLOAD: u32 = WM_APP + 5;
impl State {
    pub fn about(&self) {
        unsafe {
            let msg = format!(
                "StagePlay by Raj Tandel\nVersion {}\n\nOpen the GitHub repository?",
                crate::update::VERSION
            );
            if MessageBoxW(
                self.hwnd,
                wide(&msg).as_ptr(),
                wide("About StagePlay by Raj Tandel").as_ptr(),
                MB_YESNO | MB_ICONINFORMATION,
            ) == IDYES
            {
                if let Err(e) = crate::update::open(crate::update::REPO) {
                    self.status(&e);
                }
            }
        }
    }
    pub fn check_update(&mut self, manual: bool) {
        if self.checking_update {
            return;
        }
        self.checking_update = true;
        if manual {
            self.status("Checking GitHub for updates…");
        }
        let hwnd = self.hwnd as usize;
        std::thread::spawn(move || unsafe {
            let p = Box::into_raw(Box::new((manual, crate::update::check())));
            if PostMessageW(hwnd as HWND, WM_UPDATE, 0, p as LPARAM) == 0 {
                drop(Box::from_raw(p));
            }
        });
    }
    pub fn update_button(&mut self) {
        if self.checking_update {
            return;
        }
        let Some(r) = self.update.clone() else {
            self.check_update(true);
            return;
        };
        self.checking_update = true;
        self.status("Downloading StagePlay by Raj Tandel update…");
        let hwnd = self.hwnd as usize;
        std::thread::spawn(move || unsafe {
            let p = Box::into_raw(Box::new(crate::update::download(&r)));
            if PostMessageW(hwnd as HWND, WM_DOWNLOAD, 0, p as LPARAM) == 0 {
                drop(Box::from_raw(p));
            }
        });
    }
}

pub unsafe extern "system" fn meter_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m != WM_PAINT {
        return DefWindowProcW(h, m, w, l);
    }
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(h, &mut r);
    let bg = CreateSolidBrush(theme().bg);
    FillRect(dc, &r, bg);
    DeleteObject(bg);
    let p = GetWindowLongPtrW(GetParent(h), GWLP_USERDATA) as *const State;
    if !p.is_null() {
        let s = &*p;
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, theme().text);
        let db = |x: f32| {
            if x > 0.000001 {
                format!("{:.1}", 20.0 * x.log10())
            } else {
                "−∞".into()
            }
        };
        let green = CreateSolidBrush(0x0069c88a);
        let yellow = CreateSolidBrush(0x0048c8f5);
        let red = CreateSolidBrush(0x00595be8);
        let off = CreateSolidBrush(theme().panel);
        for (i, name) in ["Live", "Preview", "Master"].iter().enumerate() {
            let y = i as i32 * 30;
            let peak = s.meter_levels[i];
            let value = peak.map(db).unwrap_or_else(|| "—".into());
            let label = format!("{name}  {value}");
            let mut rect = RECT {
                left: 0,
                top: y,
                right: 122.min(r.right),
                bottom: y + 26,
            };
            DrawTextW(
                dc,
                wide(&label).as_ptr(),
                -1,
                &mut rect,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            let left = 125.min(r.right);
            let width = (r.right - left - 2).max(0);
            let dbfs = peak
                .map(|v| if v > 0.0 { 20.0 * v.log10() } else { -120.0 })
                .unwrap_or(-120.0);
            for segment in 0..30 {
                let x = left + width * segment / 30;
                let end = left + width * (segment + 1) / 30;
                if end - x < 2 {
                    continue;
                }
                let upper = -60.0 + (segment + 1) as f32 * 2.0;
                let brush = if dbfs < upper - 2.0 {
                    off
                } else if upper > -6.0 {
                    red
                } else if upper > -18.0 {
                    yellow
                } else {
                    green
                };
                let rect = RECT {
                    left: x,
                    right: end - 1,
                    top: y + 7,
                    bottom: y + 20,
                };
                FillRect(dc, &rect, brush);
            }
        }
        for brush in [green, yellow, red, off] {
            DeleteObject(brush);
        }
    }
    EndPaint(h, &ps);
    0
}
