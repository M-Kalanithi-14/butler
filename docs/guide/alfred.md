# Alfred, screen by screen

This page explains every screen of Alfred. Every button, switch and message has the same name here as in the window. Pictures show a demo folder. The numbers in a picture match the numbered list under it.

If you are new, read [Alfred: your first ten minutes](alfred-first-steps.md) first.

## The layout

The menu is on the left. The screen is on the right. The window has these parts:

1. **Folders**, **Changes**, **Versions**, **Branches**, **Settings** and **About** are the six screens. **Changes**, **Versions** and **Branches** need an open folder. They are greyed out until you open one.
2. **Language** at the bottom of the menu chooses English, Tamil or Hindi.
3. The status bar at the bottom shows the **Repository** (the folder) and the **Branch** that you are on. Before you save the first version the branch is empty. After the first save it shows the name, for example `main`. If you or another program change the branch outside Alfred, the status bar shows the new one when you open a screen again or when the window gets the focus.
4. Banners appear at the top when something needs your attention. They are described at the end of this page.

A message about the last step appears in a line near the top. It goes away by itself.

![The Alfred window. 1 the menu, 2 the Language list, 3 the status bar.](../img/changes-layout.png "The menu is on the left. The screen is on the right. The numbers are the same as in the list.")

## Folders: open or make a repository

This is the first screen. It says **Welcome to Alfred**.

![The Folders screen. 1 Folder path, 2 Choose folder, 3 Open, 4 Create repository here, 5 Recent folders.](../img/welcome.png "The Folders screen. The numbers are the same as in the list.")

