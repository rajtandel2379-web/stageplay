use crate::vlc::{self, Vlc};
use std::{
    ffi::{c_void, CString},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
#[path = "ui_catalog.rs"]
mod catalog_ui;
#[path = "ui_desktop.rs"]
mod desktop;
#[path = "ui_extra.rs"]
mod extra;
use extra::{set_theme, theme};

#[allow(non_upper_case_globals)]
const SS_LEFT: u32 = 0;
const SS_BLACKRECT: u32 = 4;
const BS_PUSHBUTTON: u32 = windows_sys::Win32::UI::WindowsAndMessaging::BS_PUSHBUTTON as u32;
const BS_DEFPUSHBUTTON: u32 = windows_sys::Win32::UI::WindowsAndMessaging::BS_DEFPUSHBUTTON as u32;
const LBS_NOTIFY: u32 = windows_sys::Win32::UI::WindowsAndMessaging::LBS_NOTIFY as u32;
const LBS_NOINTEGRALHEIGHT: u32 =
    windows_sys::Win32::UI::WindowsAndMessaging::LBS_NOINTEGRALHEIGHT as u32;
const ES_AUTOHSCROLL: u32 = windows_sys::Win32::UI::WindowsAndMessaging::ES_AUTOHSCROLL as u32;
const ES_NUMBER: u32 = windows_sys::Win32::UI::WindowsAndMessaging::ES_NUMBER as u32;
const CBS_DROPDOWNLIST: u32 = windows_sys::Win32::UI::WindowsAndMessaging::CBS_DROPDOWNLIST as u32;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn text(h: HWND, s: &str) {
    unsafe {
        SetWindowTextW(h, wide(s).as_ptr());
    }
}
fn get_text(h: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(h);
        let mut b = vec![0u16; n as usize + 1];
        GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32);
        String::from_utf16_lossy(&b[..n as usize])
    }
}
pub fn error(s: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(s).as_ptr(),
            wide("StagePlay").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
fn format_time(ms: i64) -> String {
    let m = ms.max(0);
    format!("{:02}:{:02}.{:03}", m / 60000, (m / 1000) % 60, m % 1000)
}
fn parse_time(s: &str) -> Option<i64> {
    let parts: Vec<_> = s.trim().split(':').collect();
    let secs = match parts.as_slice() {
        [s] => s.parse::<f64>().ok()?,
        [m, s] => m.parse::<u64>().ok()? as f64 * 60.0 + s.parse::<f64>().ok()?,
        [h, m, s] => {
            h.parse::<u64>().ok()? as f64 * 3600.0
                + m.parse::<u64>().ok()? as f64 * 60.0
                + s.parse::<f64>().ok()?
        }
        _ => return None,
    };
    if secs.is_finite() && (0.0..=604800.0).contains(&secs) {
        Some((secs * 1000.0).round() as i64)
    } else {
        None
    }
}
const BINS: usize = 8192;
struct WaveData {
    peaks: Mutex<Vec<f32>>,
    frames: AtomicU64,
    length: AtomicI64,
    cancel: AtomicBool,
}
impl WaveData {
    fn new() -> Self {
        Self {
            peaks: Mutex::new(vec![0.0; BINS]),
            frames: AtomicU64::new(0),
            length: AtomicI64::new(0),
            cancel: AtomicBool::new(false),
        }
    }
}
unsafe extern "C" fn wave_audio(data: *mut c_void, samples: *const c_void, count: u32, _: i64) {
    if data.is_null() || samples.is_null() {
        return;
    }
    let w = &*(data as *const WaveData);
    let start = w.frames.fetch_add(count as u64, Ordering::Relaxed);
    let length = w.length.load(Ordering::Relaxed);
    if length <= 0 || w.cancel.load(Ordering::Relaxed) {
        return;
    }
    let total = (length as u64).saturating_mul(44100) / 1000;
    if total == 0 {
        return;
    }
    let pcm = std::slice::from_raw_parts(samples as *const i16, count as usize * 2);
    if let Ok(mut peaks) = w.peaks.lock() {
        for (i, pair) in pcm.chunks_exact(2).enumerate().step_by(16) {
            let bin = ((start + i as u64).saturating_mul(BINS as u64) / total) as usize;
            if bin < BINS {
                peaks[bin] = peaks[bin].max(
                    (pair[0] as f32 / 32768.0)
                        .abs()
                        .max((pair[1] as f32 / 32768.0).abs()),
                );
            }
        }
    }
}
fn decode_wave_vlc(v: Arc<Vlc>, path: PathBuf, thread_w: Arc<WaveData>) {
    unsafe {
        let inst = (v.libvlc_new)(0, null());
        if inst.is_null() {
            return;
        }
        if let Ok(p) = vlc::make_player(&v, inst, &path, None, false) {
            (v.libvlc_audio_set_callbacks)(
                p,
                Some(wave_audio),
                None,
                None,
                None,
                None,
                Arc::as_ptr(&thread_w) as _,
            );
            (v.libvlc_audio_set_format)(p, b"s16l\0".as_ptr() as _, 44100, 2);
            if (v.libvlc_media_player_play)(p) == 0 {
                (v.libvlc_media_player_set_rate)(p, 2.0);
                let start = Instant::now();
                loop {
                    let len = (v.libvlc_media_player_get_length)(p);
                    if len > 0 {
                        thread_w.length.store(len, Ordering::Relaxed);
                    }
                    let state = (v.libvlc_media_player_get_state)(p);
                    if thread_w.cancel.load(Ordering::Relaxed)
                        || state == 6
                        || state == 7
                        || start.elapsed().as_secs() > 21600
                    {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
            (v.libvlc_media_player_stop)(p);
            (v.libvlc_media_player_release)(p);
        }
        (v.libvlc_release)(inst);
    }
}

fn ffmpeg_path() -> Option<PathBuf> {
    let base = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [
        base.join("ffmpeg/ffmpeg.exe"),
        base.join("../../vendor/ffmpeg/package/ffmpeg.exe"),
        base.join("../../../vendor/ffmpeg/package/ffmpeg.exe"),
        base.join("vendor/ffmpeg/package/ffmpeg.exe"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}
fn wave_cache(path: &Path) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let meta = std::fs::metadata(path).ok()?;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    "stageplay-wave-v4".hash(&mut hash);
    path.hash(&mut hash);
    meta.len().hash(&mut hash);
    meta.modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos()
        .hash(&mut hash);
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("StagePlay/wave-cache");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join(format!("{:016x}.wave", hash.finish())))
}
fn read_wave_cache(path: &Path, w: &WaveData) -> Option<()> {
    let b = std::fs::read(path).ok()?;
    if b.len() != 8 + BINS * 4 {
        return None;
    }
    let len = i64::from_le_bytes(b[..8].try_into().ok()?);
    if len <= 0 {
        return None;
    }
    let mut peaks = w.peaks.lock().ok()?;
    for (p, bytes) in peaks.iter_mut().zip(b[8..].chunks_exact(4)) {
        let value = f32::from_le_bytes(bytes.try_into().ok()?);
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return None;
        }
        *p = value;
    }
    w.length.store(len, Ordering::Relaxed);
    Some(())
}
fn fast_wave(exe: &Path, path: &Path, w: &WaveData) -> Option<()> {
    use std::{
        io::Read,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let mut probe = Command::new(exe);
    let info = probe
        .args(["-hide_banner", "-i"])
        .arg(path)
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let log = String::from_utf8_lossy(&info.stderr);
    let duration = log.split("Duration: ").nth(1)?.split(',').next()?.trim();
    let len = parse_time(duration)?;
    if len <= 0 {
        return None;
    }
    w.length.store(len, Ordering::Relaxed);
    let mut child = Command::new(exe)
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args([
            "-map", "0:a:0", "-vn", "-ac", "2", "-ar", "8000", "-f", "s16le", "pipe:1",
        ])
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut pipe = child.stdout.take()?;
    let mut buf = [0u8; 32772];
    let mut frame = 0u64;
    let mut carry = 0usize;
    let total = (len as u64).saturating_mul(8000) / 1000;
    loop {
        if w.cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        let n = match pipe.read(&mut buf[carry..]) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        };
        let mut peaks = w.peaks.lock().ok()?;
        let end = carry + n;
        let complete = end - end % 4;
        for pair in buf[..complete].chunks_exact(4) {
            let value = (i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0)
                .abs()
                .max((i16::from_le_bytes([pair[2], pair[3]]) as f32 / 32768.0).abs());
            let bin = (frame.saturating_mul(BINS as u64) / total.max(1)) as usize;
            if bin < BINS {
                peaks[bin] = peaks[bin].max(value);
            }
            frame += 1;
        }
        carry = end - complete;
        buf.copy_within(complete..end, 0);
        w.frames.store(frame, Ordering::Relaxed);
    }
    if child.wait().ok()?.success() && frame > 0 {
        Some(())
    } else {
        None
    }
}
fn start_wave(v: Arc<Vlc>, path: PathBuf) -> Arc<WaveData> {
    let w = Arc::new(WaveData::new());
    let work = w.clone();
    std::thread::spawn(move || {
        let cache = wave_cache(&path);
        if cache
            .as_ref()
            .and_then(|p| read_wave_cache(p, &work))
            .is_some()
        {
            return;
        }
        if let Some(exe) = ffmpeg_path() {
            if fast_wave(&exe, &path, &work).is_some() {
                if let Some(p) = cache {
                    if let Ok(peaks) = work.peaks.lock() {
                        let mut bytes = work.length.load(Ordering::Relaxed).to_le_bytes().to_vec();
                        for p in peaks.iter() {
                            bytes.extend_from_slice(&p.to_le_bytes());
                        }
                        let _ = std::fs::write(p, bytes);
                    }
                }
                return;
            }
        }
        if !work.cancel.load(Ordering::Relaxed) {
            if let Ok(mut peaks) = work.peaks.lock() {
                peaks.fill(0.0);
            }
            work.frames.store(0, Ordering::Relaxed);
            decode_wave_vlc(v, path, work);
        }
    });
    w
}

const ID_ADD: i32 = 101;
const ID_AUDIO: i32 = 102;
const ID_VIDEO: i32 = 103;
const ID_PREVIEW: i32 = 104;
const ID_LIVE: i32 = 105;
const ID_STOP: i32 = 106;
const ID_PSTOP: i32 = 107;
const ID_SETTINGS: i32 = 108;
const ID_SAVE: i32 = 109;
const ID_LOAD: i32 = 110;
const ID_APPLY: i32 = 111;
const ID_CLEAR: i32 = 112;
const ID_PAUSE: i32 = 113;
const WM_WAVESEEK: u32 = WM_APP + 1;
const WM_LIVESEEK: u32 = WM_APP + 6;
const LIVE_SEEK: i32 = 224;
const PLAY_FADE: i32 = 225;
const STOP_FADE: i32 = 226;
const TRANSITION: i32 = 227;
const LIVE_VOLUME: i32 = 228;
const PREVIEW_VOLUME: i32 = 229;
struct Settings {
    queue_width: i32,
    theme: usize,
    master: i32,
    text_controls: bool,
    live_device: String,
    preview_device: String,
    monitor: usize,
    controller: usize,
    fade_in: i64,
    fade_out: i64,
    volume: i32,
    preview_volume: i32,
    keys: [u32; 4],
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            queue_width: 300,
            theme: 0,
            master: 100,
            text_controls: false,
            live_device: String::new(),
            preview_device: String::new(),
            monitor: 1,
            controller: 0,
            fade_in: 0,
            fade_out: 500,
            volume: 100,
            preview_volume: 100,
            keys: [32, 67, 83, 88],
        }
    }
}
impl Settings {
    fn read(path: &Path) -> Self {
        let mut s = Self::default();
        if let Ok(t) = std::fs::read_to_string(path) {
            for line in t.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    match k {
                        "queue_width" => {
                            s.queue_width = v.parse::<i32>().unwrap_or(300).clamp(190, 900)
                        }
                        "theme" => s.theme = v.parse::<usize>().unwrap_or(0).min(3),
                        "master" => s.master = v.parse::<i32>().unwrap_or(100).clamp(0, 100),
                        "text_controls" => s.text_controls = v == "1",
                        "live" => s.live_device = v.into(),
                        "preview" => s.preview_device = v.into(),
                        "monitor" => s.monitor = v.parse().unwrap_or(1),
                        "controller" => s.controller = v.parse().unwrap_or(0),
                        "fade_in" => s.fade_in = v.parse::<i64>().unwrap_or(0).clamp(0, 30000),
                        "fade_out" => s.fade_out = v.parse::<i64>().unwrap_or(500).clamp(0, 30000),
                        "volume" => s.volume = v.parse::<i32>().unwrap_or(100).clamp(0, 100),
                        "preview_volume" => {
                            s.preview_volume = v.parse::<i32>().unwrap_or(100).clamp(0, 100)
                        }
                        "keys" => {
                            let a: Vec<_> =
                                v.split(',').filter_map(|x| x.parse::<u32>().ok()).collect();
                            if a.len() == 4 {
                                s.keys.copy_from_slice(&a)
                            }
                        }
                        _ => (),
                    }
                }
            }
        }
        s
    }
    fn write(&self, path: &Path) -> std::io::Result<()> {
        let data=format!("live={}\npreview={}\nmonitor={}\ncontroller={}\nfade_in={}\nfade_out={}\nvolume={}\nkeys={},{},{},{}\n",self.live_device,self.preview_device,self.monitor,self.controller,self.fade_in,self.fade_out,self.volume,self.keys[0],self.keys[1],self.keys[2],self.keys[3]);
        std::fs::write(
            path,
            format!(
                "theme={}\nmaster={}\ntext_controls={}\npreview_volume={}\nqueue_width={}\n{}",
                self.theme,
                self.master,
                self.text_controls as u8,
                self.preview_volume,
                self.queue_width,
                data
            ),
        )
    }
}
struct Entry {
    path: PathBuf,
    video: bool,
    name: String,
    playlists: Vec<String>,
    stream_url: Option<String>,
    youtube_id: Option<String>,
}
#[derive(Clone)]
struct PlaybackSource {
    path: PathBuf,
    name: String,
    video: bool,
    stream_url: Option<String>,
    youtube_id: Option<String>,
    wave: Option<Arc<WaveData>>,
    cue: i64,
}
struct State {
    hwnd: HWND,
    v: Arc<Vlc>,
    inst: *mut c_void,
    probe: *mut c_void,
    live: *mut c_void,
    preview: *mut c_void,
    output: HWND,
    controls: Vec<(i32, HWND)>,
    settings_controls: Vec<HWND>,
    font: HFONT,
    bg: HBRUSH,
    panel: HBRUSH,
    settings: Settings,
    settings_path: PathBuf,
    devices: Vec<(String, String)>,
    monitors: Vec<RECT>,
    entries: Vec<Entry>,
    mode_video: bool,
    selected: Option<usize>,
    wave: Option<Arc<WaveData>>,
    cue: i64,
    live_name: String,
    live_video: bool,
    live_device: String,
    pending_live: Option<i64>,
    pending_preview: Option<i64>,
    live_started: Option<Instant>,
    fade_stop: Option<Instant>,
    settings_open: bool,
    playlists: Vec<String>,
    current_playlist: String,
    library_path: PathBuf,
    toast_until: std::cell::Cell<Option<Instant>>,
    update: Option<crate::update::Release>,
    checking_update: bool,
    retired_brushes: Vec<HBRUSH>,
    last_wave_frames: u64,
    last_wave_length: i64,
    live_wave: Option<Arc<WaveData>>,
    preview_wave: Option<Arc<WaveData>>,
    meter_levels: [Option<f32>; 3],
    meter_gains: [i32; 3],
    live_gain: i32,
    outgoing: Option<(*mut c_void, Option<Instant>, i32, i64)>,
    outgoing_wave: Option<Arc<WaveData>>,
    outgoing_gain: i32,
    live_fade_in: i64,
    fade_stop_gain: i32,
    last_seek_pixel: i32,
    preview_gain: Option<i32>,
    catalog_open: bool,
    catalog_busy: bool,
    catalog_results: Vec<crate::catalog::Item>,
    toast_window: HWND,
    mini: HWND,
    queue_window: HWND,
    queue_width: i32,
    queue_undocked: bool,
    last_live: Option<PlaybackSource>,
    last_preview: Option<PlaybackSource>,
    preview_name: String,
    playback_request: u64,
    queue_collapsed: bool,
    queue_query: String,
}
fn monitor_list() -> Vec<RECT> {
    unsafe extern "system" fn cb(_: HMONITOR, _: HDC, r: *mut RECT, data: LPARAM) -> BOOL {
        if !r.is_null() {
            (*(data as *mut Vec<RECT>)).push(*r);
        }
        1
    }
    let mut v = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(cb), &mut v as *mut _ as LPARAM);
    }
    v
}
unsafe fn child(parent: HWND, class: &str, label: &str, style: u32, id: i32, font: HFONT) -> HWND {
    let style = if class == "BUTTON" {
        0x0000000b | WS_TABSTOP
    } else if matches!(class, "EDIT" | "LISTBOX" | "COMBOBOX" | "StagePlayKnob") {
        style | WS_TABSTOP
    } else {
        style
    };
    let h = CreateWindowExW(
        0,
        wide(class).as_ptr(),
        wide(label).as_ptr(),
        WS_CHILD | WS_CLIPSIBLINGS | style,
        0,
        0,
        10,
        10,
        parent,
        id as usize as HMENU,
        GetModuleHandleW(null()),
        null(),
    );
    if !h.is_null() {
        SendMessageW(h, WM_SETFONT, font as usize, 1);
    }
    h
}
impl State {
    fn ctl(&self, id: i32) -> HWND {
        self.controls
            .iter()
            .find(|x| x.0 == id)
            .map(|x| x.1)
            .unwrap_or(null_mut())
    }
    fn add(&mut self, class: &str, label: &str, style: u32, id: i32) {
        unsafe {
            let h = child(self.hwnd, class, label, style, id, self.font);
            self.controls.push((id, h));
        }
    }
    fn place(&self, id: i32, x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            SetWindowPos(
                self.ctl(id),
                null_mut(),
                x,
                y,
                w.max(1),
                h.max(1),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
            );
        }
    }
    fn init_controls(&mut self) {
        self.add("StagePlayLogo", "", 0, extra::LOGO);
        self.add("STATIC", "StagePlay", 0, 201);
        self.add("STATIC", "by Raj Tandel", 0, 221);
        self.add("BUTTON", "Audio", BS_PUSHBUTTON, ID_AUDIO);
        self.add("BUTTON", "Video", BS_PUSHBUTTON, ID_VIDEO);
        self.add("BUTTON", "Add files", BS_PUSHBUTTON, ID_ADD);
        self.add("BUTTON", "⚙", BS_PUSHBUTTON, ID_SETTINGS);
        self.add("BUTTON", "Player", BS_PUSHBUTTON, 217);
        self.add("BUTTON", "About", BS_PUSHBUTTON, 218);
        self.add("BUTTON", "Check updates", BS_PUSHBUTTON, 219);
        self.add("BUTTON", "GitHub", BS_PUSHBUTTON, 220);
        self.add("BUTTON", "Mini", BS_PUSHBUTTON, desktop::MINI_SHOW);
        self.add("BUTTON", "Queue", BS_PUSHBUTTON, desktop::QUEUE_TOGGLE);
        self.add("BUTTON", "Float", BS_PUSHBUTTON, desktop::QUEUE_DOCK);
        self.add(
            "EDIT",
            "",
            WS_BORDER | ES_AUTOHSCROLL | WS_TABSTOP,
            desktop::QUEUE_SEARCH,
        );
        unsafe {
            SendMessageW(
                self.ctl(desktop::QUEUE_SEARCH),
                0x1501,
                1,
                wide("Search queue…").as_ptr() as LPARAM,
            );
        }
        self.add("StagePlaySplitter", "", 0, desktop::SPLITTER);
        self.add("BUTTON", "Folder", BS_PUSHBUTTON, extra::FOLDER);
        self.add(
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST | WS_VSCROLL,
            extra::PLAYLIST,
        );
        self.add("BUTTON", "+", BS_PUSHBUTTON, extra::NEW_PLAYLIST);
        self.add("StagePlayKnob", "", 0, extra::MASTER);
        self.add("StagePlayKnob", "", 0, LIVE_VOLUME);
        self.add("StagePlayKnob", "", 0, PREVIEW_VOLUME);
        self.add("STATIC", "Live", 0, 230);
        self.add("STATIC", "Preview", 0, 231);
        self.add("StagePlaySeek", "", 0, LIVE_SEEK);
        self.add("StagePlayMeters", "", 0, 222);
        self.add("STATIC", "Estimated peaks · dBFS / gain dB", 0, 223);
        self.add("STATIC", "Master", 0, 405);
        unsafe {
            extra::set_knob(self.ctl(extra::MASTER), self.settings.master);
        }
        self.add("STATIC", "MEDIA QUEUE", 0, 202);
        self.add(
            "LISTBOX",
            "",
            LBS_NOTIFY | WS_BORDER | WS_VSCROLL | LBS_NOINTEGRALHEIGHT | 0x0010 | 0x0040,
            203,
        );
        unsafe {
            SendMessageW(self.ctl(203), LB_SETITEMHEIGHT, 0, 44);
        }
        self.add("BUTTON", "Remove", BS_PUSHBUTTON, ID_CLEAR);
        self.add("STATIC", "CUE / PREVIEW", 0, 204);
        self.add("STATIC", "Select a file to prepare it.", SS_LEFT, 205);
        self.add(
            "STATIC",
            "Video preview opens in Mini player",
            0x0001 | 0x0200,
            206,
        );
        self.add("StagePlayWave", "", 0, 207);
        self.add("STATIC", "Start time", 0, 208);
        self.add("EDIT", "00:00.000", WS_BORDER | ES_AUTOHSCROLL, 209);
        self.add("BUTTON", "Preview", BS_PUSHBUTTON, ID_PREVIEW);
        self.add("BUTTON", "Stop preview", BS_PUSHBUTTON, ID_PSTOP);
        self.add("BUTTON", "Play direct", BS_DEFPUSHBUTTON, ID_LIVE);
        self.add("BUTTON", "Stop direct", BS_PUSHBUTTON, ID_STOP);
        self.add("BUTTON", "Fade in", BS_PUSHBUTTON, PLAY_FADE);
        self.add("BUTTON", "Fade out", BS_PUSHBUTTON, STOP_FADE);
        self.add("BUTTON", "Crossfade", BS_PUSHBUTTON, TRANSITION);
        self.add("BUTTON", "Pause live", BS_PUSHBUTTON, ID_PAUSE);
        self.add("STATIC", "LIVE OUTPUT", 0, 210);
        self.add("STATIC", "Idle", 0, 211);
        self.add("STATIC", "Ready", SS_LEFT, 212);
        self.add("STATIC", "", 0, 213);
        for (id, label, class, style) in [
            (301, "OUTPUT SETTINGS", "STATIC", 0),
            (302, "Live audio device", "STATIC", 0),
            (303, "", "COMBOBOX", CBS_DROPDOWNLIST | WS_VSCROLL),
            (304, "Preview audio device", "STATIC", 0),
            (305, "", "COMBOBOX", CBS_DROPDOWNLIST | WS_VSCROLL),
            (306, "Video output display", "STATIC", 0),
            (307, "", "COMBOBOX", CBS_DROPDOWNLIST | WS_VSCROLL),
            (308, "Fade in (ms)", "STATIC", 0),
            (309, "", "EDIT", WS_BORDER | ES_NUMBER),
            (310, "Fade out (ms)", "STATIC", 0),
            (311, "", "EDIT", WS_BORDER | ES_NUMBER),
            (312, "Live volume (%)", "STATIC", 0),
            (313, "", "EDIT", WS_BORDER | ES_NUMBER),
            (
                314,
                "Shortcuts: Live / Preview / Stop / Stop all",
                "STATIC",
                0,
            ),
            (315, "", "EDIT", WS_BORDER | ES_AUTOHSCROLL),
            (316, "Controller display", "STATIC", 0),
            (317, "", "COMBOBOX", CBS_DROPDOWNLIST | WS_VSCROLL),
            (319, "Color theme", "STATIC", 0),
            (extra::THEME, "", "COMBOBOX", CBS_DROPDOWNLIST | WS_VSCROLL),
            (
                extra::TEXTMODE,
                "Use text values",
                "BUTTON",
                BS_PUSHBUTTON as u32,
            ),
            (extra::FADEIN, "", "StagePlayKnob", 0),
            (extra::FADEOUT, "", "StagePlayKnob", 0),
            (extra::VOLUME, "", "StagePlayKnob", 0),
            (321, "", "EDIT", WS_BORDER | ES_NUMBER),
            (406, "", "StagePlayKnob", 0),
            (407, "Master volume", "STATIC", 0),
            (ID_APPLY, "Apply settings", "BUTTON", BS_PUSHBUTTON as u32),
            (ID_SAVE, "Save preset", "BUTTON", BS_PUSHBUTTON as u32),
            (ID_LOAD, "Load preset", "BUTTON", BS_PUSHBUTTON as u32),
        ] {
            self.add(class, label, style, id);
            self.settings_controls.push(self.ctl(id));
        }
        self.init_catalog();
        self.fill_settings();
        self.fill_playlists();
        self.show_settings(false);
    }
    fn fill_settings(&self) {
        unsafe {
            SendMessageW(self.ctl(extra::THEME), CB_RESETCONTENT, 0, 0);
            for name in extra::THEME_NAMES {
                SendMessageW(
                    self.ctl(extra::THEME),
                    CB_ADDSTRING,
                    0,
                    wide(name).as_ptr() as LPARAM,
                );
            }
            SendMessageW(self.ctl(extra::THEME), CB_SETCURSEL, self.settings.theme, 0);
            extra::set_knob(self.ctl(extra::FADEIN), self.settings.fade_in as i32);
            extra::set_knob(self.ctl(extra::FADEOUT), self.settings.fade_out as i32);
            extra::set_knob(self.ctl(extra::VOLUME), self.settings.volume);
            extra::set_knob(self.ctl(extra::MASTER), self.settings.master);
            extra::set_knob(self.ctl(LIVE_VOLUME), self.settings.volume);
            extra::set_knob(self.ctl(PREVIEW_VOLUME), self.settings.preview_volume);
            extra::set_knob(self.ctl(406), self.settings.master);
            text(self.ctl(321), &self.settings.master.to_string());
            text(
                self.ctl(extra::TEXTMODE),
                if self.settings.text_controls {
                    "Use knobs"
                } else {
                    "Use text values"
                },
            );
            for id in [303, 305, 307, 317] {
                SendMessageW(self.ctl(id), CB_RESETCONTENT, 0, 0);
            }
            for (_, name) in &self.devices {
                for id in [303, 305] {
                    SendMessageW(self.ctl(id), CB_ADDSTRING, 0, wide(name).as_ptr() as LPARAM);
                }
            }
            for (i, r) in self.monitors.iter().enumerate() {
                for id in [307, 317] {
                    SendMessageW(
                        self.ctl(id),
                        CB_ADDSTRING,
                        0,
                        wide(&format!(
                            "Display {}  ({} × {})",
                            i + 1,
                            r.right - r.left,
                            r.bottom - r.top
                        ))
                        .as_ptr() as LPARAM,
                    );
                }
            }
            let find = |id: &str| self.devices.iter().position(|d| d.0 == id).unwrap_or(0);
            SendMessageW(
                self.ctl(303),
                CB_SETCURSEL,
                find(&self.settings.live_device),
                0,
            );
            SendMessageW(
                self.ctl(305),
                CB_SETCURSEL,
                find(&self.settings.preview_device),
                0,
            );
            SendMessageW(
                self.ctl(307),
                CB_SETCURSEL,
                self.settings
                    .monitor
                    .min(self.monitors.len().saturating_sub(1)),
                0,
            );
            SendMessageW(
                self.ctl(317),
                CB_SETCURSEL,
                self.settings
                    .controller
                    .min(self.monitors.len().saturating_sub(1)),
                0,
            );
            text(self.ctl(309), &self.settings.fade_in.to_string());
            text(self.ctl(311), &self.settings.fade_out.to_string());
            text(self.ctl(313), &self.settings.volume.to_string());
            text(
                self.ctl(315),
                &self
                    .settings
                    .keys
                    .iter()
                    .map(|k| {
                        if *k == 32 {
                            "Space".into()
                        } else {
                            char::from_u32(*k).unwrap_or('?').to_string()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
    }
    fn show_settings(&mut self, show: bool) {
        self.settings_open = show;
        self.catalog_open = false;
        self.layout();
        unsafe {
            InvalidateRect(self.ctl(ID_SETTINGS), null(), 1);
            InvalidateRect(self.ctl(217), null(), 1);
        }
    }
    fn layout(&self) {
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut r);
            let (w, h) = (r.right, r.bottom);
            let show = |id: i32, yes: bool| {
                SetWindowPos(
                    self.ctl(id),
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE
                        | SWP_NOSIZE
                        | SWP_NOZORDER
                        | SWP_NOACTIVATE
                        | SWP_NOREDRAW
                        | if yes { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW },
                );
            };
            self.place(extra::LOGO, 14, 7, 42, 42);
            self.place(201, 60, 2, 122, 29);
            self.place(221, 60, 31, 122, 19);
            self.place(217, 190, 13, 72, 30);
            self.place(ID_SETTINGS, 268, 13, 38, 30);
            self.place(218, 318, 13, 68, 30);
            self.place(219, 392, 13, 120, 30);
            self.place(220, 518, 13, 66, 30);
            self.place(desktop::MINI_SHOW, 686, 13, 64, 30);
            show(desktop::MINI_SHOW, true);
            for id in [extra::LOGO, 201, 221, 217, ID_SETTINGS, 212, 218, 219, 220] {
                show(id, true);
            }
            self.place(212, 18, h - 26, w - 36, 20);
            let player_ids = [
                ID_AUDIO,
                ID_VIDEO,
                ID_ADD,
                extra::FOLDER,
                202,
                203,
                ID_CLEAR,
                extra::PLAYLIST,
                extra::NEW_PLAYLIST,
                204,
                205,
                206,
                207,
                208,
                209,
                ID_PREVIEW,
                ID_PSTOP,
                ID_LIVE,
                ID_STOP,
                ID_PAUSE,
                210,
                211,
                213,
                extra::MASTER,
                405,
                222,
                223,
                LIVE_SEEK,
                PLAY_FADE,
                STOP_FADE,
                TRANSITION,
                LIVE_VOLUME,
                PREVIEW_VOLUME,
                230,
                231,
                desktop::QUEUE_TOGGLE,
                desktop::QUEUE_DOCK,
                desktop::SPLITTER,
            ];
            for id in player_ids {
                show(id, !self.settings_open && !self.catalog_open);
            }
            for id in [
                301,
                302,
                303,
                304,
                305,
                306,
                307,
                308,
                309,
                310,
                311,
                312,
                313,
                314,
                315,
                316,
                317,
                319,
                extra::THEME,
                extra::TEXTMODE,
                extra::FADEIN,
                extra::FADEOUT,
                extra::VOLUME,
                321,
                406,
                407,
                ID_APPLY,
                ID_SAVE,
                ID_LOAD,
            ] {
                show(id, self.settings_open);
            }
            self.catalog_layout(w, h);
            for id in desktop::QUEUE_IDS {
                show(
                    id,
                    (self.queue_undocked && !self.queue_collapsed)
                        || (!self.queue_undocked
                            && !self.settings_open
                            && !self.catalog_open
                            && !self.queue_collapsed),
                );
            }
            show(
                desktop::QUEUE_DOCK,
                (self.queue_undocked && !self.queue_collapsed)
                    || (!self.queue_undocked
                        && !self.settings_open
                        && !self.catalog_open
                        && !self.queue_collapsed),
            );
            show(
                desktop::SPLITTER,
                !self.settings_open
                    && !self.catalog_open
                    && !self.queue_undocked
                    && !self.queue_collapsed,
            );
            self.queue_layout();
            if self.settings_open {
                let lx = 26;
                let rx = (w * 51 / 100).max(400);
                self.place(301, lx, 64, w - 52, 28);
                for (i, (a, b)) in [
                    (302, 303),
                    (304, 305),
                    (306, 307),
                    (316, 317),
                    (319, extra::THEME),
                ]
                .iter()
                .enumerate()
                {
                    let y = 104 + i as i32 * 40;
                    self.place(*a, lx, y, 148, 25);
                    self.place(*b, lx + 150, y, (rx - lx - 166).max(120), 170);
                }
                self.place(314, lx, 314, 360, 24);
                self.place(315, lx, 341, 310, 28);
                self.place(extra::TEXTMODE, rx, 64, 132, 30);
                for (i, (label, knob, edit)) in [
                    (308, extra::FADEIN, 309),
                    (310, extra::FADEOUT, 311),
                    (312, extra::VOLUME, 313),
                    (407, 406, 321),
                ]
                .iter()
                .enumerate()
                {
                    let col = i as i32 % 2;
                    let row = i as i32 / 2;
                    let x = rx + col * ((w - rx - 24) / 2);
                    let y = 110 + row * 142;
                    let cw = ((w - rx - 24) / 2).max(90);
                    self.place(*label, x, y, cw, 24);
                    self.place(*knob, x, y + 24, cw.min(110), 108);
                    self.place(*edit, x, y + 35, cw.min(120), 28);
                    show(*knob, !self.settings.text_controls);
                    show(*edit, self.settings.text_controls);
                }
                self.place(ID_APPLY, lx, 400, 108, 32);
                self.place(ID_SAVE, lx + 116, 400, 100, 32);
                self.place(ID_LOAD, lx + 224, 400, 100, 32);
                RedrawWindow(
                    self.hwnd,
                    null(),
                    null_mut(),
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
                );
                return;
            }
            if self.catalog_open {
                RedrawWindow(
                    self.hwnd,
                    null(),
                    null_mut(),
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
                );
                return;
            }
            self.place(ID_AUDIO, 18, 61, 66, 30);
            self.place(ID_VIDEO, 90, 61, 66, 30);
            self.place(ID_ADD, 166, 61, 92, 30);
            self.place(extra::FOLDER, 264, 61, 78, 30);
            self.place(desktop::QUEUE_TOGGLE, 350, 61, 78, 30);
            let left = self.queue_width.clamp(190, (w - 440).max(190));
            let docked = !self.queue_undocked && !self.queue_collapsed;
            let x = if docked { left + 30 } else { 18 };
            let right = (w - x - 18).max(260);
            if docked {
                self.place(202, 18, 102, left - 76, 22);
                self.place(desktop::QUEUE_DOCK, left - 58, 100, 60, 27);
                self.place(extra::PLAYLIST, 18, 132, left - 48, 160);
                self.place(extra::NEW_PLAYLIST, left - 24, 132, 36, 28);
                self.place(desktop::QUEUE_SEARCH, 18, 168, left - 12, 28);
                self.place(203, 18, 204, left - 12, h - 279);
                self.place(ID_CLEAR, 18, h - 66, 90, 28);
                self.place(desktop::SPLITTER, left + 12, 102, 6, h - 150);
            }
            self.place(204, x, 102, right - 140, 22);
            self.place(213, x + right - 140, 102, 140, 22);
            self.place(205, x, 126, right, 24);
            let vh = if self.mode_video {
                ((h - 490) / 2).clamp(50, 200)
            } else {
                0
            };
            self.place(206, x, 156, right, vh.max(1));
            show(206, self.mode_video);
            let wy = if self.mode_video { 162 + vh } else { 156 };
            let wh = if self.mode_video { 42 } else { 85 };
            self.place(207, x, wy, right, wh);
            let y = wy + wh + 8;
            self.place(208, x, y + 4, 68, 24);
            self.place(209, x + 72, y, 102, 28);
            self.place(ID_PREVIEW, x + 182, y, 78, 30);
            self.place(ID_PSTOP, x + 266, y, 94, 30);
            let by = y + 36;
            let bw = ((right - 20) / 5).clamp(62, 110);
            for (i, id) in [ID_LIVE, PLAY_FADE, ID_STOP, STOP_FADE, TRANSITION]
                .iter()
                .enumerate()
            {
                self.place(*id, x + i as i32 * (bw + 4), by, bw, 30);
            }
            self.place(210, x, by + 35, 95, 20);
            self.place(ID_PAUSE, x + right - 95, by + 34, 95, 25);
            self.place(211, x, by + 57, right - 100, 21);
            self.place(LIVE_SEEK, x, by + 80, right, 24);
            let bottom = (by + 108).max(h - 160);
            for (i, (label, knob)) in [
                (405, extra::MASTER),
                (230, LIVE_VOLUME),
                (231, PREVIEW_VOLUME),
            ]
            .iter()
            .enumerate()
            {
                let kx = x + i as i32 * 60;
                self.place(*label, kx, bottom, 60, 18);
                self.place(*knob, kx, bottom + 18, 58, 64);
            }
            self.place(223, x + 184, bottom, right - 184, 20);
            self.place(222, x + 184, bottom + 22, right - 184, 90);
            RedrawWindow(
                self.hwnd,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }
    }
    fn status(&self, s: &str) {
        text(self.ctl(212), s);
        self.toast(s);
    }
    fn refresh_list(&self) {
        unsafe {
            SendMessageW(self.ctl(203), LB_RESETCONTENT, 0, 0);
            for e in self.entries.iter().filter(|e| self.visible(e)) {
                let name = &e.name;
                SendMessageW(
                    self.ctl(203),
                    LB_ADDSTRING,
                    0,
                    wide(&name).as_ptr() as LPARAM,
                );
            }
            if let Some(i) = self.selected {
                if let Some(e) = self.entries.get(i) {
                    if self.visible(e) {
                        let n = self.entries[..i].iter().filter(|e| self.visible(e)).count();
                        SendMessageW(self.ctl(203), LB_SETCURSEL, n, 0);
                    }
                }
            }
        }
    }
    fn select(&mut self) {
        let n = unsafe { SendMessageW(self.ctl(203), LB_GETCURSEL, 0, 0) };
        if n < 0 {
            return;
        }
        let idx = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| self.visible(e))
            .nth(n as usize)
            .map(|(i, _)| i);
        if idx == self.selected {
            return;
        }
        self.cancel_wave();
        self.selected = idx;
        self.cue = 0;
        text(self.ctl(209), "00:00.000");
        if let Some(i) = idx {
            let p = self.entries[i].path.clone();
            if self.entries[i].youtube_id.is_some() {
                text(
                    self.ctl(205),
                    &format!(
                        "STREAMING FROM YOUTUBE · NOT DOWNLOADED  |  {}",
                        self.entries[i].name
                    ),
                );
            } else {
                text(self.ctl(205), &self.entries[i].name);
            }
            if self.entries[i].youtube_id.is_none() {
                self.wave = Some(start_wave(self.v.clone(), p));
                self.status("Preparing waveform");
            } else {
                self.status("YouTube stream selected.");
            }
        }
    }
    fn stop_preview(&mut self) {
        unsafe {
            if !self.preview.is_null() {
                (self.v.libvlc_media_player_stop)(self.preview);
                (self.v.libvlc_media_player_release)(self.preview);
                self.preview = null_mut();
            }
            self.pending_preview = None;
            self.preview_wave = None;
        }
    }
    fn stop_live_now(&mut self) {
        unsafe {
            self.stop_outgoing();
            if !self.live.is_null() {
                (self.v.libvlc_media_player_stop)(self.live);
                (self.v.libvlc_media_player_release)(self.live);
                self.live = null_mut();
            }
            if !self.output.is_null() {
                ShowWindow(self.output, SW_HIDE);
            }
            self.pending_live = None;
            self.live_started = None;
            self.fade_stop = None;
            self.live_name.clear();
            self.live_wave = None;
            self.live_gain = 0;
            text(self.ctl(211), "Idle");
        }
    }
    fn stop_outgoing(&mut self) {
        if let Some((p, _, _, _)) = self.outgoing.take() {
            unsafe {
                (self.v.libvlc_media_player_stop)(p);
                (self.v.libvlc_media_player_release)(p);
            }
        }
        self.outgoing_wave = None;
        self.outgoing_gain = 0;
    }
    fn cue_value(&self) -> Option<i64> {
        let t = parse_time(&get_text(self.ctl(209)));
        if t.is_none() {
            self.status("Enter a valid time, such as 01:23.500.");
        }
        t
    }
    fn set_device(&self, p: *mut c_void, id: &str) {
        if let Ok(c) = CString::new(id) {
            if !id.is_empty() {
                unsafe {
                    (self.v.libvlc_audio_output_device_set)(p, null(), c.as_ptr());
                }
            }
        }
    }
    fn play(&mut self, live: bool) {
        self.play_mode(live, false, false);
    }
    fn play_mode(&mut self, live: bool, fade: bool, transition: bool) {
        let Some(i) = self.selected else {
            self.status("Select a media file first.");
            return;
        };
        let Some(cue) = self.cue_value() else { return };
        let e = &self.entries[i];
        let source = PlaybackSource {
            path: e.path.clone(),
            name: e.name.clone(),
            video: e.video,
            stream_url: e.stream_url.clone(),
            youtube_id: e.youtube_id.clone(),
            wave: self.wave.clone(),
            cue,
        };
        self.start_source(source, live, fade, transition);
    }
    fn start_source(&mut self, source: PlaybackSource, live: bool, fade: bool, transition: bool) {
        self.playback_request = self.playback_request.wrapping_add(1);
        if source.youtube_id.is_some() {
            self.resolve_source(source, live, fade, transition, self.playback_request);
            return;
        }
        self.play_source(source, live, fade, transition);
    }
    fn play_source(&mut self, source: PlaybackSource, live: bool, fade: bool, transition: bool) {
        if !live
            && !self.live.is_null()
            && (self.settings.preview_device == self.live_device
                || self.settings.preview_device.is_empty()
                || self.live_device.is_empty())
        {
            self.status(
                "Choose a separate preview device in Settings while live audio is playing.",
            );
            return;
        }
        let cue = source.cue;
        let path = source.path.clone();
        let video = source.video;
        if transition && (video || (!self.live.is_null() && self.live_video)) {
            self.status("Crossfade is available for audio tracks.");
            return;
        }
        unsafe {
            let player = if let Some(url) = &source.stream_url {
                vlc::make_stream_player(&self.v, self.inst, url, video)
            } else {
                vlc::make_player(&self.v, self.inst, &path, Some(cue), video)
            };
            let p = match player {
                Ok(p) => p,
                Err(e) => {
                    self.status(&e);
                    return;
                }
            };
            if video {
                (self.v.libvlc_media_player_set_video_title_display)(p, -1, 0);
                (self.v.libvlc_video_set_mouse_input)(p, 0);
                (self.v.libvlc_video_set_key_input)(p, 0);
            }
            if live {
                if transition && !self.live.is_null() {
                    self.stop_outgoing();
                    self.outgoing = Some((
                        self.live,
                        None,
                        self.live_gain,
                        self.settings.fade_out.max(self.settings.fade_in).max(1),
                    ));
                    self.outgoing_wave = self.live_wave.take();
                    self.outgoing_gain = self.live_gain;
                    self.live = null_mut();
                    self.fade_stop = None;
                } else {
                    self.stop_live_now();
                }
                self.live_fade_in = if transition {
                    self.settings.fade_in.max(self.settings.fade_out)
                } else if fade {
                    self.settings.fade_in
                } else {
                    0
                };
                self.live_device = self.settings.live_device.clone();
                self.set_device(p, &self.settings.live_device);
                if self.settings.preview_device == self.live_device
                    || self.settings.preview_device.is_empty()
                {
                    self.stop_preview();
                }
                if video {
                    self.show_output();
                    (self.v.libvlc_media_player_set_hwnd)(p, self.output as _);
                }
                (self.v.libvlc_audio_set_volume)(
                    p,
                    if self.live_fade_in > 0 || transition && self.outgoing.is_some() {
                        0
                    } else {
                        self.settings.volume * self.settings.master / 100
                    },
                );
                self.live_gain = if self.live_fade_in > 0 || transition && self.outgoing.is_some() {
                    0
                } else {
                    self.settings.volume * self.settings.master / 100
                };
                self.live = p;
                self.live_wave = source.wave.clone();
                self.pending_live = if source.stream_url.is_some() && cue > 0 {
                    Some(cue)
                } else {
                    None
                };
                self.live_video = video;
                self.live_started = None;
                self.live_name = source.name.clone();
            } else {
                self.stop_preview();
                self.set_device(p, &self.settings.preview_device);
                if video {
                    (self.v.libvlc_media_player_set_hwnd)(p, self.mini_video() as _);
                }
                self.preview = p;
                self.preview_wave = source.wave.clone();
                self.preview_name = source.name.clone();
                self.pending_preview = if source.stream_url.is_some() && cue > 0 {
                    Some(cue)
                } else {
                    None
                };
                (self.v.libvlc_audio_set_volume)(
                    p,
                    self.settings.preview_volume * self.settings.master / 100,
                );
            }
            if (self.v.libvlc_media_player_play)(p) != 0 {
                if live {
                    self.stop_live_now();
                } else {
                    self.stop_preview();
                }
                self.status("Playback could not start.");
                return;
            }
            if live {
                self.last_live = Some(source);
                text(self.ctl(211), &self.live_name);
                self.status("Live playback started.");
            } else {
                self.last_preview = Some(source);
                self.status("Preview playing.");
            }
            self.show_mini();
        }
    }
    fn show_output(&self) {
        unsafe {
            let r = self
                .monitors
                .get(self.settings.monitor)
                .or_else(|| self.monitors.first());
            if let Some(r) = r {
                SetWindowPos(
                    self.output,
                    HWND_TOP,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            }
        }
    }
    fn stop_live(&mut self) {
        self.playback_request = self.playback_request.wrapping_add(1);
        if self.live.is_null() {
            return;
        }
        let paused = unsafe { (self.v.libvlc_media_player_get_state)(self.live) == 4 };
        if self.settings.fade_out == 0 || paused {
            self.stop_live_now();
            self.status("Live stopped.");
        } else {
            self.fade_stop_gain = self.live_gain;
            self.fade_stop = Some(Instant::now());
        }
    }
    fn tick(&mut self) {
        unsafe {
            if self.toast_until.get().is_some_and(|t| Instant::now() >= t) {
                ShowWindow(self.toast_window, SW_HIDE);
                self.toast_until.set(None);
            }
            if !self.mini.is_null() && IsWindowVisible(self.mini) != 0 {
                self.update_mini();
            }
            let duration = self
                .wave
                .as_ref()
                .map(|w| w.length.load(Ordering::Relaxed))
                .unwrap_or(0);
            let duration_text = if duration > 0 {
                format!("Duration {}", format_time(duration))
            } else {
                String::new()
            };
            if get_text(self.ctl(213)) != duration_text {
                text(self.ctl(213), &duration_text);
            }
            for (p, pending) in [
                (self.live, &mut self.pending_live),
                (self.preview, &mut self.pending_preview),
            ] {
                if !p.is_null() && (self.v.libvlc_media_player_get_state)(p) == 3 {
                    if let Some(t) = pending.take() {
                        if t > 0 {
                            (self.v.libvlc_media_player_set_time)(p, t);
                        }
                    }
                }
            }
            if !self.live.is_null() {
                let state = (self.v.libvlc_media_player_get_state)(self.live);
                if state == 3 {
                    if get_text(self.ctl(ID_PAUSE)) != "Pause live" {
                        text(self.ctl(ID_PAUSE), "Pause live");
                    }
                    let elapsed = (self.v.libvlc_media_player_get_time)(self.live);
                    let length = (self.v.libvlc_media_player_get_length)(self.live);
                    let now_text = format!(
                        "{}   ·   {} / {}",
                        self.live_name,
                        format_time(elapsed),
                        format_time(length)
                    );
                    if get_text(self.ctl(211)) != now_text {
                        text(self.ctl(211), &now_text);
                    }
                    let mut bounds: RECT = std::mem::zeroed();
                    GetClientRect(self.ctl(LIVE_SEEK), &mut bounds);
                    let pixel = if length > 0 {
                        (elapsed.clamp(0, length) as i128 * bounds.right as i128 / length as i128)
                            as i32
                    } else {
                        0
                    };
                    if pixel != self.last_seek_pixel {
                        self.last_seek_pixel = pixel;
                        InvalidateRect(self.ctl(LIVE_SEEK), null(), 0);
                    }
                    let start = *self.live_started.get_or_insert_with(Instant::now);
                    if let Some((out, ref mut begun, gain, duration)) = self.outgoing {
                        let t = *begun.get_or_insert(start);
                        let f = 1.0 - t.elapsed().as_secs_f64() * 1000.0 / duration as f64;
                        if f <= 0.0 {
                            self.stop_outgoing();
                        } else {
                            self.outgoing_gain = (gain as f64 * f) as i32;
                            (self.v.libvlc_audio_set_volume)(out, self.outgoing_gain);
                        }
                    }
                    let gain = if let Some(stop) = self.fade_stop {
                        let f = 1.0
                            - stop.elapsed().as_secs_f64() * 1000.0
                                / self.settings.fade_out.max(1) as f64;
                        if f <= 0.0 {
                            self.stop_live_now();
                            self.status("Live stopped.");
                            0
                        } else {
                            (self.fade_stop_gain as f64 * f) as i32
                        }
                    } else if self.live_fade_in > 0 {
                        (self.settings.volume as f64 * self.settings.master as f64 / 100.0
                            * (start.elapsed().as_millis() as f64 / self.live_fade_in as f64)
                                .min(1.0)) as i32
                    } else {
                        self.settings.volume * self.settings.master / 100
                    };
                    if !self.live.is_null() {
                        if self.live_gain != gain {
                            self.live_gain = gain;
                            (self.v.libvlc_audio_set_volume)(self.live, gain);
                        }
                    }
                } else if state == 4 {
                    text(self.ctl(ID_PAUSE), "Resume live");
                    text(self.ctl(211), &format!("{}   ·   Paused", self.live_name));
                } else if state == 6 || state == 7 {
                    self.stop_live_now();
                    self.status(if state == 7 {
                        "Live playback failed."
                    } else {
                        "Live playback ended."
                    });
                }
            }
            if !self.preview.is_null() {
                let gain = self.settings.preview_volume * self.settings.master / 100;
                if self.preview_gain != Some(gain) {
                    (self.v.libvlc_audio_set_volume)(self.preview, gain);
                    self.preview_gain = Some(gain);
                }
                let state = (self.v.libvlc_media_player_get_state)(self.preview);
                if state == 6 || state == 7 {
                    self.stop_preview();
                    self.status(if state == 7 {
                        "Preview failed."
                    } else {
                        "Preview ended."
                    });
                }
            }
            let peak = |wave: &Option<Arc<WaveData>>, p: *mut c_void| -> Option<f32> {
                if p.is_null() {
                    return None;
                }
                if (self.v.libvlc_media_player_get_state)(p) != 3 {
                    return None;
                }
                let w = wave.as_ref()?;
                let len = w.length.load(Ordering::Relaxed);
                if len <= 0 {
                    return None;
                }
                let t = (self.v.libvlc_media_player_get_time)(p).clamp(0, len - 1);
                let bin = (t as u64 * BINS as u64 / len as u64) as usize;
                let value = *w.peaks.lock().ok()?.get(bin)?;
                Some(value)
            };
            let current =
                peak(&self.live_wave, self.live).map(|v| v * self.live_gain as f32 / 100.0);
            let outgoing = self.outgoing.as_ref().and_then(|(p, _, _, _)| {
                peak(&self.outgoing_wave, *p).map(|v| v * self.outgoing_gain as f32 / 100.0)
            });
            let live = match (current, outgoing) {
                (Some(a), Some(b)) => Some((a + b).min(1.0)),
                (a, b) => a.or(b),
            };
            let preview = peak(&self.preview_wave, self.preview).map(|v| {
                v * (self.settings.preview_volume * self.settings.master / 100) as f32 / 100.0
            });
            let master = match (live, preview) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            let levels = [live, preview, master];
            let gains = [
                self.live_gain,
                self.settings.preview_volume * self.settings.master / 100,
                self.settings.master,
            ];
            if levels != self.meter_levels || gains != self.meter_gains {
                self.meter_levels = levels;
                self.meter_gains = gains;
                InvalidateRect(self.ctl(222), null(), 0);
            }
            let frames = self
                .wave
                .as_ref()
                .map(|w| w.frames.load(Ordering::Relaxed))
                .unwrap_or(0);
            if frames != self.last_wave_frames
                || duration != self.last_wave_length
                || !self.preview.is_null()
            {
                self.last_wave_frames = frames;
                self.last_wave_length = duration;
                InvalidateRect(self.ctl(207), null(), 0);
            }
        }
    }
    fn command(&mut self, id: i32, notify: u32) {
        if self.mini_command(id) {
            return;
        }
        match id {
            desktop::QUEUE_SEARCH if notify == 0x0300 => {
                self.queue_query = get_text(self.ctl(desktop::QUEUE_SEARCH))
                    .trim()
                    .to_lowercase();
                if self
                    .selected
                    .is_some_and(|i| self.entries.get(i).is_some_and(|e| !self.visible(e)))
                {
                    self.selected = None;
                    self.cancel_wave();
                    text(self.ctl(205), "Select a file to prepare it.");
                }
                self.refresh_list();
                return;
            }
            desktop::QUEUE_DOCK => {
                self.dock_queue();
                return;
            }
            desktop::QUEUE_TOGGLE => {
                self.toggle_queue();
                return;
            }
            616 => {
                self.download_queued();
                return;
            }
            _ => (),
        }
        if self.catalog_command(id, notify) {
            return;
        }
        match id {
            ID_ADD => {
                let paths = file_dialog(self.hwnd, false, true, "Media files");
                if !paths.is_empty() {
                    self.add_paths(paths);
                }
            }
            extra::FOLDER => self.open_folder(),
            extra::NEW_PLAYLIST => self.create_playlist(),
            extra::PLAYLIST if notify == CBN_SELCHANGE => self.change_playlist(),
            217 => self.show_settings(false),
            218 => self.about(),
            219 => self.update_button(),
            220 => {
                if let Err(e) = crate::update::open(crate::update::REPO) {
                    self.status(&e);
                }
            }
            ID_AUDIO | ID_VIDEO => {
                let video = id == ID_VIDEO;
                if self.mode_video != video {
                    self.mode_video = video;
                    self.selected = None;
                    self.cancel_wave();
                    text(self.ctl(205), "Select a file to prepare it.");
                    self.refresh_list();
                    self.layout();
                    unsafe {
                        InvalidateRect(self.ctl(ID_AUDIO), null(), 1);
                        InvalidateRect(self.ctl(ID_VIDEO), null(), 1);
                    }
                    self.status(if video { "Video queue" } else { "Audio queue" });
                }
            }
            203 if notify == LBN_SELCHANGE => self.select(),
            ID_PREVIEW => self.play(false),
            ID_LIVE => self.play(true),
            ID_PSTOP => {
                self.playback_request = self.playback_request.wrapping_add(1);
                self.stop_preview();
                self.status("Preview stopped.");
            }
            ID_STOP => {
                self.playback_request = self.playback_request.wrapping_add(1);
                self.stop_live_now();
                self.status("Live stopped.");
            }
            PLAY_FADE => self.play_mode(true, true, false),
            STOP_FADE => self.stop_live(),
            TRANSITION => self.play_mode(true, true, true),
            ID_PAUSE => {
                if !self.live.is_null() && self.fade_stop.is_none() {
                    unsafe {
                        let state = (self.v.libvlc_media_player_get_state)(self.live);
                        if state == 3 || state == 4 {
                            (self.v.libvlc_media_player_set_pause)(
                                self.live,
                                if state == 3 { 1 } else { 0 },
                            );
                        }
                    }
                }
            }
            ID_CLEAR => {
                if let Some(i) = self.selected.take() {
                    self.cancel_wave();
                    self.entries.remove(i);
                    self.refresh_list();
                    self.save_library();
                    text(self.ctl(205), "Select a file to prepare it.");
                }
            }
            ID_SETTINGS => {
                self.show_settings(!self.settings_open);
                unsafe {
                    InvalidateRect(self.ctl(ID_SETTINGS), null(), 1);
                    InvalidateRect(self.ctl(217), null(), 1);
                }
            }
            extra::TEXTMODE => {
                self.settings.text_controls = !self.settings.text_controls;
                if !self.settings.text_controls {
                    unsafe {
                        for (knob, edit, max) in [
                            (extra::FADEIN, 309, 30000),
                            (extra::FADEOUT, 311, 30000),
                            (extra::VOLUME, 313, 100),
                            (406, 321, 100),
                        ] {
                            if let Ok(v) = get_text(self.ctl(edit)).parse::<i32>() {
                                extra::set_knob(self.ctl(knob), v.clamp(0, max));
                            }
                        }
                    }
                }
                text(
                    self.ctl(extra::TEXTMODE),
                    if self.settings.text_controls {
                        "Use knobs"
                    } else {
                        "Use text values"
                    },
                );
                self.layout();
            }
            ID_APPLY => {
                if self.apply_settings() {
                    if let Err(e) = self.settings.write(&self.settings_path) {
                        self.status(&format!("Settings could not be saved: {e}"));
                    } else {
                        self.status("Settings saved. Output changes apply to the next play.");
                    }
                }
            }
            ID_SAVE => {
                if self.apply_settings() {
                    if let Some(p) = file_dialog(self.hwnd, true, false, "StagePlay preset")
                        .into_iter()
                        .next()
                    {
                        match self.settings.write(&p) {
                            Ok(()) => self.status("Preset saved."),
                            Err(e) => self.status(&format!("Could not save preset: {e}")),
                        }
                    }
                }
            }
            ID_LOAD => {
                if let Some(p) = file_dialog(self.hwnd, false, false, "StagePlay preset")
                    .into_iter()
                    .next()
                {
                    self.settings = Settings::read(&p);
                    self.fill_settings();
                    let _ = self.settings.write(&self.settings_path);
                    self.status("Preset loaded.");
                }
            }
            _ => (),
        }
    }
    fn apply_settings(&mut self) -> bool {
        unsafe {
            let index = |id| SendMessageW(self.ctl(id), CB_GETCURSEL, 0, 0);
            let (l, p, m, c) = (index(303), index(305), index(307), index(317));
            let theme_index = index(extra::THEME);
            if !(0..4).contains(&theme_index) {
                self.status("Select a color theme.");
                return false;
            }
            if l < 0 || p < 0 || m < 0 || c < 0 {
                self.status("Select valid output devices and displays.");
                return false;
            }
            let Some(fi) = get_text(self.ctl(309))
                .parse::<i64>()
                .ok()
                .filter(|n| (0..=30000).contains(n))
            else {
                self.status("Fade times must be between 0 and 30000 ms.");
                return false;
            };
            let Some(fo) = get_text(self.ctl(311))
                .parse::<i64>()
                .ok()
                .filter(|n| (0..=30000).contains(n))
            else {
                self.status("Fade times must be between 0 and 30000 ms.");
                return false;
            };
            let Some(vol) = get_text(self.ctl(313))
                .parse::<i32>()
                .ok()
                .filter(|n| (0..=100).contains(n))
            else {
                self.status("Volume must be between 0 and 100.");
                return false;
            };
            let Some(master) = get_text(self.ctl(321))
                .parse::<i32>()
                .ok()
                .filter(|n| (0..=100).contains(n))
            else {
                self.status("Master volume must be between 0 and 100.");
                return false;
            };
            let keys: Vec<u32> = get_text(self.ctl(315))
                .split(',')
                .filter_map(|s| {
                    let t = s.trim().to_uppercase();
                    if t == "SPACE" {
                        Some(32)
                    } else if t.len() == 1 {
                        t.chars()
                            .next()
                            .map(|c| c as u32)
                            .filter(|k| (*k >= 48 && *k <= 57) || (*k >= 65 && *k <= 90))
                    } else {
                        None
                    }
                })
                .collect();
            if keys.len() != 4 || keys.iter().enumerate().any(|(i, k)| keys[..i].contains(k)) {
                self.status("Use four distinct keys: Space, A–Z or 0–9.");
                return false;
            }
            self.settings.live_device = self.devices[l as usize].0.clone();
            self.settings.preview_device = self.devices[p as usize].0.clone();
            let move_controller = self.settings.controller != c as usize;
            self.settings.monitor = m as usize;
            self.settings.controller = c as usize;
            self.settings.fade_in = fi;
            self.settings.fade_out = fo;
            self.settings.volume = vol;
            self.settings.master = master;
            self.settings.theme = theme_index as usize;
            self.apply_theme();
            extra::set_knob(self.ctl(extra::MASTER), master);
            extra::set_knob(self.ctl(LIVE_VOLUME), vol);
            self.settings.keys.copy_from_slice(&keys);
            if move_controller {
                if let Some(r) = self.monitors.get(c as usize) {
                    let mut bounds: RECT = std::mem::zeroed();
                    GetWindowRect(self.hwnd, &mut bounds);
                    let width = (bounds.right - bounds.left).min(r.right - r.left);
                    let height = (bounds.bottom - bounds.top).min(r.bottom - r.top);
                    SetWindowPos(
                        self.hwnd,
                        null_mut(),
                        r.left + (r.right - r.left - width) / 2,
                        r.top + (r.bottom - r.top - height) / 2,
                        width,
                        height,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            true
        }
    }
    fn shortcut(&mut self, key: u32) -> bool {
        if self.settings_open || self.catalog_open {
            return false;
        }
        match key {
            37 | 39 => {
                self.jump(if key == 37 { -5000 } else { 5000 });
                return true;
            }
            38 | 40 => {
                self.master_volume(self.settings.master + if key == 38 { 5 } else { -5 });
                return true;
            }
            _ => (),
        }
        if self.settings.keys[0] == key {
            self.play(true)
        } else if self.settings.keys[1] == key {
            self.play(false)
        } else if self.settings.keys[2] == key {
            self.stop_live()
        } else if self.settings.keys[3] == key {
            self.stop_preview();
            self.stop_live()
        } else {
            return false;
        }
        true
    }
}
fn is_video(p: &Path) -> bool {
    matches!(
        p.extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "mp4"
            | "mkv"
            | "mov"
            | "avi"
            | "webm"
            | "m4v"
            | "wmv"
            | "mpeg"
            | "mpg"
            | "ts"
            | "mts"
            | "m2ts"
            | "flv"
            | "ogv"
            | "vob"
    )
}
fn file_dialog(hwnd: HWND, save: bool, multi: bool, label: &str) -> Vec<PathBuf> {
    unsafe {
        let filter = if multi {
            wide("Media files\0*.mp3;*.wav;*.flac;*.aac;*.m4a;*.ogg;*.opus;*.aiff;*.aif;*.wma;*.mp4;*.mkv;*.mov;*.avi;*.webm;*.m4v;*.wmv;*.mpeg;*.mpg;*.ts;*.mts;*.m2ts;*.flv;*.ogv;*.vob\0All files\0*.*\0")
        } else {
            wide("StagePlay presets\0*.stageplay\0All files\0*.*\0")
        };
        let mut buf = vec![0u16; 65536];
        let mut of: OPENFILENAMEW = std::mem::zeroed();
        of.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        of.hwndOwner = hwnd;
        of.lpstrFilter = filter.as_ptr();
        of.lpstrFile = buf.as_mut_ptr();
        of.nMaxFile = buf.len() as u32;
        let title = wide(label);
        of.lpstrTitle = title.as_ptr();
        let ext = wide("stageplay");
        if save {
            of.lpstrDefExt = ext.as_ptr();
        }
        of.Flags = OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            }
            | if multi { OFN_ALLOWMULTISELECT } else { 0 };
        let ok = if save {
            GetSaveFileNameW(&mut of)
        } else {
            GetOpenFileNameW(&mut of)
        };
        if ok == 0 {
            return vec![];
        }
        let parts: Vec<_> = buf
            .split(|c| *c == 0)
            .take_while(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect();
        if parts.len() == 1 {
            vec![PathBuf::from(&parts[0])]
        } else if parts.len() > 1 {
            parts[1..]
                .iter()
                .map(|p| Path::new(&parts[0]).join(p))
                .collect()
        } else {
            vec![]
        }
    }
}
unsafe extern "system" fn seek_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let position = |lp: LPARAM| -> i32 {
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(h, &mut r);
        let x = (lp as u32 & 0xffff) as i16 as i32;
        (x.clamp(0, r.right.max(1)) as i64 * 100000 / r.right.max(1) as i64) as i32
    };
    match msg {
        WM_LBUTTONDOWN => {
            SetCapture(h);
            SetWindowLongPtrW(h, GWLP_USERDATA, position(lp) as isize + 1);
            InvalidateRect(h, null(), 0);
            0
        }
        WM_MOUSEMOVE if GetCapture() == h => {
            SetWindowLongPtrW(h, GWLP_USERDATA, position(lp) as isize + 1);
            InvalidateRect(h, null(), 0);
            0
        }
        WM_LBUTTONUP if GetCapture() == h => {
            let pos = position(lp);
            ReleaseCapture();
            SendMessageW(GetParent(h), WM_LIVESEEK, pos as usize, 0);
            InvalidateRect(h, null(), 0);
            0
        }
        WM_CAPTURECHANGED => {
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            InvalidateRect(h, null(), 0);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            let bg = CreateSolidBrush(theme().panel);
            FillRect(dc, &r, bg);
            DeleteObject(bg);
            let state = GetWindowLongPtrW(GetParent(h), GWLP_USERDATA) as *const State;
            let mut fraction = 0.0;
            if GetCapture() == h {
                fraction = (GetWindowLongPtrW(h, GWLP_USERDATA) - 1).max(0) as f64 / 100000.0;
            } else if !state.is_null() && !(*state).live.is_null() {
                let s = &*state;
                let len = (s.v.libvlc_media_player_get_length)(s.live);
                if len > 0 {
                    fraction = ((s.v.libvlc_media_player_get_time)(s.live) as f64 / len as f64)
                        .clamp(0.0, 1.0);
                }
            }
            let fill = RECT {
                right: (r.right as f64 * fraction) as i32,
                ..r
            };
            let brush = CreateSolidBrush(theme().accent);
            FillRect(dc, &fill, brush);
            DeleteObject(brush);
            EndPaint(h, &ps);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
unsafe extern "system" fn wave_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            let x = (lp as u32 & 0xffff) as i16 as i32;
            SendMessageW(
                GetParent(h),
                WM_WAVESEEK,
                ((x.clamp(0, r.right.max(1)) as i64 * 100000) / r.right.max(1) as i64) as usize,
                0,
            );
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            let bg = CreateSolidBrush(theme().panel);
            FillRect(dc, &r, bg);
            DeleteObject(bg);
            let parent = GetParent(h);
            let ptr = GetWindowLongPtrW(parent, GWLP_USERDATA) as *mut State;
            if !ptr.is_null() {
                let s = &*ptr;
                let mid = r.bottom / 2;
                if let Some(w) = &s.wave {
                    let pen = CreatePen(PS_SOLID, 1, theme().border);
                    let old = SelectObject(dc, pen);
                    MoveToEx(dc, 0, mid, null_mut());
                    LineTo(dc, r.right, mid);
                    SelectObject(dc, old);
                    DeleteObject(pen);
                    if let Ok(peaks) = w.peaks.lock() {
                        let pen = CreatePen(PS_SOLID, 1, theme().accent);
                        let old = SelectObject(dc, pen);
                        for x in 0..r.right {
                            let i = (x as usize * BINS / r.right.max(1) as usize).min(BINS - 1);
                            let amp = (peaks[i].sqrt() * (mid - 4).max(1) as f32) as i32;
                            MoveToEx(dc, x, mid - amp, null_mut());
                            LineTo(dc, x, mid + amp + 1);
                        }
                        SelectObject(dc, old);
                        DeleteObject(pen);
                    }
                    let len = w.length.load(Ordering::Relaxed);
                    if len > 0 {
                        let cue = parse_time(&get_text(s.ctl(209))).unwrap_or(0).min(len);
                        let x = (cue * r.right as i64 / len) as i32;
                        let pen = CreatePen(PS_SOLID, 2, 0x0068d9ff);
                        let old = SelectObject(dc, pen);
                        MoveToEx(dc, x, 0, null_mut());
                        LineTo(dc, x, r.bottom);
                        SelectObject(dc, old);
                        DeleteObject(pen);
                        if !s.preview.is_null()
                            && s.preview_wave.as_ref().is_some_and(|p| Arc::ptr_eq(p, w))
                        {
                            let time = (s.v.libvlc_media_player_get_time)(s.preview).clamp(0, len);
                            let x = (time * r.right as i64 / len) as i32;
                            let pen = CreatePen(PS_SOLID, 2, theme().accent);
                            let old = SelectObject(dc, pen);
                            MoveToEx(dc, x, 0, null_mut());
                            LineTo(dc, x, r.bottom);
                            SelectObject(dc, old);
                            DeleteObject(pen);
                        }
                    }
                } else {
                    let stream = s
                        .selected
                        .is_some_and(|i| s.entries[i].youtube_id.is_some());
                    let mut label = wide(if stream {
                        "Download this stream to generate its waveform."
                    } else {
                        "Select a file to see its waveform."
                    });
                    let mut boxrect = r;
                    SetBkMode(dc, TRANSPARENT as i32);
                    SetTextColor(dc, theme().muted);
                    DrawTextW(
                        dc,
                        label.as_mut_ptr(),
                        -1,
                        &mut boxrect,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }
            }
            EndPaint(h, &ps);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
unsafe extern "system" fn output_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_CLOSE || msg == WM_SYSCOMMAND {
        return 0;
    }
    DefWindowProcW(h, msg, wp, lp)
}
unsafe extern "system" fn main_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut State;
    if !p.is_null() {
        let s = &mut *p;
        match msg {
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                let dc = wp as HDC;
                SetTextColor(
                    dc,
                    if lp as HWND == s.ctl(205)
                        && s.selected
                            .and_then(|i| s.entries.get(i))
                            .is_some_and(|e| e.youtube_id.is_some())
                    {
                        0x009999ff
                    } else if msg == WM_CTLCOLORSTATIC {
                        theme().text
                    } else {
                        theme().text
                    },
                );
                SetBkColor(
                    dc,
                    if msg == WM_CTLCOLORSTATIC {
                        theme().bg
                    } else {
                        theme().panel
                    },
                );
                return if msg == WM_CTLCOLORSTATIC {
                    s.bg as LRESULT
                } else {
                    s.panel as LRESULT
                };
            }
            WM_DRAWITEM => {
                let d = &*(lp as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT);
                if d.CtlID == 203 {
                    desktop::draw_queue(s, d);
                    return 1;
                }
                let active = d.CtlID == ID_LIVE as u32
                    || (d.CtlID == 239 && s.catalog_open)
                    || (d.CtlID == 217 && !s.settings_open && !s.catalog_open)
                    || (d.CtlID == ID_SETTINGS as u32 && s.settings_open)
                    || (d.CtlID == ID_AUDIO as u32 && !s.mode_video)
                    || (d.CtlID == ID_VIDEO as u32 && s.mode_video);
                let pressed = d.itemState & 1 != 0;
                FillRect(d.hDC, &d.rcItem, s.bg);
                let fill = if pressed {
                    theme().border
                } else if active {
                    theme().accent
                } else {
                    theme().panel
                };
                let brush = CreateSolidBrush(fill);
                let pen = CreatePen(
                    PS_SOLID,
                    1,
                    if active {
                        theme().accent
                    } else {
                        theme().border
                    },
                );
                let oldb = SelectObject(d.hDC, brush);
                let oldp = SelectObject(d.hDC, pen);
                let r = d.rcItem;
                RoundRect(d.hDC, r.left, r.top, r.right, r.bottom, 8, 8);
                SelectObject(d.hDC, oldb);
                SelectObject(d.hDC, oldp);
                DeleteObject(brush);
                DeleteObject(pen);
                SetBkMode(d.hDC, TRANSPARENT as i32);
                SetTextColor(
                    d.hDC,
                    if active && !pressed {
                        theme().bg
                    } else {
                        theme().text
                    },
                );
                let old = SelectObject(d.hDC, s.font);
                let mut rect = r;
                let label = wide(&get_text(d.hwndItem));
                DrawTextW(
                    d.hDC,
                    label.as_ptr(),
                    -1,
                    &mut rect,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                if d.itemState & 16 != 0 {
                    let mut focus = r;
                    focus.left += 3;
                    focus.right -= 3;
                    focus.top += 3;
                    focus.bottom -= 3;
                    DrawFocusRect(d.hDC, &focus);
                }
                SelectObject(d.hDC, old);
                return 1;
            }
            WM_COMMAND => {
                s.command((wp & 0xffff) as i32, ((wp >> 16) & 0xffff) as u32);
                return 0;
            }
            extra::WM_KNOB => {
                let id = wp as i32;
                let value = lp as i32;
                match id {
                    extra::MASTER => s.master_volume(value),
                    LIVE_VOLUME => {
                        s.settings.volume = value;
                        extra::set_knob(s.ctl(extra::VOLUME), value);
                        text(s.ctl(313), &value.to_string());
                    }
                    PREVIEW_VOLUME => s.settings.preview_volume = value,
                    extra::FADEIN => text(s.ctl(309), &value.to_string()),
                    extra::FADEOUT => text(s.ctl(311), &value.to_string()),
                    extra::VOLUME => text(s.ctl(313), &value.to_string()),
                    406 => text(s.ctl(321), &value.to_string()),
                    _ => (),
                }
                return 0;
            }
            extra::WM_FILES => {
                let files = Box::from_raw(lp as *mut Vec<PathBuf>);
                s.add_paths(*files);
                return 0;
            }
            catalog_ui::WM_CATALOG => {
                let event = *Box::from_raw(lp as *mut catalog_ui::Event);
                s.catalog_event(event);
                return 0;
            }
            desktop::WM_SPLIT => {
                if !s.queue_undocked && !s.queue_collapsed {
                    let mut r: RECT = std::mem::zeroed();
                    GetClientRect(h, &mut r);
                    s.queue_width = (wp as i32 - 15).clamp(190, (r.right - 440).clamp(190, 900));
                    s.settings.queue_width = s.queue_width;
                    s.layout();
                }
                return 0;
            }
            desktop::WM_QUEUE_SIZE => {
                s.queue_layout();
                return 0;
            }
            extra::WM_UPDATE => {
                let (manual, result) = *Box::from_raw(
                    lp as *mut (bool, Result<Option<crate::update::Release>, String>),
                );
                s.checking_update = false;
                match result {
                    Ok(Some(r)) => {
                        if !s
                            .update
                            .as_ref()
                            .is_some_and(|old| old.version == r.version)
                        {
                            crate::notifications::show(
                                h,
                                "StagePlay update available",
                                &format!(
                                    "Version {} is ready. Open StagePlay to install it.",
                                    r.version
                                ),
                            );
                        }
                        s.status(&format!(
                            "StagePlay by Raj Tandel {} is available.",
                            r.version
                        ));
                        s.update = Some(r);
                        text(s.ctl(219), "Install update");
                    }
                    Ok(None) => {
                        s.update = None;
                        text(s.ctl(219), "Check updates");
                        if manual {
                            s.status("StagePlay is up to date.");
                        }
                    }
                    Err(e) => {
                        if manual {
                            s.status(&e);
                        }
                    }
                }
                return 0;
            }
            extra::WM_DOWNLOAD => {
                let result = *Box::from_raw(lp as *mut Result<PathBuf, String>);
                s.checking_update = false;
                match result {
                    Ok(p) => match crate::update::open(&p.to_string_lossy()) {
                        Ok(()) => {
                            PostMessageW(h, WM_CLOSE, 0, 0);
                        }
                        Err(e) => s.status(&e),
                    },
                    Err(e) => s.status(&e),
                }
                return 0;
            }
            WM_CONTEXTMENU if wp as HWND == s.ctl(203) => {
                s.context_menu(lp);
                return 0;
            }
            WM_SIZE => {
                s.layout();
                return 0;
            }
            WM_TIMER => {
                s.tick();
                return 0;
            }
            WM_WAVESEEK => {
                if let Some(w) = &s.wave {
                    let len = w.length.load(Ordering::Relaxed);
                    if len > 0 {
                        s.cue = len * (wp as i64) / 100000;
                        text(s.ctl(209), &format_time(s.cue));
                        if !s.preview.is_null() {
                            (s.v.libvlc_media_player_set_time)(s.preview, s.cue);
                        }
                        InvalidateRect(s.ctl(207), null(), 0);
                    }
                }
                return 0;
            }
            WM_LIVESEEK => {
                if !s.live.is_null() {
                    let length = (s.v.libvlc_media_player_get_length)(s.live);
                    if length > 0 {
                        (s.v.libvlc_media_player_set_time)(
                            s.live,
                            length * (wp.min(100000) as i64) / 100000,
                        );
                        InvalidateRect(s.ctl(LIVE_SEEK), null(), 0);
                    }
                }
                return 0;
            }
            WM_GETMINMAXINFO => {
                let m = &mut *(lp as *mut MINMAXINFO);
                m.ptMinTrackSize.x = 820;
                m.ptMinTrackSize.y = 640;
                return 0;
            }
            WM_DESTROY => {
                KillTimer(h, 1);
                PostQuitMessage(0);
                return 0;
            }
            _ => (),
        }
    }
    DefWindowProcW(h, msg, wp, lp)
}
unsafe fn register(name: &str, proc: WNDPROC, background: HBRUSH) -> Result<(), String> {
    let mut wc: WNDCLASSW = std::mem::zeroed();
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(null());
    wc.hIcon = LoadIconW(wc.hInstance, 1usize as *const u16);
    // Keep the class name alive until registration returns.
    let name = wide(name);
    wc.lpszClassName = name.as_ptr();
    wc.hbrBackground = background;
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    if RegisterClassW(&wc) == 0 {
        Err(format!("Could not register window class {name:?}"))
    } else {
        Ok(())
    }
}
pub fn run() -> Result<(), String> {
    unsafe {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let base = exe.parent().ok_or("Cannot locate executable")?;
        let candidates = [
            base.join("vendor/vlc"),
            base.join("vlc"),
            base.join("../../vendor/vlc"),
            base.join("../../../vendor/vlc"),
        ];
        let dir = candidates
            .iter()
            .find(|p| p.join("libvlc.dll").exists())
            .ok_or("VLC runtime missing. Run build.ps1 to prepare the application.")?;
        let v = Arc::new(Vlc::load(
            &std::path::absolute(dir).map_err(|e| e.to_string())?,
        )?);
        let inst = (v.libvlc_new)(0, null());
        if inst.is_null() {
            return Err("VLC could not initialize.".into());
        }
        let probe = (v.libvlc_media_player_new)(inst);
        if probe.is_null() {
            (v.libvlc_release)(inst);
            return Err("VLC could not create a player.".into());
        }
        let devices = vlc::devices(&v, probe);
        let cfg = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| base.to_path_buf())
            .join("StagePlay");
        let _ = std::fs::create_dir_all(&cfg);
        let settings_path = cfg.join("settings.ini");
        let mut settings = Settings::read(&settings_path);
        let queue_width = settings.queue_width;
        set_theme(settings.theme);
        let bg = CreateSolidBrush(theme().bg);
        let panel = CreateSolidBrush(theme().panel);
        register("StagePlayMain", Some(main_proc), bg)?;
        register("StagePlayWave", Some(wave_proc), bg)?;
        register("StagePlaySeek", Some(seek_proc), bg)?;
        desktop::register_desktop()?;
        register("StagePlayKnob", Some(extra::knob_proc), bg)?;
        register("StagePlayMeters", Some(extra::meter_proc), bg)?;
        register("StagePlayLogo", Some(extra::logo_proc), bg)?;
        register("StagePlayIntro", Some(extra::intro_proc), bg)?;
        register("StagePlayPrompt", Some(extra::prompt_proc), bg)?;
        register(
            "StagePlayOutput",
            Some(output_proc),
            GetStockObject(BLACK_BRUSH) as HBRUSH,
        )?;
        let h = CreateWindowExW(
            0,
            wide("StagePlayMain").as_ptr(),
            wide("StagePlay by Raj Tandel").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1050,
            740,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if h.is_null() {
            return Err("Could not create the main window.".into());
        }
        let output = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            wide("StagePlayOutput").as_ptr(),
            wide("StagePlay Output").as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            100,
            100,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        let font = CreateFontW(
            -16,
            0,
            0,
            0,
            FW_NORMAL as i32,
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
        let title_font = CreateFontW(
            -24,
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
        if !settings_path.exists() {
            if let Some(d) = devices
                .iter()
                .find(|(_, n)| n.to_lowercase().contains("speaker"))
            {
                settings.live_device = d.0.clone();
            }
            if let Some(d) = devices
                .iter()
                .find(|(_, n)| n.to_lowercase().contains("headphone"))
            {
                settings.preview_device = d.0.clone();
            }
        }
        let mut s = Box::new(State {
            hwnd: h,
            v: v.clone(),
            inst,
            probe,
            live: null_mut(),
            preview: null_mut(),
            output,
            controls: vec![],
            settings_controls: vec![],
            font,
            bg,
            panel,
            settings,
            settings_path,
            devices,
            monitors: monitor_list(),
            entries: vec![],
            mode_video: false,
            selected: None,
            wave: None,
            cue: 0,
            live_name: String::new(),
            live_video: false,
            live_device: String::new(),
            pending_live: None,
            pending_preview: None,
            live_started: None,
            fade_stop: None,
            settings_open: false,
            update: None,
            checking_update: false,
            retired_brushes: vec![],
            last_wave_frames: 0,
            last_wave_length: 0,
            live_wave: None,
            preview_wave: None,
            meter_levels: [None; 3],
            meter_gains: [0; 3],
            live_gain: 0,
            outgoing: None,
            outgoing_wave: None,
            outgoing_gain: 0,
            live_fade_in: 0,
            fade_stop_gain: 0,
            last_seek_pixel: -1,
            preview_gain: None,
            catalog_open: false,
            catalog_busy: false,
            catalog_results: vec![],
            toast_window: null_mut(),
            mini: null_mut(),
            queue_window: null_mut(),
            queue_width,
            queue_undocked: false,
            queue_collapsed: false,
            queue_query: String::new(),
            last_live: None,
            last_preview: None,
            preview_name: String::new(),
            playback_request: 0,
            playlists: vec![extra::ALL.into()],
            current_playlist: extra::ALL.into(),
            library_path: cfg.join("library.txt"),
            toast_until: std::cell::Cell::new(None),
        });
        s.load_library();
        s.init_desktop();
        s.init_controls();
        s.refresh_list();
        s.layout();
        SendMessageW(s.ctl(201), WM_SETFONT, title_font as usize, 1);
        SetWindowLongPtrW(h, GWLP_USERDATA, &mut *s as *mut State as isize);
        crate::notifications::register(h);
        SetTimer(h, 1, 50, None);
        ShowWindow(h, SW_SHOW);
        UpdateWindow(h);
        extra::show_intro(h);
        s.check_update(false);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if desktop::edit_shortcut(&msg) {
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == 13 && s.catalog_enter() {
                continue;
            }
            if msg.message == WM_KEYDOWN && GetForegroundWindow() == h {
                if msg.lParam & (1 << 30) != 0 && s.settings.keys.contains(&(msg.wParam as u32)) {
                    continue;
                }
                let focus = GetFocus();
                let mut class = [0u16; 64];
                GetClassNameW(focus, class.as_mut_ptr(), 64);
                let name = String::from_utf16_lossy(&class)
                    .trim_end_matches('\0')
                    .to_string();
                if name != "Edit" && name != "ComboBox" && s.shortcut(msg.wParam as u32) {
                    continue;
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        SetWindowLongPtrW(h, GWLP_USERDATA, 0);
        crate::notifications::remove(h);
        DestroyWindow(s.toast_window);
        DestroyWindow(s.mini);
        DestroyWindow(s.queue_window);
        if let Some(w) = s.wave.take() {
            w.cancel.store(true, Ordering::Relaxed);
        }
        s.stop_preview();
        s.stop_live_now();
        let _ = s.settings.write(&s.settings_path);
        (v.libvlc_media_player_release)(s.probe);
        (v.libvlc_release)(inst);
        if !output.is_null() {
            DestroyWindow(output);
        }
        DeleteObject(font);
        DeleteObject(title_font);
        DeleteObject(s.bg);
        DeleteObject(s.panel);
        for brush in &s.retired_brushes {
            DeleteObject(*brush);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times() {
        assert_eq!(parse_time("01:23.500"), Some(83500));
        assert_eq!(parse_time("1:02:03"), Some(3723000));
        assert_eq!(parse_time("NaN"), None);
        assert_eq!(parse_time("-1"), None);
        assert_eq!(parse_time(&format_time(123456)), Some(123456));
    }
    #[test]
    fn formats() {
        assert!(is_video(Path::new("clip.MP4")));
        assert!(!is_video(Path::new("song.flac")));
    }
}

pub fn self_test() -> String {
    unsafe {
        let mut lines = Vec::new();
        lines.push(match crate::catalog::check_runtime(&catalog_ui::base()) {
            Ok(()) => "PASS: YouTube components".into(),
            Err(e) => format!("FAIL: YouTube components: {e}"),
        });
        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => return e.to_string(),
        };
        let base = exe.parent().unwrap();
        let dirs = [
            base.join("vendor/vlc"),
            base.join("vlc"),
            base.join("../../vendor/vlc"),
            base.join("../../../vendor/vlc"),
        ];
        let Some(dir) = dirs.iter().find(|p| p.join("libvlc.dll").exists()) else {
            return "FAIL: runtime missing".into();
        };
        let v = match Vlc::load(&std::path::absolute(dir).unwrap()) {
            Ok(v) => Arc::new(v),
            Err(e) => return format!("FAIL: {e}"),
        };
        lines.push("PASS: VLC exports loaded".to_string());
        let inst = (v.libvlc_new)(0, null());
        if inst.is_null() {
            return "FAIL: VLC initialization".into();
        }
        lines.push("PASS: VLC initialized".into());
        let p = (v.libvlc_media_player_new)(inst);
        if p.is_null() {
            (v.libvlc_release)(inst);
            return "FAIL: player creation".into();
        }
        let ds = vlc::devices(&v, p);
        lines.push(format!(
            "PASS: player created, {} audio device entries",
            ds.len()
        ));
        for (_, name) in ds {
            lines.push(format!("Device: {name}"));
        }
        (v.libvlc_media_player_release)(p);
        lines.push(crate::test_media::video_test(&v, inst));
        let path = std::env::temp_dir().join(format!("stageplay-test-{}.wav", std::process::id()));
        let rate = 44100u32;
        let frames = rate * 5;
        let bytes = frames * 4;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 4).to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&bytes.to_le_bytes());
        for n in 0..frames {
            let sample =
                ((n as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 1000.0) as i16;
            wav.extend_from_slice(&sample.to_le_bytes());
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        if std::fs::write(&path, &wav).is_ok() {
            let fast = WaveData::new();
            let fast_ok = ffmpeg_path()
                .and_then(|exe| fast_wave(&exe, &path, &fast))
                .is_some()
                && fast
                    .peaks
                    .lock()
                    .map(|p| p.iter().any(|v| *v > 0.01))
                    .unwrap_or(false);
            lines.push(format!(
                "{}: FFmpeg fast waveform",
                if fast_ok { "PASS" } else { "FAIL" }
            ));
            let wave = start_wave(v.clone(), path.clone());
            let start = Instant::now();
            while start.elapsed().as_secs() < 8 {
                if wave
                    .peaks
                    .lock()
                    .map(|p| p.iter().any(|x| *x > 0.01))
                    .unwrap_or(false)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let ok = wave
                .peaks
                .lock()
                .map(|p| p.iter().any(|x| *x > 0.01))
                .unwrap_or(false);
            lines.push(format!(
                "{}: decoded waveform ({} frames, {} ms)",
                if ok { "PASS" } else { "FAIL" },
                wave.frames.load(Ordering::Relaxed),
                wave.length.load(Ordering::Relaxed)
            ));
            wave.cancel.store(true, Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_millis(500));
            let sink = Arc::new(WaveData::new());
            sink.length.store(5000, Ordering::Relaxed);
            match vlc::make_player(&v, inst, &path, Some(2000), false) {
                Ok(player) => {
                    (v.libvlc_audio_set_callbacks)(
                        player,
                        Some(wave_audio),
                        None,
                        None,
                        None,
                        None,
                        Arc::as_ptr(&sink) as _,
                    );
                    (v.libvlc_audio_set_format)(player, b"s16l\0".as_ptr() as _, 44100, 2);
                    let result = (v.libvlc_media_player_play)(player);
                    std::thread::sleep(std::time::Duration::from_millis(700));
                    let time = (v.libvlc_media_player_get_time)(player);
                    lines.push(format!(
                        "{}: playback from cue ({} ms, {} decoded frames)",
                        if result == 0 && time >= 1900 {
                            "PASS"
                        } else {
                            "FAIL"
                        },
                        time,
                        sink.frames.load(Ordering::Relaxed)
                    ));
                    (v.libvlc_media_player_stop)(player);
                    (v.libvlc_media_player_release)(player);
                }
                Err(e) => lines.push(format!("FAIL: {e}")),
            }
            let _ = std::fs::remove_file(&path);
        } else {
            lines.push("FAIL: could not create test WAV".into());
        }
        (v.libvlc_release)(inst);
        lines.join("\n")
    }
}
