use serde_json::Value;
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub channel: String,
}

fn command(base: &Path) -> Result<Command, String> {
    let dir = base.join("catalog");
    let exe = dir.join("yt-dlp.exe");
    let deno = dir.join("deno.exe");
    if !exe.is_file() || !deno.is_file() {
        return Err(format!(
            "YouTube components are missing in {}. Install StagePlay using the Setup installer or extract the full portable ZIP.",
            dir.display()
        ));
    }
    let mut cmd = Command::new(exe);
    cmd.creation_flags(0x08000000)
        .args([
            "--ignore-config",
            "--no-playlist",
            "--no-warnings",
            "--no-colors",
            "--encoding",
            "utf-8",
            "--socket-timeout",
            "15",
            "--retries",
            "2",
            "--js-runtimes",
        ])
        .arg(format!("deno:{}", deno.display()));
    Ok(cmd)
}

pub fn check_runtime(base: &Path) -> Result<(), String> {
    command(base)?;
    for name in ["yt-dlp.exe", "deno.exe"] {
        let output = Command::new(base.join("catalog").join(name))
            .creation_flags(0x08000000)
            .arg("--version")
            .output()
            .map_err(|e| format!("Could not run {name}: {e}"))?;
        if !output.status.success() {
            return Err(format!("{name} could not start."));
        }
    }
    Ok(())
}

