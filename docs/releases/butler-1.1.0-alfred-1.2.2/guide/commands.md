# Every command

Every command below was run against a real repository. The outputs are copied from the terminal, and where a path or a device id would show your computer's details, it is shortened. Your ids, dates and paths will differ.

Most commands accept these options, so they are not repeated in each table:

| Option | What it does |
| --- | --- |
| `--repo <folder>` | Work on the repository in this folder. Without it, Butler looks for `.butler` in the current folder, then in each folder above it. |
| `--json` | Print one JSON document instead of text. Useful in scripts. |
| `-h`, `--help` | Show the help for the command. Add a command name, for example `butler commit --help`. |
| `-V`, `--version` | Show the version of Butler. |

**Revisions.** Many commands take a *revision*, which names a version. You can use an id (`eb4065af253f`), a branch name (`main`), a milestone or tag name (`draft-1`), or a position relative to `HEAD`: `HEAD` is the current version, `HEAD~1` the one before it, `HEAD~2` two before.

## Saving and reading history

### init

Make a repository in a folder. Butler creates a hidden `.butler` folder and leaves your files alone.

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

| Option | What it does |
| --- | --- |
| `-m, --message <MESSAGE>` | Required. What the version is about. |
| `[PATHS]...` | Save only these files or folders. Other changes stay. |
| `--all` | Save every change. This is the default when no paths are given. |
| `--allow-empty` | Save a version even when nothing changed. |
| `--reason <REASON>` | Why the change was made, at least 10 characters. Needed in the clinical profile. |
| `--deid-override <DEID_OVERRIDE>` | Save even though the de-identification check fired. The check reads DICOM files, and CSV files that you mark as `phi` in a `.butlerattributes` file; Word, Excel and PDF files are not checked. To mark a CSV file, add a line with its path and the word `phi`, such as `participants.csv phi`; for CSV files the check looks at the column names in the first row. The justification goes in the audit log. Clinical profile only. |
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

### diff

Show what changed, in a way that fits the file type. With no revision, it compares the last version with your current files. With one revision, it compares that version with your files. With two, it compares the two versions.

| Option | What it does |
| --- | --- |
| `[REVS]...` | Up to two revisions. |
| `[PATHS]...` | Only these paths. Put `--` before them. |
| `--format <FORMAT>` | `text` (the default), `json` (one object per file) or `html` (a web page you can open in a browser, for example `butler diff --format html > diff.html`). |
| `--stat` | Only count the changes per file. |
| `--max-changes <N>` | Stop after this many changes. Default 2000. |
| `--show-recalc` | Show spreadsheet values that Excel only recalculated, not typed. |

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

| Option | What it does |
| --- | --- |
| `-n, --limit <N>` | Show only the newest N versions. |
| `--path <PATH>` | Show only versions that changed this file. |
| `--graph` | Draw branches and merges. |
| `--all` | With `--graph`, show every branch, not only the current one. |

```console
butler log -n 2
```

```text
64360dfca14e (HEAD -> main) 2026-12-21 21:17 +0530 Demo Author Revise storage conditions
eb4065af253f (milestone: draft-1) 2026-12-21 21:17 +0530 Demo Author First draft of methods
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

| Argument | What it does |
| --- | --- |
| `[REV]` | The version to show. Default `HEAD`. |

```console
butler show HEAD
```

```text
commit 64360dfca14e6fa183db44dba099ba897f44f204976f1c8bac70eb0cabd79631
Author: Demo Author
Date:   2026-12-21 21:17 +0530

    Revise storage conditions

