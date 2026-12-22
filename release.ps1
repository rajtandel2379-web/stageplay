$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
& .\build.ps1
if ($LASTEXITCODE -ne 0) { throw 'Build failed.' }
$cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
if (!$cargo) { $cargo = Join-Path $env:USERPROFILE '.cargo/bin/cargo.exe' }
$version = ((& $cargo metadata --no-deps --format-version 1) | ConvertFrom-Json).packages[0].version
if (!$version) { throw 'Could not read version.' }
$compiler = @(
    $env:STAGEPLAY_ISCC,
    (Join-Path $PSScriptRoot 'vendor/inno/ISCC.exe'),
    'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
    'C:\Program Files\Inno Setup 6\ISCC.exe'
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (!$compiler) { throw 'Install Inno Setup 6 or place its compiler in vendor/inno.' }
[IO.Directory]::CreateDirectory((Join-Path $PSScriptRoot 'artifacts')) | Out-Null
& $compiler "/DAppVersion=$version" '.\installer\StagePlay.iss'
if ($LASTEXITCODE -ne 0) { throw 'Installer compilation failed.' }
Copy-Item 'dist/StagePlay-release/stageplay.exe' 'artifacts/StagePlay-by-Raj-Tandel.exe' -Force
Compress-Archive -Path 'dist/StagePlay-release/*' -DestinationPath 'artifacts/StagePlay-by-Raj-Tandel-Portable.zip' -Force
Write-Host "Release $version is ready in artifacts."
