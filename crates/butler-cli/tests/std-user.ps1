#Requires -Version 5.1
# Runs as a standard user, started by installer.ps1 (GitHub Actions only). Prints what this session looks like, so that a
# failure shows its cause, then runs the setup the way a person without administrator rights would and prints what it said.
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Butler,
    [Parameter(Mandatory)][string]$Mode
)
$ErrorActionPreference = 'Continue'
"whoami: $(whoami)"
foreach ($n in 'TEMP', 'TMP', 'LOCALAPPDATA', 'APPDATA', 'USERPROFILE') { "$n=$([Environment]::GetEnvironmentVariable($n))" }
$probe = Join-Path $env:TEMP 'butler-probe.txt'
try { Set-Content -LiteralPath $probe 'x' -ErrorAction Stop; Remove-Item -LiteralPath $probe; 'TEMP can be written: yes' } catch { "TEMP can be written: NO ($($_.Exception.Message))" }
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Butler'
$o = & $Butler path check-dir --dir $dir 2>&1
"butler path check-dir --dir '$dir': exit code $LASTEXITCODE, $o"
$p = Start-Process -FilePath $Setup -ArgumentList '/S', $Mode -Wait -PassThru
"setup /S $Mode : exit code $($p.ExitCode)"
$log = Join-Path $env:TEMP 'butler-setup.log'
if (Test-Path -LiteralPath $log) { 'butler-setup.log says:'; Get-Content -LiteralPath $log }
exit $p.ExitCode
