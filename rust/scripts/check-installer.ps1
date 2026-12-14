# Installs the dev and release installers side by side (per user, silent), checks what they
# registered, sends links through the registered schemes and a file through the Open With
# command, then uninstalls both and checks that nothing is left (CI: windows-latest).
#   scripts/check-installer.ps1 -Dev <dev setup.exe> -Release <release setup.exe>
# Links: the dev build writes each link and file it receives to CORNERMARK_LINK_LOG (links.rs).
# The release build logs nothing, so for it the check is that a link starts the app.
# Nothing here captures the screen, taps input or asks for a permission.
param([Parameter(Mandatory)] [string]$Dev, [Parameter(Mandatory)] [string]$Release)
$ErrorActionPreference = "Stop"
$classes = "HKCU:\Software\Classes"
$builds = @(
    @{ Setup = $Dev; Name = "Cornermark Dev"; Id = "local.emretufan.cornermark.dev"; Scheme = "cornermark-dev"; ProgId = "CornermarkDev" },
    @{ Setup = $Release; Name = "Cornermark"; Id = "local.emretufan.cornermark"; Scheme = "cornermark"; ProgId = "Cornermark" }
)
foreach ($b in $builds) {
    $b.Dir = Join-Path $env:LOCALAPPDATA "Programs\$($b.Name)"
    $b.Exe = Join-Path $b.Dir "$($b.Name).exe"
    $b.Command = "`"$($b.Exe)`" `"%1`""
    $b.Uninstall = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$($b.Id)"
    $b.Shortcut = Join-Path ([Environment]::GetFolderPath("Programs")) "$($b.Name).lnk"
}
$failures = 0
function Check([bool]$ok, [string]$what) {
    if ($ok) { Write-Host "ok   $what" } else { Write-Host "FAIL $what"; $script:failures++ }
}
function Value([string]$key, [string]$name) {
    (Get-ItemProperty -Path $key -Name $name -ErrorAction SilentlyContinue).$name
}
function HasValue([string]$key, [string]$name) {
    $null -ne (Get-ItemProperty -Path $key -Name $name -ErrorAction SilentlyContinue)
}
function WaitFor([scriptblock]$condition, [int]$seconds) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) { if (& $condition) { return $true }; Start-Sleep -Milliseconds 250 }
    return [bool](& $condition)
}
function Running([string]$name) { @(Get-Process -Name $name -ErrorAction SilentlyContinue) }

# Install.
foreach ($b in $builds) {
    $p = Start-Process -FilePath $b.Setup -ArgumentList "/S" -Wait -PassThru
    Check ($p.ExitCode -eq 0) "$($b.Name): setup /S exits 0"
}
Check (WaitFor { (Running "Cornermark").Count -eq 0 -and (Running "Cornermark Dev").Count -eq 0 } 5) "a silent install without /R opens nothing"

# What each build registered; both side by side.
$images = ".png", ".jpg", ".jpeg", ".heic"
$videos = ".mp4", ".mov"
foreach ($b in $builds) {
    $n = $b.Name
    Check (Test-Path $b.Exe) "${n}: executable in $($b.Dir)"
    Check (Test-Path (Join-Path $b.Dir "Uninstall.exe")) "${n}: uninstaller"
    Check (Test-Path $b.Shortcut) "${n}: Start menu shortcut"
    Check ((Value $b.Uninstall "DisplayName") -eq $n) "${n}: Settings > Apps entry"
    Check ((Value $b.Uninstall "QuietUninstallString") -like "*Uninstall.exe*/S") "${n}: quiet uninstall string"
    $scheme = Join-Path $classes $b.Scheme
    Check (HasValue $scheme "URL Protocol") "${n}: $($b.Scheme):// is a URL protocol"
    Check ((Value "$scheme\shell\open\command" "(default)") -eq $b.Command) "${n}: $($b.Scheme):// opens $($b.Command)"
    foreach ($kind in "Image", "Video") {
        Check ((Value "$classes\$($b.ProgId).$kind\shell\open\command" "(default)") -eq $b.Command) "${n}: $($b.ProgId).$kind opens the app"
    }
    foreach ($ext in $images) { Check (HasValue "$classes\$ext\OpenWithProgids" "$($b.ProgId).Image") "${n}: Open With for $ext" }
    foreach ($ext in $videos) { Check (HasValue "$classes\$ext\OpenWithProgids" "$($b.ProgId).Video") "${n}: Open With for $ext" }
    Check ((Value "$classes\Applications\$n.exe" "FriendlyAppName") -eq $n) "${n}: listed under Applications"
}

