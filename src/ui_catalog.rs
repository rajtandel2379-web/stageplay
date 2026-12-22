use super::*;
use crate::catalog::{self, Item};
use windows_sys::Win32::{
    System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED},
    UI::Shell::{
        SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS,
        BROWSEINFOW,
    },
};

pub(super) const WM_CATALOG: u32 = WM_APP + 7;
const TAB: i32 = 239;
const SEARCH: i32 = 240;
const FIND: i32 = 241;
const RESULTS: i32 = 242;
const AUDIO: i32 = 243;
const VIDEO: i32 = 244;
const SAVE_AUDIO: i32 = 245;
const SAVE_VIDEO: i32 = 246;
const INFO: i32 = 247;
const HEADING: i32 = 248;
const HELP: i32 = 249;
const CONTROLS: [i32; 10] = [
    SEARCH, FIND, RESULTS, AUDIO, VIDEO, SAVE_AUDIO, SAVE_VIDEO, INFO, HEADING, HELP,
];

pub(super) enum Event {
    Search(Result<Vec<Item>, String>),
    Download(Result<PathBuf, String>),
    Resolve(
        PlaybackSource,
        bool,
        bool,
        bool,
        u64,
        Result<String, String>,
    ),
}

pub(super) fn base() -> PathBuf {
    let base = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    [
        base.clone(),
        base.join(".."),
        base.join("../../vendor"),
        base.join("../../../vendor"),
    ]
    .into_iter()
    .find(|p| p.join("catalog/yt-dlp.exe").is_file() && p.join("catalog/deno.exe").is_file())
    .unwrap_or(base)
}

fn send(hwnd: usize, event: Event) {
    unsafe {
        let p = Box::into_raw(Box::new(event));
        if PostMessageW(hwnd as HWND, WM_CATALOG, 0, p as LPARAM) == 0 {
            drop(Box::from_raw(p));
        }
    }
}

fn folder(hwnd: HWND) -> Option<PathBuf> {
    unsafe {
        let init = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let title = wide("Choose a download folder");
        let mut bi: BROWSEINFOW = std::mem::zeroed();
        bi.hwndOwner = hwnd;
        bi.lpszTitle = title.as_ptr();
        bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
        let pidl = SHBrowseForFolderW(&bi);
        let mut buf = [0u16; 32768];
        let ok = !pidl.is_null() && SHGetPathFromIDListW(pidl, buf.as_mut_ptr()) != 0;
        if !pidl.is_null() {
            CoTaskMemFree(pidl as _);
        }
        if init >= 0 {
            CoUninitialize();
        }
        if !ok {
            return None;
        }
        let n = buf.iter().position(|v| *v == 0).unwrap_or(buf.len());
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..n])))
    }
}

