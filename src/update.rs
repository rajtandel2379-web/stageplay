use std::ptr::null_mut;
use std::{
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
};
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::*};
pub const REPO: &str = "https://github.com/rajtandel2379-web/stageplay";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ASSET: &str = "StagePlay-by-Raj-Tandel-Setup.exe";
#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub url: String,
}
fn version(s: &str) -> Option<[u32; 3]> {
    let mut p = s.trim_start_matches('v').split('.');
    let a = p.next()?.parse().ok()?;
    let b = p.next()?.parse().ok()?;
    let c = p.next()?.parse().ok()?;
    if p.next().is_some() {
        None
    } else {
        Some([a, b, c])
    }
}
fn curl() -> Command {
    let mut c = Command::new("curl.exe");
    c.creation_flags(0x08000000).stdin(Stdio::null());
    c
}
pub fn check() -> Result<Option<Release>, String> {
    let out = curl()
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--max-time",
            "25",
            "--user-agent",
            "StagePlay-by-Raj-Tandel",
            "https://api.github.com/repos/rajtandel2379-web/stageplay/releases/latest",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("GitHub update check unavailable.".into());
    }
    let json: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|_| "Invalid release response.")?;
    let tag = json["tag_name"].as_str().ok_or("Release has no version.")?;
    let remote = version(tag).ok_or("Release version is not supported.")?;
    if remote <= version(VERSION).unwrap_or([0, 0, 0]) {
        return Ok(None);
    }
    let url = json["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str() == Some(ASSET)))
        .and_then(|a| a["browser_download_url"].as_str())
        .ok_or("Release installer is not available yet.")?;
    let expected = format!("{REPO}/releases/download/{tag}/{ASSET}");
    if url != expected {
        return Err("Unexpected release asset address.".into());
    }
    Ok(Some(Release {
        version: tag.trim_start_matches('v').into(),
        url: url.into(),
    }))
}
pub fn download(r: &Release) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("StagePlay-update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(ASSET);
    let out = curl()
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--max-time",
            "900",
            "--output",
        ])
        .arg(&path)
        .arg(&r.url)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&path);
        return Err("Download failed. Try again later.".into());
    }
    Ok(path)
}
pub fn open(target: &str) -> Result<(), String> {
    unsafe {
        use std::os::windows::ffi::OsStrExt;
        let wide = |s: &str| {
            std::ffi::OsStr::new(s)
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>()
        };
        let result = ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide(target).as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        if result as usize <= 32 {
            Err("Windows could not open the requested item.".into())
        } else {
            Ok(())
        }
    }
}
pub fn boot_check() {
    if let Ok(Some(r)) = check() {
        crate::notifications::background(
            "StagePlay update available",
            &format!("Version {} is ready to install.", r.version),
        );
        unsafe {
            let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
            let msg = format!(
                "StagePlay by Raj Tandel {} is available. Download and install it now?",
                r.version
            );
            if MessageBoxW(
                null_mut(),
                wide(&msg).as_ptr(),
                wide("StagePlay by Raj Tandel").as_ptr(),
                MB_YESNO | MB_ICONINFORMATION,
            ) == IDYES
            {
                if let Err(e) = download(&r).and_then(|p| open(&p.to_string_lossy())) {
                    MessageBoxW(
                        null_mut(),
                        wide(&e).as_ptr(),
                        wide("StagePlay by Raj Tandel").as_ptr(),
                        MB_OK | MB_ICONERROR,
                    );
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert_eq!(version("v1.2.0"), Some([1, 2, 0]));
        assert!(version("1.2").is_none());
    }
}
