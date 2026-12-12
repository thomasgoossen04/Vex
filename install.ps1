# Vex toolchain installer for Windows (`vexup`, `vex` compiler + LSP, `vmm` package manager, and `std`).
#
# Usage (PowerShell):
#   irm https://raw.githubusercontent.com/thomasgoossen04/Vex/main/install.ps1 | iex
#   .\install.ps1 [-Version "0.1.37"] [-NoZig] [-Uninstall]

param(
    [string]$Version = "latest",
    [switch]$WithZig,
    [switch]$NoModifyPath,
    [switch]$Uninstall,
    [switch]$NoZig
)

$ErrorActionPreference = "Stop"

$VexHome = if ($env:VEX_HOME) { $env:VEX_HOME } else { Join-Path $HOME ".vex" }
$Server  = if ($env:VEXUP_SERVER) { $env:VEXUP_SERVER.TrimEnd('/') } else { "https://github.com" }
$Repo    = if ($env:VEXUP_REPO) { $env:VEXUP_REPO.Trim('/') } else { "thomasgoossen04/Vex" }
$BinDir  = Join-Path $VexHome "bin"

if ($Uninstall) {
    if (Test-Path $VexHome) {
        Remove-Item -Recurse -Force $VexHome
        Write-Host "Removed $VexHome"
    }
    exit 0
}

$Arch = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "aarch64" } else { "x86_64" }
$Target = "$Arch-windows"

$CurlArgs = @("-fsSL")
if ($env:VEXUP_TOKEN) {
    $CurlArgs += @("-H", "Authorization: token $($env:VEXUP_TOKEN)")
} elseif ($env:GITHUB_TOKEN) {
    $CurlArgs += @("-H", "Authorization: token $($env:GITHUB_TOKEN)")
}

if ($Version -eq "latest") {
    # GitHub's `releases/latest` returns one release object; Forgejo / Gitea's list returns an array.
    $ApiUrl = if ($Server -match '^https?://(www\.)?github\.com$') {
        "https://api.github.com/repos/$Repo/releases/latest"
    } else {
        "$Server/api/v1/repos/$Repo/releases?limit=1"
    }
    $Json = & curl.exe @CurlArgs $ApiUrl | ConvertFrom-Json
    $Release = @($Json) | Select-Object -First 1
    if (-not $Release -or -not $Release.tag_name) {
        throw "No releases found at $ApiUrl"
    }
    $Tag = $Release.tag_name
    $Ver = $Tag.TrimStart('v')
} else {
    $Ver = $Version.TrimStart('v')
    $Tag = "v$Ver"
}

$Archive = "vex-$Ver-$Target.zip"
$DownloadUrl = "$Server/$Repo/releases/download/$Tag/$Archive"
$WorkDir = Join-Path ([System.IO.Path]::GetTempPath()) "vexup-install-$PID"
New-Item -ItemType Directory -Force -Path $WorkDir | Out-Null

try {
    $ArchivePath = Join-Path $WorkDir $Archive
    Write-Host "Downloading Vex $Ver ($Target)..."
    & curl.exe @CurlArgs -o $ArchivePath $DownloadUrl
    if ($LASTEXITCODE -ne 0) { throw "Failed to download $DownloadUrl" }

    $UnpackDir = Join-Path $WorkDir "unpack"
    Expand-Archive -Path $ArchivePath -DestinationPath $UnpackDir -Force

    $UnpackedRoot = $UnpackDir
    if (-not (Test-Path (Join-Path $UnpackedRoot "bin\vex.exe"))) {
        $Sub = Get-ChildItem -Path $UnpackDir -Directory | Select-Object -First 1
        if ($Sub) { $UnpackedRoot = $Sub.FullName }
    }

    $TcDir = Join-Path (Join-Path $VexHome "toolchains") $Ver
    New-Item -ItemType Directory -Force -Path (Join-Path $VexHome "toolchains") | Out-Null
    if (Test-Path $TcDir) { Remove-Item -Recurse -Force $TcDir }
    Move-Item -Path $UnpackedRoot -Destination $TcDir

    $VexupExe = Join-Path $TcDir "bin\vexup.exe"
    & $VexupExe self install-shims
    & $VexupExe default $Ver
} finally {
    if (Test-Path $WorkDir) { Remove-Item -Recurse -Force $WorkDir }
}

if (-not $NoModifyPath) {
    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if ($UserPath -notlike "*$BinDir*") {
        $NewPath = if ($UserPath) { "$BinDir;$UserPath" } else { $BinDir }
        [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
        $env:Path = "$BinDir;$env:Path"
        Write-Host "Added $BinDir to User PATH"
    }
}

if (-not $NoZig) {
    & (Join-Path $TcDir "bin\vex.exe") toolchain install
    if ($LASTEXITCODE -ne 0) { throw "Zig installation failed" }
}

& (Join-Path $BinDir "vexup.exe") status
