# How do I...?

Each answer has two ways: the Alfred way and the Butler way. Choose the tab of your program. The choice is remembered. Without JavaScript, both ways are shown.

Every Butler answer was run on a real repository. Ids and dates will differ on your computer.

## Save a version

<!-- tabs -->

<!-- tab: Alfred -->

1. Open **Changes**.
2. Press **Save a version**.
3. Type a message in **What changed? (message)**.
4. Press **Save**.

<!-- tab: Butler -->

```console
butler commit -m "First version"
```

```text
[1d72b5ca4031] 2 files, 6 new objects
```

To save only some files, name them: `butler commit notes.md -m "Fix the title only"`. The other changes stay.

<!-- /tabs -->

## See what changed

<!-- tabs -->

<!-- tab: Alfred -->

Open **Changes**. Click a file. The part **What changed** shows the difference.

<!-- tab: Butler -->

```console
butler status
butler diff
```

```text
M  notes.md
modified notes.md (text)
  ~ line=2-3 [lines]
      - First draft.
      + Second draft.
      + A new line.
```

<!-- /tabs -->

## Get an old file back

<!-- tabs -->

<!-- tab: Alfred -->

1. Open **Versions**. Select the old version.
2. Click the file in the list of files.
3. Press **Save a copy of this version**. This is the safe choice. The file goes in a new folder next to your project.
4. Or press **Go back to this version (replace)**. Alfred asks first. Your current changes to that file are lost.

<!-- tab: Butler -->

```console
butler restore notes.md --rev HEAD~2
```

```text
Restored 1 file(s)
```

`HEAD~2` means two versions before the current one. You can use a milestone name or an id instead. To get the whole folder as it was, use a dot: `butler restore . --rev HEAD~1`. Files that did not exist in that version are not removed. They stay in your folder.

If you changed the file and did not save, Butler refuses. It says `file has changes that are not committed; commit them, or use --force to overwrite`. Save a version first, or add `--force` if you want to lose the changes.

This also happens when you restore the same file twice from two different versions. The first restore changes the file, so the second sees an unsaved change. Save a version between them. Or add `--force` to the second command. Then the first restored text is lost.

<!-- /tabs -->

## Undo a whole version

Undoing makes a new version. Nothing is deleted.

<!-- tabs -->

<!-- tab: Alfred -->

In **Versions**, select the version. Press **Revert this version**. Alfred asks: *Make a new version that undoes this one?* Press OK.

<!-- tab: Butler -->

```console
butler revert HEAD -m "Undo the last version"
```

```text
Revert: [99108178be50]
```

<!-- /tabs -->

## Name an important version

<!-- tabs -->

<!-- tab: Alfred -->

Alfred shows milestones and tags in the list of versions. To make one, use Butler.

<!-- tab: Butler -->

```console
butler milestone draft-1 -m "Ready to share"
```

```text
Milestone draft-1 at 187ccc20abaa
```

You can now write `draft-1` wherever an id is wanted.

<!-- /tabs -->

## Try an idea on a branch, and join it later

<!-- tabs -->

<!-- tab: Alfred -->

1. Open **Branches**. Type a name in **New branch name**. Press **Create from current version**.
2. Press **Switch** beside the new branch.
3. Work, and save versions as usual.
4. To go back, press **Switch** beside `main`.
5. To join the idea in, be on `main`. Press **Merge into current** beside the other branch. Then press **Start merge**.

<!-- tab: Butler -->

```console
butler branch create experiment
butler switch experiment
```

```text
Made branch experiment at 187ccc20abaa
Switched to experiment
```

Work and save versions. Then go back and join:

```console
butler switch main
butler merge experiment
```

```text
Switched to main
Fast-forwarded to 2fdf008bc7dd
```