fn run(cmd: &mut Command) -> Result<String, String> {
    let out = cmd
        .output()
        .map_err(|e| format!("Could not run YouTube component: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = err
            .lines()
            .find(|s| s.contains("ERROR:"))
            .unwrap_or("YouTube request failed. Check your connection and try again.");
        return Err(msg.chars().take(200).collect());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn valid_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn search(base: &Path, query: &str) -> Result<Vec<Item>, String> {
    let mut cmd = command(base)?;
    let link_id = query
        .strip_prefix("https://youtu.be/")
        .map(|s| s.split(['?', '&', '/']).next().unwrap_or(""))
        .or_else(|| {
            if query.starts_with("https://www.youtube.com/watch?")
                || query.starts_with("https://youtube.com/watch?")
            {
                query
                    .split('?')
                    .nth(1)?
                    .split('&')
                    .find_map(|p| p.strip_prefix("v="))
            } else {
                None
            }
        })
        .filter(|id| valid_id(id));
    if let Some(id) = link_id {
        cmd.args(["--dump-single-json", "--skip-download", "--"])
            .arg(format!("https://www.youtube.com/watch?v={id}"));
        let v: Value =
            serde_json::from_str(&run(&mut cmd)?).map_err(|_| "Invalid video response.")?;
        return Ok(vec![Item {
            id: id.into(),
            title: v["title"].as_str().unwrap_or("Untitled").into(),
            channel: v["channel"]
                .as_str()
                .or_else(|| v["uploader"].as_str())
                .unwrap_or("YouTube")
                .into(),
        }]);
    }
    cmd.args([
        "--flat-playlist",
        "--dump-single-json",
        "--skip-download",
        "--",
    ])
    .arg(format!("ytsearch10:{query}"));
    let data: Value =
        serde_json::from_str(&run(&mut cmd)?).map_err(|_| "Invalid search response.")?;
    Ok(data["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let id = v["id"].as_str()?;
            if !valid_id(id) {
                return None;
            }
            Some(Item {
                id: id.into(),
                title: v["title"].as_str().unwrap_or("Untitled").into(),
                channel: v["channel"]
                    .as_str()
                    .or_else(|| v["uploader"].as_str())
                    .unwrap_or("YouTube")
                    .into(),
            })
        })
        .collect())
}

pub fn stream(base: &Path, id: &str, video: bool) -> Result<String, String> {
    if !valid_id(id) {
        return Err("Invalid YouTube video ID".into());
    }
    let mut cmd = command(base)?;
    cmd.args([
        "--get-url",
        "-f",
        if video {
            "best[ext=mp4][vcodec!=none][acodec!=none]/best"
        } else {
            "bestaudio/best"
        },
        "--",
    ])
    .arg(format!("https://www.youtube.com/watch?v={id}"));
    let url = run(&mut cmd)?;
    if !url.starts_with("https://") || url.contains(['\r', '\n']) {
        return Err("YouTube did not return a playable stream.".into());
    }
    Ok(url)
}

pub fn download(base: &Path, id: &str, video: bool, dir: &Path) -> Result<PathBuf, String> {
    if !valid_id(id) {
        return Err("Invalid YouTube video ID".into());
    }
    let mut cmd = command(base)?;
    cmd.args([
        "--no-progress",
        "--windows-filenames",
        "--no-overwrites",
        "--print",
        "after_move:filepath",
        "--no-simulate",
        "--ffmpeg-location",
    ])
    .arg(if base.join("ffmpeg/ffmpeg.exe").is_file() {
        base.join("ffmpeg/ffmpeg.exe")
    } else {
        base.join("ffmpeg/package/ffmpeg.exe")
    })
    .args([
        "-f",
        if video {
            "bv*[ext=mp4]+ba[ext=m4a]/b[ext=mp4]"
        } else {
            "ba[ext=m4a]/ba"
        },
        "-o",
    ])
    .arg(dir.join("%(title).120B [%(id)s].%(ext)s"))
    .arg("--")
    .arg(format!("https://www.youtube.com/watch?v={id}"));
    let output = run(&mut cmd)?;
    let path = PathBuf::from(output.lines().last().unwrap_or(""));
    if !path.is_file() {
        return Err("Download finished without a usable file.".into());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids() {
        assert!(valid_id("abcdefgh_-1"));
        assert!(!valid_id("../bad"));
    }
    #[test]
    #[ignore = "Requires internet and a built StagePlay runtime"]
    fn youtube_stream_playback() {
        use std::{
            ffi::c_void,
            ptr::null,
            time::{Duration, Instant},
        };
        let base = PathBuf::from(std::env::var_os("STAGEPLAY_TEST_RUNTIME").expect("runtime path"));
        let results = search(&base, "https://www.youtube.com/watch?v=iTHUUjTA-LI").unwrap();
        assert_eq!(results.len(), 1);
        let url = stream(&base, &results[0].id, false).unwrap();
        unsafe extern "C" fn discard(_: *mut c_void, _: *const c_void, _: u32, _: i64) {}
        unsafe {
            let v = crate::vlc::Vlc::load(&base.join("vlc")).unwrap();
            let inst = (v.libvlc_new)(0, null());
            assert!(!inst.is_null());
            let p = crate::vlc::make_stream_player(&v, inst, &url, false).unwrap();
            (v.libvlc_audio_set_callbacks)(
                p,
                Some(discard),
                None,
                None,
                None,
                None,
                std::ptr::null_mut(),
            );
            (v.libvlc_audio_set_format)(p, b"s16l\0".as_ptr() as _, 44100, 2);
            let started = (v.libvlc_media_player_play)(p) == 0;
            let until = Instant::now() + Duration::from_secs(20);
            let mut playing = false;
            while Instant::now() < until {
                if (v.libvlc_media_player_get_time)(p) > 500 {
                    playing = true;
                    break;
                }
                if (v.libvlc_media_player_get_state)(p) == 7 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            (v.libvlc_media_player_stop)(p);
            (v.libvlc_media_player_release)(p);
            (v.libvlc_release)(inst);
            assert!(started && playing, "YouTube stream did not play in VLC");
        }
    }
    #[test]
    #[ignore = "Downloads a public NASA video; requires internet and a built runtime"]
    fn youtube_downloads() {
        let base = PathBuf::from(std::env::var_os("STAGEPLAY_TEST_RUNTIME").expect("runtime path"));
        let dir = base.join("../../vendor/catalog/download-test");
        std::fs::create_dir_all(&dir).unwrap();
        let audio = download(&base, "82jE-yvB8xU", false, &dir).unwrap();
        let video = download(&base, "82jE-yvB8xU", true, &dir).unwrap();
        assert!(audio.metadata().unwrap().len() > 0);
        assert!(video.metadata().unwrap().len() > 0);
        assert_ne!(audio, video);
    }
}