1. **Folder path** is where you type the full path of a folder. Give the full path, for example `D:\Work` on Windows or `/home/you/Work` on Linux and Mac. A short path is not accepted. Alfred says: *Give the full path of the folder, for example D:\Work on Windows or /home/you/Work on Linux and Mac.*
2. **Choose folder...** opens a window in which you pick the folder.
3. **Open** opens the folder. It must hold a [repository](words.md#repository) already. If it does not, Alfred says: *This folder has no Butler project yet. To start one here, press "Create repository here".*
4. **Create repository here** makes a repository in the folder. Your files are not changed. Use it for a new folder.
5. **Recent folders** lists the folders that you opened before. Click one to open it. At first it says *No recent folders yet. Choose a folder above to begin.*

If the folder is inside a folder of another version control system, Alfred never saves or changes that system's own hidden folders. See [When something goes wrong](problems.md#a-butler-folder-inside-a-git-folder).

## Changes: what you have edited

**Changes** lists the files that differ from your last version. The text under the title says: *Files you added, edited or removed since your last saved version. Save a version to keep them.*

![The Changes screen. 1 a file label, 2 a changed file, 3 Save a version, 4 Send and Get, 5 Stash changes.](../img/changes.png "The list of changed files, and the buttons below it. The numbers are the same as in the list.")

1. Each file has a label. **New** is a file that was not in the last version. **Changed** was edited. **Removed** was deleted. **Renamed** has a new name. **Conflict** is a file that a merge could not join by itself.
2. Click a file to see what changed in it. The part **What changed** shows the difference. See [Diff: what changed](#diff-what-changed).
3. **Save a version** opens the window for a new version. See below. The list of files stands at the top of the screen. **Save a version**, **Send (push)** and **Get (pull)** stand below it, in this order. **Stash changes** is further down.
4. **Send (push)** and **Get (pull)** are switched off. The **?** beside them says: *Remote sync is coming in a later version.* Point at a button to see the same words in a small box. A [remote](words.md#remote) is a folder, for example on a second drive, that holds a copy of your versions. To copy history to another drive, use [Butler](how-do-i.md#make-a-copy-on-a-second-drive).
5. **Stash changes** puts your changes aside. See below.

When nothing differs, Alfred says: *Nothing has changed. Edit a file in this folder and it will show up here.*

If the last version holds files of another version control system, Alfred says so. It never changes them in your folder, and your next version leaves them out.

### Save a version

Press **Save a version**. A window opens with these fields.

- **What changed? (message)** is a short note. It is required.
- **Reason for change (optional)** is a longer reason. It is needed only in the [clinical profile](#the-clinical-profile). There the label says **Reason for change (required, at least 10 characters)**.
- **Save** saves the version. **Cancel** closes the window.

![The Save a version window. 1 the message, 2 the reason, 3 Save, 4 Cancel.](../img/commit-dialog.png "The window for a new version. The numbers are the same as in the list.")

Alfred then says *Saved a version.* If no file changed, it says *Nothing to save: no file has changed since the last version.*

If another window or Butler changed the branch after you opened the window, Alfred saves nothing. It says which branch is current now and the status bar shows it. Your message and your reason stay in the fields. Press **Save a version** and **Save** again to save to the branch that is shown.

### The clinical profile

Some folders use the clinical profile. It is for work with data about patients. In this profile, Alfred checks the changed files before it saves. It can read two things only. One is certain header fields of DICOM images. The other is the column names in the first row of CSV files that you marked as personal data. It never reads the values in a CSV file. It does not read Word, Excel or PDF files at all.

If a marked file cannot be read, Alfred warns you: *these files are marked as personal data, but the check cannot read their type.* The warning does not mean that the file is safe. Alfred still saves the version without that check. Look at those files yourself before you share the version.

If you leave the reason empty, Alfred asks you to write one. If the check finds names or other identifiers, Alfred does not save. It lists what it found and tells you to remove the identifiers from the files. The window has no button to skip this check. If you must skip it, use the [Butler command line](terminal.md).

![The warning in the Save a version window. 1 the warning text.](../img/clinical-warning.png "The warning sits between the fields and the Save button.")

### Stashed changes

A [stash](words.md#stash) puts your unsaved changes away. Your files go back to the last version. You can bring the changes back later. Stashes stay on this computer. They are never sent.

- **Note for this stash (optional)** is a label.
- **Stash changes** puts the changes aside. Alfred says *Changes stashed.* If no file changed, it says *Nothing to put aside: no file has changed.*
- Each stash in the list has **Restore stashed changes** and **Delete**. **Delete** asks first: *Delete this stash? It cannot be restored afterwards.*

## Versions: the history

**Versions** lists every saved version, newest first. A label marks the **Current** version, a **Milestone** or a **Tag**.

![The Versions screen. 1 the search box, 2 Show all branches, 3 the branch graph, 4 one version.](../img/versions.png "The list of versions, with the branch graph beside it. The numbers are the same as in the list.")

![Alfred search in the history](../img/search.png "Search finds a word in every version.")

1. **Text to find** is a search box. Type a word and press **Search**. Alfred lists every version in which the word was added or removed, also inside Word, Excel and PowerPoint files. **More options** shows two extra fields: **Pattern (regular expression)** and **Only files matching (for example *.docx)**. If nothing is found, Alfred says *Nothing found in the history yet.*
2. **Show all branches** draws every branch in the graph. Without it, only the current branch is drawn.
3. The **branch graph** is beside the list. Each dot is a version. Each coloured line is a branch. A line that splits off is a new branch. A line that joins back is a merge. Click a dot to select that version.
4. A version in the list shows its message, its author, its date and how long ago it was. Click it to select it.

The list shows the newest versions only. At its end you see *Older versions are not shown.* Press **Show older versions** to see more.

![The end of the list. 1 Show older versions.](../img/versions-older.png "The button at the end of the list.")

> **Tip:** You can make the same graph as a picture with the command [`butler graph`](commands.md#graph).

When a folder has no versions, Alfred says: *No versions yet. Open Changes and press Save a version to make the first one.*

![Alfred branch graph beside the list of versions](../img/graph-pane.png "The branch graph sits beside the list of versions.")

### What you can do with a version

Select a version. Then you see these actions.

![The actions of a version of another branch. 1 Revert this version, 2 Copy this change to the current branch, 3 Edit last message.](../img/version-actions.png "The actions for a version of another branch. Edit last message is grey here.")

| Button | What it does |
| --- | --- |
| **Revert this version** | Makes a new version that undoes this one. Nothing is deleted. Alfred asks: *Make a new version that undoes this one?* |
| **Copy this change to the current branch** | Copies the change of a version from another branch onto your branch. It is there only for a version of another branch. |
| **Edit last message** | Changes the message of the newest version. It is grey for every other version. It cannot change a version that was pushed, reviewed or signed. Alfred asks before it replaces the version. The question names the changed files of the folder that go into it. You type the **New message** and press **Save message**. |

Under the list of versions you see the files that the selected version changed. Click a file to see what changed in it, and its **History of this file**. Then these buttons appear:

| Button | What it does |
| --- | --- |
| **Save a copy of this version** | Puts the file in a new folder next to your project, named after the project, with *restored* and the version id. Your own files are not touched. |
| **Go back to this version (replace)** | Puts the old file over the file in your folder. Alfred asks first: *Replace the file with the older version? Your current changes to it are lost.* |
| **Who changed this?** | Shows **Who changed each part**: which version and person last changed each paragraph, row or line. |
| **Lock** | Tells others that you are editing this file. It does not stop anyone. |
| **Unlock** | Releases your lock. |

![The file buttons. 1 Save a copy of this version, 2 Go back to this version (replace), 3 Who changed this?, 4 Lock, 5 Unlock.](../img/versions-file-actions.png "The buttons for one file of a version. The numbers are the same as in the table.")

![Alfred shows who changed each line](../img/blame.png "Who changed this? names the version and the person for each line.")

> **Careful:** **Go back to this version (replace)** can lose work that you did not save. Save a version first, or choose **Save a copy of this version**.

For the first version, Alfred says *First version: everything in it is new.* and offers nothing to go back to. For a merge it says: *A merge: this shows what the merge brought in from the other branch.*

### Reviews

Under the versions you see **Reviews**. A review is a note from a person about a version. It is recorded with the version. If there is none, Alfred says *No reviews yet.*

1. Type a note in **Message**.
2. Press **Ask for review**, **Approve**, **Add comment** or **Ask for changes**.

Alfred says *Review saved.* A review is signed, so it needs a signing key. Alfred cannot make a key. Make one once with [`butler keys generate`](commands.md#keys-generate). Without a key, Alfred shows an error that says *no signing key*.

### Autosaves

Autosaves are safety copies that Alfred makes while you work. See [Settings](#autosave-while-i-work) for how to turn them on. The list **Autosaves** shows them by day, newest first, with the words *Today* and *Yesterday*. **Show more** shows older ones. Select one to see **Autosave from** and a time and a branch. You can then:

| Button | What it does |
| --- | --- |
| **See the changes** | Shows what changed since the version it was based on. |
| **Bring back these files** | Puts the folder back as it was in this autosave. Files that you changed are replaced. Files that you added are removed. Your present work is first kept as an autosave, so nothing is lost. |
| **Save a copy to another folder** | Puts the files in a new folder inside the folder you choose. Your own folder is not touched. |
| **Save as a version** | Puts the folder back to this autosave and saves it as a version. |
| **Delete** | Removes the autosave. This cannot be undone. |

![The Autosaves list. 1 the list, 2 See the changes, 3 Bring back these files, 4 Save a copy to another folder, 5 Save as a version, 6 Delete.](../img/autosaves.png "The Autosaves list, grouped by day. The numbers are the same as in the table.")

**Autosave settings** opens [Settings](#autosave-while-i-work). Before a step that changes files, Alfred shows a short window and asks. Press **Cancel** to stop.

- For **Save a copy to another folder**, the window has **Folder to put the copy in** and **Choose folder...**. Press **Save the copy**.
- For **Save as a version**, the window has **Message for the version**. The standard message is *Saved from an autosave*. Press **Save version**.
- For **Bring back these files**, press **Bring back**. For **Delete**, the window asks *Delete this autosave?*. Press **Delete autosave**.

## Diff: what changed

The part **What changed** is under **Changes** and **Versions**. It shows what differs, in a way that fits the kind of file.

![The What changed table. 1 Where, 2 Kind, 3 Before, 4 After, 5 Words.](../img/diff.png "A text file with a changed line. The numbers are the same as in the list.")

The table has these columns.

- **Where** says where the change is: a line, a paragraph, a row or a page.
- **Kind** says what kind of change it is.
- **Before** and **After** show the old and the new content. In **Changes**, **Before** is the last saved version and **After** is the file in your folder. In **Versions**, **Before** is the version before the selected one.
- **Words** marks the words that changed. Removed words are struck through. Added words are highlighted.

If Alfred cannot compare, it says *No differences.* or *No meaningful changes.* If there are too many changes, it says *More changes exist than are shown.* **Via proxy** means that Alfred compared a plain-text export of the file, not the file itself.

## Branches: separate lines of work

**Branches** lists the lines of work in the folder. The branch you are on is marked **current**. The text under the title says: *A branch is a separate line of work. Try an idea on a branch without touching your main work.*

![The Branches screen. 1 Switch, 2 Merge into current, 3 New branch name, 4 Create from current version.](../img/branches.png "The branch you are on is marked current. The numbers are the same as in the list.")

1. **Switch** moves your files to that branch. If some files have changes that are not saved, Alfred asks: *Some files have uncommitted changes. Carry them to the other branch?* Press OK to take them along. Press Cancel to stop and save first.
2. **Merge into current** brings that branch into the one you are on. See below.
3. **New branch name** is where you type a name. If it is empty, Alfred says: *Type a name for the new branch.*
4. **Create from current version** makes the branch. It begins at the version you are on. It does not change your files.

If the folder has no branches yet, Alfred says *This folder has no branches yet.*

### Merge

**Merge into current** opens the **Merge** screen.

![The Merge screen. 1 the files that will change, 2 Start merge.](../img/merge.png "The merge screen lists the files that will change. The numbers are the same as in the list.")

1. **Files that will change** lists what the merge will do. If it will change nothing, Alfred says *No files will change.*
2. **Start merge** starts the merge. If there is no conflict, Alfred says *Merge finished.*
3. **Back to branches** returns to the list.

If both branches changed the same file, the screen shows **Conflicting files** instead.

![The Merge screen with conflicts. 1 the conflicting files, 2 Keep mine, Keep theirs and Edit and mark resolved, 3 the number of conflicts left, 4 Finish merge, 5 Cancel merge.](../img/merge-conflicts.png "Two files are in conflict. Finish merge is pale until no conflict is left.")

1. **Conflicting files** lists the files that both branches changed. Click a file. Two tables show **Yours (current branch)** and **Other branch**.
2. For each file, choose one button:
   - **Keep mine** keeps the version of your branch. It takes the whole file, not a part of it.
   - **Keep theirs** keeps the version of the **Other branch**. It also takes the whole file. Alfred asks first: *Replace your version of this file with the other branch's version?*
   - **Edit and mark resolved** is for when you want to mix both. Edit the file in its folder. Remove the marker lines, then press this button. A marker line starts with `<<<<<<<`, `=======` or `>>>>>>>`. The text between `<<<<<<< ours` and `=======` is from your branch. The text between `=======` and `>>>>>>> theirs` is from the other branch. A Word, Excel or PowerPoint file has no markers. Use **Keep mine** or **Keep theirs**, or combine the two files in Word with **Review**, **Compare** or **Combine**. Save the result, then press this button.
3. **{n} conflict(s) left.** counts what is left to do.
4. **Finish merge** is pale until the count says 0. Type a **Message for the merge** first if you want.
5. **Cancel merge** puts the files back as they were. Alfred asks first.

If the merge stopped on conflicts, Alfred says *The merge stopped on conflicts.*

## Settings

**Settings** has these parts.

![The Settings screen. 1 Theme, 2 Your details, 3 Save settings, 4 Updates, 5 File Explorer menu, 6 Autosave switch, 7 Old automatic saves, 8 Show the tour again.](../img/settings.png "The Settings screen. The numbers follow the parts in the order of this page.")

### Appearance and your details

- **Theme** is **System** (follows Windows), **Light**, **Dark** or **Black (OLED)**. Black uses true black, which saves power on OLED screens. Your choice is remembered.
- **Your details** are **Author name** and **Author e-mail**. They are saved with every version. Press **Save settings**. Alfred says *Settings saved.*

### Updates

Alfred can look for a new version and install it. See [Install and update](install.md#update).

![The update choices. 1 When a new version is out, 2 Check now, 3 Download and install.](../img/updates.png "The update choices. After Check now, a newer version shows what it repairs.")

- **When a new version is out** has four choices: **Never check**, **Tell me**, **Download, then tell me** and **Download and install**. **Tell me** is the usual choice. With **Download and install**, Alfred installs only when you close it, never while you work. It tells you at the next start.
- **Check now** checks at once. It works with every choice. Alfred says *Alfred is up to date.* or *Alfred {version} is available.*
- **Download and install** appears when a newer version exists. Nothing is downloaded until you press it.

If Scoop or winget installed Alfred, do not press **Download and install**: use `scoop update alfred` or `winget upgrade MK.Alfred`. Alfred 1.2.0 to 1.3.0 still show the button, and with Scoop it installs a second Alfred. See [If you installed with winget or Scoop](install.md#if-you-installed-with-winget-or-scoop).

### File Explorer menu

**Add to File Explorer menu** adds a **Butler** entry to the right-click menu, for your account only. Right-click a file. Under **Butler** you see **Save a version**, **Show history in Alfred**, **Lock** and **Unlock**. Right-click a folder, or the empty space in a folder. Under **Butler** you see **Open in Alfred** and **Save a version of this folder**. On Windows 11 you may need to choose **Show more options** first. It needs no administrator rights. **Remove from File Explorer menu** takes it out.

### Autosave while I work

The switch **Autosave while I work** is for each folder. While it is on, Alfred makes a safety copy of your folder each time you stop working for a moment. The copies stay on this computer. They are not sent when you push, and they do not replace saving a version.

![The switch Autosave while I work. It is off.](../img/autosave-switch.png "The switch Autosave while I work. It is off at first.")

- The status line says *Autosave is on. Your work is copied after a pause.* or *Autosaved* and a time.
- If a file is open in Word, Excel or PowerPoint, Alfred says it waits, and tries again.
- In the clinical profile, autosave is off, because the copies could hold personal data.

### Old automatic saves

![Alfred retention settings](../img/retention.png "How long old automatic saves are kept.")

Autosaves do not stay for ever. **Remove old automatic saves** is on by default. **Keep automatic saves for** chooses how long: a number of days from 1 to 3650, or **Custom...**. With **Custom...**, type the **Number of days (1 to 3650)**. The standard is 30 days. Named, reviewed, signed and shared versions are always kept. **Preview what would be removed** shows what the next clean-up will take. Press **Save retention settings** to keep your choice.

Alfred removes old autosaves the next time you save a version. In the clinical profile nothing is removed.

### Help

**Show the tour again** walks through the main buttons again.

### Ask a question or share feedback

**Ask a question or share feedback** opens a Google Form. Questions get a reply by e-mail.

## About

**About** shows the **Alfred version**, the **Butler version**, the **Licence** and the **Project page**. It also has **Ask a question or share feedback** and **Show the tour again**.

## Languages

Choose a language with **Language** at the bottom of the menu. The change applies at once, and it is remembered.

![The Language list. Tamil is chosen.](../img/language.png "The Language list in Alfred.")

![The warning for an unchecked language. 1 the Language list, 2 the warning, 3 Report a wrong word.](../img/language-warning.png "The warning at the top. The words are in the chosen language and in English.")

English is checked by its authors. Tamil and Hindi are not yet checked by a native speaker. When you choose one of them, a notice appears: **Warning** *No native speaker has checked this translation yet, so some words may be wrong.* **Report a wrong word** opens the feedback form. A window **This translation is not checked** explains it too. Close it with **Close**.

## Banners and messages at the top

| Message | What it means |
| --- | --- |
| *Alfred {version} is available.* with **Download and install** and **Later** | A new version is out. **Later** hides the banner until the next start. |
| *Alfred {version} is downloaded and ready to install.* with **Try now** | You chose **Download, then tell me**. Press **Try now** to install it. |
| *Alfred {version} is downloaded. It is installed when you close Alfred.* | You chose **Download and install**. |
| *Alfred {version} is available. Update it with:* and a command | Scoop or winget installed Alfred. Run the command. |
| *Alfred was updated to version {version}.* | The update worked. |
| *Alfred {version} was not installed: the installer did not finish.* | Alfred does not try again by itself. Press **Try now**. |
| *{What} was stopped part-way. Your saved versions are safe.* | A step (a switch, a merge) was stopped, for example by a power cut. See below. |

If a list cannot be read, Alfred says *Could not load this:* and a reason. It shows the button **Try again**. If a step fails, Alfred says *Something went wrong:* and a reason. See [When something goes wrong](problems.md).

### A step was stopped

Alfred writes down what it is about to change, and keeps the originals. If the computer stops in the middle, Alfred shows a banner at the next start. Your saved versions are always safe.

![The banner after a stopped step. 1 the text, 2 Put the folder back.](../img/recover-banner.png "The banner that offers to put the folder back.")

- **Put the folder back** puts back only the files that the stopped step touched. Other unsaved work stays as it is. If you changed a file after the stop, your version is kept next to it. A file you deleted yourself stays deleted.
- **Set the kept copies aside** appears when the note about the stop is damaged, or when a kept original is missing. Alfred asks *Set the kept copies aside?* and explains. Press **Set aside** to go on, or **Cancel**. Alfred moves the kept originals and the note into a new folder next to your project. Nothing is deleted. Afterwards the folder may be only half switched. Then open **Versions**, choose the version you want and press **Go back to this version (replace)**.

![The banner for a damaged note. 1 the text, 2 Set the kept copies aside.](../img/recover-banner-damaged.png "The banner when the note about the stopped step is damaged.")

Until you press one of them, Alfred does not change the folder. It says: *The folder is waiting to be put back after a stopped change.* In Butler, the same is done by [`butler recover`](commands.md#recover).

### Closing Alfred during a step

![The closing message.](../img/closing-message.png "The message that appears when you close Alfred during a step.")

If you close Alfred while it saves or merges, it does not stop in the middle. It says: *Alfred is finishing a step and closes when it is done. Close again after 10 seconds to close at once.* If you close it at once, the step may be stopped part-way. The banner above then helps you at the next start.

## Tips for a first week

- Save a version at the end of every working session. Use a message that says what you did.
- Use **Save a copy of this version** to look at an old file. Use **Go back to this version (replace)** only when you are sure.
- Use a branch for any idea that you might throw away.
- Turn on **Autosave while I work** for your most important folder.
- Press **Show the tour again** when you forget where a button is.
