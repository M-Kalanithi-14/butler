# Install and update

This page tells you what to download, how to install it, and how to keep it up to date. Choose the Windows files below or go to [Install on Linux](#install-on-linux).

## What to download

Download the files from the [release page on the website](https://m-kalanithi-14.github.io/butler/#download). Choose the newest version.

| You want | File | What to do |
| --- | --- | --- |
| The window (Alfred) | `Alfred_<version>_x64-setup.exe` | Run it and follow the steps. Start Alfred from the Start menu. |
| The window, as an MSI package | `Alfred_<version>_x64_en-US.msi` | For an administrator who installs programs for many people. |
| The command line (Butler), recommended | `Butler_<version>_x64-setup.exe` | Run it and follow the steps. Afterwards `butler` works in every new terminal. |
| The command line (Butler), with one line | A line in PowerShell | No file to download. See [Install with one line in PowerShell](#install-with-one-line-in-powershell). |
| The command line, by hand | `butler-<version>-windows-x64.exe` | For Scoop, winget or a portable copy. Rename it to `butler.exe`. |
| A check of the files | `SHA256SUMS.txt` | It lists the [SHA-256 sum](words.md#sha-256) of each file. |

> **Note:** Alfred and Butler have their own version numbers. They can differ. This is normal. Both work on the same history.

## Check the download (optional)

You can skip this part. It needs a terminal. If you use only Alfred, go on to [Install Alfred](#install-alfred).

A SHA-256 sum is a short code that belongs to one exact file. If one byte of the file changes, the code changes. You compare the code of your file with the code in `SHA256SUMS.txt`.

1. Open File Explorer. Open the **Downloads** folder.
2. Click the address bar. Type `powershell` and press Enter. A blue window opens in that folder.
3. Type this line. Use the name of your own file in place of the example. Press Enter.

```console
Get-FileHash .\Butler_1.3.0_x64-setup.exe -Algorithm SHA256
```

4. Open `SHA256SUMS.txt` in Notepad. Find the line that ends with the name of your file. Its first part is the code.
5. Compare the two codes. They must be the same, character for character. PowerShell shows capital letters and the file shows small letters. That is no difference.

If the codes differ, do not run the file. Download it again.

## Windows may warn you

The installers are not code-signed yet. So Windows SmartScreen can show "Windows protected your PC". The setup of Butler shows **Unknown publisher** when it asks for administrator rights.

If the sum matches the file in `SHA256SUMS.txt`, choose **More info** and then **Run anyway**.

## Install Alfred

1. Run `Alfred_<version>_x64-setup.exe`.
2. Follow the steps of the setup.
3. Open Alfred from the Start menu.

Alfred starts with a short guided tour. You can skip it, or show it again later in **Settings**.

## Install Butler with the setup

<!-- steps -->

1. Run `Butler_<version>_x64-setup.exe`. Click **Next** on the first page and **I Agree** on the licence page.
2. Choose who Butler is for. Choose **For everyone on this computer** if you have an administrator account, or you know the administrator password, and other people use the computer. Choose **Only for me** if you have no administrator right, or you are the only user. **For everyone on this computer** is the default. It installs in `C:\Program Files\Butler`. Windows asks for administrator rights. **Only for me** installs in `%LOCALAPPDATA%\Programs\Butler`. It needs no administrator rights.
3. Click **Install**.
4. The setup adds the Butler folder to your **PATH**. PATH is the list of folders where Windows looks for a program when you type its name in a terminal. On the last page, read the line that says what to do next. Click **Finish**.
5. **Close all terminal windows and open a new one.** A terminal that was open during the install does not know about the change. This includes the terminal inside VS Code. Close VS Code completely and start it again.

Then check it. See [The terminal in five minutes](terminal.md) if you do not know how to open a terminal.

```console
butler --version
```

You should see the name and the number of the version, such as `butler 1.3.0`. If another `butler.exe` is found first on your PATH, the last page of the setup names it. Remove that file, or the old one keeps starting.

Run the setup again to repair Butler, or to install a newer version over an older one. If Butler is running, the setup asks you to close it. Choose **Retry**.

## Install with one line in PowerShell

This is another way to install Butler. It needs no download by hand. It is for Windows 64-bit. You can skip it and use the setup file above.

The line installs for you only. It needs no administrator rights. It downloads the setup file from the release page, checks its [SHA-256 sum](words.md#sha-256), and only then runs it.

> **Careful:** Such a line runs a script from the internet. Use it only from this address: `m-kalanithi-14.github.io/butler`. The SHA-256 sum in the script protects you from a damaged file. It does not protect you from a script that someone has changed. If you want to read the script first, use [the careful way](#the-careful-way-read-the-script-first).

### Open PowerShell

1. Press the **Windows** key.
2. Type `powershell`.
3. Press Enter. A blue window opens.

### Install Butler

Type this line, or copy it from the box. Press Enter.

```console
irm https://m-kalanithi-14.github.io/butler/install.ps1 | iex
```

You see lines like these. The numbers are examples.

```text
Downloading Butler 1.3.0 from https://github.com/M-Kalanithi-14/butler/releases/download/v1.3.0/Butler_1.3.0_x64-setup.exe
Installing Butler ...
Butler 1.3.0 is ready in C:\Users\Asha\AppData\Local\Programs\Butler
Next: type  butler --help  in this window. To remove it: Windows Settings, Apps, Butler.
```

`butler` works in this window at once. Other windows that were open before need to be closed and opened again.

### Install Butler and Alfred

Type this line instead. It installs Alfred as well.

```console
irm https://m-kalanithi-14.github.io/butler/install-alfred.ps1 | iex
```

At the end you see `Alfred is installed. Find it in the Start menu. To remove it: Windows Settings, Apps, Alfred.`

If Alfred is open, the script stops with `Alfred is open. Close it, then run this again.` Close Alfred and type the line again.

### The careful way: read the script first

Use this way if you want to see what the script does before it runs.

1. Download the script to a file.

```console
irm https://m-kalanithi-14.github.io/butler/install.ps1 -OutFile install.ps1
```

2. Open it in Notepad and read it. It is short. Close Notepad.

```console
notepad install.ps1
```

3. Run it. Windows may refuse to run script files. The words `-ExecutionPolicy Bypass` allow it for this one run only. They change no setting of your computer.

```console
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

For Butler and Alfred, add `-Alfred` at the end of the third line.

### Update

Type the same line again. The script installs a newer version. If your version is the newest, it says `Butler 1.3.0 is installed and up to date. It is left as it is.` You can also run `butler update`. See [Update](#update). Close Alfred before you update it.

### If the script stops

| You see | What it means | What to do |
| --- | --- | --- |
| `Another Butler is already installed at ... It is not changed.` | A Butler that this script did not install was found. It may come from winget or Scoop. | Update it the way you installed it. The line names the command. |
| `Butler ... is installed, but its version could not be read. It is not changed.` | The entry of Butler in Windows is not in the usual form. | Install with the setup file. |
| `Butler ... is installed for everyone on this computer. It is not changed.` | The setup for everyone is installed. This script works for you only. | Run the newer setup file as administrator. |
| `The downloaded Butler file does not match its SHA-256. It was not run.` | The file is damaged or changed. | Try again. If it happens again, download the setup file by hand and check it. |
| `Open the normal PowerShell, not the one marked (x86), and run this again.` | You opened the 32-bit PowerShell. | Close it. Open PowerShell from the Start menu again, without `(x86)`. |
| `Alfred was not tried.` | Butler failed, so the script did not go on to Alfred. | Read the red line above it, solve that, and type the line again. |
| `butler.exe is running.` | Butler is in use. | Close every terminal and program that uses Butler. Try again. |
| The line is blocked, or a virus scanner removes the script. | Some scanners and company computers block this kind of line. | Use the setup file. |

### Remove

Open Windows Settings, **Apps**, **Installed apps**. Choose **Butler** or **Alfred**, then **Uninstall**. Your projects and their versions stay.

## Install on Linux

Linux downloads start with Butler 1.3.0 and Alfred 1.4.0 for x86_64. Check the [release list](https://github.com/M-Kalanithi-14/butler/releases) for the two versions. Earlier releases have Windows files only.

Choose one way to install:

- **For your account only:** use `install.sh` below. You do not need administrator rights.
- **For everyone:** [add the signed package repository](#check-the-repository-key) to get updates through your system, or [download individual files](#packages-and-the-portable-window). Installing packages may ask for an administrator password.

**Do not keep a copy from `install.sh` alongside a package from the repository.** Your terminal may start the older copy. Before switching, remove the old installation, including Alfred if you installed it separately. Use the same method for both programs.

Arch Linux packages in the AUR (`butler-bin` and `alfred-butler-bin`) and a Homebrew tap for Butler on Linux are planned. Neither is available yet.

### Install for yourself

Download the script, read it and run it without `sudo`. It checks the file against the SHA-256 written in the script and installs Butler in `~/.local/bin`. The checksum cannot protect you if the script itself has changed. Use the project's protected `main` branch or the signed script on the release page.

```sh
curl -fsSLo install.sh https://raw.githubusercontent.com/M-Kalanithi-14/butler/main/install.sh
less install.sh
sh install.sh
```

Open a new terminal if asked. Run `butler install alfred` to add the window to the applications menu, or use `sh install.sh --alfred` for both. To update Butler, run `butler update`. To remove just Butler and its PATH entry, run `sh install.sh --uninstall`. See [the Alfred command](commands.md#install-alfred) for removal of the window. For PDF text comparisons, install `poppler-utils` on Debian or Ubuntu.

### Check the repository key

The project publishes a list of packages (a repository). Your system checks the signature on that list before installing updates. You need `curl` and `gpg` (GnuPG). Open a terminal in an empty folder and run:

```sh
curl -fsSLo butler-archive-keyring.asc https://m-kalanithi-14.github.io/butler/repo/butler-archive-keyring.asc && gpg --show-keys --with-fingerprint butler-archive-keyring.asc
```

Look for one public key (`pub`). Compare its full code (fingerprint) with this one. Ignore spaces.

```text
C045 C2FA 7D6B AAA2 8231 5FF6 7A54 8B97 9CE6 BBB1
```

**Stop if the command fails, another key appears or the fingerprint differs.** Check the same fingerprint each time your package manager asks you to trust the Butler key.

Stay in the same folder and follow the section for your system. The examples install both programs. Use these package names after the final `install`:

- Butler only: `butler`
- Alfred only: `alfred-butler`
- Both: `butler alfred-butler`

### Debian, Ubuntu and Mint (APT)

After [checking the key](#check-the-repository-key), run the command below. APT uses this key only for the Butler repository. It then fetches the package list and installs the programs.

```sh
sudo install -Dm644 butler-archive-keyring.asc /etc/apt/keyrings/butler-archive-keyring.asc &&
echo 'deb [arch=amd64 signed-by=/etc/apt/keyrings/butler-archive-keyring.asc] https://m-kalanithi-14.github.io/butler/repo/apt stable main' | sudo tee /etc/apt/sources.list.d/butler.list &&
sudo apt update && sudo apt install butler alfred-butler
```

Go to [Update Linux packages](#update-linux-packages).

### Fedora and openSUSE (RPM)

After [checking the key](#check-the-repository-key), download and read the repository settings:

```sh
curl -fsSLo butler.repo https://m-kalanithi-14.github.io/butler/repo/butler.repo && cat butler.repo
```

Check that the file contains only these lines. `gpgcheck=1` checks each package and `repo_gpgcheck=1` checks the package list. Stop if the file differs.

```text
[butler]
name=Butler and Alfred
baseurl=https://m-kalanithi-14.github.io/butler/repo/rpm/
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=https://m-kalanithi-14.github.io/butler/repo/butler-archive-keyring.asc
```

**Fedora (DNF):**

```sh
sudo rpm --import butler-archive-keyring.asc && sudo install -m644 butler.repo /etc/yum.repos.d/butler.repo && sudo dnf install butler alfred-butler
```

**openSUSE (Zypper):**

```sh
sudo rpm --import butler-archive-keyring.asc && sudo install -m644 butler.repo /etc/zypp/repos.d/butler.repo && sudo zypper refresh butler && sudo zypper install butler alfred-butler
```

### Update Linux packages

Run `butler --version` to check Butler. Open Alfred from the applications menu. For a repository installation, `butler update --check` and `butler update` show how to get a newer version. Only the package manager replaces the installed files.

For Butler, use the line for your system. For Alfred, replace the final `butler` with `alfred-butler`.

- Debian, Ubuntu or Mint: `sudo apt update && sudo apt install --only-upgrade butler`
- Fedora: `sudo dnf upgrade butler`
- openSUSE: `sudo zypper refresh && sudo zypper update butler`

### Remove Linux packages or the repository

To remove the programs, use the command for your system. Leave out the name of any program you want to keep. Your projects, saved versions and settings stay.

- Debian, Ubuntu or Mint: `sudo apt remove butler alfred-butler`
- Fedora: `sudo dnf remove butler alfred-butler`
- openSUSE: `sudo zypper remove butler alfred-butler`

To stop getting updates from the repository, remove it separately. This leaves installed programs in place. On Fedora and openSUSE, RPM keeps the imported key.

- Debian, Ubuntu or Mint: `sudo rm -f /etc/apt/sources.list.d/butler.list /etc/apt/keyrings/butler-archive-keyring.asc && sudo apt update`
- Fedora: `sudo rm -f /etc/yum.repos.d/butler.repo`
- openSUSE: `sudo zypper removerepo butler`

### Packages and the portable window

For a single download, choose the `.deb` for Debian, Ubuntu or Mint, or the `.rpm` for Fedora or openSUSE. In the download folder use `sudo apt install ./file.deb`, `sudo dnf install ./file.rpm` or `sudo zypper install ./file.rpm`, replacing the example name with the file you chose. Repeat for the other program if needed. These files do not add an update repository. To update by hand, download a newer package and install it the same way. Use the [package removal commands](#remove-linux-packages-or-the-repository) above to uninstall.

For Alfred alone, download the AppImage. For example, run `chmod +x Alfred_1.4.0_amd64.AppImage`, then `./Alfred_1.4.0_amd64.AppImage`. It needs glibc 2.35 or newer and FUSE 2 (`libfuse2` on Ubuntu 22.04, `libfuse2t64` on Ubuntu 24.04).

On minimal systems without a desktop, the AppImage needs the usual desktop libraries: fontconfig, HarfBuzz, FriBidi, EGL and OpenGL ES.

On Debian or Ubuntu, run `sudo apt install libfontconfig1 libharfbuzz0b libfribidi0 libegl1 libgles2`.

### Check a signature by hand

Install `minisign` and compare the key below with the updater public key in a trusted copy of the source. Download the Butler tarball from the release page. Extract it to get the program and its `.sig` file:

```sh
file=butler-1.3.0-linux-x64
tar -xzf "$file.tar.gz"
base64 -d "$file.sig" > "$file.minisig"
minisign -Vm "$file" -x "$file.minisig" -P RWSlaGlLjuE569p/WO5YnSK3vRMWlY5eOuhEK54v+xhR15AV15Vl6kYa
```

Stop if the check fails. To check another file, download it and its `.sig` from the same release. Set `file` to its name, for example `file=install.sh`, then run the `base64` and `minisign` commands.

## Uninstall

On Linux, follow [Install for yourself](#install-for-yourself) or [Remove Linux packages or the repository](#remove-linux-packages-or-the-repository), depending on how you installed the programs.

Open Windows Settings, **Apps**, **Installed apps**. Choose **Butler** or **Alfred**, then **Uninstall**. Your repositories and settings are not touched. The uninstaller of Butler takes it out of PATH first.

## Update

If you installed from a Linux repository, [use your package manager](#update-linux-packages). For a personal installation, you can update by hand or let the program help. You choose how much it does.

### The four choices

Both programs have the same four choices. They are called the *update mode*.

| Choice | What the program does |
| --- | --- |
| Off ("Never check") | It never looks for a new version by itself. You can still check by hand. |
| Tell me (the usual choice) | It tells you when a new version is out. You decide what happens next. |
| Download, then tell me | It downloads the new version and keeps the file. You start the installation. |
| Download and install | It downloads the new version and installs it. Alfred waits until you close it. It never installs while you work. |

Every update file is signed. A program installs a file only if the signature and the SHA-256 sum are right. If either check fails, nothing is installed.

**In Alfred.** Open **Settings**. Under **Updates**, find **When a new version is out**. Choose one of the four. The button **Check now** works with every choice.

**In Butler.** Set the choice once for your account. The option `--global` means: for your account, not for one folder.

```console
butler config set update.mode notify --global
```

The values are `off`, `notify`, `download` and `install`. See [config](commands.md#config).

To check by hand, or to update at once:

```console
butler update --check
butler update
```

`--check` only says whether a newer version exists. `butler update` asks before it changes anything. Add `--yes` to skip the question.

> **Note:** The update mode is read only from your own settings. A repository can never switch on a download or an installation.

### If Butler is in Program Files

If Butler is in `C:\Program Files\Butler`, an ordinary account cannot change it. Then `butler update` starts itself again with administrator rights. Windows asks you first. If you answer **No**, nothing changes.

### If you installed with winget or Scoop

winget and Scoop keep their own list of what is installed. So they must do the update. Use the command from this table, not the update function of the programs.

| Program | winget | Scoop |
| --- | --- | --- |
| Butler | `winget upgrade MK.Butler` | `scoop update butler` |
| Alfred | `winget upgrade MK.Alfred` | `scoop update alfred` |

If you use Scoop, turn off automatic update checks. In Butler, run `butler config set --global update.mode off`. In Alfred, choose **Never check**. If you add `--force`, `butler update` replaces the file anyway. Do not do this unless you know why.

Older versions do not all know this:

| Version | What happens | What to do |
| --- | --- | --- |
| Butler 1.1.0 | `butler update` replaces the file. Scoop or winget still names the old version. | Run `scoop update`, then `scoop update butler`, or `winget upgrade MK.Butler`. |
| Butler 1.2.0 and later | `butler update` stops and names the right command. | Use that command. |
| Alfred 1.2.0 to 1.3.1, from Scoop | **Download and install** installs a second Alfred. The copy from Scoop stays old. | Do not press the button. Run `scoop update`, then `scoop update alfred`. |
| Alfred 1.2.0 to 1.3.1, from winget | Alfred does not see that winget installed it, and shows the button. | Run `winget upgrade MK.Alfred`, so that winget keeps the right version in its list. |

Do you have a second Alfred already? In Windows, open **Settings**, then **Apps**, and uninstall the Alfred that stands there. If you are asked about deleting the application data, do not agree. Your projects stay. Then run `scoop update alfred`.

Older versions do not all know this:

| Version | What happens | What to do |
| --- | --- | --- |
| Butler 1.1.0 | `butler update` replaces the file. Scoop or winget still names the old version. | Run `scoop update`, then `scoop update butler`, or `winget upgrade MK.Butler`. |
| Butler 1.2.0 | `butler update` stops and names the right command. | Use that command. |
| Alfred 1.2.0 to 1.3.0, from Scoop | **Download and install** installs a second Alfred. The copy from Scoop stays old. | Do not press the button. Run `scoop update`, then `scoop update alfred`. |
| Alfred 1.2.0 to 1.3.0, from winget | Alfred does not see that winget installed it, and shows the button. | Run `winget upgrade MK.Alfred`, so that winget keeps the right version in its list. |

Do you have a second Alfred already? In Windows, open **Settings**, then **Apps**, and uninstall the Alfred that stands there. If you are asked about deleting the application data, do not agree. Your projects stay. Then run `scoop update alfred`.

## For administrators

**Folders.** "For everyone" always uses `C:\Program Files\Butler`. You cannot change the folder, and `/D=` is refused with it. The reason: the system PATH is read by programs that run with administrator rights. So Butler must be in a folder that only SYSTEM, Administrators and TrustedInstaller own and can change. The setup checks this and stops with a clear text if the folder is not safe. "Only for me" accepts any full path except a drive root such as `D:\`.

**Silent install.** `Butler_<version>_x64-setup.exe /S` installs for everyone. It needs a terminal that you opened as administrator. `/S /CURRENTUSER` installs only for the current account. Add `/D=C:\Tools\Butler` as the very last item to choose its folder. `/FORCE` installs an older setup over a newer Butler.

| Exit code | Setup (install) |
| --- | --- |
| 0 | Installed. |
| 1 | This computer runs 32-bit Windows. Butler needs 64-bit Windows. |
| 2 | Stopped by the person, or by an error before anything was written. |
| 3 | Installed, but not added to PATH. The last page says how to do it by hand. |
| 32 | `butler.exe` is running. |
| 87 | The folder is refused, or `/D=` cannot be used. |
| 740 | "Everyone" without administrator rights. Use `/CURRENTUSER`, or open the terminal as administrator. |
| 1603 | The setup could not start its own copy of `butler.exe`. Nothing was changed. |
| 1638 | A newer Butler is installed. Use `/FORCE` to go back. |

With `/S`, nobody sees a message. So the setup writes the reason to a log file, `butler-setup.log`. With administrator rights it is in `C:\Program Files`. Without them it is in your temp folder. A run that ends with code 0 deletes the file.

**PATH backup.** Before every change of PATH, Butler saves the old value in the registry, under `SOFTWARE\Butler\PathBackup`. To put it back, run `butler path restore` (your own PATH) or `butler path restore --system` in a terminal opened as administrator. Then open a new terminal.

**Long PATH.** Command Prompt (`cmd.exe`) cannot use a PATH that is longer than 8,191 characters. PowerShell can. Butler never shortens your PATH. Remove entries that you no longer need.

**Windows on ARM.** Butler is built for 64-bit Intel and AMD Windows. Windows 11 on ARM runs it through emulation. This was not tested on ARM.

## Next

- To use the window, go to [Alfred: your first ten minutes](alfred-first-steps.md).
- To use the terminal, go to [The terminal in five minutes](terminal.md).
