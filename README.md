# StagePlay by Raj Tandel

A native Windows audio and video performance player built in Rust.

[GitHub repository](https://github.com/rajtandel2379-web/stageplay) · [Download releases](https://github.com/rajtandel2379-web/stageplay/releases/latest)

## Download

Choose **StagePlay-by-Raj-Tandel-Setup.exe** from the latest release for the Windows installer. It lets you choose the installation folder, desktop and Start menu shortcuts, and startup update checks. The portable ZIP includes the application and its runtime. The standalone EXE requires the runtime folders from that ZIP.

## Use

- Switch between Audio and Video, add files or import folders recursively.
- Open **YouTube**, search by title or paste a YouTube watch or short link. Select a result and choose **Use as audio** or **Use as video** to prepare a temporary stream in the player.
- **Download audio** saves an audio file and **Download video** saves an MP4 when a compatible format is available. Choose a folder when prompted. Download only material you own or have permission to download. Completed files are added to the library.
- Streams require an internet connection and may expire. Select the result again to refresh the stream. Waveforms and estimated meters are available for downloaded files.
- Create playlists with **+**. Right-click queue entries to organize, rename, remove, or permanently delete files. Disk deletion requires confirmation.
- Use **Search queue** to filter the current audio or video queue by name. Clear the field to show all entries in the current playlist.
- YouTube streams stay in the queue with a red **YT STREAM · NOT DOWNLOADED** label. Right-click a stream and choose **Download to library** to save it later.
- Use **Float** to move and resize the queue in its own window, **Dock** to return it, or the queue toggle to collapse it. Text fields support standard Windows copy, paste and select-all shortcuts.
- The **Mini player** stays available while browsing. It controls live and preview playback independently and displays video previews. Close its window to hide it and reopen it with **Mini**.
- In-app notices appear near the top of the player for six seconds and can be dismissed with ×. Windows notifications announce available and installed updates when Windows permits notifications.
- Click a waveform or enter a timestamp to cue playback. Drag the live progress bar and release to seek during audio or video playback. Preview and live use independent players and can use separate audio devices.
- **Play direct** starts immediately. **Fade in** starts the selected file using the configured fade-in time. **Stop direct** stops immediately, and **Fade out** uses the configured fade-out time. **Crossfade** transitions to the selected audio track using the longer of the two fade times. Video crossfades are unavailable.
- Master, live and preview volume have independent knobs. Master scales both outputs. Drag a knob vertically or use the mouse wheel.
- Drag knobs vertically or use the mouse wheel. The settings tab provides themes, fade times, volume, device routing, display selection, presets, and optional numeric controls.
- Left and right seek five seconds. Up and down adjust master volume by 5%. Space starts live, C previews, S stops live and X stops all by default.
- Segmented meters show estimated peak dBFS from the decoded waveform and applied volume. Green spans −60 to −18 dBFS, yellow −18 to −6 dBFS, and red −6 to 0 dBFS. Master shows the higher estimated peak of the two outputs. Crossfade peaks use a conservative sum. These values do not measure the physical audio endpoint.
- **About** shows the installed version. **GitHub** opens the repository. **Check updates** checks the latest published release. When a newer installer exists, select **Install update** to download and launch it. The installer can also check at Windows startup and prompts before installing.

Waveforms are scanned with FFmpeg in the background and cached under Local AppData. VLC is the fallback decoder. Test physical audio routing, latency and display placement before a performance.

The dark Windows interface draws on [FerroUI](https://github.com/wieslawsoltes/FerroUI)'s WinUI design language. StagePlay retains its native Win32 controls and VLC window integration. The FerroUI framework is not bundled.

## Build

Requirements are Windows x64, Rust stable with the MSVC build tools, PowerShell, and Inno Setup 6 for installers.

```powershell
.\build.ps1
.\release.ps1
```

The build downloads pinned VLC, FFmpeg, yt-dlp and Deno packages and checks their SHA-256 hashes when preparing the runtime. The catalog components run only for search, streaming preparation and downloads. The release script creates the installer, portable ZIP and executable in `artifacts`. The app uses the Windows `curl.exe` for GitHub update checks and downloads.

## Publishing

Push changes to `main`. The release workflow assigns the next patch version when the current version has already been published, commits the version change, builds and tests the Windows package, then publishes the GitHub release. It needs Actions enabled and permission to write repository contents. A manual version increase in Cargo.toml and Cargo.lock is also supported.

## License

StagePlay source is MIT licensed. Bundled components have their own licenses. See LICENSE and THIRD_PARTY.md.
