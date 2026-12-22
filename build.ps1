$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$catalog = Join-Path $PSScriptRoot 'vendor/catalog'
[IO.Directory]::CreateDirectory($catalog) | Out-Null
if (!(Test-Path (Join-Path $catalog 'yt-dlp.exe'))) {
    $yt = Join-Path $catalog 'yt-dlp.exe'
    Invoke-WebRequest 'https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp.exe' -OutFile $yt
    if ((Get-FileHash $yt -Algorithm SHA256).Hash -ne '4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6') { throw 'YouTube component checksum mismatch.' }
}
if (!(Test-Path (Join-Path $catalog 'deno.exe'))) {
    $archive = Join-Path $catalog 'deno.zip'
    Invoke-WebRequest 'https://github.com/denoland/deno/releases/download/v2.9.10/deno-x86_64-pc-windows-msvc.zip' -OutFile $archive
    if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne 'a450f28de01bcad49005eb4a1963883e871c19a0a1f642292882e5d079f3482d') { throw 'Runtime package checksum mismatch.' }
    Expand-Archive $archive $catalog -Force
}
$ffmpeg = Join-Path $PSScriptRoot 'vendor/ffmpeg/package/ffmpeg.exe'
if (!(Test-Path $ffmpeg)) {
    $archive = Join-Path $PSScriptRoot 'ffmpeg.tgz'
    $ffhash = '2AA313BE3585994D710197BC4196F5FCBB6A1469BE1013B24D200E45D773592F'
    if (!(Test-Path $archive) -or (Get-FileHash $archive -Algorithm SHA256).Hash -ne $ffhash) {
        Invoke-WebRequest 'https://registry.npmjs.org/@ffmpeg-installer/win32-x64/-/win32-x64-4.1.0.tgz' -OutFile $archive
    }
    if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne $ffhash) { throw 'FFmpeg package checksum mismatch.' }
    $ffdir = Join-Path $PSScriptRoot 'vendor/ffmpeg'
    [IO.Directory]::CreateDirectory($ffdir) | Out-Null
    & tar -xf $archive -C $ffdir
    if ($LASTEXITCODE -ne 0 -or !(Test-Path $ffmpeg)) { throw 'FFmpeg extraction failed.' }
}
$version = '3.0.24'
$hash = '3DA3F37EE2B2B10E5C788D830A3B513658C36521EA1B0F966ED86EB69F41EF3C'
$runtime = Join-Path $PSScriptRoot 'vendor/vlc'
if (!(Test-Path (Join-Path $runtime 'libvlc.dll')) -or !(Test-Path (Join-Path $runtime 'plugins'))) {
    $package = Join-Path $PSScriptRoot 'vlc.nupkg'
    if (!(Test-Path $package) -or (Get-FileHash $package -Algorithm SHA256).Hash -ne $hash) {
        Invoke-WebRequest -Uri "https://api.nuget.org/v3-flatcontainer/videolan.libvlc.windows/$version/videolan.libvlc.windows.$version.nupkg" -OutFile $package
    }
    if ((Get-FileHash $package -Algorithm SHA256).Hash -ne $hash) { throw 'VLC package checksum mismatch.' }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($package)
    try {
        foreach ($entry in $zip.Entries) {
            if ($entry.FullName -match '^build/x64/(libvlc\.dll|libvlccore\.dll|plugins/.+|hrtfs/.+|lua/.+)$' -and $entry.Name) {
                $relative = $entry.FullName.Substring(10).Replace('/', [IO.Path]::DirectorySeparatorChar)
                $dest = [IO.Path]::GetFullPath((Join-Path $runtime $relative))
                if (!$dest.StartsWith(([IO.Path]::GetFullPath($runtime) + [IO.Path]::DirectorySeparatorChar), [StringComparison]::OrdinalIgnoreCase)) { throw 'Invalid package path.' }
                [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest)) | Out-Null
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $dest, $true)
            }
        }
    } finally { $zip.Dispose() }
}
$cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
if (!$cargo) { $cargo = Join-Path $env:USERPROFILE '.cargo/bin/cargo.exe' }
& $cargo test --locked --target x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) { throw 'Tests failed.' }
& $cargo build --locked --release --target x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) { throw 'Build failed.' }
$dist = Join-Path $PSScriptRoot 'dist/StagePlay-release'
[IO.Directory]::CreateDirectory($dist) | Out-Null
Copy-Item 'target/x86_64-pc-windows-msvc/release/stageplay.exe' $dist -Force
$icon = Get-ChildItem 'target/x86_64-pc-windows-msvc/release/build' -Recurse -Filter stageplay.ico | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (!$icon) { throw 'Application icon missing.' }
Copy-Item $icon.FullName (Join-Path $dist 'stageplay.ico') -Force
$ffDist = Join-Path $dist 'ffmpeg'
[IO.Directory]::CreateDirectory((Join-Path $dist 'catalog')) | Out-Null
Copy-Item (Join-Path $catalog 'yt-dlp.exe'),(Join-Path $catalog 'deno.exe') (Join-Path $dist 'catalog') -Force
Copy-Item 'licenses/yt-dlp-LICENSE.txt','licenses/deno-LICENSE.md' (Join-Path $dist 'catalog') -Force
[IO.Directory]::CreateDirectory($ffDist) | Out-Null
Copy-Item $ffmpeg $ffDist -Force
& $ffmpeg -L 2>&1 | Out-File (Join-Path $ffDist 'LICENSE-NOTICE.txt') -Encoding utf8
& $ffmpeg -buildconf 2>&1 | Out-File (Join-Path $ffDist 'BUILD-CONFIG.txt') -Encoding utf8
$vlcDist = Join-Path $dist 'vlc'
[IO.Directory]::CreateDirectory($vlcDist) | Out-Null
foreach ($name in @('libvlc.dll','libvlccore.dll','plugins','hrtfs','lua')) {
    $source = Join-Path $runtime $name
    if (Test-Path $source) { Copy-Item -LiteralPath $source -Destination $vlcDist -Recurse -Force }
}
Copy-Item 'README.md','THIRD_PARTY.md','LICENSE' $dist -Force
Write-Host "Ready: $dist\stageplay.exe"