impl State {
    pub(super) fn resolve_source(
        &self,
        source: PlaybackSource,
        live: bool,
        fade: bool,
        transition: bool,
        request: u64,
    ) {
        let hwnd = self.hwnd as usize;
        std::thread::spawn(move || {
            let result = catalog::stream(
                &base(),
                source.youtube_id.as_deref().unwrap_or(""),
                source.video,
            );
            send(
                hwnd,
                Event::Resolve(source, live, fade, transition, request, result),
            );
        });
        self.status("Preparing YouTube stream…");
    }
    pub(super) fn download_queued(&mut self) {
        let Some(i) = self.selected else { return };
        let Some(id) = self.entries[i].youtube_id.clone() else {
            return;
        };
        let video = self.entries[i].video;
        if self.catalog_busy {
            self.status("A YouTube task is already running.");
            return;
        }
        let consent = unsafe {
            MessageBoxW(
                self.hwnd,
                wide("Download only content you own or have permission to download. Continue?")
                    .as_ptr(),
                wide("YouTube download").as_ptr(),
                MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
            )
        };
        if consent != IDYES {
            return;
        }
        let Some(dir) = folder(self.hwnd) else { return };
        self.catalog_busy = true;
        self.status("Downloading YouTube media…");
        let hwnd = self.hwnd as usize;
        std::thread::spawn(move || {
            send(
                hwnd,
                Event::Download(catalog::download(&base(), &id, video, &dir)),
            )
        });
    }
    pub(super) fn init_catalog(&mut self) {
        for (id, class, label, style) in [
            (TAB, "BUTTON", "YouTube", 0),
            (SEARCH, "EDIT", "", WS_BORDER | ES_AUTOHSCROLL),
            (FIND, "BUTTON", "Search", 0),
            (RESULTS, "LISTBOX", "", LBS_NOTIFY | WS_BORDER | WS_VSCROLL | LBS_NOINTEGRALHEIGHT),
            (AUDIO, "BUTTON", "Use as audio", 0),
            (VIDEO, "BUTTON", "Use as video", 0),
            (SAVE_AUDIO, "BUTTON", "Download audio", 0),
            (SAVE_VIDEO, "BUTTON", "Download video", 0),
            (INFO, "STATIC", "Search to find videos.", 0),
            (HEADING, "STATIC", "YouTube catalog", 0),
            (HELP, "STATIC", "Search YouTube or paste a video link. Download only content you have permission to use.", 0),
        ] {
            self.add(class, label, style, id);
        }
    }

    pub(super) fn catalog_layout(&self, w: i32, h: i32) {
        unsafe {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW;
            SetWindowPos(
                self.ctl(TAB),
                null_mut(),
                590,
                13,
                90,
                30,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW | SWP_SHOWWINDOW,
            );
            for id in CONTROLS {
                SetWindowPos(
                    self.ctl(id),
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    flags
                        | if self.catalog_open {
                            SWP_SHOWWINDOW
                        } else {
                            SWP_HIDEWINDOW
                        },
                );
            }
            if self.catalog_open {
                let x = 22;
                let width = (w - 44).max(300);
                self.place(HEADING, x, 66, width, 26);
                self.place(HELP, x, 98, width, 24);
                self.place(SEARCH, x, 132, width - 108, 32);
                self.place(FIND, x + width - 96, 132, 96, 32);
                self.place(RESULTS, x, 180, width, (h - 290).max(90));
                let y = (h - 98).max(282);
                for (i, id) in [AUDIO, VIDEO, SAVE_AUDIO, SAVE_VIDEO].iter().enumerate() {
                    self.place(*id, x + i as i32 * 132, y, 124, 32);
                }
                self.place(INFO, x, y + 38, width, 24);
            }
        }
    }

    pub(super) fn open_catalog(&mut self) {
        self.settings_open = false;
        self.catalog_open = true;
        self.layout();
        unsafe {
            SetFocus(self.ctl(SEARCH));
        }
    }

    pub(super) fn catalog_command(&mut self, id: i32, notify: u32) -> bool {
        if id == TAB {
            self.open_catalog();
            return true;
        }
        if !self.catalog_open {
            return false;
        }
        if id == FIND {
            if self.catalog_busy {
                return true;
            }
            let query = get_text(self.ctl(SEARCH)).trim().to_string();
            if query.is_empty() {
                text(self.ctl(INFO), "Enter a search or YouTube link.");
                return true;
            }
            self.catalog_busy = true;
            text(self.ctl(INFO), "Searching YouTube…");
            let hwnd = self.hwnd as usize;
            std::thread::spawn(move || send(hwnd, Event::Search(catalog::search(&base(), &query))));
            return true;
        }
        if [AUDIO, VIDEO, SAVE_AUDIO, SAVE_VIDEO].contains(&id) {
            if self.catalog_busy {
                return true;
            }
            let index = unsafe { SendMessageW(self.ctl(RESULTS), LB_GETCURSEL, 0, 0) };
            let Some(item) = self.catalog_results.get(index as usize).cloned() else {
                text(self.ctl(INFO), "Select a result first.");
                return true;
            };
            let video = id == VIDEO || id == SAVE_VIDEO;
            if id == SAVE_AUDIO || id == SAVE_VIDEO {
                let hwnd = self.hwnd as usize;
                let consent = unsafe {
                    MessageBoxW(self.hwnd,
                    wide("Download only content you own or have permission to download. Continue?").as_ptr(),
                    wide("YouTube download").as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2)
                };
                if consent != IDYES {
                    return true;
                }
                let Some(dir) = folder(self.hwnd) else {
                    return true;
                };
                self.catalog_busy = true;
                text(self.ctl(INFO), "Downloading…");
                std::thread::spawn(move || {
                    send(
                        hwnd,
                        Event::Download(catalog::download(&base(), &item.id, video, &dir)),
                    )
                });
            } else {
                self.add_youtube_item(item, video);
            }
            return true;
        }
        if id == RESULTS && notify == LBN_DBLCLK {
            return self.catalog_command(AUDIO, 0);
        }
        false
    }