# Links through the registered scheme (dev): the first link starts the app, a later one goes to
# the running app through the single-instance pipe and its own process exits.
# Not `$dev`: PowerShell names are case-blind, and that is the [string] parameter `$Dev`, which
# would turn the build's table into the text "System.Collections.Hashtable".
$devBuild = $builds[0]
$log = Join-Path $env:TEMP "cornermark-link-$PID.log"
Remove-Item $log -ErrorAction SilentlyContinue
$env:CORNERMARK_LINK_LOG = $log
function Logged([string]$line) { (Test-Path $log) -and ((Get-Content $log) -contains $line) }
$cold = "cornermark-dev://check-link/cold-$PID"
Start-Process $cold
Check (WaitFor { Logged $cold } 90) "cornermark-dev:// link starts the app and reaches it"
$warm = "cornermark-dev://check-link/warm-$PID"
Start-Process $warm
Check (WaitFor { Logged $warm } 90) "a second cornermark-dev:// link reaches the running app"
if (-not (Logged $warm)) {
    Write-Host "link log:"; if (Test-Path $log) { Get-Content $log | Out-Host }
    Get-Process -Name $devBuild.Name -ErrorAction SilentlyContinue | Select-Object Id, StartTime, Responding | Out-Host
}
Check (WaitFor { (Running $devBuild.Name).Count -eq 1 } 15) "one Cornermark Dev process runs (single instance)"

# A file through the Open With command Explorer runs, with the app running.
$png = Join-Path $env:TEMP "cornermark check $PID.png"
[IO.File]::WriteAllBytes($png, [byte[]](0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A))
Start-Process -FilePath $devBuild.Exe -ArgumentList "`"$png`""
Check (WaitFor { (Test-Path $log) -and (Select-String -Path $log -SimpleMatch "opened file $png" -Quiet) } 90) "Open With hands the file to the running app"
Get-Content $log -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "  log: $_" }
Stop-Process -Name $devBuild.Name -Force -ErrorAction SilentlyContinue
Remove-Item $png -ErrorAction SilentlyContinue

# The release scheme starts the release build.
Start-Process "cornermark://check-link"
Check (WaitFor { (Running "Cornermark").Count -ge 1 } 90) "cornermark:// link starts Cornermark"
Stop-Process -Name "Cornermark" -Force -ErrorAction SilentlyContinue
Remove-Item Env:CORNERMARK_LINK_LOG

# An update (M3): cargo-packager-updater runs the setup with /S /R over the installed app; /R
# reopens it. Plain /S (above) does not.
$rel = $builds[1]
Check ((Running $rel.Name).Count -eq 0) "Cornermark is closed before the update"
# Not -Wait: it waits for every process the setup starts, and /R starts the app, which runs on.
$p = Start-Process -FilePath $rel.Setup -ArgumentList "/S", "/R" -PassThru
$p.WaitForExit()
Check ($p.ExitCode -eq 0) "Cornermark: setup /S /R exits 0"
Check (WaitFor { (Running $rel.Name).Count -ge 1 } 90) "setup /R reopens Cornermark"
Stop-Process -Name $rel.Name -Force -ErrorAction SilentlyContinue

# Uninstall. NSIS copies the uninstaller to %TEMP% and returns at once: wait for the files to go.
foreach ($b in $builds) {
    $p = Start-Process -FilePath (Join-Path $b.Dir "Uninstall.exe") -ArgumentList "/S" -Wait -PassThru
    Check ($p.ExitCode -eq 0) "$($b.Name): uninstall /S exits 0"
    Check (WaitFor { -not (Test-Path $b.Dir) } 60) "$($b.Name): install folder removed"
}
foreach ($b in $builds) {
    $n = $b.Name
    Check (-not (Test-Path $b.Shortcut)) "${n}: Start menu shortcut removed"
    Check (-not (Test-Path $b.Uninstall)) "${n}: Settings > Apps entry removed"
    Check (-not (Test-Path (Join-Path $classes $b.Scheme))) "${n}: $($b.Scheme):// removed"
    Check (-not (Test-Path "$classes\$($b.ProgId).Image")) "${n}: image ProgID removed"
    Check (-not (Test-Path "$classes\$($b.ProgId).Video")) "${n}: video ProgID removed"
    Check (-not (Test-Path "$classes\Applications\$n.exe")) "${n}: Applications entry removed"
    foreach ($ext in $images) { Check (-not (HasValue "$classes\$ext\OpenWithProgids" "$($b.ProgId).Image")) "${n}: Open With for $ext removed" }
    foreach ($ext in $videos) { Check (-not (HasValue "$classes\$ext\OpenWithProgids" "$($b.ProgId).Video")) "${n}: Open With for $ext removed" }
    Check (-not (HasValue "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" $b.Id)) "${n}: no login item left"
}

if ($failures -gt 0) { Write-Host "$failures check(s) failed"; exit 1 }
Write-Host "installer checks passed"
