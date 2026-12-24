#Requires -Version 5.1
<#
.SYNOPSIS
    Opens the real Butler setup and uninstaller in GitHub Actions, clicks through them and saves a PNG of each page
    (welcome, licence, for whom, the question that an administrator gets for "Only for me", folder, finish, uninstaller). "For everyone" has a fixed folder and no folder page, so the
    folder page is shown through "Only for me" so that a person can look at them. Windows PowerShell 5.1
    (UI Automation is not in PowerShell 7). Runs only when GITHUB_ACTIONS and CI are "true"; it installs for everyone.
.PARAMETER Setup
    Butler_<version>_x64-setup.exe (built with windows/build-installer.ps1).
.PARAMETER OutDir
    Folder for the PNG files (the job uploads it as an artifact).
#>
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$OutDir)
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:CI -ne 'true') {
    Write-Error 'installer-pages.ps1 installs Butler for real. It runs only in GitHub Actions. Nothing was done.'
    exit 2
}
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
. (Join-Path $PSScriptRoot 'win32-ui.ps1')
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path -LiteralPath $OutDir).Path
$script:n = 0

function Desktop-Shot([string]$name) {
    $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
    $g.Dispose()
    $file = Join-Path $OutDir $name
    $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
    Write-Host "  saved $file"
}
# On every failure: a picture of the whole desktop, and every top-level window with process, class, title and buttons.
function Fail([string]$why) {
    Write-Host "FAILED: $why"
    try { Add-Type -AssemblyName System.Windows.Forms; Desktop-Shot 'FAILURE-desktop.png' } catch { Write-Host "  (no desktop picture: $($_.Exception.Message))" }
    Write-Host '--- visible top-level windows ---'
    Write-Host ([Win]::Dump())
    throw $why
}
function Shot([IntPtr]$h, [string]$name) {
    Start-Sleep -Milliseconds 700
    $r = New-Object Win+RECT
    [void][Win]::GetWindowRect($h, [ref]$r)
    $bmp = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $dc = $g.GetHdc()
    [void][Win]::PrintWindow($h, $dc, 2)
    $g.ReleaseHdc($dc); $g.Dispose()
    $script:n++
    $file = Join-Path $OutDir ('{0:D2}-{1}.png' -f $script:n, $name)
    $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
    Write-Host "  saved $file"
}
function Wait-Window([Diagnostics.Process]$p, [int]$seconds = 30) {
    $until = (Get-Date).AddSeconds($seconds)
    do { $h = [Win]::TopOf([uint32]$p.Id); if ($h -ne [IntPtr]::Zero) { return $h }; Start-Sleep -Milliseconds 300 } while ((Get-Date) -lt $until)
    Fail "the window of process $($p.Id) did not open within $seconds s"
}
# The message box of the setup is a window of its own, so it is looked for among all windows of the process.
function Wait-Question([Diagnostics.Process]$p, [string]$pattern, [int]$seconds = 20) {
    $until = (Get-Date).AddSeconds($seconds)
    do { $w = [Win]::WindowWith([uint32]$p.Id, $pattern); if ($w -ne [IntPtr]::Zero) { return $w }; Start-Sleep -Milliseconds 300 } while ((Get-Date) -lt $until)
    Fail "no window with a button '$pattern' appeared within $seconds s"
}
function Wait-Button([IntPtr]$top, [string]$pattern, [int]$seconds = 40) {
    $until = (Get-Date).AddSeconds($seconds)
    do { $b = [Win]::FindButton($top, $pattern); if ($b -ne [IntPtr]::Zero) { return $b }; Start-Sleep -Milliseconds 300 } while ((Get-Date) -lt $until)
    Fail "button '$pattern' did not appear within $seconds s"
}
# Waits for the button, takes the picture of the page, then clicks it.
function Page([IntPtr]$top, [string]$button, [string]$name, [int]$seconds = 40) {
    $b = Wait-Button $top $button $seconds
    Shot $top $name
    [Win]::Click($b)
}

# A click that arrives before the page is ready is lost. For the button that ends the program, a second click does no harm,
# so it is repeated until the process is gone (a button of a page in the middle is not repeated: it could skip the next page).
function Close-With([IntPtr]$top, [string]$pattern, [Diagnostics.Process]$proc, [string]$what) {
    $until = (Get-Date).AddSeconds(40)
    do {
        $b = [Win]::FindButton($top, $pattern)
        if ($b -ne [IntPtr]::Zero) { [Win]::Click($b) }
        if ($proc.WaitForExit(3000)) { return }
    } while ((Get-Date) -lt $until)
    Fail "$what did not close"
}

$dir = Join-Path $env:LOCALAPPDATA 'Programs\Butler'
Write-Host '== setup'
$p = Start-Process -FilePath $Setup -PassThru
$h = Wait-Window $p
Page $h '^Next' 'welcome'
Page $h '^I Agree' 'licence'
# "For everyone" (the default) has a fixed folder and no folder page; choose "Only for me" to see that page.
$all = Wait-Button $h '^For everyone'
Shot $h 'for-whom'
[Win]::Choose((Wait-Button $h '^Only for me'))
Start-Sleep -Milliseconds 300
Shot $h 'for-whom-only-me'
[Win]::Click((Wait-Button $h '^Next'))
# The runner is an administrator, so the setup asks whether "Only for me" should install for this account.
$q = Wait-Question $p '^Yes'
Shot $q 'question-administrator'
[Win]::Click([Win]::FindButton($q, '^Yes'))
Page $h '^Install' 'folder'
$f = Wait-Button $h '^Finish' 120
Shot $h 'finish'
Close-With $h '^Finish' $p 'the setup'

Write-Host '== uninstaller'
$u = Start-Process -FilePath (Join-Path $dir 'uninstall.exe') -ArgumentList "_?=$dir" -PassThru
$h = Wait-Window $u
Page $h '^Next' 'uninstaller-welcome'
Page $h '^Uninstall' 'uninstaller-confirm'
$c = Wait-Button $h '^Close' 60
Shot $h 'uninstaller-done'
Close-With $h '^Close' $u 'the uninstaller'
Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue
Write-Host "Saved $script:n page screenshots to $OutDir"
