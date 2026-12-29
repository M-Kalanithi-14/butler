#Requires -Version 5.1
<#
.SYNOPSIS
    Builds Butler_<version>_x64-setup.exe from a butler.exe with NSIS (butler.nsi). Does not run it.
.PARAMETER Makensis
    Path of makensis.exe. Default: the one in PATH, else the NSIS that Tauri downloads for Alfred.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Out,
    [string]$Makensis
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..\..')).Path
if (-not $Makensis) {
    $cmd = Get-Command makensis.exe -ErrorAction SilentlyContinue
    $Makensis = if ($cmd) { $cmd.Source } else { Join-Path $env:LOCALAPPDATA 'tauri\NSIS-3.13\makensis.exe' }
}
if (-not (Test-Path -LiteralPath $Makensis)) { throw "makensis.exe not found: $Makensis" }
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Out) | Out-Null
$mit = Join-Path $root 'LICENSE-MIT'
$apache = Join-Path $root 'LICENSE-APACHE'
$notices = Join-Path $root 'Butler-THIRD-PARTY.txt'
if (-not (Test-Path -LiteralPath $notices -PathType Leaf)) { throw 'Run python .github/notices.py --download Butler before building the installer.' }

# One text for the licence page: both licences of the repository, unchanged (UTF-16 with a mark, which NSIS reads for sure).
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("butler-licence-" + [guid]::NewGuid().ToString('N') + '.txt')
try {
    $nl = "`r`n"
    $text = "Butler is free software. You may use it under either of these two licences, as you choose.$nl$nl" +
    "=== MIT License ===$nl$nl" + ((Get-Content -Raw -LiteralPath $mit -Encoding UTF8) -replace "`r?`n", $nl) + "$nl$nl" +
    "=== Apache License 2.0 ===$nl$nl" + ((Get-Content -Raw -LiteralPath $apache -Encoding UTF8) -replace "`r?`n", $nl)
    [IO.File]::WriteAllText($tmp, $text, [Text.UnicodeEncoding]::new($false, $true))
    $args = @(
        '/WX', '/V2',
        "/DVERSION=$Version", "/DOUTFILE=$Out", "/DBUTLER_EXE=$Exe",
        "/DICON=$(Join-Path $root 'assets\icon\butler.ico')",
        "/DWELCOME_BMP=$(Join-Path $PSScriptRoot 'welcome.bmp')",
        "/DNOTICES=$notices",
        "/DLICENSE_PAGE=$tmp", "/DLICENSE_MIT=$mit", "/DLICENSE_APACHE=$apache",
        (Join-Path $PSScriptRoot 'butler.nsi')
    )
    & $Makensis @args
    if ($LASTEXITCODE) { throw "makensis failed (exit code $LASTEXITCODE)" }
} finally { Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue }
if (-not (Test-Path -LiteralPath $Out -PathType Leaf)) { throw "makensis did not write $Out" }
Write-Host "Built $Out"
