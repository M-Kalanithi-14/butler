# Installs or updates Butler for this user on Windows, and Alfred with -Alfred. No administrator rights.
#   irm https://m-kalanithi-14.github.io/butler/install.ps1 | iex
#   & ([scriptblock]::Create((irm https://m-kalanithi-14.github.io/butler/install.ps1))) -Alfred
# It downloads the setup from the GitHub release, checks its SHA-256 and runs it silently. All code is in one function
# that the last line calls, so a script that arrives only in part does nothing. It never calls exit.
param([switch]$Alfred)
function Install-Butler([bool]$WithAlfred = $(throw 'Incomplete script, nothing was done.')) {
    $BV = '1.2.0'; $BSHA = '0aa052a0f328d12e878d538f559fcb9315d389d86c65d68ff46abec8f95f97cb'
    $AV = '1.3.0'; $ASHA = '85da5007d69f09629e92d92a05e9d12796f7edff1b7ac42ca3a3411e951906a3'
    $Base = 'https://github.com/M-Kalanithi-14/butler/releases/download'
    $UK = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Butler'
    $UKM = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Butler'
    $AK = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Alfred'
    $AKM = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Alfred'
    $AP = 'butler-desktop'
    # The texts are the exit codes of the Butler setup only; the Alfred setup is a different program.
    $codes = @{ 1 = 'Butler needs 64-bit Windows.'; 2 = 'The setup was stopped.'
        3 = 'Butler is installed, but its folder could not be added to PATH. Add it yourself in the Windows settings for environment variables.'
        32 = 'butler.exe is running. Close every terminal and program that uses it, then run this again.'
        87 = 'The setup did not accept the folder.'; 740 = 'The setup asked for administrator rights.'
        1603 = 'The setup could not start its own helper. A security program may have stopped it.'
        1638 = 'A newer version is already installed.' }
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('butler-install-' + [guid]::NewGuid().ToString('N') + '.exe')
    $old = [Net.ServicePointManager]::SecurityProtocol
    $name = 'Butler'
    # Downloads, checks and runs one setup. Returns its exit code.
    $step = {
        param($tag, $ver, $sha, $setupArgs)
        if ($ver -notmatch '^\d+\.\d+\.\d+$' -or $sha -notmatch '^[0-9a-fA-F]{64}$') { throw "This install script is not ready: no release is filled in for $name." }
        $url = "$Base/$tag/${name}_${ver}_x64-setup.exe"
        Write-Host "Downloading $name $ver from $url"
        try { Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $tmp } catch { throw "Could not download $name. Check the network and try again. ($($_.Exception.Message))" }
        $f = [IO.File]::OpenRead($tmp)
        try { $got = [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($f)) -replace '-', '' } finally { $f.Dispose() }
        if ($got -ne $sha) { throw "The downloaded $name file does not match its SHA-256. It was not run." }
        Write-Host "Installing $name ..."
        $p = Start-Process -FilePath $tmp -ArgumentList $setupArgs -Wait -PassThru
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
        $p.ExitCode
    }
    # Small helpers: a property that may be missing (also under strict mode), a version that may not parse, and "file is inside folder".
    $val = { param($o, $n) $o | Select-Object -ExpandProperty $n -ErrorAction SilentlyContinue }
    $ver = { param($t) $v = $null; if ([version]::TryParse("$t", [ref]$v)) { $v } }
    $under = { param($file, $dir) $d = "$dir".Trim('"').TrimEnd('\'); $d -ne '' -and "$file".StartsWith("$d\", [StringComparison]::OrdinalIgnoreCase) }
    # Is this product to be installed or updated? Says why not, in one sentence. Returns $true or $false.
    $judge = {
        param($n, $k, $km, $exe, $want)
        $cu = Get-ItemProperty $k -ErrorAction SilentlyContinue
        $all = Get-ItemProperty $km -ErrorAction SilentlyContinue
        $o = Get-Command $exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        $text = "$n $(& $val $cu DisplayVersion)".Trim()
        $loc = & $val $cu InstallLocation
        if ($all) { Write-Host "$n $(& $val $all DisplayVersion) is installed for everyone on this computer. It is not changed."; return $false }
        if ($o -and -not ($cu -and (-not $loc -or (& $under $o.Source $loc)))) {
            $how = if ($o.Source -like '*\scoop\*') { " Update it with: scoop update $($n.ToLower())" } elseif ($o.Source -like '*\WinGet\*') { " Update it with: winget upgrade $($n.ToLower())" } else { '' }
            Write-Host "Another $n is already installed at $($o.Source). It is not changed.$how"; return $false
        }
        if ($cu) {
            $v = & $ver (& $val $cu DisplayVersion)
            if (-not $v) { Write-Host "$text is installed, but its version could not be read. It is not changed."; return $false }
            if ($v -ge [version]$want) { Write-Host "$text is installed and up to date. It is left as it is."; return $false }
            Write-Host "Updating $text to $want."
        }
        $true
    }
    try {
        $ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'
        if (-not [Environment]::Is64BitOperatingSystem) { throw 'Butler needs 64-bit Windows. This computer runs 32-bit Windows.' }
        if (-not [Environment]::Is64BitProcess) { throw 'Open the normal PowerShell, not the one marked (x86), and run this again.' }
        [Net.ServicePointManager]::SecurityProtocol = $old -bor [Net.SecurityProtocolType]::Tls12
        if (& $judge 'Butler' $UK $UKM 'butler' $BV) {
            $c = & $step "v$BV" $BV $BSHA @('/S', '/CURRENTUSER')
            if ($c -eq 3) { Write-Host $codes[3] } elseif ($c) {
                $why = if ($codes.ContainsKey($c)) { $codes[$c] } else { "The setup stopped with code $c. See $env:TEMP\butler-setup.log" }
                throw "Butler was not installed. $why"
            }
            $cu = Get-ItemProperty $UK -ErrorAction SilentlyContinue
            $dir = "$(& $val $cu InstallLocation)".Trim('"')
            if (-not $dir) { throw 'The setup finished, but Butler was not found afterwards.' }
            if (-not ($env:Path -split ';' | Where-Object { $_.TrimEnd('\') -ieq $dir.TrimEnd('\') })) { $env:Path = "$env:Path;$dir" }
            Write-Host "Butler $(& $val $cu DisplayVersion) is ready in $dir"
            Write-Host 'Next: type  butler --help  in this window. To remove it: Windows Settings, Apps, Butler.'
        }
        if ($WithAlfred) {
            $name = 'Alfred'
            if (& $judge 'Alfred' $AK $AKM $AP $AV) {
                if (Get-Process -Name $AP -ErrorAction SilentlyContinue) { throw 'Alfred is open. Close it, then run this again.' }
                $c = & $step "alfred-v$AV" $AV $ASHA @('/S')
                if ($c) { throw "Alfred was not installed. The setup stopped with code $c." }
                Write-Host 'Alfred is installed. Find it in the Start menu. To remove it: Windows Settings, Apps, Alfred.'
            }
        }
    } catch {
        Write-Host $_.Exception.Message -ForegroundColor Red
        if ($WithAlfred -and $name -eq 'Butler') { Write-Host 'Alfred was not tried.' }
    } finally {
        [Net.ServicePointManager]::SecurityProtocol = $old
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue }
    }
}
Install-Butler ([bool]$Alfred)
