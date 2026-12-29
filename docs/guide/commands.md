# Every command

Every example below was run on a real project in a test folder. The answers are copied from the terminal. Names are demo names. Your ids, dates and paths will differ. Each command has the same parts. They are: what it does, when you need it, how to read the answer, the options, how to undo it and common mistakes.

Most commands accept these options, so they are not repeated in each table:

| Option | What it does |
| --- | --- |
| `--repo <folder>` | Work on the repository in this folder. Without it, Butler looks for `.butler` in the current folder, then in each folder above it. |
| `--json` | Print one JSON document instead of text. Useful in scripts. |
| `-h`, `--help` | Show the help for the command. Add a command name, for example `butler commit --help`. |
| `-V`, `--version` | Show the version of Butler. |

**Revisions.** Many commands take a *revision*. A revision names one version. You can use an id such as `eb4065af253f`. You can use a branch name such as `main`, or a milestone or tag name such as `draft-1`. You can also count back from `HEAD`. `HEAD` is the current version. `HEAD~1` is the one before it. `HEAD~2` is two before.

**Ids.** Copy the first 12 characters of an id, exactly as `butler log` shows them. Butler refuses an id of fewer than 8 characters. The message is `'2fdf008' is not a revision; use a branch name, HEAD, or at least 8 hex digits`. See [Butler says an id is not a revision](problems.md#butler-says-an-id-is-not-a-revision).

## I want to ...

Find your task in the list. Then follow the link.

**Start and save**

| I want to ... | Use |
| --- | --- |
| Start to use Butler in a folder | [init](#init) |
| Save my work as a version | [commit](#commit) |
| See which files changed | [status](#status) |
| See what changed in a file | [diff](#diff) |
| Fix my last message or add a forgotten file | [commit --amend](#commit) |

**Look at the past**

| I want to ... | Use |
| --- | --- |
| See the list of versions | [log](#log) |
| Read one version | [show](#show) |
| Find a word I wrote long ago | [search](#search) |
| See who wrote a line | [blame](#blame) |
| See the branches as a picture | [graph](#graph) |

**Go back**

| I want to ... | Use |
| --- | --- |
| Get one old file back | [restore](#restore) |
| Undo a version I saved | [revert](#revert) |
| Take one change from another branch | [pick](#pick) |
| Put half-done work aside | [stash](#stash) |
| Get back work that I did not save | [autosaves](#autosaves) |
| Repair a folder after a power cut | [recover](#recover) |

**Branches and names**

| I want to ... | Use |
| --- | --- |
| Try an idea without risk | [branch](#branch), then [switch](#switch) |
| Bring two lines of work together | [merge](#merge), then [resolve](#resolve) |
| Name a version for others | [milestone](#milestone) or [tag](#tag) |

**Share and copy**

| I want to ... | Use |
| --- | --- |
| Keep a copy on a backup drive | [remote add](#remote-add), then [push](#push) |
| Get new work from a copy | [pull](#pull) |
| Make a working copy elsewhere | [clone](#clone) |
| Tell others that I edit a file | [lock](#lock) |
| Use my history in Git | [export git](#export-git) |
| Give my data to an archive | [export rocrate](#export-rocrate) |

**Check and review**

| I want to ... | Use |
| --- | --- |
| Ask for a review | [review request](#review-request) |
| Prove who saved a version | [keys generate](#keys-generate), then [verify](#verify) |
| Check that the record is not damaged | [fsck](#fsck) |
| Use the clinical rules | [profile](#profile) |

**Settings and updates**

| I want to ... | Use |
| --- | --- |
| Set my name | [config set](#config-set) |
| Update Butler | [update](#update) |
| Record how a result was made | [run](#run) |
| Save my work while I edit | [watch](#watch) |

## Saving and reading history

### init

Make a repository in a folder. Butler creates a hidden `.butler` folder and leaves your files alone.

**When you need it.** You start to use Butler in a folder.

**Read the answer.** Butler prints the folder in which it made the repository.

**Undo it.** Delete the hidden `.butler` folder. Your files stay, but the history is lost.

**Common mistakes.** Running it in the wrong folder, such as your home folder. Go to the project folder first with `cd`.

| Argument or option | What it does |
| --- | --- |
| `[PATH]` | The folder to turn into a repository. Without it, the current folder. |

```console
butler init C:\demo\my-project
```

```text
Made a repository in C:\demo\my-project
```

### commit

Save changes as one version. Butler saves all changes unless you name files, in which case only those are saved and the rest stay as changes.

**When you need it.** You reach a point that you may want to return to.

**Read the answer.** The id of the new version is in square brackets. Then you see how many files were saved and how many new objects were stored. With `--amend`, a second line names the changed files that went in. For example: `Changed files of the folder that went into this version: a.txt, b.txt.` After ten names it says `and 2 more`.

**Undo it.** Run `butler revert HEAD` to make a new version that undoes it. To fix only the message of the newest version, use `commit --amend`.

**Common mistakes.** Forgetting `-m`. Butler says `give a message: butler commit -m "..."`. Butler refuses an empty or blank message. It says: `a version needs a message that says what changed: butler commit -m "Fix the dosing table" (in Alfred, type it in the message box)`. Saving when nothing changed gives `nothing to commit`.

| Option | What it does |
| --- | --- |
| `-m, --message <MESSAGE>` | Required. What the version is about. |
| `[PATHS]...` | Save only these files or folders. Other changes stay. |
| `--all` | Save every change. This is the default when no paths are given. |
| `--amend` | Replace the latest version. Changed files in the folder go in too. To change only the message, run `butler stash push` first and `butler stash pop` after it. Without `-m`, the old message stays. Refused once that version is shared, reviewed, signed or named by a tag. |
| `--allow-empty` | Save a version even when nothing changed. |
| `--reason <REASON>` | Why the change was made, at least 10 characters. Needed in the clinical profile. |
| `--deid-override <DEID_OVERRIDE>` | Save even though the de-identification check fired. Give the reason as text. It goes in the audit log. Clinical profile only. The check is narrow. See [profile show](#profile-show) for what it reads. To mark a CSV file, add a line such as `participants.csv phi` to `.butlerattributes`. |
| `--allow-stale-proxy` | Save even when an export proxy is missing or out of date. See `commit.require_proxies` in [config](#config). |

```console
butler commit -m "First draft of methods"
butler commit notes.txt -m "Fix the title only"
butler commit --allow-empty -m "Checkpoint before the trial"
```

```text
[eb4065af253f] 2 files, 6 new objects
[92ac34c6c1b9] 1 files, 4 new objects
[b8d3bded5c76] 8 files, 4 new objects
```

### status

Show which files changed since the last version.

**When you need it.** You want to see which files wait to be saved.

**Read the answer.** Each line starts with a letter. `A` is added, `M` modified, `D` deleted, `R` renamed, `U` conflict and `!` ignored.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Running it outside a project folder. Butler says `is not inside a Butler repository`.

| Option | What it does |
| --- | --- |
| `--ignored` | Also list files that the ignore rules hide. |

```console
butler status
```

```text
On branch main
M  notes.txt
M  samples.csv
```

The letters are: `A` added, `M` modified, `D` deleted, `R` renamed, `U` conflict, `!` ignored.

```console
butler status --ignored
```

```text
On branch main
A  .butlerignore
!  c.tmp
```

Files that match a line in `.butlerignore` are shown with `!` and are never saved.

**Links.** A symbolic link is a file that points to another path. Butler saves it as a link. It keeps the target text exactly as it is. When a version is written back, Butler makes the same link again. This works for absolute links, links that go up with `..`, broken links and links to folders.

Butler never follows a link. It does not read, write or remove anything through a link inside the project. So a project from someone else cannot reach files outside its folder. A command that would write below a link stops with a message and changes nothing.

On Windows, making a link needs a right. Turn on Developer Mode, or use an administrator account. Without the right, Butler leaves the path empty. It never puts a file from another version there. It does not show the path as changed. It keeps the link in the next version. It gives one warning.

**Butler in a Git repository.** A folder can be a Git repository and a Butler project at once. Butler never reads, saves, changes or removes the folders of other version control systems. These are `.git`, `.hg` and `.svn`. It ignores them at any depth and in any spelling, such as `.GIT`, `.git.` and `git~1`.

The commands `switch`, `restore`, `merge`, `stash`, `pull`, `clone` and the autosave restore leave those folders as they are. A remote cannot place a Git hook in your folder. The files `.gitignore`, `.gitattributes` and `.github` are normal files.

Versions made by Butler 1.1.0 or earlier can hold a copy of `.git`. Status shows one line about it. Your next commit leaves the copy out and says so once. Your folder stays as it is. Older versions keep their copy, so `show`, `log` and `diff` still read it. If a password or key was in that copy, replace it.

### diff

Show what changed, in a way that fits the file type. With no revision, it compares the last version with your current files. With one revision, it compares that version with your files. With two, it compares the two versions.

**When you need it.** You want to see what changed before you save, or between two versions.

**Read the answer.** Each file has a heading with its name and type. A line with `+` was added. A line with `-` was removed. A line with `~` was changed.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Using a version name that does not exist. Butler says `is not a revision`. See `butler log` for the ids.

| Option | What it does |
| --- | --- |
| `[REVS]...` | Up to two revisions. |
| `[PATHS]...` | Only these paths. Put `--` before them. |
| `--format <FORMAT>` | `text` (the default), `json` (one object per file) or `html` (a web page you can open in a browser; see below). |
| `--stat` | Only count the changes per file. |
| `--max-changes <N>` | Stop after this many changes. Default 2000. |
| `--show-recalc` | Show spreadsheet values that Excel only recalculated, not typed. |
| `--root` | Compare nothing with one version (default `HEAD`): every file in it is shown as new, with its content. For the first version, which has nothing before it. |

A new file is shown with what is in it. This can be its paragraphs, rows, cells or slides. If Butler cannot read the format, it shows the size. A file is new in the first version, in a later version or in your folder. To see the first version, use `butler diff --root <id>`. The id is on the last line of `butler log`.

When several files are new, each shows a short preview of about 20 changes. All files together show at most `--max-changes` changes. The rest are listed by size, with a warning that says how many. Name one file after `--` to see more of it.

Butler reads only the start of a text or table file. For a new file of any other type above 20 MB, it shows the type and the size only.

**PDF files.** Butler and Alfred need a separate program called `pdftotext` to compare the text in a PDF. If you need to tell them where to find it, see [config set](#config-set).

To read a diff in a browser, save the html output to a file and open it: `butler diff --format html > diff.html`. This gives a correct file in PowerShell 7, `cmd` and other shells.

Windows PowerShell 5.1 is different. There, `>` writes UTF-16 and spoils accented letters and symbols. Use `cmd /c "butler diff --format html > diff.html"`. Or set the encoding first: `[Console]::OutputEncoding = [Text.Encoding]::UTF8; butler diff --format html | Out-File -Encoding utf8 diff.html`.

```console
butler diff
```

```text
modified notes.txt (text)
  ~ line=1 [lines]
      - Methods draft.
      + Methods draft, revised.
modified samples.csv (csv)
  + row=2 [row]
      + {"id":"2","mass_g":"5.1"}
```

```console
butler diff --stat HEAD~1 HEAD
```

```text
notes.txt | modified text (+0 -0 ~1 >0)
```

```console
butler diff --format json HEAD~1 HEAD
```

```text
{"adapter":"text","adapter_version":1,"changes":[{"after":"Main and alt wording.", ...}]...
```

### log

Show the history, newest first.

**When you need it.** You want to see the list of versions.

**Read the answer.** Each line has the id, the names, the date, the author and the message. The newest version is first.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Expecting to see autosaves. They are not in the history. Use `butler autosaves`.

| Option | What it does |
| --- | --- |
| `-n, --limit <N>` | Show only the newest N versions. |
| `--path <PATH>` | Show only versions that changed this file. |
| `--graph` | Draw branches and merges. |
| `--all` | With `--graph`, show every branch, not only the current one. |

After each date, some commands add how long ago it was, in brackets. These commands are `log`, `show`, `search`, `blame`, `autosaves` and `butler graph`. Butler uses the clock of your computer. You see `just now`, `1 minute ago`, `2 hours ago`, `1 day ago`, `3 months ago` or `1 year ago`. A month is 30 days. A year is 365 days. A date later than your clock gets no brackets. The `--json` output does not change.

The picture of `butler graph` cannot renew itself. So it also says `Drawn on <date and time>` at the top right. The times in the examples below were made two days after the versions.

```console
butler log -n 2
```

```text
64360dfca14e (HEAD -> main) 2026-12-21 21:17 +0530 (2 days ago) Demo Author Revise storage conditions
eb4065af253f (milestone: draft-1) 2026-12-21 21:17 +0530 (2 days ago) Demo Author First draft of methods
```

```console
butler log --graph --all
```

```text
* 632d704b9d75 (HEAD -> main) Demo Author Combine wording
* | a66a1b65fd7d Demo Author Main wording
| * 195753a31105 (side) Demo Author Side wording
```

### show

Show one version: its message, author, and the files it changed with their sizes.

**When you need it.** You want to read one version: who made it, when, and which files it changed.

**Read the answer.** The top shows the full id, the author, the date and the message. Then each changed file is listed with its sizes.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Short ids. Some commands need at least 8 characters of an id.

For the first version, every file is listed as added. The output ends with this line: `First version: everything in it is new. See what is in it: butler diff --root <id>`.

| Argument | What it does |
| --- | --- |
| `[REV]` | The version to show. Default `HEAD`. |

```console
butler show HEAD
```

```text
commit 64360dfca14e6fa183db44dba099ba897f44f204976f1c8bac70eb0cabd79631
Author: Demo Author
Date:   2026-12-21 21:17 +0530 (2 days ago)

    Revise storage conditions

modified  notes.txt  15 -> 24 bytes, 0% of chunks reused
modified  samples.csv  16 -> 22 bytes, 0% of chunks reused
```

A [chunk](words.md#chunk) is a small piece of a file. `0% of chunks reused` means that all pieces are new.

### restore

Get files back from a version. Without `--to`, the file in your folder is replaced. With `--to`, Butler writes a copy somewhere else and leaves your folder alone.

**When you need it.** You deleted or spoiled a file and want the old one back.

**Read the answer.** Butler says how many files it put back.

**Undo it.** If you used `--force`, your unsaved changes to that file are gone. Save a version before you restore, so that you can get them back.

**Common mistakes.** Restoring a second time after a first restore of the same file. The message `file has changes that are not committed` means that your copy differs from the last version. The first restore is such a change. Save a version first, or add `--force` if you want to lose the changes.

| Option | What it does |
| --- | --- |
| `[PATHS]...` | The files to restore. |
| `--rev <REV>` | The version to take the files from. Default `HEAD`. Files that are not in that version are not removed. |
| `--to <FOLDER>` | Write a copy into this folder instead of replacing the file. |
| `--force` | Replace the file even when it has changes that are not saved. Those changes are lost. |

```console
butler restore notes.txt --rev HEAD~1 --to C:\demo\restored
```

```text
Restored 1 file(s)
```

```console
butler restore notes.txt --rev HEAD
```

```text
error: C:\demo\my-project\notes.txt: file has changes that are not committed; commit them, or use --force to overwrite
```

```console
butler restore notes.txt --rev HEAD --force
```

```text
Restored 1 file(s)
```

### revert

Undo one version by making a new version. Nothing is deleted. The history keeps both the old version and its undoing.

**When you need it.** A version was a mistake, but you have already saved other versions after it.

| Option | What it does |
| --- | --- |
| `<REV>` | The version to undo. |
| `-- <PATHS>` | Undo it only in these files or folders. |
| `-m`, `--message` | The message of the new version. |
| `--reason` | Why the change is made, at least 10 characters. Needed in the clinical profile. |

```console
butler revert HEAD -m "Undo the last version"
```

```text
Revert: [99108178be50]
```

The code in brackets is the id of the new version.

**Undo it.** Run `butler revert` on the new version. Or go back with [restore](#restore).

**Common mistakes.** If you changed the files and did not save, Butler refuses. Save the changes first, or put them aside with [stash](#stash). If the undo clashes with later changes, Butler stops and lists the files.

### pick

Copy the changes of one version onto your branch, as a new version. Use it to take one change from another branch, without a full [merge](#merge).

**When you need it.** A branch has ten versions. You want only one of them.

| Option | What it does |
| --- | --- |
| `<REV>` | The version to copy. Use a branch name, `HEAD`, or at least 8 hex digits of an id. |
| `-- <PATHS>` | Copy only the changes of these files or folders. |
| `-m`, `--message` | The message of the new version. |
| `--reason` | Why the change is made, at least 10 characters. Needed in the clinical profile. |

```console
butler pick experiment -m "Copy the row"
```

```text
Pick: [251983ffed89]
```

**Undo it.** Run [revert](#revert) on the new version.

**Common mistakes.** A short id such as `2fdf008` is refused: `'2fdf008' is not a revision; use a branch name, HEAD, or at least 8 hex digits`. Use the whole id shown by `butler log`.

### search

Find a word in every version, newest first. It also looks inside Word, Excel and PowerPoint files.

**When you need it.** You remember a sentence but not when it was written, or when it was removed.

| Option | What it does |
| --- | --- |
| `<TEXT>` | The text to find. |
| `--path` | Only files whose path matches this pattern, for example `"*.docx"`. |
| `--regex` | Read the text as a regular expression, a pattern with special characters. |
| `--all-branches` | Search every branch, not only the current one. |

```console
butler search "draft" --path "*.md"
```

```text
187ccc20abaa 2026-12-24 07:18 +0530 (2 minutes ago) Demo Author  notes.md line=2 added  Second draft.
187ccc20abaa 2026-12-24 07:18 +0530 (2 minutes ago) Demo Author  notes.md line=2 removed  First draft.
1d72b5ca4031 2026-12-24 07:18 +0530 (2 minutes ago) Demo Author  notes.md line=2 added  First draft.
```

Each line gives the version, its date and author, the file, the place, whether the text was `added` or `removed`, and the text.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Put a text with spaces in quotes. In the terminal, `*.md` without quotes may be expanded by the terminal itself, so always quote the pattern.

### blame

Show which version last changed each line, row or paragraph of a file.

**When you need it.** You see a line and ask: who wrote this, and when?

**Read the answer.** Each line starts with the version that last changed it. Then you see the place and the text.

| Option | What it does |
| --- | --- |
| `<FILE>` | The file to look at. |
| `--rev` | The version to look at. The default is `HEAD`. For example `--rev HEAD~3`. |

```console
butler blame notes.md
```

```text
1d72b5ca4031 2026-12-24 07:18 +0530 (2 minutes ago) Demo Author  line=1  # Demo
187ccc20abaa 2026-12-24 07:18 +0530 (2 minutes ago) Demo Author  line=2  Second draft.
187ccc20abaa 2026-12-24 07:18 +0530 (2 minutes ago) Demo Author  line=3  A new line.
2fdf008bc7dd 2026-12-24 07:18 +0530 (2 minutes ago) Demo Author  line=4  An idea to try.
```

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** A file that is new and not yet saved has no history. Save a version first.

### stash

Put your changes aside, so the folder is back at the last version. Bring them back later.

**When you need it.** You are in the middle of work and must do something else. You do not want to save half-done work as a version.

**Read the answer.** See each subcommand below.

**Undo it.** `stash pop` undoes `stash push`. `stash drop` cannot be undone.

**Common mistakes.** The folder has no changes. Butler says `no local changes to stash`.

| Option | What it does |
| --- | --- |
| `-m`, `--message` | A note for the stash. Same as `stash push -m`. |

Running `butler stash` alone is the same as `butler stash push`. A stash stays on this computer. It is never sent when you push.

#### stash push

Put the changes aside.

**When you need it.** You must put your work aside for a short time.

**Read the answer.** Butler prints the id of the stash. It says that the folder is back at the last version.

**Undo it.** Run `butler stash pop`.

**Common mistakes.** Stashing when there is nothing to stash. Butler says `no local changes to stash`.

| Option | What it does |
| --- | --- |
| `-m`, `--message` | A note for the stash. |

```console
butler stash push -m "half a table"
```

```text
Stashed the changes [f14f154f4a6f]. The folder is back at the last version.
```

#### stash list

List the stashes, newest first.

**When you need it.** You forgot what you put aside.

**Read the answer.** Each line is `stash`, the number, your note and the short id in brackets. Number `0` is the newest. The id is for `--id`.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Expecting stashes on another computer. A stash stays on this computer.

```console
butler stash list
```

```text
stash 0: half a table [572acc8dc2bf]
```

#### stash pop

Bring a stash back and remove it from the list.

**When you need it.** You are ready to go on with the work that you put aside.

**Read the answer.** Butler says that the changes are in the folder. They are not saved yet. Use `butler commit` to save them.

**Undo it.** Run `butler stash push` again.

**Common mistakes.** Popping into a folder that has other changes. Save or stash those changes first. A wrong number gives `no stash 0; see butler stash list`. `--id` is not a number. Give 4 or more characters of the id from `butler stash list`. A shorter id, or one that fits two stashes, changes nothing.

| Option | What it does |
| --- | --- |
| `<N>` | The number of the stash. The default is `0`, the newest. |
| `--id` | Which stash, by the id from `butler stash list`. Use 4 or more characters. |

```console
butler stash pop
```

```text
Stash pop: changes are in the folder. Save them with `butler commit -m "..."`.
```

#### stash drop

Delete a stash without bringing it back.

**When you need it.** You no longer want something that you put aside.

**Read the answer.** Butler says that it deleted the stash.

**Undo it.** You cannot. A dropped stash does not come back.

**Common mistakes.** A wrong number. `error: no stash 0; see butler stash list` means the list is empty or the number is wrong. Do not type `--id 0` for number 0. `--id` takes an id, not a number. Butler then changes nothing and says how to use the number.

| Option | What it does |
| --- | --- |
| `<N>` | The number of the stash. The default is `0`, the newest. |
| `--id` | Which stash, by the id from `butler stash list`. Use 4 or more characters. A shorter id, or one that fits two stashes, drops nothing. |

```console
butler stash drop 0
butler stash drop --id 2
```

```text
Dropped stash [572acc8dc2bf].
error: '2' is not a stash id: give 4 or more characters of the id from `butler stash list`. To use a stash number, leave out --id, for example `butler stash drop 0`
```

### graph

Draw the branches and merges as a picture (a PNG file) and open it.

**When you need it.** You want to see how your branches split and join.

**Read the answer.** Each dot is a version. Each coloured line is a branch.

| Option | What it does |
| --- | --- |
| `--out` | Where to save the picture. The default is `butler-graph.png` in the repository folder. |
| `-n`, `--limit` | How many versions to draw, newest first. The default is 200, the most is 400. |
| `--all-branches` | Draw every branch, not only the current one. |
| `--theme` | `light` (the default) or `dark`. |
| `--no-open` | Save the picture, but do not open it. |

```console
butler graph --all-branches --theme dark --no-open
```

```text
Drew 4 versions to C:\demo\project\butler-graph.png
```

Each dot is a version. Each coloured line is a branch. A line that splits is a new branch. A line that joins is a merge. Alfred shows the same graph in a pane next to the list of versions.

**Undo it.** Delete the picture file. The history is not changed.

**Common mistakes.** Looking for the picture in the wrong place. It is saved as `butler-graph.png` in the top folder of the project. This is so even when your terminal is in a sub-folder. Butler ignores that file name, so it is not a change and is never saved. The next `butler graph` replaces it. If you use `--out` with another name inside the project, Butler lists the picture as a new file.

### shell

Add Butler to the right-click menu of File Explorer. Windows only, for your account only. It needs no administrator rights.

**When you need it.** You want to start Butler from the right-click menu of File Explorer.

**Read the answer.** Use one of the three subcommands below.

**Undo it.** Run `butler shell uninstall`.

**Common mistakes.** Using it on macOS or Linux. The menu is for Windows only.

#### shell install

Add the menu.

**When you need it.** You want the Butler menu in File Explorer. A file then has these entries under **Butler**: **Save a version**, **Show history in Alfred**, **Lock** and **Unlock**. A folder has **Open in Alfred** and **Save a version of this folder**.

**Read the answer.** Butler prints nothing when it works. Check with `butler shell status`.

**Undo it.** Run `butler shell uninstall`.

**Common mistakes.** Giving the wrong `--alfred` path. The menu then cannot start Alfred.

| Option | What it does |
| --- | --- |
| `--alfred` | The Alfred program to start from the menu. The default is `butler-desktop.exe` next to `butler`. |

```console
butler shell install
```

#### shell uninstall

Remove the menu.

**When you need it.** You no longer want the Butler menu.

**Read the answer.** Butler prints nothing when it works. The menu is gone.

**Undo it.** Run `butler shell install`.

**Common mistakes.** Expecting the programs to go. Only the menu entries are removed.

```console
butler shell uninstall
```

#### shell status

Say whether the menu is installed. If it is not, the answer lists what is missing and ends with `Run butler shell install.`

**When you need it.** You want to know if the menu is there.

**Read the answer.** Butler says that the menu is installed. Or it lists what is missing and ends with `Run butler shell install.`

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Reading a long list of missing keys as an error. It only means that the menu is not installed.

```console
butler shell status
```

## Branches and merging

### branch

Make, list, rename or delete branches. Without a subcommand, it lists them.

**When you need it.** You want a second line of work next to the main one.

**Read the answer.** See each subcommand below. With no subcommand, Butler lists the branches.

**Undo it.** See each subcommand below.

**Common mistakes.** Using spaces in a branch name. Use letters, digits and `-`.

#### branch list

**When you need it.** You want to see all branches.

**Read the answer.** Each line has the name, the id of its newest version and its message. The current branch starts with `*`.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Looking for autosaves. They are on a hidden branch and are not listed.

| Option | What it does |
| --- | --- |
| (none) | Lists every branch. The current one starts with `*`. |

```console
butler branch list
```

```text
  alt bf73e2eab6d6 Alt notes
  field-trip 4c4643b53954 Add trial notes
* main b8d3bded5c76 Checkpoint
```

#### branch create

**When you need it.** You want to start a new line of work from a version.

**Read the answer.** Butler says the name and the version where the branch starts. It does not switch to it.

**Undo it.** Run `butler branch delete <name>`.

**Common mistakes.** Expecting to be on the new branch. Use `butler switch <name>`, or `butler switch -c <name>` to make it and move in one step.

| Argument or option | What it does |
| --- | --- |
| `<NAME>` | The new branch name. |
| `--rev <REV>` | Make the branch at this version. Default `HEAD`. |

```console
butler branch create draft-2
```

```text
Made branch draft-2 at 64360dfca14e
```

#### branch rename

**When you need it.** A branch has a wrong or old name.

**Read the answer.** Butler says the old and the new name.

**Undo it.** Run the command again with the names the other way round.

**Common mistakes.** Renaming the branch you are on. This works, but others who know the old name must learn the new one.

| Argument | What it does |
| --- | --- |
| `<OLD> <NEW>` | The branch to rename, then its new name. |

```console
butler branch rename draft-2 draft-old
```

```text
Renamed draft-2 to draft-old
```

#### branch delete

**When you need it.** A branch is finished and you want to tidy up.

**Read the answer.** Butler says that it deleted the branch. Its versions stay if another branch has them.

**Undo it.** Make the branch again with `butler branch create <name> --rev <id>`. The id is in `butler log`.

**Common mistakes.** Deleting the branch you are on. Switch away first. Butler refuses to delete a branch whose versions are in no other branch, unless you add `--force`.

| Argument or option | What it does |
| --- | --- |
| `<NAME>` | The branch to delete. |
| `--force` | Delete it even when its versions are not in another branch. |

```console
butler branch delete draft-old
```

```text
Deleted branch draft-old
```

### switch

Move to another branch. Your files change to match it.

**When you need it.** You want to work on another branch.

**Read the answer.** Butler says which branch you are on now.

**Undo it.** Switch back to the branch that you left.

**Common mistakes.** Unsaved changes. Butler refuses and names the files. Save them, or add `--carry` to take them along when they do not clash.

| Argument or option | What it does |
| --- | --- |
| `<NAME>` | The branch to switch to. |
| `-c, --create` | Make the branch first, then switch to it. |
| `--carry` | Take uncommitted changes along when they do not clash with the other branch. |

```console
butler switch -c field-trip
butler switch main
```

```text
Switched to field-trip
Switched to main
```

If a file has changes that are not saved, Butler stops and tells you. Save the changes, or try again with `--carry`.

### merge

Bring another branch into the current one. If both branches changed the same part of a file, Butler stops with a conflict.

**When you need it.** You want to bring the work of another branch into this one.

**Read the answer.** `Fast-forwarded` means that no new version was needed. A conflict message lists the files that you must fix.

**Undo it.** Before it is finished, `butler merge --abort` puts the files back. After it is saved, use `butler revert` on the merge version.

**Common mistakes.** Both branches changed the same file. Butler stops and lists the conflicts. Fix them, then use `butler resolve`.

| Argument or option | What it does |
| --- | --- |
| `[BRANCH]` | The branch, or version, to bring in. |
| `-m, --message <MESSAGE>` | The message for the merge version. |
| `--abort` | Undo a merge that stopped on conflicts. |

```console
butler merge field-trip -m "Bring in trial notes"
```

```text
Fast-forwarded to 4c4643b53954
```

```console
butler merge side -m "Bring in side"
```

```text
error: Merge stopped: 1 conflict(s).
  notes.txt: both sides changed it: 1 overlapping edits; look for <<<<<<< markers
Open both files, combine by hand (for example Word Compare/Combine), then run `butler resolve <path>` for each. Then run `butler commit -m "..."`. To give up, run `butler merge --abort`.
```

```console
butler merge --abort
```

```text
Merge undone; 1 file(s) put back
```

**A conflict, step by step.** Both branches changed line 2 of `notes.md`. On `main` it says `Main wording.` On `other` it says `Other wording.` You run `butler merge other` while you are on `main`. Butler stops. It writes both texts into the file, between markers:

```text
# Demo
<<<<<<< ours
Main wording.
=======
Other wording.
>>>>>>> theirs
```

- The lines after `<<<<<<< ours` are from your branch, the one you are on. This is `mine` in `--keep mine`.
- The lines after `=======` are from the other branch, the one that you merge in. This is `theirs` in `--keep theirs`.
- The line `>>>>>>> theirs` ends the conflict.

To go on, do one of these:

1. Open the file in a text editor. Keep the text you want. Delete the three marker lines. Save the file. Run `butler resolve notes.md`.
2. Or take one side whole: `butler resolve --keep mine notes.md`, or `butler resolve --keep theirs notes.md`. This replaces the whole file with that side. It does not mix the two.

Then run `butler commit -m "Merged"`. See [resolve](#resolve).

A Word, Excel or PowerPoint file gets no markers. Butler cannot write them inside such a file. Choose `--keep mine` or `--keep theirs`. Or combine the two files in Word with **Review**, **Compare** or **Combine**, save the result in your folder, and run `butler resolve <file>`.

### resolve

After a conflicting merge, mark one file as fixed. Open the file first, remove the `<<<<<<<`, `=======` and `>>>>>>>` markers, and keep the text you want.

**When you need it.** A merge stopped on conflicts and you have fixed a file.

**Read the answer.** Butler says when all conflicts are fixed, and what to do next.

**Undo it.** Nothing is saved yet, so use `butler merge --abort` to start again.

**Common mistakes.** Forgetting to remove the marker lines (`<<<<<<<`, `=======`, `>>>>>>>`) from the file.

| Argument | What it does |
| --- | --- |
| `<PATH>` | The file whose conflict is fixed. You can name several. |
| `--keep <SIDE>` | Do not use the edited file. Take one side whole: `mine` (your branch) or `theirs` (the branch you merged). |

```console
butler resolve notes.txt
```

```text
All conflicts resolved. Run `butler commit -m "..."` to finish the merge.
```

Then save the merge: `butler commit -m "Combine wording"`.

To take one side whole, for several files at once:

```console
butler resolve --keep theirs a.txt b.txt
```

## Names for versions

### milestone

Name a version so you can find it later. Milestones are good for versions other people will read.

**When you need it.** You want a name for a version that others will read.

**Read the answer.** Butler prints the name and the id of the version it marked. With no name, it lists the milestones.

**Undo it.** `butler milestone <name> --delete`. The version stays.

**Common mistakes.** Using spaces in the name. Use letters, digits, `-`, `_`, `.` and `/`.

| Argument or option | What it does |
| --- | --- |
| `[NAME]` | The name, for example `draft-1`. |
| `-m, --message <MESSAGE>` | A note about the milestone. |
| `--rev <REV>` | The version to mark. Default `HEAD`. |
| `-d, --delete` | Delete the milestone. The version stays. |

```console
butler milestone draft-1 -m "sent to supervisor"
```

```text
Milestone draft-1 at eb4065af253f
```

```console
butler milestone draft-b --rev HEAD~1 -m "before the trial"
```

```text
Milestone draft-b at b8d3bded5c76
```

```console
butler milestone draft-1 --delete
```

```text
Deleted milestone draft-1
```

### tag

Give a version a plain name. Tags are like milestones without a message, and Git export keeps them as Git tags.

**When you need it.** You want a plain name for a version.

**Read the answer.** Butler prints the name and the id of the version it tagged. With no name, it lists the tags.

**Undo it.** `butler tag <name> --delete`. The version stays.

**Common mistakes.** Using spaces in the name.

| Argument or option | What it does |
| --- | --- |
| `[NAME]` | The tag name. |
| `-m, --message <MESSAGE>` | A note about the tag. |
| `--rev <REV>` | The version to tag. Default `HEAD`. |
| `-d, --delete` | Delete the tag. |

```console
butler tag draft-final -m "last draft"
butler tag --delete draft-final
```

```text
Tag draft-final at 64360dfca14e
Deleted tag draft-final
```

## Sharing and copies

### remote

Add, list or remove remote folders. A remote is a folder such as a backup drive or a folder in a cloud app. Butler only copies files there.

**When you need it.** You want a copy of your work in another folder, for example a backup drive.

**Read the answer.** See each subcommand below.

**Undo it.** See each subcommand below.

**Common mistakes.** Thinking that a remote is a server. It is a folder. Butler only copies files there.

#### remote add

**When you need it.** You want to name a folder where copies go.

**Read the answer.** Butler says `Added remote` and the name.

**Undo it.** Run `butler remote remove <name>`.

**Common mistakes.** Using a name that exists. Choose another name.

| Argument | What it does |
| --- | --- |
| `<NAME>` | A short name for the remote, such as `backup`. |
| `<FOLDER>` | The folder that holds the copy. |

```console
butler remote add backup D:\backup
```

```text
Added remote backup
```

#### remote list

**When you need it.** You forgot the names of your remotes.

**Read the answer.** Each line has the name, a tab and the folder.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Expecting a list when you have none. Butler prints nothing.

| Option | What it does |
| --- | --- |
| (none) | Lists the remotes and their folders. |

```console
butler remote list
```

```text
backup	D:\backup
```

#### remote remove

**When you need it.** You no longer use a remote.

**Read the answer.** Butler says `Removed remote` and the name.

**Undo it.** Add it again with `butler remote add`. The files in the folder were not touched.

**Common mistakes.** Thinking that the folder is deleted. Only the name is forgotten.

| Argument | What it does |
| --- | --- |
| `<NAME>` | The remote to forget. The folder itself is not touched. |

```console
butler remote remove backup
```

```text
Removed remote backup
```

### push

Send your versions to a remote folder.

**When you need it.** You want a copy of your versions in a remote folder.

**Read the answer.** Butler says how many objects it sent. `0 object(s) sent` means the remote already had everything.

**Undo it.** A remote is only a copy. Delete its folder to remove the copy. Your own history is not changed.

**Common mistakes.** `no remote chosen`. Add one first with `butler remote add`.

| Argument | What it does |
| --- | --- |
| `[REMOTE]` | The remote to send to. Run `butler remote list` to see the names. |
| `[BRANCH]` | The branch to send. |

```console
butler push backup
```

```text
Pushed main to backup: 17 object(s) sent
```

### pull

Get other people's versions from a remote folder.

**When you need it.** You want the versions that another person or device sent.

**Read the answer.** `already up to date` means that nothing new came. Otherwise Butler says what it fetched.

If Butler refuses a version because of a file path, your working files, branches and tags stay as they were. The data (packs) and names already fetched from the shared folder stay in `.butler`. Do not edit that folder. If Windows cannot use a name such as `a:b`, ask the sender to rename the file and save a new version.

**Undo it.** Switch to an older version, or use `butler revert`, if you do not like what came.

**Common mistakes.** Pulling from a folder you do not trust. See the warning on [Share your work with someone else](how-do-i.md#share-your-work-with-someone-else).

| Argument | What it does |
| --- | --- |
| `[REMOTE]` | The remote to get from. Run `butler remote list` to see the names. |

```console
butler pull backup
```

```text
already up to date
```

### clone

Copy a remote folder into a new repository.

**When you need it.** You want a working copy from a remote folder, on this or another computer.

**Read the answer.** Butler prints the new folder.

**Undo it.** Delete the new folder.

**Common mistakes.** The folder is not a Butler remote. Make one with `butler push` first. A clone makes one local branch, the one that was current in the remote.

| Argument | What it does |
| --- | --- |
| `<FOLDER>` | The remote folder to copy. |
| `<DEST>` | The new folder to make. A short name is made in the folder where your terminal is. Leave your project first, with `cd ..`. |

```console
butler clone D:\backup my-copy
```

```text
Cloned into my-copy
```

### export

Export a repository for papers, archives or Git. Each export is a separate command.

**When you need it.** You want your work in a form that others can read without Butler.

**Read the answer.** See each subcommand below.

**Undo it.** Delete what the export wrote. Your project is not changed.

**Common mistakes.** Writing into a folder that is inside your project. Choose a folder outside it.

#### export git

Make a Git repository with the same commits, branches and tags. Large files become Git LFS pointers, and their bytes are kept in `.git/lfs/objects`.

**When you need it.** You want to move your history into Git, or give it to someone who uses Git.

**Read the answer.** Butler says how many commits, branches and tags it wrote. It also says how many files became Git LFS pointers.

**Undo it.** Delete the new Git folder. Your project is not changed.

**Common mistakes.** Using a folder that is not empty. Make a new folder.

| Argument or option | What it does |
| --- | --- |
| `<DEST>` | The folder for the Git repository. |
| `--lfs-threshold <BYTES>` | Files above this size become LFS pointers. Default 1 MiB. |

```console
butler export git C:\demo\git-out
```

```text
Wrote 3 commit(s), 2 branch(es), 1 tag(s) to C:/demo/git-out; 0 file(s) are Git LFS pointers (their bytes are in .git/lfs/objects).
```

#### export prov

Write W3C PROV-O records of the recorded runs up to a version. See [run](#run).

**When you need it.** A journal or an archive asks for the record of how your results were made.

**Read the answer.** The answer is a long text. It describes each recorded run. `--format ttl` writes Turtle, a shorter text form.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Using it before any run was recorded. Butler says `no run records up to HEAD; make some with butler run -- <command>`.

| Argument or option | What it does |
| --- | --- |
| `[REV]` | The version to export up to. Default `HEAD`. |
| `--format <FORMAT>` | `jsonld` (the default) or `ttl` (Turtle). |

```console
butler export prov HEAD
```

```text
{
  "@context": {
    "butler": "urn:butler:vocab:",
    "prov": "http://www.w3.org/ns/prov#",
    ...
```

Write the output to a file with the normal Windows redirection: `butler export prov HEAD > prov.jsonld`.

#### export rocrate

Write a folder with the files of a version and an `ro-crate-metadata.json` file, the format archives use for research data.

**When you need it.** An archive asks for your data as a Research Object Crate.

**Read the answer.** Butler says how many files it wrote, and the file `ro-crate-metadata.json`.

**Undo it.** Delete the new folder. Your project is not changed.

**Common mistakes.** Forgetting `--to`. It is required.

| Argument or option | What it does |
| --- | --- |
| `[REV]` | The version to export. Default `HEAD`. |
| `--to <FOLDER>` | The folder to write. Required. |

```console
butler export rocrate HEAD --to C:\demo\crate
```

```text
Wrote 3 file(s) and ro-crate-metadata.json to C:/demo/crate
```

### lock

Claim a file so others know you are editing it. Locks are advisory: Butler shows them to the people who share the repository. A lock does not stop another person's computer, or a copy in a cloud folder, from changing the file.

**When you need it.** You will edit a file and want the others to know.

**Read the answer.** Butler prints `Locked` and the path. `butler locks` lists the locks.

**Undo it.** `butler unlock <file>`.

**Common mistakes.** A lock does not stop anyone. It only shows that you are editing. Saving a read-only file in a program. See below.

| Argument or option | What it does |
| --- | --- |
| `<PATH>` | The file to lock. |
| `-n, --note <NOTE>` | A short reason, shown to others. |

```console
butler lock samples.csv -n "adding trial 3"
butler locks
butler unlock samples.csv
```

```text
Locked samples.csv
samples.csv	Demo Author <demo@example.org>	adding trial 3
Unlocked samples.csv
```

**Files that are read-only until you lock them.** Some files have the policy `lock`. These are Word (`.docx`, `.docm`, `.dotx`), Excel (`.xlsx`, `.xlsm`, `.xltx`) and PowerPoint (`.pptx`, `.pptm`, `.potx`) files, IFC files (`.ifc`), and every file that `.butlerattributes` marks with `policy=lock`. After `switch`, `restore`, `clone`, `pull` and `unlock`, Butler makes these files read-only on your computer. Run `butler lock <file>` and the file is writable. If you save such a file without a lock, the program says "read-only" or "permission denied". Close the file, run `butler lock <file>`, open it and save again. The read-only mark is only a reminder on your computer. It does not stop another person.

If you save a version of such a file without a lock, Butler warns: `changed without a lock: report.docx. Run butler lock <path> before editing these files`. The file is read-only until you lock it.

### unlock

Release a lock.

**When you need it.** You have finished editing a locked file.

**Read the answer.** Butler prints `Unlocked` and the path.

**Undo it.** Lock the file again.

**Common mistakes.** Unlocking a file that another person locked needs `--force`. Ask them first. After `unlock`, a Word, Excel or PowerPoint file is read-only again. Lock it before you edit it again.

| Argument or option | What it does |
| --- | --- |
| `<PATH>` | The file to unlock. |
| `--force` | Release a lock that another person holds. Butler records this in the log. |

```console
butler unlock notes.txt
```

```text
Unlocked notes.txt
```

### locks

List the locks in this repository and on its remotes. Takes no options beyond the global ones.

**When you need it.** You want to know who is editing which file.

**Read the answer.** Each line has the path, the person and the note.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Thinking that a lock blocks a file. Locks only show who is editing. A read-only Word or Excel file on your computer is not a lock of another person. See [lock](#lock).

## Checking and reviewing

### whoami

Show the author name, e-mail and device id that Butler records. The device id is a random code for this computer.

**When you need it.** You want to check the name that Butler writes in each version.

**Read the answer.** The first line is the name and the e-mail. The second line is the device id.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** A wrong name in your versions. Set it with `butler config set user.name "..."`.

```console
butler whoami
```

```text
Demo Author <demo@example.org>
device <device-id>
```

### config

Read or change settings. Repository settings apply to one repository; `--global` changes settings for every repository on this computer.

**When you need it.** You want to read or change a setting.

**Read the answer.** See each subcommand below.

**Undo it.** Set the old value again.

**Common mistakes.** Typing a key that does not exist. Butler saves it anyway and warns `unknown config key 'x'; saved anyway`. The exit code is 0. No command removes a key. To remove it, delete its line in the file `.butler/config.toml` of the repository (or in your user config file with `--global`).

#### config get

**When you need it.** You want to know the value of one setting.

**Read the answer.** Butler prints the value.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** An unset key. Butler says `'<key>' is not set`.

| Argument | What it does |
| --- | --- |
| `<KEY>` | The setting to print, such as `user.name`. |

```console
butler config get user.name
```

```text
Demo Author
```

#### config set

**When you need it.** You want to change a setting, for example your name.

**Read the answer.** Butler prints nothing when it works. Check with `butler config get <key>`.

**Undo it.** Set the old value again.

**Common mistakes.** A value that is not allowed. For example `butler config set update.mode banana` gives `'banana' is not allowed for update.mode`.

| Argument or option | What it does |
| --- | --- |
| `<KEY> <VALUE>` | The setting and its new value. |
| `--global` | Save the setting for all your repositories, not only this one. |

```console
butler config set user.name "Demo Author"
butler config set user.email "demo@example.org"
```

These change this repository only. The `--global` form writes to your user configuration.

**The program for PDF text.** You can set the path to `pdftotext` only in your own settings. If the project specifies a path, Butler and Alfred warn you and ignore it. `config get` and `config list` do not show the ignored path as your choice.

To choose a copy of `pdftotext` you trust, use `butler config set --global adapters.pdftotext <path>`. Replace `<path>` with the full path to the program you installed outside the project. Put quotes round the path if it contains spaces. Butler refuses this setting without `--global`.

#### config list

Print every setting. Takes no options beyond the global ones.

**When you need it.** You want to see every setting.

**Read the answer.** Each line is `key = value`.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Looking for a setting that is not there. Settings you never changed use their default.

```console
butler config list
```

```text
core.device_id = <device-id>
user.email = demo@example.org
user.name = Demo Author
```

### keys

Make and show your signing key. A signed version proves who saved it.

**When you need it.** You want your versions to carry your signature.

**Read the answer.** See each subcommand below.

**Undo it.** See each subcommand below.

**Common mistakes.** Losing the private key file. Then you cannot sign again with that key.

#### keys generate

Make a new key. An existing key is never replaced. Keep the private key file safe: if it is lost, you cannot sign again with this key.

**When you need it.** You want to sign your versions and reviews.

**Read the answer.** Butler prints your public key. Share it. Keep the private key file safe.

**Undo it.** You cannot delete a key with Butler. Keep the old key file.

**Common mistakes.** Running it twice. An existing key is never replaced.

```console
butler keys generate
```

```text
Made a signing key. Public key: 0b56f8e2b96bb81a079e20f382be877ac7c6b6f9fbc02d27e4717636122c34dd
Keep the private key file safe: if it is lost, you cannot sign again with this key.
```

#### keys show

Print the public key. Share it so others can check your signatures.

**When you need it.** You want to give your public key to others.

**Read the answer.** Butler prints the public key.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Looking for the private key. Butler never prints it.

```console
butler keys show
```

```text
0b56f8e2b96bb81a079e20f382be877ac7c6b6f9fbc02d27e4717636122c34dd
```

### verify

Check the signature of a version and of its reviews.

**When you need it.** You want to know if a version and its reviews are signed.

**Read the answer.** `signature valid` is good. `unsigned` means the version has no signature.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Worrying about `unsigned`. A version saved before you made a key has no signature.

| Argument | What it does |
| --- | --- |
| `[REV]` | The version to check. Default `HEAD`. |

```console
butler verify draft-1
```

```text
commit eb4065af253f: signature unsigned
review 596e4ccc1725: review requested by Demo Author, signature valid (key 0b56f8e2b96bb81a)
```

"Unsigned" means the version was saved before you made a key, or without one.

### review

Ask for, give and list reviews of a version. A review is recorded with the version. It is always signed. You need a signing key first. Make one with [keys generate](#keys-generate). Without a key, Butler says `no signing key; make one with butler keys generate`.

**When you need it.** You want a colleague to check a version.

**Read the answer.** See each subcommand below.

**Undo it.** See each subcommand below.

**Common mistakes.** Reviewing a version that has no milestone name. Use a name or an id that `butler log` shows.

#### review request

**When you need it.** You want someone to check a version.

**Read the answer.** Butler says that it asked for a review, and prints the id of the review.

**Undo it.** A review stays in the record. Add a comment that says it is no longer needed.

**Common mistakes.** Using a name that does not exist. Butler says `is not a revision`.

| Argument or option | What it does |
| --- | --- |
| `<REV>` | The version to review. |
| `-m, --message <MESSAGE>` | A note for the reviewer. |

```console
butler review request draft-1
```

```text
Asked for a review of draft-1 [596e4ccc1725]
```

#### review approve

**When you need it.** You checked a version and it is good.

**Read the answer.** Butler says `Approved` and prints the id of the review.

**Undo it.** A review stays in the record. Add a comment with `--changes` to say you changed your mind.

**Common mistakes.** Approving the wrong version. Check the name or the id first.

| Argument or option | What it does |
| --- | --- |
| `<REV>` | The version to approve. |
| `-m, --message <MESSAGE>` | A note with the approval. |

```console
butler review approve draft-1 -m "Looks right"
```

```text
Approved draft-1 [b206ae77261a]
```

#### review comment

**When you need it.** You want to say something about a version or about one place in a file.

**Read the answer.** Butler says `Added comment` and prints the id of the comment.

**Undo it.** A comment stays in the record. Add another comment to correct it.

**Common mistakes.** Using `--locator` without `--path`. Name the file first.

| Argument or option | What it does |
| --- | --- |
| `<REV>` | The version to comment on. |
| `-m, --message <MESSAGE>` | The comment. |
| `--changes` | Ask for changes instead of only commenting. |
| `--path <PATH>` | The file the comment is about. |
| `--locator <LOCATOR>` | The place in the file, such as `p=3` for a paragraph or `Sheet1!B4` for a spreadsheet cell. |

```console
butler review comment draft-1 -m "Check the units"
```

```text
Added comment on draft-1 [ac0381960151]
```

#### review list

**When you need it.** You want to read all reviews.

**Read the answer.** Each line has the id, the version, what happened, who did it and the message. `[signature valid]` means the signature is correct.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Expecting reviews of an older name. Give the same name that you used for the review.

| Argument | What it does |
| --- | --- |
| `[REV]` | Only the reviews of this version. Without it, all reviews. |

```console
butler review list
```

```text
596e4ccc1725 draft-1 review requested by Demo Author [signature valid]
ac0381960151 draft-1 comment by Demo Author: Check the units [signature valid]
b206ae77261a draft-1 approved by Demo Author: Looks right [signature valid]
```

### audit

Check the audit log of the clinical profile.

**When you need it.** You use the clinical profile and must prove that nobody changed the log.

**Read the answer.** See `audit verify` below.

**Undo it.** See `audit verify` below.

**Common mistakes.** Running it in the default profile. It then has no log to check.

#### audit verify

Check that no line of the audit log was changed, removed or added. Takes no options beyond the global ones.

**When you need it.** You use the clinical profile and want to check that nobody changed the audit log. Butler 1.3.0 and Alfred 1.4.0 repair gaps in the clinical audit log. The check cannot recover entries that earlier versions never wrote.

**Read the answer.** `Audit log is intact: 5 entries.` is good. If a line was changed, removed or added, Butler says so.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Expecting a count of 0 in a project that worked. Each action adds an entry.

```console
butler audit verify
```

```text
Audit log is intact: 5 entries.
```

### profile

Show the active profile and what it does.

**When you need it.** You want to know which rules Butler uses now.

**Read the answer.** See `profile show` below.

**Undo it.** Change the profile with `butler config set profile.name <name>`.

**Common mistakes.** Thinking that the clinical profile makes you compliant. It helps, but it does not do it alone.

#### profile show

**When you need it.** You want to see the active profile and what it does.

**Read the answer.** The first line is the profile name. The `default` profile has no extra controls. The `clinical` profile lists its controls.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Thinking that the clinical profile reads every file for personal data. It does not. See the limits below.

```console
butler profile show
```

```text
Profile: default
The clinical profile adds audit and de-identification controls: `butler config set profile.name clinical`.
```

After `butler config set profile.name clinical`, the same command lists the controls:

```console
butler profile show
```

```text
Profile: clinical
Active controls: reason for change on every commit (10 characters at least); de-identification check: for DICOM files certain header fields (patient name, ID, birth date, address, telephone numbers, institution and physician names), for CSV files marked `phi` only the column names in the first row, never the values; Word, Excel, PDF and other types are not read at all, and a commit that changes such a file marked `phi` warns; commits signed when a key exists; hash-chained audit log (`butler audit verify`); no forced branch delete, no gc, no autosave.
These controls help with audit-trail rules. They do not make the system compliant on their own.
```

Here is a commit in the clinical profile. The test files are made-up data. The file `report.docx` is marked `phi` in `.butlerattributes`. Butler cannot read a Word file, so it warns and still saves:

```console
butler commit -m "Add files" --reason "Synthetic demo of the warning"
```

```text
warning: 1 file(s) marked `phi` were not checked for personal data, because the check cannot read their type: report.docx. The check reads certain DICOM header fields and, in a CSV file, only the column names in the first row, never the values; Word, Excel and PDF files are not read at all. Look at these files yourself before you share this version.
warning: this commit is not signed; make a key with `butler keys generate`
[1b8bb7e0af0b] 4 files, 4 new objects
```

Without `--reason`, the same commit is refused:

```text
error: refused by policy: the clinical profile needs a reason for change: add --reason "<why, 10 characters at least>"
```

A CSV file with a column called `patient_name` is refused:

```text
error: refused by policy: de-identification check failed: cohort.csv: CSV column 'patient_name' looks like an identifier. Remove the identifiers, or commit with --deid-override "<justification>"
```

In the clinical profile the de-identification check is narrow. For DICOM files it reads certain header fields. These are patient name, ID, birth date, address, telephone numbers, institution and physician names.

For a CSV file marked `phi` it reads only the column names in the first row. It never reads the values. A file called `.csv` that is not text is not counted as read. Word, Excel and PDF files are not read at all.

A commit can change such a file that is marked `phi`. A merge can do the same, compared with its first parent. Butler does not refuse this. It prints one warning that names the files. It names the first 10, then their number. `--json` lists all of them in `unchecked_phi`. The audit log records them as `unchecked_phi`.

Deleted files give no warning. Renamed files with the same content give none. Files not marked `phi` give none, and other profiles give none. Look at the unchecked files yourself before you share the version.

### fsck

Check the repository for damage. `--full` also reads every stored object.

**When you need it.** Something went wrong, such as a power cut or a damaged disk. Or you want to be sure that the record is whole.

**Read the answer.** `OK: 53 objects checked` is good. Butler lists damaged objects if there are any.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Using `--full` on a big project and thinking it is stuck. It reads every object and takes longer.

| Option | What it does |
| --- | --- |
| `--full` | Read and check every object, not only the links between them. Slower. |

```console
butler fsck --full
```

```text
OK: 67 objects checked
```

### recover

Put the folder back after a command was stopped part-way. A power cut or a crash can do this while `switch`, `merge`, `pull`, `pick`, `revert` or `stash` is changing your files.

**When you need it.** A command stopped part-way, and Butler says that you must run `butler recover`.

**Read the answer.** Butler says what it put back and what it removed. `Nothing to recover` means that no change was stopped.

**Undo it.** Not needed. `recover` itself puts the folder back as it was.

**Common mistakes.** Using `butler restore . --force` first. That throws away unsaved changes. Run `butler recover`.

Until you run `recover`, commands that change things refuse and say so. These are `commit`, `switch`, `merge`, `pull`, `revert`, `pick`, `stash`, `lock`, `unlock` and autosave. They also include `restore` of the whole folder. `status`, `log`, `restore` of single files and the other read-only commands still work.

Before Butler changes a file, it writes the file down and keeps the original. It also keeps the branch you were on. It keeps the other branches and versions it may move, an unfinished merge and its file cache. `recover` puts back exactly those. After it, the files, the branch, the versions and the merge state are as before the command. So a stopped `merge` leaves no half merge behind.

Your other unsaved edits are left alone. Files that Butler did not touch are left alone too. If you changed one of the files after the stop, your version is kept next to it as `name (your copy).ext`. A file that you deleted yourself after the stop stays deleted. If the command had in fact finished, only its record was left. Then `recover` says so and only cleans up. It is safe to run it twice.

| Option | What it does |
| --- | --- |
| `--discard` | Do not undo anything. Move the kept originals and the record into a new folder next to the project, and let Butler work again. For a record that is damaged. |
| `--yes` | With `--discard`: do not ask. |

```console
butler recover
```

```text
The switch to 'b' was stopped part-way. Put 1 file(s) back, removed 1 new file(s).
```

```console
butler recover
```

```text
Nothing to recover: no change was stopped part-way.
```

With `--json`, the same as data, for example `{"nothing_to_do":true,"recovered":false,"warnings":[]}` when there is nothing to do. After a stop it lists `put_back`, `removed`, `state_back`, `already_gone`, `your_copies`, `incomplete` and `refused`, and `finished` (true when only the record was left over).

If a kept original is missing, `recover` names the files it left alone and exits with an error. Then `butler restore . --force` brings every file back to the last saved version. It also throws away unsaved changes. Use it only when you have none.

**If the record is damaged: `--discard`.**

When the record of the stopped change is empty, garbled or cut short, `recover` cannot tell what to put back. It says so in plain words. For example:

```text
error: The record of the stopped change is damaged (it was cut short), so Butler cannot put the folder back by itself. Your saved versions are safe and no project file was touched. To go on without undoing it, run `butler recover --discard`: it moves the kept originals and the record into a new folder next to your project (nothing is deleted) and lets Butler work again.
```

If a program (a virus scanner, a backup tool) is holding the record right now, it says to try again in a moment instead.

`butler recover --discard` does not put anything back. It changes no file of your project. It moves the kept originals and the record into a new folder next to the project. The folder is named `<project> - kept originals <date>`. If Butler cannot write there, it uses `.butler`. Then it removes the record, so Butler works again. Nothing is deleted. It asks first. `--yes` skips the question.

```console
butler recover --discard --yes
```

```text
The record of the stopped change and 1 folder(s) of kept originals are now in C:\Work\thesis - kept originals 2026-12-23 09-11-58. Nothing was deleted and no project file was changed. Butler works again; look at the folder with `butler status`.
```

With `--json` it gives `{"discarded":true,"kept_folders":1,"moved_to":"..."}`.

### gc

Pack stored data and remove data that no version can reach. Unreachable data younger than 14 days is kept. First it removes the autosaves older than `retention.autosave_days` (30 days by default) that no tag, milestone, review, signature or remote copy keeps; `--dry-run` lists them.

**When you need it.** The record has grown and you want to tidy it. Or you want to remove autosaves that are old.

**Read the answer.** Butler says how many objects it packed, how many it removed and how many it kept. It also says how old the autosaves are that it removed.

**Undo it.** Removed data is gone. Use `--dry-run` first to see what would happen.

**Common mistakes.** Running it in the clinical profile. It is refused there.

| Option | What it does |
| --- | --- |
| `--dry-run` | Show what would happen without changing anything. |

```console
butler gc --dry-run
```

```text
Dry run: 0 object(s) packed, 17 loose duplicate(s) removed, 0 unreachable removed, 1 unreachable kept (younger than 14 days)
```

### adapters

Butler reads each file type with an adapter. Adapters decide how a file is compared.

**When you need it.** You want to know how Butler reads a file type.

**Read the answer.** See each subcommand below.

**Undo it.** See each subcommand below.

**Common mistakes.** Thinking that an adapter is a program that you install. Most adapters are built in.

#### adapters list

**When you need it.** You want to know which file types Butler reads in a special way.

**Read the answer.** Each line has the adapter, its version, its policy and the file extensions.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Expecting your own types. Types with no adapter use `binary` or `text`.

```console
butler adapters list
```

```text
pdf      v1 policy=store  ["pdf"]
image    v1 policy=store  ["png","jpg","jpeg","tif","tiff","bmp","gif","webp"]
docx     v1 policy=lock   ["docx","docm","dotx"]
csv      v1 policy=merge  ["csv","tsv"]
text     v1 policy=merge  ["txt","md","py", ...]
binary   v1 policy=store  []
```

The policy tells how Butler handles two people who edit one file.

- `merge`: Butler combines the edits part by part.
- `lock`: Butler expects one person at a time.
- `store`: Butler saves the file whole. It does not compare its parts.

#### adapters test

Run the detection and extraction on one file, to see what Butler reads from it.

**When you need it.** A file looks wrong in `butler diff` and you want to see what Butler reads from it.

**Read the answer.** `selected` is the adapter that Butler chose. `metadata` is what it found in the file.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Giving a folder. Give one file.

| Argument | What it does |
| --- | --- |
| `<FILE>` | The file to test. |

```console
butler adapters test samples.csv
```

```text
selected: csv
metadata: {"columns":2,"rows":2}
```

#### adapters trust

Give Butler permission to run a project's own comparison program (an adapter). Check the program and its files before you run this command. Only approve an adapter you trust.

**When you need it.** You want to use a project adapter for the first time. If you approved it before Butler 1.2.1, you need to approve it again.

**Read the answer.** Butler shows the command it will run and the number of files. It then says that it trusts the adapter. If it cannot find the adapter, it says so.

**Undo it.** Delete the adapter in `.butler\adapters`.

**Common mistakes.** Checking only the description. Your approval covers every file in the adapter's folder. If anyone adds, changes, removes or renames a file, Butler stops using the adapter. Check the files again before you give fresh approval. Butler refuses an adapter if its folder contains a symbolic link or a Windows folder link (junction).

| Argument | What it does |
| --- | --- |
| `<ID>` | The adapter's name. |

```console
butler adapters trust text
```

```text
error: no repository adapter 'text' in C:\demo\my-project\.butler\adapters
```

The error means no adapter of that name is installed in this repository.

## Updates

### install

Add Alfred, Butler's desktop app, to your account on Windows or Linux.

#### install alfred

```console
butler install alfred
```

Butler shows the version, download size and installation folder, then asks once. It checks the signature of the download before installing Alfred. Open Alfred from the Start menu on Windows or the applications menu on Linux.

If you already have Alfred, Butler shows its version and offers an update only when a newer version is available.

**Installed with winget, Scoop, a `.deb` or an `.rpm`?** Butler shows how to update that copy and leaves it alone. Use `--force` only if you want a separate copy for your account. Butler reports which copy comes first on PATH. On Linux, the separate menu entry is **Alfred (user copy)** (`alfred-butler-user.desktop`). If both installations would use the same files or Windows registration, Butler stops.

| Option | What it does |
| --- | --- |
| `--yes` | Skip the question: `butler install alfred --yes`. Required without a terminal. Butler still checks the signature. |
| `--force` | Allow a second copy beside a package installation. This does not skip confirmation or replace the package. |

On Linux, `install.sh --uninstall` leaves Alfred installed by `--alfred`. To remove that copy, delete `~/.local/bin/alfred.AppImage`, `~/.local/bin/.alfred-version`, `~/.local/share/applications/alfred-butler.desktop` and `~/.local/share/icons/hicolor/128x128/apps/alfred-butler.png`.

### update

Check for a newer Butler and install it. Butler asks before it changes anything, and it installs only a file signed by the Butler release key.

**When you need it.** You want to know if a newer Butler exists, and install it.

**Read the answer.** `is up to date` means that you have the newest. Otherwise Butler names the new version and asks.

**Undo it.** Keep the old file: Butler saves a copy beside it during the update, and deletes it when the update succeeded.

**Common mistakes.** Using it for a copy installed by Scoop or winget. Use those programs instead, or add `--force`.

| Option | What it does |
| --- | --- |
| `--check` | Only report whether a newer version exists. Nothing is downloaded or changed. |
| `--yes` | Install without asking. For scripts; the signature and checksum are still checked. |
| `--force` | Replace the file even when Scoop or winget installed it (see below). |

```console
butler update --check
butler update
```

```text
Butler 1.2.1 is available (you have 1.2.0). Run `butler update` to install it.
```

```text
Install Butler 1.2.1? [y/N] y
Updated Butler 1.2.0 to 1.2.1. Run `butler --version` to check.
```

Butler downloads the new `butler.exe`, checks its SHA-256 and its signature, and only then replaces the running program. If either check fails, the update is refused and the installed version stays as it is. Run `butler --version` afterwards to confirm the new version.

**Installed with Scoop or winget.** Butler knows those folders by their path. It then stops. It tells you to run `scoop update butler` or `winget upgrade MK.Butler`. Then the package manager keeps track of the version. `butler update --force` replaces the file anyway. `--check` always works.

**Installed in Program Files.** Butler may be in a folder that you cannot write to. Then `butler update` asks, or `--yes` answers for you. After that, Butler starts itself again through Windows with administrator rights.

You see the Windows question. It says **Unknown publisher**, because Butler is not code-signed yet. The second process downloads the manifest and the file again. It checks the SHA-256 and the signature itself. From the first process it takes only the wish to update. If you answer **No**, nothing is changed.

Butler does this only for the copy in `C:\Program Files\Butler`, and only when administrators alone can change its folder and `butler.exe`. For a copy in any other folder, it tells you to open a terminal as administrator and run `butler update`. After an update, **Installed apps** shows the new version.

**One update at a time.** While an update runs, a lock file `.butler-update.lock` sits beside `butler.exe`. A second `butler update` stops at once and says so; nothing is changed. A lock left behind by a crash is recognised and replaced by itself. Leftover staging and backup files are removed only when they are older than 10 minutes.

**If `butler.exe` is missing after a power cut or a crash.** Before it replaces the file, Butler saves a verified copy beside it as `.butler-backup-<number>.exe` and deletes the copy when the update has succeeded. If the update was cut off, the copy is still there. In the folder of `butler.exe`, list it, then copy it back:

```console
dir /a .butler-backup-*
copy /Y .butler-backup-<number>.exe butler.exe
```

On macOS and Linux use `ls -a .butler-backup-*` and `cp .butler-backup-<number>.exe butler`.

**Start-up check.** Each time you run a command, Butler checks for a newer version in the background. If there is one, it prints one line when the command ends: ``Butler 1.2.1 is available. Run `butler update`.`` The check waits at most 3 seconds. It never delays or fails the command.

It prints nothing in these cases: you use `--json`, the `CI` environment variable is set, or you run `butler update` itself.

**Update choices.** `butler config set --global update.mode <choice>` sets what Butler does about a new version; Alfred has the same list under **Settings**, Updates.

| Choice | What Butler does |
| --- | --- |
| `off` | Never checks. `butler update` still works. |
| `notify` | The check above, and one line. This is the usual choice and the default. |
| `download` | A separate background process downloads the new `butler.exe`, checks it, and keeps it. One line after a later command says that it is ready; you run `butler update`, which uses the kept file. |
| `install` | The same, and the background process also replaces `butler.exe`. One line after a later command says that Butler was updated. |

No command waits for the background process. It starts at most once every 6 hours. The kept file lies in a folder beside your user config (`updates\butler`). Only you can write there.

Butler checks the file after the download and again just before the installation. It checks the signature, the SHA-256 and the version. As far as Windows allows, the file is closed to changes between the check and the start of the installation. A kept file of an older version is removed. Butler never installs an older version.

For a copy in Program Files, `install` only downloads. It tells you to run `butler update`, and Windows then asks for administrator rights. For a copy placed by winget or Scoop, Butler only gives notice. It names `winget upgrade MK.Butler` or `scoop update butler`.

Nothing is checked or downloaded when the `CI` environment variable is set. Butler reads the choice from your user config only. So a shared folder cannot switch it on.

Butler and Alfred ignore `update.auto_check` in a project's settings. In your own settings, the old choice `update.auto_check false` still means `off` if you have not set `update.mode`. To turn off automatic checks for your account, run `butler config set --global update.mode off`.

**Privacy.** A check sends only an HTTPS request for the update manifest, a small file on the project's website. It sends no identifiers, no version history and no telemetry. A file is downloaded only when you agree to install it.

## Running commands and autosave

### run

Run a command and save what it made, with a record of how it was made. Everything after `--` is the command.

**When you need it.** You make a result with a program and want to record how you made it.

**Read the answer.** Butler prints the id of the new version, the exit code of your command and how many output files it saved.

**Undo it.** Run `butler revert <id>`.

**Common mistakes.** Putting options after the command. Put `--` before your command, and all of it comes after `--`.

| Argument or option | What it does |
| --- | --- |
| `<COMMAND>...` | The command to run, after `--`. |
| `--input <PATH>` | A file or folder the command reads. Repeat for more. |
| `--output <PATH>` | An output to record even when it did not change. Changed files are found on their own. |
| `-m, --message <MESSAGE>` | The message for the saved version. |
| `--shell` | Run the command through the system shell, so you can use redirection such as `>`. |

```console
butler run --shell --input samples.csv -m "make result" -- "echo done > result.txt"
```

```text
[0f7301cdbe60] exit 0, 1 output file(s)
```

### rerun

Run a recorded command again and compare its outputs with the ones saved.

**When you need it.** You want to check that a result can be made again.

**Read the answer.** `All outputs are byte-identical.` is good. Otherwise Butler lists the files that differ.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Using it on a version that has no recorded run. Butler says so.

| Argument | What it does |
| --- | --- |
| `[REV]` | The version whose command is run again. Default `HEAD`. |

```console
butler rerun HEAD
```

```text
All outputs are byte-identical.
```

### watch

Save your work by itself while you edit. Saves go on a hidden branch that is never pushed, cloned or exported. Stop with `Ctrl+C`. Only one program can do this for a project at a time: if Alfred is already saving it, `butler watch` says so and stops.

**When you need it.** You want Butler to save your work while you edit.

**Read the answer.** Butler prints `autosaved` and an id each time it saves.

**Undo it.** Stop it with `Ctrl+C`. The autosaves stay. Delete them with `butler autosaves drop`.

**Common mistakes.** Running it twice for one project, or while Alfred saves it. Butler says so and stops.

Autosaves stay when you save a normal version. They are removed after the retention period (30 days by default; see `gc` and `retention.autosave_days`). They never show in `log`, the graph, `search` or `blame`.

| Option | What it does |
| --- | --- |
| `--interval <SECONDS>` | Save after this many seconds without edits. Default 60. |

```console
butler watch --interval 2
```

```text
Watching C:\demo\my-project; saving after 2 s without edits. Stop with Ctrl-C.
autosaved [5ef37aac81a5]
```

### autosaves

List, look at, restore or delete the autosaves.

**When you need it.** You want to get back work that you did not save as a version.

**Read the answer.** Each line has the id, the time, the branch and what changed. See each subcommand below.

**Undo it.** Autosaves stay until they are old. `butler autosaves drop <id>` removes one.

**Common mistakes.** Looking for autosaves in `butler log`. They are not there.

In the clinical profile autosave is off. Making, showing and restoring autosaves are refused there. `autosaves` (list) and `autosaves drop` still work, so you can remove older autosaves. A drop is written to the audit log first.

The dropped data stays on disk, because `gc` is refused in that profile. It goes with a `gc` run after the repository has left the profile. Saving a version never moves or deletes autosaves there. `config set profile.name clinical` and `profile show` tell you how many are left.

Running `butler autosaves` alone is the same as `butler autosaves list`. It takes the same options.

| Option | What it does |
| --- | --- |
| `--branch` | List the autosaves of another branch than the current one. |
| `--all` | List the autosaves of every branch. |
| `--limit` | Show this many, newest first. The default is 50. |
| `--skip` | Skip this many first. This gives the next page. |
| `--no-limit` | Show every autosave, not one page. |

#### autosaves list

List autosaves, newest first, 50 at a time. Each line gives the time and the branch. It also says how many files differ from the version it was based on: `+` added, `~` changed, `-` deleted. Add `--json` for scripts.

**When you need it.** You want to see your autosaves.

**Read the answer.** `+1 ~2 -0` means 1 file added, 2 changed, 0 deleted since the version the autosave is based on.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Seeing nothing. Butler says `No autosaves`. Run `butler watch` to make them.

| Option | What it does |
| --- | --- |
| `--branch` | List the autosaves of another branch than the current one. |
| `--all` | List the autosaves of every branch. |
| `--limit` | Show this many, newest first. The default is 50. |
| `--skip` | Skip this many first. This gives the next page. |
| `--no-limit` | Show every autosave, not one page. |

```console
butler autosaves
```

```text
6be82c7a5a9d 2026-12-24 07:36 +0530 (just now) main +0 ~1 -0  autosave
9d6e65490edb 2026-12-24 07:36 +0530 (just now) main +0 ~1 -0  autosave
```

```console
butler autosaves
```

```text
No autosaves. `butler watch` makes them while you work.
```

#### autosaves show

Show what an autosave changed since the version it was based on.

**When you need it.** You want to know what an autosave holds before you restore it.

**Read the answer.** The first lines give the time and the version it is based on. Then you see the changes.

**Undo it.** Nothing changes, so there is nothing to undo.

**Common mistakes.** Using an id that is too short. Use 4 or more characters from `butler autosaves`.

| Option | What it does |
| --- | --- |
| `<ID>` | The id from `butler autosaves`. The first characters are enough. |
| `-- <PATHS>` | Only these files or folders. |

```console
butler autosaves show 9d6e
```

```text
Autosave 9d6e65490edb on main, 2026-12-24 07:36 +0530 (just now)
Based on a46162908058: 0 added, 1 changed, 0 deleted
  modified notes.txt

modified notes.txt (text)
  ~ line=1 [lines]
      - Combined wording.
      + Autosave one.
```

#### autosaves restore

Put the project folder back to that autosave, including files it did not have. Your present work is first kept as a new autosave, so nothing is lost.

**When you need it.** You lost work, or a program spoiled a file.

**Read the answer.** Butler says how many files it put back and how many it removed. A second sentence names the autosave that now holds your earlier work, and the command that brings it back.

**Undo it.** Restore the other autosave. Butler saved your present work as an autosave first.

**Common mistakes.** Restoring into the project when you want to look first. Use `--copy` to write into a new folder.

| Option | What it does |
| --- | --- |
| `<ID>` | The id from `butler autosaves`. |
| `-- <PATHS>` | Only these files or folders. |
| `--copy` | Write the files into this new, empty folder instead of the project. The project is not touched. |
| `--yes` | For an autosave of a renamed branch: restore it here without asking. |

```console
butler autosaves restore f5245d
```

```text
Restored 1 file(s), removed 0. Your earlier work is kept as autosave a5f3076ffd71; bring it back with `butler autosaves restore a5f3076ffd71`.
```

To look first, write the files into a new folder. Your project is not touched:

```console
butler autosaves restore 6be82c7a5a9d --copy ..\old
```

```text
Wrote 3 file(s) into C:\demo\old.
```

An id is the first characters shown by `autosaves`. Use 4 or more, and make them unique.

Before it writes, restore does several checks. It checks file locks the way `revert` does. It refuses while a merge is in progress. It never touches files that the ignore rules skip. It finds files that another program has open, and files that clash with a folder. It keeps the read-only attribute. If it fails half way, it puts back the files it changed.

`--copy` needs a folder outside the project. An autosave of another branch can only be copied. This is also true when its branch no longer exists.

#### autosaves drop

Delete one autosave, after asking. Refused when a tag, milestone, review, signature or remote copy depends on it.

**When you need it.** You no longer need an autosave.

**Read the answer.** Butler asks first. After `y` it says that it deleted the autosave.

**Undo it.** You cannot. A dropped autosave does not come back.

**Common mistakes.** Using it without `--yes` in a script. Butler then refuses and deletes nothing.

| Option | What it does |
| --- | --- |
| `<ID>` | The id from `butler autosaves`. |
| `--yes` | Do not ask. |

```console
butler autosaves drop 6be82c7a5a9d
```

```text
Delete autosave 6be82c7a5a9d? [y/N] error: nothing deleted; run again with --yes to delete without asking
```

The question needs a typed `y`. In a script, add `--yes`.

### squash-autosave

Turn the autosaves into one normal version, and optionally name it.

**When you need it.** You want to keep the work of an autosave session as one normal version.

**Read the answer.** Butler prints the id of the new version.

**Undo it.** Run `butler revert <id>`.

**Common mistakes.** Using it when there are no autosaves. Butler says `there are no autosaves on this branch`.

| Option | What it does |
| --- | --- |
| `-m, --message <MESSAGE>` | The message for the new version. |
| `--to <NAME>` | Also make a milestone with this name on the new version. |

```console
butler squash-autosave --to draft-3 -m "Autosaved drafting"
```

```text
[85afd2858daf] autosaves squashed
```

## Quick reference

| Command | What it does |
| --- | --- |
| `init` | Make a repository in a folder |
| `commit` | Save changes as one version |
| `status` | Show changed files |
| `diff` | Show what changed |
| `log` | Show history |
| `show` | Show one version |
| `restore` | Get files back from a version |
| `branch` | Make, list, rename or delete branches |
| `switch` | Change branch |
| `merge` | Bring another branch in |
| `resolve` | Mark a merge conflict as fixed |
| `milestone` | Name a version |
| `tag` | Give a version a plain name |
| `remote` | Add, list or remove remote folders |
| `push` / `pull` / `clone` | Send, get or copy versions |
| `lock` / `unlock` / `locks` | Claim and release files |
| `whoami` | Show your name and device |
| `config` | Read or change settings |
| `update` | Check for a newer Butler and install it |
| `keys` | Make and show your signing key |
| `verify` | Check signatures |
| `review` | Ask for, give and list reviews |
| `audit` | Check the clinical audit log |
| `profile` | Show the active profile |
| `run` / `rerun` | Run a command and record it, or run it again |
| `export` | Export as Git, PROV-O or RO-Crate |
| `watch` / `squash-autosave` | Autosave, and turn autosaves into a version |
| `autosaves` | List, show, restore or delete autosaves |
| `adapters` | List file formats, test one, trust one |
| `gc` / `fsck` | Tidy and check the repository |
| `recover` | Put the folder back after a change was stopped part-way (`--discard` for a damaged record) |
| `revert` / `pick` | Undo a version, or copy one version onto this branch |
| `search` / `blame` | Find text in the history, or see who changed a line |
| `stash` | Put changes aside and bring them back |
| `graph` | Draw the branches as a PNG picture |
| `shell` | Add or remove the File Explorer right-click menu |
