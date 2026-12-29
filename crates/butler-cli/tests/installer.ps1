#Requires -Version 5.1
<#
.SYNOPSIS
    Installs, updates and uninstalls the real Butler setup (SPEC-004 AC-21). It changes the system PATH, Program Files
    and the registry, so it runs ONLY in GitHub Actions (GITHUB_ACTIONS and CI both "true"). It stops at once anywhere else.
.PARAMETER Exe
    A release build of butler.exe (cargo build --release -p butler-cli).
.PARAMETER HooksExe
    The same butler built with --features test-hooks (copied away before it overwrote Exe). It is installed by the real
    setup to run `butler update` against a local, throw-away-key manifest (tests/installed_update.rs).
.PARAMETER Makensis
    makensis.exe (the job installs NSIS 3.13 with a fixed SHA-256).
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$HooksExe,
    [Parameter(Mandatory)][string]$Makensis
)
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:CI -ne 'true') {
    Write-Error 'installer.ps1 changes the real PATH and Program Files. It runs only in GitHub Actions (GITHUB_ACTIONS=true and CI=true). Nothing was done.'
    exit 2
}
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..\..')).Path
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$HooksExe = (Resolve-Path -LiteralPath $HooksExe).Path
$build = Join-Path $PSScriptRoot '..\windows\build-installer.ps1'
$work = Join-Path $env:RUNNER_TEMP 'butler-installer-test'
New-Item -ItemType Directory -Force -Path $work | Out-Null

$version = [regex]::Match((Get-Content -Raw -LiteralPath (Join-Path $root 'Cargo.toml')), '(?ms)^\[workspace\.package\]\s*$.*?^version\s*=\s*"([^"]+)"').Groups[1].Value
$oldVersion = '0.9.0'
$systemDir = Join-Path $env:ProgramFiles 'Butler'
$userDir = Join-Path $env:LOCALAPPDATA 'Programs\Butler'
$failures = [System.Collections.Generic.List[string]]::new()
$planted = @()
$skipped = [System.Collections.Generic.List[string]]::new()
# A step that cannot run here is listed at the end; it never passes silently.
function Skip([string]$what) { Write-Host "  SKIP $what"; Write-Host "::warning::Not run: $what"; $script:skipped.Add($what) }
# A local test account. `net user` asks a question for a password of more than 14 characters, and without a person to
# answer it creates nothing, so the passwords here are short.
function New-TestUser([string]$name) {
    net user $name 'Qw3!rty-8zXp' /add | Out-Null
    if ($LASTEXITCODE) { throw "the test account $name could not be made (net user exit code $LASTEXITCODE)" }
}
# Does the account (a name or a SID) have an explicit "modify" entry on the path?
function Has-Modify([string]$path, [string]$who) {
    $sid = if ($who -like 'S-1-*') { $who } else { ([Security.Principal.NTAccount]$who).Translate([Security.Principal.SecurityIdentifier]).Value }
    [bool]((Get-Acl $path).Access | Where-Object { -not $_.IsInherited -and $_.AccessControlType -eq 'Allow' -and $_.IdentityReference.Translate([Security.Principal.SecurityIdentifier]).Value -eq $sid -and (([int]$_.FileSystemRights -band 197055) -eq 197055) })
}
function Invoke-Icacls { icacls @args | Out-Null; if ($LASTEXITCODE) { throw "icacls $args failed with exit code $LASTEXITCODE" } }
function Check([bool]$ok, [string]$what) {
    if ($ok) { Write-Host "  ok   $what" } else { Write-Host "  FAIL $what"; $script:failures.Add($what) }
}

