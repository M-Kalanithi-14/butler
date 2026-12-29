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

### The Actions list

Every thing that you can act on has one **Actions** button: a version, a file, a branch, a name, an autosave, a stash, and a file with a merge conflict. The button is named for the thing, for example *Actions for draft*. A right-click on the thing opens the same list. With the keyboard, move to the thing and press **Shift+F10** or the menu key. Choosing an entry starts it. The list scrolls when the window is low, and it stays inside the window.

- Use the arrow keys, **Home**, **End** and **Enter**. **Esc** or **Tab** closes the list, and so does a click outside it. The focus goes back to where you were.
- An entry that is not possible now stays in the list, grey, with the reason under it. It does nothing.
- Entries that delete or replace something stand at the end, after a line, in the danger colour. Their words say what they do, and Alfred asks first. The colour is never the only sign.
- Buttons that act on the whole project stay buttons, for example **Save a version**, **Stash changes**, **Create from current version** and **Start merge**.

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
4. **Send (push)** and **Get (pull)** are grey until the project has a [shared folder](words.md#remote). The **?** beside them says: *Add a shared folder first: open Shared folders in the menu.* When a folder exists, the **?** says what Send and Get do. See [Shared folders: send and get](#shared-folders-send-and-get).
5. **Stash changes** puts your changes aside. See below.

When nothing differs, Alfred says: *Nothing has changed. Edit a file in this folder and it will show up here.*

If the last version holds files of another version control system, Alfred says so. It never changes them in your folder, and your next version leaves them out.

### Files you never want saved

Some files do not belong in your versions: temporary files, copies, large exports. You can tell Alfred to leave them out.

1. Right-click a file in the list of changes. With the keyboard, move to the file and press **Shift+F10** or the menu key. Or click the file and open its **Actions** list. See [The Actions list](#the-actions-list).
2. Choose one entry. **Never save this file** leaves out this file only. **Never save this folder** names the folder and leaves out everything in it; it is not offered for a file in the top folder. **Never save files of this type** names the ending, for example `*.dat`, and leaves out every file with that ending; it is not offered for a file without an ending.
3. Use the arrow keys and **Enter** in the menu. **Esc** closes it, and the focus goes back to the file.

Alfred adds one line to the file `.butlerignore` in your folder and tells you which line. The file keeps your own notes and the order of your lines. From now on the next version leaves out the new files that match.

A file that is already in a saved version stays in it. Butler still tracks it and still saves its changes, and Alfred says so in plain words. A rule only keeps new files out.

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
- Each stash in the list has one **Actions** button, and a right-click opens the same list. **Restore stashed changes** brings the changes back. **Delete** stands at the end, after a line, and asks first: *Delete this stash? It cannot be restored afterwards.*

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

Select a version. Then you see one **Actions** button for it. A right-click on a version in the list opens the same list, also for a version that you did not select.

![Actions for the selected version on another branch.](../img/version-actions.png "Open Actions beside the selected version.")

![Version menu: 1 name the version, 2 save a copy, 3 export a research package, 4 replace working files.](../img/version-menu.png "Right-click a version for the same list.")

| Entry | What it does |
| --- | --- |
| **Name this version** | Gives the version a milestone or a tag. See below. |
| **New branch from this version** | Makes a branch that starts at this version. See below. |
| **Export as a research package (RO-Crate)** | Makes a folder with the files of this version and a description that other research programs can read. |
| **Copy this change to the current branch** | Copies the change of a version from another branch onto your branch. For a version that is already on your branch it is grey, with the reason *This version is already on the current branch.* |
| **Edit last message** | Changes the message of the newest version. It is grey for every other version, with the reason *Only the latest version can be edited.* It cannot change a version that was pushed, reviewed or signed. Alfred asks before it replaces the version. The question names the changed files of the folder that go into it. A box opens under **Actions**: you type the **New message** and press **Save message**. |
| **Ask for review**, **Approve**, **Add comment**, **Ask for changes** | Add a review to the version. See [Reviews](#reviews). |
| **Revert this version** | Makes a new version that undoes this one. Nothing is deleted. Alfred asks: *Make a new version that undoes this one?* For the first version it is grey: *The first version has nothing before it, so there is nothing to go back to.* |

#### Restore a folder or a whole version

Suppose the date in `plans/fair.txt` was right last week. Select last week's version. Expand **Folders in this version**, open **Actions** beside `plans` and choose **Save a copy of this folder**. Choose a new or empty folder outside your project. Look there for `plans/fair.txt`. For the whole project, use **Actions** beside the version instead and choose **Save a copy of this version**.

![1 Actions for the whole version. 2 Actions beside plans under Folders in this version.](../img/restore-folder.png "Choose the version or just one folder.")

Both lists also offer **Go back to this version (replace)**. This writes into your working folder. Read the question and the names of unsaved files at risk. If you need any of them, cancel and save your work first.

#### Name a version

![Name this version: 1 fair-plan, 2 the message Ready to share, 3 Milestone or Tag.](../img/name-version.png "Give the plan a name before sharing it.")

In the **Actions** list of the version choose **Name this version**. A window opens with these fields.

- **Name**: for example `v1` or `handed-in`. Use letters, digits, `-`, `_`, `.` and `/`, with no spaces. If Alfred cannot use the name, it says why in the window and keeps what you typed, so you can change it and press **Save** again. A name that is there already is refused. On Windows, a name that differs from an old one only in capital letters counts as the same name.
- **Message (optional)**: a short note about why this version matters.
- **Kind of name**: **Milestone** is an important point, for example a version you handed in; it keeps a message, who made it and when. **Tag** is a simple label such as `v1`; a message is optional.

The name shows beside the version in the list and in the graph. To remove a name, select the version. Under **Names on this version** each name has its own **Actions** button. Its list has one entry, **Delete the name** (in the danger colour). Alfred asks first, and says that only the name goes and that the version with all its files stays. The name is deleted in this folder only. A shared folder and your other computers keep their own copy of the name, and **Get** (pull) brings the name back from a computer that has it. Delete it there too if it should go for good.

#### A new branch from an old version

In the **Actions** list of a version, **New branch from this version** asks for the **Name of the new branch**. It makes the branch at the version you selected. It does not change the files in your folder, and you stay on your branch. To work on the new branch, open **Branches**, open its **Actions** list and choose **Switch to this branch**.

Under the list of versions you see the files that the selected version changed. Click a file to see what changed in it, and its **History of this file**. The file then has one **Actions** button. A right-click on a file in this list, or in the list of changes, opens the same list.

| Entry | What it does |
| --- | --- |
| **Who changed this?** | Shows **Who changed each part**: which version and person last changed each paragraph, row or line. |
| **Lock** | Tells others that you are editing this file. It does not stop anyone. |
| **Unlock** | Releases your lock. |
| **Save a copy of this version** | Puts the file in a new folder next to your project, named after the project, with *restored* and the version id. Your own files are not touched. It is in the list only for a file of a version. |
| **Never save this file**, **Never save this folder**, **Never save files of this type** | Leave the file out of the next versions. See [Files you never want saved](#files-you-never-want-saved). |
| **Go back to this version (replace)** | Stands last, after a line, in the danger colour. Puts the old file over the file in your folder. Alfred asks first: *Replace the file with the older version? Your current changes to it are lost.* It is in the list only for a file of a version. |

![The buttons for one file of a version. The Actions button of the file.](../img/versions-file-actions.png "The buttons for one file of a version.")

![Alfred shows who changed each line](../img/blame.png "Who changed this? names the version and the person for each line.")

> **Careful:** **Go back to this version (replace)** can lose work that you did not save. Save a version first, or choose **Save a copy of this version**.

For the first version, Alfred says *First version: everything in it is new.* and offers nothing to go back to. For a merge it says: *A merge: this shows what the merge brought in from the other branch.*

### Reviews

Under the versions you see **Reviews**. A review is a note from a person about a version. It is recorded with the version. If there is none, Alfred says *No reviews yet.*

1. Open the **Actions** list of the version.
2. Choose **Ask for review**, **Approve**, **Add comment** or **Ask for changes**.
3. A small window asks for a **Message**. You can leave it empty. Press **Save**.

Alfred says *Review saved.* A review is signed, so it needs a signing key. Alfred cannot make a key. Make one once with [`butler keys generate`](commands.md#keys-generate). Without a key, Alfred shows an error that says *no signing key*.

### Autosaves

Autosaves are safety copies that Alfred makes while you work. See [Settings](#autosave-while-i-work) for how to turn them on. The list **Autosaves** shows them by day, newest first, with the words *Today* and *Yesterday*. **Show more** shows older ones. Select one to see **Autosave from** and a time and a branch. You can then:

The autosave has one **Actions** button, and a right-click on an autosave in the list opens the same list.

| Entry | What it does |
| --- | --- |
| **See the changes** | Shows what changed since the version it was based on. If there is nothing earlier to compare with, it is grey and says so. |
| **Save a copy to another folder** | Puts the files in a new folder inside the folder you choose. Your own folder is not touched. |
| **Save as a version** | Puts the folder back to this autosave and saves it as a version. |
| **Bring back these files** | Stands near the end, after a line, in the danger colour. Puts the folder back as it was in this autosave. Files that you changed are replaced. Files that you added are removed. Your present work is first kept as an autosave, so nothing is lost. |
| **Delete** | Stands last. Removes the autosave. This cannot be undone. |

In the clinical profile the entries that change your files are grey, with the reason *Not possible in the clinical profile.*

![The Autosaves list. 1 the list, 2 the details of the chosen autosave.](../img/autosaves.png "The Autosaves list, grouped by day.")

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

![The Branches screen. 1 Actions for experiment, 2 New branch name, 3 Create from current version.](../img/branches.png "The branch you are on is marked current.")

Every branch has one **Actions** button, named for the branch (for example *Actions for draft*). A right-click on the branch opens the same list. Use the arrow keys, **Home**, **End** and **Enter**; **Esc** closes the list and the focus goes back to the button. The list scrolls when the window is low. An entry that is not possible now stays in the list, grey, with the reason under it, and does nothing. Dangerous entries stand at the end after a line, in the danger colour, and their words say what they do.

1. **Switch to this branch** moves your files to that branch. If some files have changes that are not saved, Alfred asks: *Some files have uncommitted changes. Carry them to the other branch?* Press OK to take them along. Press Cancel to stop and save first.
2. **Merge into the current branch** brings that branch into the one you are on. See below.
3. **New branch name** is where you type a name. If it is empty, Alfred says: *Type a name for the new branch.*
4. **Create from current version** makes the branch. It begins at the version you are on. It does not change your files.
5. **Rename this branch** changes the name of a branch. The versions and the files stay as they are. If you rename the branch you are on, the new name shows everywhere in Alfred at once. Alfred also moves the autosaves of that branch to the new name. If an earlier branch with the new name left autosaves behind, Alfred refuses the new name and says so; choose another name, or delete those autosaves first in the list **Autosaves** on the **Versions** screen.
6. **Delete branch** (with the name of the branch) removes a branch. For the branch you are on it is grey, with the reason *You are on this branch.* Switch to another branch first. Alfred asks: *Delete the branch ...? Only the name of the branch goes.* Versions that another branch, tag or milestone also holds stay in the lists.

If some versions are on no other branch, tag or milestone, Alfred asks a second time and says how many. After the deletion those versions disappear from the lists. A later clean-up of the project can remove them for good. It can, but it need not do so at once: versions that a copy on another computer, a stash or an autosave still holds may stay longer. In the clinical profile Alfred does not allow this deletion, because it would hide versions, and says so instead of asking. If the branch moved while you were deciding (another window, the command line or an autosave changed it), Alfred refuses and you look at it again before you delete it. A branch you delete here is gone from this folder only; **Get** does not bring back a branch.

If the folder has no branches yet, Alfred says *This folder has no branches yet.*

### Merge

**Merge into current** opens the **Merge** screen.

![The Merge screen. 1 the files that will change, 2 Start merge.](../img/merge.png "The merge screen lists the files that will change. The numbers are the same as in the list.")

1. **Files that will change** lists what the merge will do. If it will change nothing, Alfred says *No files will change.*
2. **Start merge** starts the merge. If there is no conflict, Alfred says *Merge finished.*
3. **Back to branches** returns to the list.

If both branches changed the same file, the screen shows **Conflicting files** instead.

![The Merge screen with conflicts. 1 the conflicting files, 3 the number of conflicts left, 4 Finish merge, 5 Cancel merge.](../img/merge-conflicts.png "Two files are in conflict. Finish merge is pale until no conflict is left.")

1. **Conflicting files** lists the files that both branches changed. Click a file. Two tables show **Yours (current branch)** and **Other branch**.
2. For each file, open its **Actions** list (the button under the two tables, or a right-click on the file in the list) and choose one entry:
   - **Edit and mark resolved** is for when you want to mix both. Edit the file in its folder. Remove the marker lines, then choose this entry.
   - **Keep mine** keeps the version of your branch. It takes the whole file, not a part of it. It stands after the line, in the danger colour.
   - **Keep theirs** keeps the version of the **Other branch**. It also takes the whole file. It stands after the line, in the danger colour. Alfred asks first: *Replace your version of this file with the other branch's version?*
   - About **Edit and mark resolved**: A marker line starts with `<<<<<<<`, `=======` or `>>>>>>>`. The text between `<<<<<<< ours` and `=======` is from your branch. The text between `=======` and `>>>>>>> theirs` is from the other branch. A Word, Excel or PowerPoint file has no markers. Use **Keep mine** or **Keep theirs**, or combine the two files in Word with **Review**, **Compare** or **Combine**. Save the result, then choose this entry.
3. **{n} conflict(s) left.** counts what is left to do.
4. **Finish merge** is pale until the count says 0. Type a **Message for the merge** first if you want.
5. **Cancel merge** puts the files back as they were. Alfred asks first.

If the merge stopped on conflicts, Alfred says *The merge stopped on conflicts.*

## Shared folders: send and get

![Shared folders: 1 add a folder, 2 the shared drive with its Actions button.](../img/shared-folders.png "Use Actions to send, get or forget a folder.")

A **shared folder** is a folder on a USB drive, on a network drive, or a folder that a cloud program (for example OneDrive or Dropbox) keeps the same on several computers. You use it to hand your versions to another computer, or to keep a copy. In Butler it is called a [remote](words.md#remote).

> **Careful:** get only from shared folders of people you trust. Alfred never writes files outside your project or into the hidden folders `.git` and `.butler`. Still, a folder from a stranger is a risk.

Open **Shared folders** in the menu. The page has the title **Shared folders** and the list **Shared folders of this project**. Without a folder it says: *No shared folder yet. Press Add a shared folder, then choose the folder.*

1. Press **Add a shared folder...** and choose the folder. Alfred says *Added* and the folder stands in the list. Alfred refuses the project folder itself, a folder inside the project and the folder of another Butler project, and says why. In the clinical profile Alfred also shows the warning about cloud folders that Butler shows.
2. Each folder in the list has **Actions**, or a right click. **Send to this folder** puts your versions in the folder. **Get from this folder** brings in what others sent. **Remove this folder from the list** asks first. It forgets the folder only: the folder and the files in it stay where they are.
3. **Send (push)** and **Get (pull)** on the screen Changes do the same. With one shared folder they use it. With more than one, Alfred asks **Which shared folder?** and you choose; **Cancel** closes the question.

What goes into the folder and what stays here:

- Send puts in the versions of the branch you are on, with the names you gave to versions (milestones and tags) and the reviews. Other branches are not sent. Switch to a branch, then press **Send (push)**.
- Autosaves, stashed changes and your unsaved changes stay on this computer.
- A name that you delete here stays in the shared folder. **Get (pull)** on another computer can bring it back.
- **Get (pull)** brings in the versions of the branch you are on. Without clashes they join your work by themselves.

Send and Get can take minutes on a slow drive. The window stays usable and the line under the title says that it works. A second press does nothing. If you close Alfred meanwhile, it finishes the step first and then closes. In the clinical profile the engine refuses nothing here. Every Send writes a line in the audit log, and a Get writes one when it brings in something (names, branch changes or a merge). A Get that brings nothing writes nothing.

What Alfred says:

| Alfred says | What it means |
|---|---|
| *Sent 3 new versions to ...* | The versions are in the shared folder. |
| *Nothing new to send ...* | The folder has all your versions. |
| *The other side has newer versions. Press Get to bring them in.* | Someone sent versions that you do not have yet. |
| *Got new versions from ...* | New versions joined your work. The lists, the branch and the open file are new. |
| *Nothing new in ...* | There is nothing to get. |
| *Got versions from ..., but some files were changed on both sides.* | Alfred opens the merge screen. See [Merge](#merge). |
| *Your unsaved changes are in the way.* | Save a version, or stash the changes, then press Get again. |
| *The shared folder is not there ...* | The drive is not connected. Connect it and try again. |
| *Alfred is not allowed to use ...* | The folder is read-only, or you may not write in it. |
| *There is no free space left ...* | The drive is full. |
| *Another step is working on this project.* | Wait a moment and try again. |
| *This folder is not a shared folder of Alfred or Butler.* | Choose the folder that was used before, or an empty folder. |
| *Alfred did not get these versions ...* | The folder holds a path that Alfred never writes (for example `.git` or `.butler`, or a place behind a link), or it is damaged. No file of your project was changed. |

### Copy a shared folder to this computer

![Copy the club project: 1 shared source, 2 empty club-copy destination, 3 Copy.](../img/copy-project.png "Use a different folder for the new working copy.")

On the first screen, **Copy a shared folder to this computer** makes a new project from a shared folder. Choose **Shared folder (the source)** and **New project folder (empty or new)** with **Choose folder...**, then press **Copy**. The source must be a shared folder that someone sent to. The target must be empty or new; otherwise Alfred refuses. If the copy breaks in the middle, Alfred removes what it made, so no half project stays. When it works, Alfred says *Copied. The project is open now.* and opens it.

## Settings

**Settings** has these parts.

![The Settings screen. 1 Theme, 2 Your details, 3 Save settings, 4 Updates, 5 File Explorer menu, 6 Autosave switch, 7 Old automatic saves, 8 Show the tour again.](../img/settings.png "The Settings screen. The numbers follow the parts in the order of this page.")

### Appearance and your details

- **Theme** is **System** (follows Windows), **Light**, **Dark** or **Black (OLED)**. Black uses true black, which saves power on OLED screens. Your choice is remembered.
- **Your details** are **Author name** and **Author e-mail**. They are saved with every version. Press **Save settings**. Alfred says *Settings saved.*

### Files that are never saved

![1 The rule *.tmp, 2 Save rules, 3 draft.tmp listed as ignored.](../img/ignore-rules.png "Check which files a rule leaves out.")

This part of **Settings** shows the text of the rules, one rule per line, and a list of the files that are ignored now. A line that starts with `#` is a note for you. Here are three rules with their meaning:

```
# keep copies out
/exports/
*.bak2
/notes/private.txt
```

- `/exports/` leaves out the folder `exports` at the top of your project, with everything in it.
- `*.bak2` leaves out every file with the ending `.bak2`, in any folder.
- `/notes/private.txt` leaves out this one file.

Press **Save rules** to keep your changes. If a line cannot be read, Alfred shows the reason and the line number and saves nothing. If the file was changed by another program after you opened this part, Alfred does not overwrite it. Press **Load the rules again**, then repeat your change. A file that is already in a version stays tracked, as above. If `.butlerignore` is a link, Alfred does not read or write it.

### Updates

Alfred can look for a new version and install it. See [Install and update](install.md#update).

![The update choices. 1 When a new version is out, 2 Check now, 3 Download and install.](../img/updates.png "The update choices. After Check now, a newer version shows what it repairs.")

- **When a new version is out** has four choices: **Never check**, **Tell me**, **Download, then tell me** and **Download and install**. **Tell me** is the usual choice. With **Download and install**, Alfred installs only when you close it, never while you work. It tells you at the next start.
- **Check now** checks at once. It works with every choice. Alfred says *Alfred is up to date.* or *Alfred {version} is available.*
- **Download and install** appears when a newer version exists. Nothing is downloaded until you press it.

If Scoop or winget installed Alfred, do not press **Download and install**: use `scoop update alfred` or `winget upgrade MK.Alfred`. Alfred 1.2.0 to 1.3.1 still show the button, and with Scoop it installs a second Alfred. See [If you installed with winget or Scoop](install.md#if-you-installed-with-winget-or-scoop).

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

### Project care

![Project care: 1 Quick check, 2 Full check, 3 Free disk space with a trial result, 4 destination for a Git export.](../img/project-care.png "Check before you clean up. The trial changes nothing.")

For example, after moving the club project to a new drive, run **Full check**. If it passes, try **Free disk space** and cancel at the question to see the estimate without removing anything. For a colleague using Git, export to `club-git`. To share only the fair plan as it stood last week, export that version as a research package instead.

**Locks.** Before changing `plans/fair.txt`, open its **Actions** and choose **Lock**. In **Settings**, under **Project care**, look at **Locks** for the file, person, device, time and any note. With no shared folder, only this computer sees the lock. A lock is a request, not a barrier. Ask the person before editing a file they locked. When you finish, open **Actions** beside your lock and choose **Unlock**.

![Locks: 1 plans/fair.txt with the person, device, time and note Checking the date, 2 Actions to unlock it.](../img/locks.png "Check who holds the lock before editing.")

**Project care** is a part of **Settings**. It looks after the whole project. None of its steps changes your project files. A step can take some minutes. Alfred says what it does and for how many seconds, and you can go on using Alfred. Other steps on the same project wait, and pressing a button again does nothing. Alfred stops autosave while a step that writes runs, and starts it again after.

**Check this project (fsck).** This looks at your saved versions and says if anything is damaged. A check changes nothing.

- **Quick check** looks that every saved piece is there. It takes seconds, in a big project a minute or two.
- **Full check** also reads every saved piece again and compares it with the mark that was made when it was saved (fingerprint). It finds more. In a big project it can take many minutes.
- If all is well, Alfred says *All good.* and how many items it checked.
- If something is damaged, Alfred lists the problems. Each line names the file or the version when Alfred can tell. If it cannot, the line names only the stored item. Do not delete anything and do not use **Free disk space**. If you have a copy of the project in a shared folder, get the missing versions from there with **Get**. Alfred cannot repair a file itself. See [When something goes wrong](problems.md).

**Free disk space (gc).** This packs the stored data, and removes stored data that nothing needs any more. Press **Free disk space**. Alfred first makes a trial run. It changes nothing and tells you how big the project store is now, how many items it would pack, how many single copies and unheld items it would delete, and how many old autosaves it would remove. Then it asks. Only after you say yes does the real run start. Your project files are never touched.

- What can be lost for good: items that no branch, name, stash, autosave or review holds. They are parts of versions that are on no list any more, for example of a branch that you deleted. After the real run they cannot be brought back.
- Items younger than 14 days always stay. This also protects a save that another program makes at the same moment.
- When it is done, Alfred says how big the store was and how big it is now, and says if the numbers differ from the trial run. The size can change by less than the number of items suggests, and it can even grow a little, because packing keeps all the data.
- The button is grey, with the reason beside it, in the clinical profile, while a merge is not finished, and when Alfred cannot read the list of branches and names of the project.

**Export as a Git repository.** Type a new or empty folder in **New or empty folder for the Git repository**, or press **Choose folder...**, then press **Export as a Git repository**. Alfred makes a Git repository with the same versions, branches and names (milestones and tags). Large files are not put into the history; a small note points to each one (Git LFS). Not exported are autosaves, stashes, reviews, signatures, run records and the list of locks. It needs Git on this computer. Alfred refuses a folder that has files in it, the project itself and a folder inside the project. If the export breaks in the middle, Alfred removes the unfinished copy. The result says where the repository is.

**Export as a research package (RO-Crate).** Select a version, press **Actions** and choose **Export as a research package (RO-Crate)**. Choose a new or empty folder. Alfred writes the files of that version and a file that describes them (`ro-crate-metadata.json`) into it. The same rules apply as for the Git export.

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