    pub(super) fn catalog_event(&mut self, event: Event) {
        if !matches!(event, Event::Resolve(..)) {
            self.catalog_busy = false;
        }
        match event {
            Event::Resolve(mut source, live, fade, transition, request, result) => {
                if request != self.playback_request {
                    return;
                }
                match result {
                    Ok(url) => {
                        source.stream_url = Some(url);
                        self.play_source(source, live, fade, transition);
                    }
                    Err(e) => self.status(&e),
                }
            }
            Event::Search(Ok(items)) => unsafe {
                self.catalog_results = items;
                SendMessageW(self.ctl(RESULTS), LB_RESETCONTENT, 0, 0);
                for item in &self.catalog_results {
                    let label = format!("{}  ·  {}", item.title, item.channel);
                    SendMessageW(
                        self.ctl(RESULTS),
                        LB_ADDSTRING,
                        0,
                        wide(&label).as_ptr() as LPARAM,
                    );
                }
                if !self.catalog_results.is_empty() {
                    SendMessageW(self.ctl(RESULTS), LB_SETCURSEL, 0, 0);
                }
                text(
                    self.ctl(INFO),
                    &format!("{} results", self.catalog_results.len()),
                );
            },
            Event::Download(Ok(path)) => {
                self.add_paths(vec![path]);
                text(
                    self.ctl(INFO),
                    "Download complete and added to the library.",
                );
                self.status("Download complete and added to the library.");
            }
            Event::Search(Err(e)) | Event::Download(Err(e)) => {
                text(self.ctl(INFO), &e);
                self.status(&e);
            }
        }
    }

    fn add_youtube_item(&mut self, item: Item, video: bool) {
        self.cancel_wave();
        self.selected = None;
        self.mode_video = video;
        self.current_playlist = extra::ALL.into();
        self.fill_playlists();
        let index = self
            .entries
            .iter()
            .position(|e| e.youtube_id.as_deref() == Some(&item.id) && e.video == video);
        let index = index.unwrap_or_else(|| {
            self.entries.push(Entry {
                path: PathBuf::from(format!("YouTube {}", item.id)),
                name: item.title,
                video,
                playlists: vec![],
                stream_url: None,
                youtube_id: Some(item.id),
            });
            self.entries.len() - 1
        });
        if !self.visible(&self.entries[index]) {
            text(self.ctl(desktop::QUEUE_SEARCH), "");
            self.queue_query.clear();
        }
        self.save_library();
        self.show_settings(false);
        self.refresh_list();
        let n = self.entries[..index]
            .iter()
            .filter(|e| self.visible(e))
            .count();
        unsafe {
            SendMessageW(self.ctl(203), LB_SETCURSEL, n, 0);
        }
        self.select();
        self.status("YouTube stream selected. Choose Preview or Play direct.");
    }

    pub(super) fn catalog_enter(&mut self) -> bool {
        if self.catalog_open && unsafe { GetFocus() == self.ctl(SEARCH) } {
            self.catalog_command(FIND, 0)
        } else {
            false
        }
    }
}
