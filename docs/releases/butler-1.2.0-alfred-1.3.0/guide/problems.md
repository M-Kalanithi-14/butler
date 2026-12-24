# When something goes wrong

A message is not a disaster. Most messages tell you exactly what to do. This page lists the messages that you may see, what they mean, and what to do. First, three facts that calm most worries.

- Saving a version never deletes anything. It only adds to the history.
- Your saved versions are safe, even after a power cut. See [A step was stopped](#a-step-was-stopped).
- Butler messages start with `error:` and say why. Read the whole line. It often holds the answer.

## Messages of Butler

| Message | What it means | What to do |
| --- | --- | --- |
| `is not inside a Butler repository; run butler init first or pass --repo` | The terminal is in a folder that Butler does not watch. | Go to your project folder with `cd`. Or run `butler init` there. Or add `--repo <folder>`. |
| `nothing to commit: the working tree matches HEAD` | No file differs from your last version. | Nothing to save. Change a file first. |
| `a version needs a message that says what changed: butler commit -m "Fix the dosing table"` | The message is empty or blank. | Type a message that says what changed. In Alfred, type it in the message box. |
| `give a message: butler commit -m "..."` | You forgot the message. | Add `-m "what you did"`. |
| `'x' is not a revision; use a branch name, HEAD, or at least 8 hex digits` | Butler does not know that version name. | Use `butler log` to see the ids. Use a branch, `HEAD`, a milestone name, or at least 8 characters of an id. |
| `no branch 'x'; see butler branch, or use --create` | The branch does not exist. | Check the name with `butler branch list`. Or make it with `butler switch -c x`. |
| `2 file(s) have changes that are not committed ... Commit them first, or use --carry` | You tried to switch branch with unsaved changes. | Save them with `butler commit`. Or put them aside with `butler stash`. Or add `--carry` to take them along. `--carry` is refused when the other branch has a different version of the same file. Butler says `cannot carry your changes`. Then save the changes with `butler commit`, or put them aside with `butler stash`. |
| `file has changes that are not committed; commit them, or use --force to overwrite` | `butler restore` would replace a file that you changed. | Save a version first. Or add `--force`, if you want to lose the changes. |
| `'x' is not in that revision; list its files with butler diff --root <version> --stat` | That file was not in that version. | Check the name. Run `butler diff --root <version> --stat`. It lists every file of that version. (`butler show` lists only the files that the version changed.) |
| `'2' is not a stash id: give 4 or more characters of the id from butler stash list ...` | You typed `--id` with a short number. `--id` takes an id, not a number. Nothing was changed. | For the stash with number 2, write `butler stash drop 2` (or `pop 2`). For an id, copy 4 or more characters from `butler stash list`. |
| `changed without a lock: report.docx. Run butler lock <path> before editing these files` | A Word, Excel or PowerPoint file changed, and you did not lock it. These files are read-only until you lock them. | Run `butler lock <file>`. Then edit and save. |
| A program says that a Word, Excel or PowerPoint file is "read-only" or that permission is denied. | Butler makes these files read-only after `switch`, `restore`, `clone`, `pull` and `unlock`. | Close the file. Run `butler lock <file>`. Open it and save again. A lock does not stop other people. |
| `'main' is the branch you are on; switch to another branch first` | You cannot delete the branch you are on. | Switch to another branch, then delete. |
| `'bad name' is not a valid name; use letters, digits, '-', '_', '.' and '/'` | A name has a space or another character that is not allowed. | Use a name such as `thesis-draft`. |
| `'x' is not allowed for update.mode` | A setting has a value that does not exist. | Use `off`, `notify`, `download` or `install`. |
| `no remote chosen; add one with butler remote add <name> <folder>` | `push` or `pull` has no place to go to. | Add one. See [Make a copy on a second drive](how-do-i.md#make-a-copy-on-a-second-drive). |
| `is not a Butler remote; check the folder, or run butler push once to make it` | You tried to clone from a folder that holds no Butler history. | Check the path. A remote is made by the first `butler push`. |
| `error: unrecognized subcommand` | You typed a command that does not exist. | Check the spelling. `butler --help` lists all commands. |

### Butler says an id is not a revision

You typed a short id, for example `2fdf008`. It has 7 characters. Butler needs at least 8 hex digits, so it refuses it.

```text
error: '2fdf008' is not a revision; use a branch name, HEAD, or at least 8 hex digits
```

Do this:

1. Run `butler log`.
2. Look at the first column. It shows 12 characters of each id.
3. Copy all 12 characters. Do not type only a part.
4. Paste them into your command, for example `butler show 2fdf008bc7dd`.

You can also use a branch name, a milestone name, a tag name or `HEAD` instead of an id.

### Two names that differ only in letter case

```text
error: C:\demo\proj: two names differ only by case or Unicode form ('inner'); rename one so the project works on Windows and macOS
```

Butler found two files or folders, such as `Inner` and `inner`, whose names differ only in capital letters. Windows and macOS treat them as one name. So one would overwrite the other. Butler refuses to save them, and nothing is changed. Rename one of them. Then save again.

### A Butler folder inside a Git folder

You may use Butler in a folder that has a `.git` folder (Git), `.hg` (Mercurial) or `.svn` (Subversion). Butler never saves or writes these folders. Alfred says: *The latest version holds files of Git or another version control system. Alfred never changes them in your folder. Your next version leaves them out; older versions keep them.* This is not an error.

> **Careful:** If a folder has a `.git` folder, do not move branches in Butler and in Git at the same time. Each program changes your files without telling the other.

### Links that cannot be made

```text
1 symbolic link(s) could not be made, because this system or disk does not allow it (on Windows turn on Developer Mode, or run as administrator): shortcut.txt. Their paths stay empty, and the links stay in your saved versions
```

Windows lets only some accounts make links. Open Windows Settings, find *For developers*, and turn on **Developer Mode**. Then run the step again. On Linux this message does not occur. See [Use links in your folder](how-do-i.md#use-links-in-your-folder).

## A step was stopped

If the power fails, or the program crashes, while Butler changes your files, the change may be half done. Butler writes down what it is about to change, and keeps the originals first. Next time, it tells you. Commands that change files refuse until you act. Commands that only read still work.

```console
butler recover
```

```text
The switch to 'b' was stopped part-way. Put 1 file(s) back, removed 1 new file(s).
```

If the note about the stop is damaged, `butler recover` says so and names `--discard`. See [recover](commands.md#recover). In Alfred, a banner at the top says *{what} was stopped part-way. Your saved versions are safe.* Press **Put the folder back**. See [Alfred, screen by screen](alfred.md#a-step-was-stopped).

## Messages of Alfred

| Message | What it means | What to do |
| --- | --- | --- |
| *Something went wrong:* and a text | A step failed. The text says why. | Read the text. Try again. If it keeps coming, copy the text and use **Ask a question or share feedback**. |
| *Give the full path of the folder, starting with the drive letter, for example D:\\Work.* | The folder path is short or relative. | Type the whole path, or use **Choose folder...**. |
| *Nothing to save: no file has changed since the last version.* | Nothing differs. | Change a file first. |
| *Type a name for the new branch.* | **New branch name** is empty. | Type a name. |
| *Some files have uncommitted changes. Carry them to the other branch?* | You have unsaved changes and you are switching branch. | **OK** takes them along. **Cancel** stops. Save a version first if you are not sure. |
| *The merge stopped on conflicts.* | Both branches changed the same file. | Choose for each file. See [Merge](alfred.md#merge). |
| *This list belongs to another folder. Wait for it to reload, then try again.* | You pressed a button while Alfred was still loading another folder. | Wait a moment. Try again. |
| *Could not load this:* and a text, with **Try again** | A list could not be read. | Press **Try again**. |
| *Alfred {version} was not installed: the installer did not finish.* | An update stopped. Alfred does not try again by itself. | Press **Try now** in the banner. |
| *There is no update file for this system yet.* | No installer exists for your system. | Download from the project page. |
| *The folder is waiting to be put back after a stopped change.* | A step was stopped earlier. | Press **Put the folder back** at the top. |
| *Another program is already autosaving this folder.* | Butler (`watch`) is autosaving the same folder. | Wait. Alfred takes over when it stops. |
| *is open in Word, Excel or PowerPoint, so autosave is waiting.* | Autosave cannot copy an open Office file. | Nothing. It tries again. |

## Updates

| Problem | What to do |
| --- | --- |
| *Could not check for updates:* | You may be offline. Try again later. The programs work without it. |
| The update was refused: the signature or the SHA-256 sum is wrong. | Nothing was installed. Download the installer from the website and check its sum. See [Install and update](install.md#check-the-download-optional). |
| `butler update` says to use `scoop update butler` or `winget upgrade MK.Butler` | Scoop or winget installed Butler, so they must update it. Use the command. |
| Two Alfreds are installed, or the Alfred from Scoop stays old | The update button of Alfred 1.2.0 to 1.3.0 installed a second copy. Uninstall the Alfred in the Windows **Settings**, under **Apps**, then run `scoop update alfred`. Your projects stay. |
| `butler.exe` is gone after a power cut during an update | A copy is beside it, named `.butler-backup-<number>.exe`. In that folder, run `copy /Y .butler-backup-<number>.exe butler.exe`. |

## The line in PowerShell does not work

| You see | What to do |
| --- | --- |
| The line is blocked, or a virus scanner removes the script. | Some scanners and company computers block a line that runs a script from the internet. Use the setup file. See [Install and update](install.md#what-to-download). |
| `Alfred is open. Close it, then run this again.` | Close Alfred. Type the line again. |
| `Another Butler is already installed at ... It is not changed.` | Butler was installed another way, for example with winget or Scoop. The line names the command that updates it. |
| `butler.exe is running.` | Close every terminal and program that uses Butler. Type the line again. |
| `The downloaded Butler file does not match its SHA-256. It was not run.` | Try again. If it happens again, download the setup file by hand and check it. See [Check the download](install.md#check-the-download-optional). |

See [Install with one line in PowerShell](install.md#install-with-one-line-in-powershell).

## Windows says "Windows protected your PC"

The installers are not code-signed yet. Check the SHA-256 sum first. See [Install and update](install.md#windows-may-warn-you).

## I typed `butler` and the terminal does not know it

- Close **all** terminal windows and open a new one. The terminal reads PATH only when it starts.
- Check that Butler is installed. Look for `butler.exe` in `C:\Program Files\Butler`.
- If you use the single file, put it in a folder on your PATH, or open the terminal in its folder.

## I still need help

Use **Ask a question or share feedback**. It opens a Google Form. Questions get a reply by e-mail. Say what you did, what you expected, and what the program said.
