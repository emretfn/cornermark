# Builds the Windows installer on Windows (CI: windows-latest), as scripts/windows.sh does from a Mac.
#   scripts/windows-installer.ps1            -> target/windows/Cornermark-Dev-<version>-<arch>-setup.exe
#   scripts/windows-installer.ps1 -Release   -> target/windows/Cornermark-<version>-<arch>-setup.exe
# Builds the release profile of the cornermark crate (with CORNERMARK_RELEASE=1 for -Release), then
# runs makensis (NSIS 3; installed with Chocolatey when the runner lacks it). Prints the setup path.
param([switch]$Release, [string]$Target = "x86_64-pc-windows-msvc")
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$arch = if ($Target -like "aarch64*") { "arm64" } else { "x64" }
if ($Release) {
    $env:CORNERMARK_RELEASE = "1"
    $name = "Cornermark"; $id = "local.emretufan.cornermark"; $scheme = "cornermark"; $progid = "Cornermark"
    $ico = "crates/cornermark/assets/cornermark.ico"; $file = "Cornermark-$version-$arch"
} else {
    Remove-Item Env:CORNERMARK_RELEASE -ErrorAction SilentlyContinue
    $name = "Cornermark Dev"; $id = "local.emretufan.cornermark.dev"; $scheme = "cornermark-dev"; $progid = "CornermarkDev"
    $ico = "crates/cornermark/assets/cornermark-dev.ico"; $file = "Cornermark-Dev-$version-$arch"
}

cargo build --locked --release -p cornermark --target $Target
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
# An absolute Windows path: makensis reads it whatever its own working folder is.
$bin = Join-Path (Get-Location).Path "target\$Target\release\cornermark.exe"
if (-not (Test-Path $bin)) {
    Get-ChildItem "target\$Target\release" -ErrorAction SilentlyContinue | Out-Host
    throw "no $bin after the build"
}

$makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $makensis) { $makensis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
if (-not (Test-Path $makensis)) {
    choco install nsis -y --no-progress | Out-Host
    $makensis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
}
New-Item -ItemType Directory -Force target/windows | Out-Null
$out = "target/windows/$file-setup.exe"
& $makensis -V2 -NOCD -INPUTCHARSET UTF8 "-DNAME=$name" "-DAPPID=$id" "-DSCHEME=$scheme" "-DPROGID=$progid" `
    "-DEXE=$name.exe" "-DSRC=$bin" "-DICON=$ico" "-DVERSION=$version" "-DOUT=$out" installer/cornermark.nsi | Out-Host
if ($LASTEXITCODE -ne 0) { throw "makensis failed" }
Write-Output (Resolve-Path $out).Path