modified  notes.txt  15 -> 24 bytes, 0% of chunks reused
modified  samples.csv  16 -> 22 bytes, 0% of chunks reused
```

### restore

Get files back from a version. Without `--to`, the file in your folder is replaced. With `--to`, Butler writes a copy somewhere else and leaves your folder alone.

| Option | What it does |
| --- | --- |
| `[PATHS]...` | The files to restore. |
| `--rev <REV>` | The version to take the files from. Default `HEAD`. |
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

## Branches and merging

### branch

Make, list, rename or delete branches. Without a subcommand, it lists them.

#### branch list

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

### resolve

After a conflicting merge, mark one file as fixed. Open the file first, remove the `<<<<<<<`, `=======` and `>>>>>>>` markers, and keep the text you want.

| Argument | What it does |
| --- | --- |
| `<PATH>` | The file whose conflict is fixed. |

```console
butler resolve notes.txt
```

```text
All conflicts resolved. Run `butler commit -m "..."` to finish the merge.
```

Then save the merge: `butler commit -m "Combine wording"`.

## Names for versions

### milestone

Name a version so you can find it later. Milestones are good for versions other people will read.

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

#### remote add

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

| Argument | What it does |
| --- | --- |
| `<FOLDER>` | The remote folder to copy. |
| `<DEST>` | The new folder to make. |

```console
butler clone D:\backup my-copy
```

```text
Cloned into my-copy
```

### export

Export a repository for papers, archives or Git. Each export is a separate command.

#### export git

Make a Git repository with the same commits, branches and tags. Large files become Git LFS pointers, and their bytes are kept in `.git/lfs/objects`.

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

Claim a file so others know you are editing it. Locks are advisory: Butler shows them, but they do not stop a copy in a cloud folder from changing.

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

### unlock

Release a lock.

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

## Checking and reviewing

### whoami

Show the author name, e-mail and device id that Butler records. The device id is a random code for this computer.

```console
butler whoami
```

```text
Demo Author <demo@example.org>
device <device-id>
```

### config

Read or change settings. Repository settings apply to one repository; `--global` changes settings for every repository on this computer.

#### config get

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

| Argument or option | What it does |
| --- | --- |
| `<KEY> <VALUE>` | The setting and its new value. |
| `--global` | Save the setting for all your repositories, not only this one. |

```console
butler config set user.name "Demo Author"
butler config set user.email "demo@example.org"
```

These change this repository only. The `--global` form writes to your user configuration.

#### config list

Print every setting. Takes no options beyond the global ones.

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

#### keys generate

Make a new key. An existing key is never replaced. Keep the private key file safe: if it is lost, you cannot sign again with this key.

```console
butler keys generate
```

```text
Made a signing key. Public key: 0b56f8e2b96bb81a079e20f382be877ac7c6b6f9fbc02d27e4717636122c34dd
Keep the private key file safe: if it is lost, you cannot sign again with this key.
```

#### keys show

Print the public key. Share it so others can check your signatures.

```console
butler keys show
```

```text
0b56f8e2b96bb81a079e20f382be877ac7c6b6f9fbc02d27e4717636122c34dd
```

### verify

Check the signature of a version and of its reviews.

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

Ask for, give and list reviews of a version. A review is recorded with the version and is signed when you have a key.

#### review request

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

#### audit verify

Check that no line of the audit log was changed, removed or added. Takes no options beyond the global ones.

```console
butler audit verify
```

```text
Audit log is intact: 0 entries.
```

### profile

Show the active profile and what it does.

#### profile show

```console
butler profile show
```

```text
Profile: default
The clinical profile adds audit and de-identification controls: `butler config set profile.name clinical`.
```

### fsck

Check the repository for damage. `--full` also reads every stored object.

| Option | What it does |
| --- | --- |
| `--full` | Read and check every object, not only the links between them. Slower. |

```console
butler fsck --full
```

```text
OK: 67 objects checked
```

### gc

Pack stored data and remove data that no version can reach. Unreachable data younger than 14 days is kept.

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

#### adapters list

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

The policy is how Butler handles two people editing one file: `merge` combines the edits part by part, `lock` expects one person at a time, and `store` saves the file whole and does not compare its parts.

#### adapters test

Run the detection and extraction on one file, to see what Butler reads from it.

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

Approve an adapter that is stored in the repository, so Butler may run it. Adapters come from code, so trust only the ones you know.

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

### update

Check for a newer Butler and install it. Butler asks before it changes anything, and it installs only a file signed by the Butler release key.

| Option | What it does |
| --- | --- |
| `--check` | Only report whether a newer version exists. Nothing is downloaded or changed. |
| `--yes` | Install without asking. For scripts; the signature and checksum are still checked. |

```console
butler update --check
butler update
```

```text
Butler 1.1.0 is available (you have 1.0.0). Run `butler update` to install it.
```

```text
Install Butler 1.1.0? [y/N] y
Updated Butler 1.0.0 to 1.1.0. Run `butler --version` to check.
```

Butler downloads the new `butler.exe`, checks its SHA-256 and its signature, and only then replaces the running program. If either check fails, the update is refused and the installed version stays as it is. Run `butler --version` afterwards to confirm the new version.

**If an update fails.** If `butler update` stops with an error and `butler.exe` is no longer in its folder, download it again: take `butler-<version>-windows-x64.exe` from the [release page](https://github.com/M-Kalanithi-14/butler/releases), rename it to `butler.exe` and put it back in the same folder. Then run `butler --version`.

**Start-up check.** Each time you run a command, Butler checks for a newer version in the background. If one exists, it prints one line when the command ends: ``Butler 1.1.0 is available. Run `butler update`.`` The check waits at most 3 seconds, never delays or fails the command, and prints nothing with `--json`, when the `CI` environment variable is set, or when you run `butler update` itself.

**Turn it off** with `butler config set --global update.auto_check false`. Turn it back on with `true`. It is on by default. Alfred has the same switch under **Settings**, Updates.

**Privacy.** A check sends only an HTTPS request for the update manifest, a small file on the project's website. It sends no identifiers, no version history and no telemetry. A file is downloaded only when you agree to install it.

## Running commands and autosave

### run

Run a command and save what it made, with a record of how it was made. Everything after `--` is the command.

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

Save your work by itself while you edit. Saves go on a hidden branch. Stop with `Ctrl+C`.

**Warning.** `butler watch` is the only way to make autosaves. Alfred does not make or show them. A normal save (`butler commit`, or **Save a version** in Alfred) removes the autosaves of that branch, so run `butler squash-autosave` first if you want to keep them. The clinical profile refuses `watch`, autosave and `squash-autosave`.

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

### squash-autosave

Turn the autosaves into one normal version, and optionally name it.

Run this before your next normal save, because a normal save removes the autosaves of the branch. Alfred cannot do this step. It stops with an error when there are no autosaves, or when they are older than the branch (then save normally instead). The clinical profile refuses `squash-autosave`, `watch` and autosave.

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
| `adapters` | List file formats, test one, trust one |
| `gc` / `fsck` | Tidy and check the repository |