# --- registry helpers: raw values, never expanded
$sysKeyPath = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
function Get-RawPath([string]$scope) {
    $k = if ($scope -eq 'system') { [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($sysKeyPath) } else { [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment') }
    try {
        $v = $k.GetValue('Path', $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        $t = if ($null -eq $v) { $null } else { $k.GetValueKind('Path').ToString() }
        return [pscustomobject]@{ Value = $v; Kind = $t }
    } finally { $k.Dispose() }
}
function Set-RawPath([string]$scope, $saved) {
    $k = if ($scope -eq 'system') { [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($sysKeyPath, $true) } else { [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true) }
    try {
        if ($null -eq $saved.Value) { $k.DeleteValue('Path', $false) }
        else { $k.SetValue('Path', $saved.Value, [Microsoft.Win32.RegistryValueKind]$saved.Kind) }
    } finally { $k.Dispose() }
}
function Count-Entry([string]$scope, [string]$dir) {
    $v = (Get-RawPath $scope).Value
    if ($null -eq $v) { return 0 }
    return @($v.Split(';') | Where-Object { $_.Trim('"').TrimEnd('\') -ieq $dir.TrimEnd('\') }).Count
}

# --- run `butler --version` from another folder in a NEW cmd, PowerShell and Git Bash whose environment is read freshly from the registry
# What a new terminal gets: the system PATH, then the user PATH, both with their %NAMES% filled in.
function Join-Fresh([string]$system, [string]$user) {
    $m = [Environment]::ExpandEnvironmentVariables($system)
    if ($user) { $m + ';' + [Environment]::ExpandEnvironmentVariables($user) } else { $m }
}
function Get-FreshPath { Join-Fresh (Get-RawPath 'system').Value (Get-RawPath 'user').Value }
function Invoke-Fresh([string]$file, [string[]]$arguments) {
    $psi = [Diagnostics.ProcessStartInfo]::new($file)
    foreach ($a in $arguments) { $psi.ArgumentList.Add($a) }
    $psi.WorkingDirectory = $env:SystemRoot
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.Environment['Path'] = Get-FreshPath
    $p = [Diagnostics.Process]::Start($psi)
    $out = $p.StandardOutput.ReadToEnd() + $p.StandardError.ReadToEnd()
    $p.WaitForExit()
    return [pscustomobject]@{ Code = $p.ExitCode; Output = $out.Trim() }
}
function Check-Terminals([string]$ver, [string]$label) {
    $bash = Join-Path ${env:ProgramFiles} 'Git\bin\bash.exe'
    $runs = @(
        @{ n = 'cmd'; f = "$env:SystemRoot\System32\cmd.exe"; a = @('/c', 'butler --version') },
        @{ n = 'Windows PowerShell'; f = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"; a = @('-NoProfile', '-Command', 'butler --version') },
        @{ n = 'Git Bash'; f = $bash; a = @('-lc', 'butler --version') }
    )
    foreach ($r in $runs) {
        $res = Invoke-Fresh $r.f $r.a
        Check ($res.Code -eq 0 -and $res.Output -match "butler\s+$([regex]::Escape($ver))") "$label : butler --version in a new $($r.n) from another folder ($($res.Output))"
    }
}

# A process that Explorer starts gets its environment from Explorer, which re-reads it when the broadcast arrives:
# this proves the broadcast, not just the registry. Not built by this script.
function Check-Explorer([string]$ver, [string]$label) {
    if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Check $false "Explorer is not running ($label): the broadcast cannot be seen through it"; return }
    $cmd = Join-Path $work 'from-explorer.cmd'
    $out = Join-Path $work 'from-explorer.txt'
    Remove-Item -LiteralPath $out -ErrorAction SilentlyContinue
    Set-Content -LiteralPath $cmd "@echo off`r`ncd /d %SystemRoot%`r`nbutler --version > `"$out`" 2>&1"
    Start-Process explorer.exe -ArgumentList "`"$cmd`""
    $until = (Get-Date).AddSeconds(30)
    while (-not (Test-Path $out) -and (Get-Date) -lt $until) { Start-Sleep -Milliseconds 500 }
    $text = if (Test-Path $out) { (Get-Content -Raw $out).Trim() } else { '' }
    Check ($text -match "butler\s+$([regex]::Escape($ver))") "$label : butler --version in a shell that Explorer started ($text)"
}
function Build-Setup([string]$ver, [string]$from = $Exe, [string]$tag = '') {
    $out = Join-Path $work "Butler_${ver}${tag}_x64-setup.exe"
    & $build -Version $ver -Exe $from -Out $out -Makensis $Makensis | Out-Null
    return $out
}
# A silent setup that stops says why in butler-setup.log (Program Files with administrator rights, else the temp folder):
# print it, so that no exit code is a riddle.
$setupLogs = @((Join-Path $env:ProgramFiles 'butler-setup.log'), (Join-Path $env:TEMP 'butler-setup.log'))
function Show-SetupLog {
    foreach ($log in $setupLogs) {
        if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log | ForEach-Object { Write-Host "         setup said: $_" }; Remove-Item -LiteralPath $log -Force }
    }
}
function Run-Setup([string]$setup, [string[]]$arguments) {
    Show-SetupLog
    $p = Start-Process -FilePath $setup -ArgumentList $arguments -Wait -PassThru
    Show-SetupLog
    # Whatever the exit code: no private helper folder may stay in Program Files (the leftovers made on purpose excepted).
    $left = @(Get-ChildItem -LiteralPath $env:ProgramFiles -Force -Directory -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^\.butler-setup-\d+$' -and $_.Name -notin $script:planted })
    if ($left.Count) { $script:failures.Add("helper folder left in Program Files after exit code $($p.ExitCode) of: $arguments"); Write-Host "  FAIL leftover after exit code $($p.ExitCode)" }
    return $p.ExitCode
}
function Run-Uninstall([string]$dir, [string]$scope) {
    # `_?=` makes the uninstaller run in place and wait; it then cannot delete itself, so that is done here.
    Show-SetupLog
    $p = Start-Process -FilePath (Join-Path $dir 'uninstall.exe') -ArgumentList '/S', "_?=$dir" -Wait -PassThru
    Show-SetupLog
    $left = @(Get-ChildItem -LiteralPath $env:ProgramFiles -Force -Directory -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^\.butler-setup-\d+$' -and $_.Name -notin $script:planted })
    if ($left.Count) { $script:failures.Add("helper folder left in Program Files after uninstall exit code $($p.ExitCode)"); Write-Host '  FAIL leftover after uninstall' }
    $script:butlerLeft = Test-Path -LiteralPath (Join-Path $dir 'butler.exe')
    Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue
    return $p.ExitCode
}
function Uninstall-Version([string]$hive) {
    $k = "$hive`:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Butler"
    if (Test-Path $k) { return (Get-ItemProperty $k) } else { return $null }
}

. (Join-Path $PSScriptRoot 'win32-ui.ps1')   # [EnvListener]: a hidden top-level window that counts the broadcasts
[EnvListener]::Start()
function Debris { @(Get-ChildItem -LiteralPath $env:ProgramFiles -Force -Filter '.butler-setup-*' -ErrorAction SilentlyContinue).Count }

$savedSystem = Get-RawPath 'system'
$savedUser = Get-RawPath 'user'
try {
    Write-Host "Butler $version, building the setups"
    $setupNew = Build-Setup $version
    $setupOld = Build-Setup $oldVersion
    foreach ($s in $setupNew, $setupOld) {
        $bytes = [IO.File]::ReadAllBytes($s)
        $latin = [Text.Encoding]::Latin1.GetString($bytes)
        foreach ($n in $env:USERNAME, $root) {
            Check (-not $latin.Contains($n) -and -not $latin.Contains([Text.Encoding]::Latin1.GetString([Text.Encoding]::Unicode.GetBytes($n)))) "no personal or project path in $(Split-Path -Leaf $s): $n"
        }
    }

    # A system PATH of more than 4000 characters with %VARIABLES% and an empty entry, kept equal over install and uninstall.
    # What a new terminal gets is about 6,000 characters: Command Prompt cannot use more than 8,191 (see the longer one below).
    $original = $savedSystem.Value
    function New-LongPath([int]$wanted) {
        $parts = [System.Collections.Generic.List[string]]::new()
        do {
            $parts.Add("%SystemRoot%\ButlerTest\p$($parts.Count)")
            $v = if ($original) { $original.TrimEnd(';') + ';;' + ($parts -join ';') + ';' } else { $parts -join ';' }
        } while ((Join-Fresh $v $savedUser.Value).Length -lt $wanted)
        return $v
    }
    $base = New-LongPath 6000
    Set-RawPath 'system' ([pscustomobject]@{ Value = $base; Kind = 'ExpandString' })
    $before = Get-RawPath 'system'
    $freshLen = (Get-FreshPath).Length
    Check ($before.Value.Length -gt 4000 -and $freshLen -lt 7900) "system PATH is longer than 4000 characters ($($before.Value.Length)), and a new terminal gets $freshLen, below the 8,191 of Command Prompt"

    Write-Host '== for everyone, silent'
    $n0 = [EnvListener]::Count
    Check ((Run-Setup $setupNew @('/S', '/ALLUSERS')) -eq 0) 'setup exit code 0'
    Check (Test-Path (Join-Path $systemDir 'butler.exe')) 'butler.exe is in Program Files'
    Check ((Get-Item (Join-Path $systemDir 'Butler-THIRD-PARTY.txt')).Length -gt 0) 'third-party notices are installed'
    $after = Get-RawPath 'system'
    Check ($after.Kind -eq 'ExpandString') 'PATH value type is kept (REG_EXPAND_SZ)'
    $lastTest = ($before.Value -split ';' | Where-Object { $_ -like '%SystemRoot%\ButlerTest\*' } | Select-Object -Last 1)
    Check ($lastTest -and $after.Value.StartsWith($before.Value) -and $after.Value.Contains($lastTest)) "every old entry and its %VARIABLES% are kept (the last one is $lastTest)"
    Check ((Count-Entry 'system' $systemDir) -eq 1) 'one PATH entry'
    $bk = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SOFTWARE\Butler\PathBackup')
    Check ($bk -and $bk.GetValue('Path', $null, 'DoNotExpandEnvironmentNames') -ceq $before.Value -and $bk.GetValueKind('Path').ToString() -eq 'ExpandString') 'the PATH backup holds the old raw value and type'
    Check ([EnvListener]::Count -gt $n0) 'WM_SETTINGCHANGE "Environment" was broadcast'
    Check ((Debris) -eq 0) 'no private helper folder is left in Program Files'
    $entry = Uninstall-Version 'HKLM'
    Check ($entry.DisplayVersion -eq $version -and $entry.Publisher -eq 'Butler contributors' -and $entry.QuietUninstallString -and $entry.UninstallString -and $entry.EstimatedSize -gt 0) 'Installed apps entry: version, publisher, size, uninstall strings'
    Check-Terminals $version 'everyone'
    Check-Explorer $version 'everyone'

    Write-Host '== second install adds no second entry'
    Check ((Run-Setup $setupNew @('/S', '/ALLUSERS')) -eq 0) 'second install exit code 0'
    Check ((Count-Entry 'system' $systemDir) -eq 1) 'still one PATH entry'

    Write-Host '== a repository is left alone by the uninstall'
    $repo = Join-Path $work 'repo'
    New-Item -ItemType Directory -Force -Path $repo | Out-Null
    Set-Content -LiteralPath (Join-Path $repo 'a.txt') 'hello'
    & (Join-Path $systemDir 'butler.exe') init $repo | Out-Null

    Write-Host '== uninstall, silent'
    $n0 = [EnvListener]::Count
    Check ((Run-Uninstall $systemDir 'system') -eq 0) 'uninstall exit code 0'
    $gone = Get-RawPath 'system'
    Check ($gone.Value -ceq $before.Value -and $gone.Kind -eq $before.Kind) 'system PATH is the same as before the install, byte for byte'
    Check ($null -eq (Uninstall-Version 'HKLM')) 'Installed apps entry is removed'
    Check ((Test-Path (Join-Path $repo '.butler')) -and (Test-Path (Join-Path $repo 'a.txt'))) 'the repository is still there'
    Check ([EnvListener]::Count -gt $n0) 'the uninstall broadcast the change too'
    Check ((Debris) -eq 0) 'no helper folder left after the uninstall'

    Write-Host '== a PATH that Command Prompt cannot use (more than 8,191 characters): it installs all the same, and says so'
    $huge = New-LongPath 8400
    Set-RawPath 'system' ([pscustomobject]@{ Value = $huge; Kind = 'ExpandString' })
    $hugeBefore = Get-RawPath 'system'
    Check ((Run-Setup $setupNew @('/S', '/ALLUSERS')) -eq 0 -and (Count-Entry 'system' $systemDir) -eq 1) 'installs with exit code 0 and adds its entry'
    Check ((Get-RawPath 'system').Value.StartsWith($hugeBefore.Value)) 'every old entry is kept'
    $said = (& (Join-Path $systemDir 'butler.exe') path add --system --dir $systemDir) -join "`n"
    Check ($said -match 'already' -and $said -match 'Warning: PATH is \d+ characters' -and $said -match 'cmd\.exe') "butler path add says that Command Prompt cannot use it ($said)"
    $res = Invoke-Fresh "$env:SystemRoot\System32\cmd.exe" @('/c', 'butler --version')
    Check ($res.Code -ne 0) 'Command Prompt really cannot find butler with that PATH (if this fails, the limit has moved: change CMD_MAX)'
    $res = Invoke-Fresh "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" @('-NoProfile', '-Command', 'butler --version')
    Check ($res.Code -eq 0 -and $res.Output -match 'butler') "Windows PowerShell finds it ($($res.Output))"
    Check ((Run-Uninstall $systemDir 'system') -eq 0 -and (Get-RawPath 'system').Value -ceq $hugeBefore.Value) 'the uninstall gives the long PATH back, byte for byte'
    Set-RawPath 'system' $before

    Write-Host '== /D= : for everyone the folder is fixed (87); only me may choose; a bad folder is refused'
    foreach ($arg in '/D=C:\ButlerBad', "/D=$env:ProgramFiles\Butler Custom") {
        $code = Run-Setup $setupNew @('/S', '/ALLUSERS', $arg)
        Check ($code -eq 87) "/D= with everyone is refused with exit code 87 ($arg, got $code)"
    }
    Write-Host '== the log of a silent run: new each run with a header, deleted by a run that ends with 0, never written through a link'
    $log = $setupLogs[0]
    foreach ($i in 1, 2) { [void](Start-Process -FilePath $setupNew -ArgumentList '/S', '/ALLUSERS', '/D=C:\ButlerBad' -Wait -PassThru) }
    $lines = @(Get-Content -LiteralPath $log -ErrorAction SilentlyContinue)
    Check ($lines.Count -ge 2 -and $lines[0] -match '^Butler setup \d+\.\d+\.\d+, \d{4}-\d\d?-\d\d? \d\d?:\d\d?:\d\d?$' -and $lines[1] -match '/D=') "the refusal is in $log under one header line ($($lines -join ' | '))"
    Check (@($lines | Where-Object { $_ -like 'Butler setup *' }).Count -eq 1) 'the second run started the file new (one header only)'
    $p = Start-Process -FilePath $setupNew -ArgumentList '/S', '/ALLUSERS' -Wait -PassThru
    Check ($p.ExitCode -eq 0 -and -not (Test-Path -LiteralPath $log)) 'a run that ends with exit code 0 deletes the file of the earlier run'
    Check ((Run-Uninstall $systemDir 'system') -eq 0) 'uninstall after that'
    $victim = Join-Path $work 'victim.txt'
    Set-Content -LiteralPath $victim 'keep'
    cmd /c mklink "`"$log`"" "`"$victim`"" | Out-Null
    [void](Start-Process -FilePath $setupNew -ArgumentList '/S', '/ALLUSERS', '/D=C:\ButlerBad' -Wait -PassThru)
    Check ((Get-Content -LiteralPath $victim -Raw).Trim() -eq 'keep') 'a link at the log path is not followed'
    cmd /c del "`"$log`"" | Out-Null
    Remove-Item -LiteralPath $victim -Force
    $chosen = Join-Path $work 'my butler'
    Check ((Run-Setup $setupNew @('/S', '/CURRENTUSER', "/D=$chosen")) -eq 0 -and (Test-Path (Join-Path $chosen 'butler.exe')) -and (Count-Entry 'user' $chosen) -eq 1) 'only me: /D= works'
    Run-Uninstall $chosen 'user' | Out-Null
    # NSIS drops a /D= value that it cannot use and keeps its default folder; the setup must see that and refuse.
    # A quoted value and a lower-case /d= are not read by NSIS either.
    foreach ($bad in '/D=C:\', '/D=C:', "/D=$work\..\x", "/D=$env:ProgramFiles\Butler", "/D=`"$work\quoted`"", "/d=$work\lower") {
        $code = Run-Setup $setupNew @('/S', '/CURRENTUSER', $bad)
        Check ($code -eq 87) "only me: $bad is refused with exit code 87 (got $code)"
    }
    Check ($null -eq (Uninstall-Version 'HKLM') -and $null -eq (Uninstall-Version 'HKCU') -and (Get-RawPath 'system').Value -ceq $before.Value -and (Get-RawPath 'user').Value -ceq $savedUser.Value -and -not (Test-Path $userDir) -and -not (Test-Path $systemDir)) 'a refused folder wrote nothing'

    Write-Host '== the one folder for everyone is refused when its rights or owner are not right (exit code 87)'
    $pfb = Join-Path $env:ProgramFiles 'Butler'
    New-TestUser 'butlerfake'
    $bad = @(
        @{ name = 'a named user may write'; set = { Invoke-Icacls $pfb /grant 'butlerfake:(OI)(CI)M' }; seen = { Has-Modify $pfb 'butlerfake' } },
        @{ name = 'Power Users may write'; set = { Invoke-Icacls $pfb /grant '*S-1-5-32-547:(OI)(CI)M' }; seen = { Has-Modify $pfb 'S-1-5-32-547' } },
        @{ name = 'Users may write'; set = { Invoke-Icacls $pfb /grant '*S-1-5-32-545:(OI)(CI)M' }; seen = { Has-Modify $pfb 'S-1-5-32-545' } },
        @{ name = 'the owner is a user'; set = { Invoke-Icacls $pfb /setowner butlerfake }; seen = { (Get-Acl $pfb).Owner -match 'butlerfake' } }
    )
    foreach ($t in $bad) {
        New-Item -ItemType Directory -Force -Path $pfb | Out-Null
        & $t.set
        Check ([bool](& $t.seen)) "$($t.name): the test did set it"
        $code = Run-Setup $setupNew @('/S', '/ALLUSERS')
        Check ($code -eq 87) "$($t.name): exit code 87 (got $code)"
        Check ($null -eq (Uninstall-Version 'HKLM') -and (Get-RawPath 'system').Value -ceq $before.Value -and @(Get-ChildItem -LiteralPath $pfb -Force).Count -eq 0) "$($t.name): nothing was written"
        Remove-Item -LiteralPath $pfb -Recurse -Force
    }
    $jt = Join-Path $work 'jt'
    New-Item -ItemType Directory -Force -Path $jt | Out-Null
    cmd /c mklink /J "`"$pfb`"" "`"$jt`"" | Out-Null
    $code = Run-Setup $setupNew @('/S', '/ALLUSERS')
    Check ($code -eq 87) "the folder is a junction: exit code 87 (got $code)"
    cmd /c rmdir "`"$pfb`"" | Out-Null

    Write-Host '== a butler.exe and an uninstall.exe that were moved in keep their own rights: they are replaced, not written over'
    New-Item -ItemType Directory -Force -Path $pfb | Out-Null   # made here by an administrator, so it is as it should be
    foreach ($f in 'butler.exe', 'uninstall.exe') { Copy-Item -LiteralPath $Exe -Destination (Join-Path $pfb $f) }
    Invoke-Icacls (Join-Path $pfb 'butler.exe') /grant '*S-1-5-32-545:(M)'      # a file that every user may write
    foreach ($f in 'butler.exe', 'uninstall.exe') { (Get-Item -LiteralPath (Join-Path $pfb $f)).IsReadOnly = $true }   # and read-only, which must not stop the replacement
    Invoke-Icacls (Join-Path $pfb 'uninstall.exe') /setowner butlerfake         # a file that a user owns
    foreach ($f in 'butler.exe', 'uninstall.exe') {
        & $Exe path check-dir --everyone --file $f 2>&1 | Out-Null
        Check ($LASTEXITCODE -ne 0) "$f with weak rights is refused by the check that butler update makes before it asks for administrator rights"
    }
    Check ((Run-Setup $setupNew @('/S', '/ALLUSERS')) -eq 0) 'install over them: exit code 0'
    foreach ($f in 'butler.exe', 'uninstall.exe') {
        $out = & (Join-Path $pfb 'butler.exe') path check-dir --everyone --file $f 2>&1
        Check ($LASTEXITCODE -eq 0) "$f has the rights of the folder after the install ($out)"
    }
    foreach ($f in 'butler.exe', 'uninstall.exe') { (Get-Item -LiteralPath (Join-Path $systemDir $f)).IsReadOnly = $true }
    Check ((Run-Uninstall $systemDir 'system') -eq 0 -and -not $script:butlerLeft) 'uninstall of that install, butler.exe and uninstall.exe read-only: exit code 0 and butler.exe is removed'
    $keep2 = Join-Path $work 'keep2'
    New-Item -ItemType Directory -Force -Path $keep2, $pfb | Out-Null
    Set-Content -LiteralPath (Join-Path $keep2 'k.txt') 'k'
    cmd /c mklink /J "`"$pfb\uninstall.exe`"" "`"$keep2`"" | Out-Null
    $code = Run-Setup $setupNew @('/S', '/ALLUSERS')
    Check ($code -eq 87 -and (Test-Path (Join-Path $keep2 'k.txt')) -and $null -eq (Uninstall-Version 'HKLM')) "uninstall.exe is a junction: exit code 87, nothing written, what it points to is left alone (got $code)"
    cmd /c rmdir "`"$pfb\uninstall.exe`"" | Out-Null
    Remove-Item -LiteralPath $pfb -Recurse -Force
    net user butlerfake /delete | Out-Null

    Write-Host '== a run that stops after it made the folder takes the folder away again'
    $fake = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Butler'
    New-Item -Path $fake -Force | Out-Null
    Set-ItemProperty -Path $fake -Name DisplayVersion -Value '99.0.0'
    $code = Run-Setup $setupNew @('/S', '/ALLUSERS')
    Check ($code -eq 1638 -and -not (Test-Path $pfb)) "an older setup over a newer Butler: exit code 1638 and no folder is left (got $code)"
    Remove-Item -Path $fake -Recurse -Force

    Write-Host '== leftovers of an earlier run are removed at the next elevated run, real folders of that exact name only'
    $real = Join-Path $env:ProgramFiles '.butler-setup-111'
    $other = Join-Path $env:ProgramFiles '.butler-setup-abc'
    $lnk = Join-Path $env:ProgramFiles '.butler-setup-222'
    $keep = Join-Path $work 'keep'
    New-Item -ItemType Directory -Force -Path $real, $other, $keep | Out-Null
    Set-Content -LiteralPath (Join-Path $real 'helper.exe') 'x'
    Set-Content -LiteralPath (Join-Path $keep 'k.txt') 'k'
    cmd /c mklink /J "`"$lnk`"" "`"$keep`"" | Out-Null
    $script:planted = @('.butler-setup-abc', '.butler-setup-222')
    Check ((Run-Setup $setupNew @('/S', '/ALLUSERS')) -eq 0) 'install with leftovers around'
    Check (-not (Test-Path $real) -and (Test-Path $other) -and (Test-Path (Join-Path $keep 'k.txt'))) 'the old folder is gone; a folder with another name and a junction (and what it points to) are left alone'
    cmd /c rmdir "`"$lnk`"" | Out-Null
    Remove-Item -LiteralPath $other -Recurse -Force
    $script:planted = @()
    Run-Uninstall $systemDir 'system' | Out-Null

    Write-Host '== uninstall with butler.exe missing and damaged'
    Run-Setup $setupNew @('/S', '/ALLUSERS') | Out-Null
    Remove-Item -LiteralPath (Join-Path $systemDir 'butler.exe') -Force
    Check ((Run-Uninstall $systemDir 'system') -eq 0) 'uninstall without butler.exe: exit code 0'
    Check ((Get-RawPath 'system').Value -ceq $before.Value) 'PATH is clean after an uninstall without butler.exe'
    Run-Setup $setupNew @('/S', '/ALLUSERS') | Out-Null
    [IO.File]::WriteAllBytes((Join-Path $systemDir 'butler.exe'), [byte[]](1..200))
    Check ((Run-Uninstall $systemDir 'system') -eq 0) 'uninstall with a damaged butler.exe: exit code 0'
    Check ((Get-RawPath 'system').Value -ceq $before.Value) 'PATH is clean after an uninstall with a damaged butler.exe'
    Write-Host '== update over an older version, older over newer'
    Check ((Run-Setup $setupOld @('/S', '/ALLUSERS')) -eq 0) 'old version installed'
    Check ((Uninstall-Version 'HKLM').DisplayVersion -eq $oldVersion) 'old version shows in Installed apps'
    Check ((Run-Setup $setupNew @('/S', '/ALLUSERS')) -eq 0) 'new version over the old one, exit code 0'
    Check ((Uninstall-Version 'HKLM').DisplayVersion -eq $version) 'Installed apps shows the new version'
    Check ((Count-Entry 'system' $systemDir) -eq 1) 'one PATH entry after the update'
    Check-Terminals $version 'update'
    $code = Run-Setup $setupOld @('/S', '/ALLUSERS')
    Check ($code -eq 1638 -and (Uninstall-Version 'HKLM').DisplayVersion -eq $version) "an older setup over a newer Butler stops with exit code 1638 (got $code)"
    Check ((Run-Setup $setupOld @('/S', '/ALLUSERS', '/FORCE')) -eq 0 -and (Uninstall-Version 'HKLM').DisplayVersion -eq $oldVersion) '/FORCE installs the older one'
    Run-Setup $setupNew @('/S', '/ALLUSERS') | Out-Null

    Write-Host '== butler.exe in use: silent setup waits about 10 s, then exit code 32 and changes nothing'
    (Get-Item -LiteralPath (Join-Path $systemDir 'butler.exe')).IsReadOnly = $true   # in use and read-only: it must stay read-only
    $lock = [IO.File]::Open((Join-Path $systemDir 'butler.exe'), 'Open', 'Read', 'Read')
    $sw = [Diagnostics.Stopwatch]::StartNew()
    try { $code = Run-Setup $setupOld @('/S', '/ALLUSERS', '/FORCE') } finally { $lock.Dispose() }
    Check ($code -eq 32 -and $sw.Elapsed.TotalSeconds -ge 8) "exit code 32 after about 10 s while butler.exe is in use (got $code after $([int]$sw.Elapsed.TotalSeconds) s)"
    Check ((Uninstall-Version 'HKLM').DisplayVersion -eq $version) 'the installed version did not change'
    $ro = (Get-Item -LiteralPath (Join-Path $systemDir 'butler.exe'))
    Check $ro.IsReadOnly 'the file is read-only again after the setup stopped because it was in use'
    $ro.IsReadOnly = $false

    Write-Host '== only for me beside everyone'
    $beforeUser = Get-RawPath 'user'
    Check ((Run-Setup $setupNew @('/S', '/CURRENTUSER')) -eq 0) 'only-me setup exit code 0 while the everyone install is there'
    Check (Test-Path (Join-Path $userDir 'butler.exe')) 'butler.exe is in the user folder'
    Check ((Count-Entry 'user' $userDir) -eq 1 -and (Count-Entry 'system' $systemDir) -eq 1) 'one entry in each PATH'
    Check ((Uninstall-Version 'HKCU').DisplayVersion -eq $version -and (Uninstall-Version 'HKLM').DisplayVersion -eq $version) 'two Installed apps entries'
    Check-Terminals $version 'only me and everyone'
    Check-Explorer $version 'only me and everyone'
    Check ((Run-Setup $setupNew @('/S', '/CURRENTUSER')) -eq 0 -and (Count-Entry 'user' $userDir) -eq 1) 'second user install adds no second entry'
    Check ((Run-Uninstall $userDir 'user') -eq 0) 'user uninstall exit code 0'
    $goneUser = Get-RawPath 'user'
    Check ($goneUser.Value -ceq $beforeUser.Value -and $goneUser.Kind -eq $beforeUser.Kind) 'user PATH is the same as before'
    Check ($null -eq (Uninstall-Version 'HKCU') -and $null -ne (Uninstall-Version 'HKLM') -and (Count-Entry 'system' $systemDir) -eq 1) 'the everyone install is untouched by the user uninstall'
    Check ((Run-Uninstall $systemDir 'system') -eq 0 -and (Get-RawPath 'system').Value -ceq $before.Value) 'the everyone uninstall restores the system PATH'

    Write-Host '== PATH step fails: exit code 3, Butler stays installed'
    $k = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($sysKeyPath, $true)
    $k.SetValue('Path', [byte[]](1, 2, 3, 4), [Microsoft.Win32.RegistryValueKind]::Binary); $k.Dispose()
    $code = Run-Setup $setupNew @('/S', '/ALLUSERS')
    Check ($code -eq 3 -and (Test-Path (Join-Path $systemDir 'butler.exe'))) "exit code 3 when PATH cannot be changed (got $code)"
    Set-RawPath 'system' $before
    Run-Uninstall $systemDir 'system' | Out-Null

    Write-Host '== butler update of a real install, both kinds (test-hooks build, local signed manifest)'
    $setupHooks = Build-Setup $version $HooksExe '-hooks'
    foreach ($kind in @(@('everyone', '/ALLUSERS', $systemDir, 'HKLM'), @('only me', '/CURRENTUSER', $userDir, 'HKCU'))) {
        Check ((Run-Setup $setupHooks @('/S', $kind[1])) -eq 0) "hooks build installed ($($kind[0]))"
        $env:BUTLER_INSTALLED_EXE = Join-Path $kind[2] 'butler.exe'
        $env:BUTLER_INSTALLED_HIVE = $kind[3]
        Push-Location $root
        try { cargo test -p butler-cli --release --features test-hooks --test installed_update -- --ignored 2>&1 | Out-Host; $ok = ($LASTEXITCODE -eq 0) } finally { Pop-Location }
        Check $ok "butler update replaced the file and Installed apps shows 9.9.9 ($($kind[0]))"
        Run-Uninstall $kind[2] $kind[3] | Out-Null
    }
    Remove-Item Env:BUTLER_INSTALLED_EXE, Env:BUTLER_INSTALLED_HIVE -ErrorAction SilentlyContinue

    Write-Host '== a standard user (a local account that is not an administrator)'
    # No try/catch that turns a failure into a skip: when this cannot run on the runner, the job fails.
    try {
        New-TestUser 'butlerstd'
        Start-Service seclogon -ErrorAction SilentlyContinue   # "Secondary Logon" starts a process as another account
        $secure = ConvertTo-SecureString 'Qw3!rty-8zXp' -AsPlainText -Force
        $profileDir = 'C:\Users\butlerstd'
        $public = 'C:\Users\Public'
        $copy = Join-Path $public 'Butler_std_setup.exe'
        Copy-Item -LiteralPath $setupNew -Destination $copy -Force
        Copy-Item -LiteralPath $Exe -Destination (Join-Path $public 'butler_std.exe') -Force
        Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'std-user.ps1') -Destination $public -Force
        # Runs a program as that user with the environment that a logon gives it (not the one of this session).
        function Start-AsStandardUser([string[]]$arguments) {
            $psi = [Diagnostics.ProcessStartInfo]::new("$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe")
            foreach ($a in $arguments) { $psi.ArgumentList.Add($a) }
            $psi.UserName = 'butlerstd'; $psi.Domain = $env:COMPUTERNAME; $psi.Password = $secure; $psi.LoadUserProfile = $true
            $psi.UseShellExecute = $false; $psi.RedirectStandardOutput = $true; $psi.RedirectStandardError = $true; $psi.WorkingDirectory = 'C:\'
            $e = @{ USERPROFILE = $profileDir; LOCALAPPDATA = "$profileDir\AppData\Local"; APPDATA = "$profileDir\AppData\Roaming"; TEMP = "$profileDir\AppData\Local\Temp"; TMP = "$profileDir\AppData\Local\Temp"; USERNAME = 'butlerstd'; HOMEPATH = '\Users\butlerstd' }
            foreach ($k in $e.Keys) { $psi.Environment[$k] = $e[$k] }
            $p = [Diagnostics.Process]::Start($psi)
            $out = $p.StandardOutput.ReadToEnd() + $p.StandardError.ReadToEnd()
            $p.WaitForExit()
            $out.Trim() -split "`r?`n" | ForEach-Object { Write-Host "         $_" }
            return $p.ExitCode
        }
        # The first logon makes the profile; its temp folder is made here if the logon did not.
        [void](Start-AsStandardUser @('-NoProfile', '-Command', 'exit 0'))
        New-Item -ItemType Directory -Force -Path "$profileDir\AppData\Local\Temp" | Out-Null
        $run = { param($mode) Start-AsStandardUser @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $public 'std-user.ps1'), '-Setup', $copy, '-Butler', (Join-Path $public 'butler_std.exe'), '-Mode', $mode) }
        $code = & $run '/ALLUSERS'
        Check ($code -eq 740) "standard user, everyone: exit code 740 (got $code)"
        $code = & $run '/CURRENTUSER'
        $mine = "$profileDir\AppData\Local\Programs\Butler\butler.exe"
        Check ($code -eq 0 -and (Test-Path $mine)) "standard user, only me: exit code 0 and the files are in that user's own folder (got $code)"
        Check ($null -eq (Uninstall-Version 'HKLM') -and (Get-RawPath 'system').Value -ceq $before.Value) 'the standard user changed nothing system-wide'
    } finally {
        net user butlerstd /delete 2>$null | Out-Null
        Remove-Item -LiteralPath 'C:\Users\butlerstd', 'C:\Users\Public\Butler_std_setup.exe', 'C:\Users\Public\butler_std.exe', 'C:\Users\Public\std-user.ps1' -Recurse -Force -ErrorAction SilentlyContinue
    }

    # What a runner cannot do. They are listed, never counted as passed.
    Skip 'the UAC question (runner has no UAC): relaunch with runas, answer Yes / No, and `butler update` elevation in Program Files'
    Skip 'a standard user who types the password of another administrator account (the UAC prompt)'
    Skip 'exit code 1 (32-bit Windows) and exit code 2 (the person cancels): need a person or another system'
    Skip 'the setup pages by eye: see the screenshots of installer-pages.ps1'
}
finally {
    Set-RawPath 'system' $savedSystem
    Set-RawPath 'user' $savedUser
    Remove-Item -LiteralPath $systemDir, $userDir -Recurse -Force -ErrorAction SilentlyContinue
}
if ($skipped.Count) { Write-Host "`n$($skipped.Count) step(s) were NOT run:"; $skipped | ForEach-Object { "  - $_" } }
if ($failures.Count) { Write-Host "`n$($failures.Count) check(s) failed:"; $failures | ForEach-Object { "  - $_" }; exit 1 }
Write-Host "`nAll installer checks passed."