If you do not want the idea, do not merge. To drop the branch, use `butler branch delete experiment`. See [branch delete](commands.md#branch-delete).

<!-- /tabs -->

## Put changes aside for a while

<!-- tabs -->

<!-- tab: Alfred -->

In **Changes**, under **Stashed changes**, type a note and press **Stash changes**. Later press **Restore stashed changes** beside it.

<!-- tab: Butler -->

```console
butler stash push -m "half a table"
butler stash pop
```

```text
Stashed the changes [f14f154f4a6f]. The folder is back at the last version.
Stash pop: changes are in the folder. Save them with `butler commit -m "..."`.
```

<!-- /tabs -->

## Find a word in the old versions

<!-- tabs -->

<!-- tab: Alfred -->

In **Versions**, type the word in **Text to find**. Press **Search**. Use **More options** to look only at some files.

<!-- tab: Butler -->

```console
butler search "idea"
```

```text
2fdf008bc7dd 2026-12-24 07:18 +0530 (2 minutes ago) Demo Author  notes.md line=4 added  An idea to try.
```

<!-- /tabs -->

## See who changed a line

<!-- tabs -->

<!-- tab: Alfred -->

In **Versions**, select a version and a file. Press **Who changed this?**.

<!-- tab: Butler -->

```console
butler blame notes.md
```

```text
1d72b5ca4031 2026-12-24 07:18 +0530 (2 minutes ago) Demo Author  line=1  # Demo
187ccc20abaa 2026-12-24 07:18 +0530 (2 minutes ago) Demo Author  line=2  Second draft.
```

<!-- /tabs -->

## Make a copy on a second drive

A copy on another drive protects you if your disk breaks. In Butler, such a place is called a [remote](words.md#remote). It is a plain folder. You send your versions to it with `push`.

<!-- tabs -->

<!-- tab: Alfred -->

Alfred cannot send versions yet. The buttons **Send (push)** and **Get (pull)** are switched off. Use Butler for this. You can use both programs on the same folder.

<!-- tab: Butler -->

Do this once. Use the path of a folder on the other drive. The folder does not need to exist. Butler makes it, with its parent folders, at the first `push`. The drive itself must be there.

```console
butler remote add backup D:\backup
```

```text
Added remote backup
```

Do this each time that you want to copy.

```console
butler push
```

```text
Pushed main to backup: 23 object(s) sent
```

The second time, only new versions are sent. If nothing is new, it says `0 object(s) sent`.

To make a working copy from the backup, on this or another computer, first leave your project folder. Type `cd ..` to go one folder up. Do not clone inside a project: Butler would list the copy as new files of that project.

```console
butler clone D:\backup my-copy
```

```text
Cloned into C:\demo\my-copy
```

The new folder `my-copy` is made in the folder where your terminal is. You can also give a full path. The new folder must not already hold a Butler repository. The old folder `D:\backup` must be a place that you pushed to.

A clone makes **one** local branch: the branch that was current in the backup. Other branches stay in the backup. Make them in the copy when you need them.

<!-- /tabs -->

> **Careful:** [Update](install.md#update) before you clone a project or open one that someone gave you. Even after updating, only use project folders and backups from people you know and trust.

## Share your work with someone else

> **Careful:** Only pull from a shared folder you trust. Before Butler 1.2.1, `butler pull` could replace existing files outside your project or in the hidden `.butler` folder. In older versions of Butler and Alfred, even comparing files could start a program you had not chosen. If you compared files in a project you do not trust, run a virus check on your computer. See [What is new](whats-new.md).

Both people use a shared folder, such as a network drive or a cloud folder, as the remote. Each person works in their own copy. Send with `push`, get with `pull`.

<!-- tabs -->

<!-- tab: Alfred -->

Alfred cannot send or get yet. Use Butler for sharing. Alfred shows the versions that the other person made, after you use `butler pull`.

<!-- tab: Butler -->

```console
butler pull
butler push
```

Before you edit a Word or Excel file, tell the others. A lock does this. It does not stop anyone. It only shows that you are editing. Word, Excel and PowerPoint files are read-only on your computer until you lock them. If the program says "read-only" or "permission denied", run `butler lock <file>` and save again.

```console
butler lock notes.md -n "editing"
butler locks
butler unlock notes.md
```

```text
Locked notes.md
notes.md	Demo Author <demo@example.org>	editing
Unlocked notes.md
```

<!-- /tabs -->

## Turn on automatic saves

Automatic saves are safety copies that the program makes while you work. They are not versions. They stay on your computer. They are never sent.

<!-- tabs -->

<!-- tab: Alfred -->

Open **Settings**. Turn on **Autosave while I work**. The switch is for the open folder only. Look at the copies in **Versions**, under **Autosaves**.

<!-- tab: Butler -->

Run `watch` and leave the terminal window open:

```console
butler watch --interval 60
```

It saves after you stop typing for a while. Press Ctrl+C to stop. To list the copies, use `butler autosaves`. To turn them into one normal version, use `butler squash-autosave -m "Drafting"`.

<!-- /tabs -->

## Choose how long automatic saves stay

Autosaves older than 30 days are removed by default. Named, reviewed, signed and shared versions are always kept. Removal happens when you save a version.

<!-- tabs -->

<!-- tab: Alfred -->

Open **Settings**. Under **Old automatic saves**, choose **Keep automatic saves for** a number of days, or turn off **Remove old automatic saves**. Press **Save retention settings**. **Preview what would be removed** shows what the next clean-up takes.

<!-- tab: Butler -->

```console
butler config set retention.autosave_days 14
butler gc --dry-run
```

`retention.enabled` set to `false` turns the removal off. `gc --dry-run` lists what would go, and changes nothing.

<!-- /tabs -->

## Draw the branches as a picture

<!-- tabs -->

<!-- tab: Alfred -->

Open **Versions**. The graph is beside the list. Turn on **Show all branches** to see every branch.

<!-- tab: Butler -->

```console
butler graph --all-branches --theme dark
```

It saves a PNG file and opens it. Add `--no-open` to only save it, and `--out` to choose where.

<!-- /tabs -->

## Choose how updates work

<!-- tabs -->

<!-- tab: Alfred -->

Open **Settings**. Under **Updates**, choose **When a new version is out**. See [Install and update](install.md#update).

<!-- tab: Butler -->

```console
butler config set update.mode notify --global
butler update --check
```

<!-- /tabs -->

## Use Butler in a folder that Git also uses

A folder can hold a Git repository (a `.git` folder), or one of Mercurial or Subversion (`.hg`, `.svn`). Butler never saves or writes these hidden folders. It saves the other files. Alfred says: *The latest version holds files of Git or another version control system. Alfred never changes them in your folder.* See [When something goes wrong](problems.md#a-butler-folder-inside-a-git-folder).

## Use links in your folder

A link is a file that points to another file. Butler saves a link as its target text and writes it back as a link. It never reads or writes through a link.

- **Windows:** making links needs Developer Mode, or administrator rights. Turn on Developer Mode in Windows Settings, under *For developers*. If links cannot be made, Butler says so and leaves their paths empty. The links stay in your saved versions.
- **Linux:** links work with no setup.

## Work with data about patients

Use the clinical profile. See [profile](commands.md#profile) and [The clinical profile in Alfred](alfred.md#the-clinical-profile). Know the limits of its check. It reads certain DICOM header fields. In a CSV file marked `phi`, it reads the column names only, never the values. It does not read Word, Excel or PDF files at all.

## Change the language of Alfred

Use **Language** at the bottom of the menu. English, Tamil and Hindi are offered. Tamil and Hindi show a warning, because no native speaker has checked them yet.
