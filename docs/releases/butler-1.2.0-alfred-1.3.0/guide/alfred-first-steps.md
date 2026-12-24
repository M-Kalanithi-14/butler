# Alfred: your first ten minutes

In this walkthrough you open a folder in Alfred and save a version. You see what changed. You get an old file back. You try an idea on a branch. Every button and message below is the real text of Alfred. The pictures show a small demo folder.

You need Alfred installed. See [Install](install.md). You do not need a terminal.

## 1. Start Alfred

Open Alfred from the Start menu. The first time, Alfred shows a short **guided tour**. It points at the main buttons, one at a time. Press **Next** to go on. Press **Skip tour** to close it, or **Remind me later** to see it at the next start. You can show it again at any time with **Show the tour again** in **Settings**.

![The guided tour. 1 the button that the tour points at, 2 the step number, 3 Back and Next, 4 Skip tour and Remind me later.](../img/tour.png "The guided tour points at the buttons one by one. Here it is step 11 of 18.")

## 2. Choose a folder

The first screen is **Folders**. It says **Welcome to Alfred**.

![The Folders screen. 1 Folder path, 2 Choose folder, 3 Open, 4 Create repository here, 5 Recent folders.](../img/welcome.png "The Folders screen. Type a path, or press Choose folder.")

Do one of these:

- Type the full path of your folder in **Folder path**. Give the full path, for example `D:\Work` on Windows or `/home/you/Work` on Linux and Mac. A short path is not accepted.
- Press **Choose folder...** and pick the folder in the window that opens.

Then press one button:

- **Open** if Butler or Alfred has already saved versions in this folder.
- **Create repository here** if the folder is new to Alfred. A [repository](words.md#repository) is a folder that Alfred watches. Your files are not changed.

After **Create repository here**, Alfred goes to **Changes** by itself. Every file in the folder is listed as **New**. The status bar at the bottom shows the folder. The branch is empty until you save the first version. Then it shows `main`.

If you press **Open** on a folder that has no repository, Alfred stays on **Folders**. It says: *This folder has no Butler project yet. To start one here, press "Create repository here".* Press **Create repository here** instead.

Folders that you opened before are listed under **Recent folders**. Click one to open it again.

## 3. See what changed

After you open a folder, Alfred shows **Changes**. This is the list of files that you added, edited or removed since your last saved version. The first time, every file is **New**. Later you also see **Changed**, **Removed**, **Renamed** and **Conflict**.

![The Changes screen. 1 a file label, 2 a changed file, 3 Save a version, 4 Send and Get, 5 Stash changes.](../img/changes.png "The Changes screen lists the files that differ from the last version.")

**Send (push)** and **Get (pull)** are grey. They are not ready yet. Point at one and a box says: *Remote sync is coming in a later version.*

![The box that says remote sync is coming.](../img/sync-soon.png "The box at the grey buttons.")

Click a file name to see exactly what changed. The part below, **What changed**, shows the difference.

## 4. Save your first version

First tell Alfred who you are. Each version carries your name.

1. Press **Settings**.
2. Type your name in **Author name**. Type your e-mail in **Author e-mail**.
3. Press **Save settings**. Alfred says **Settings saved.**
4. Press **Changes** again.

If you skip this, Alfred still saves. It uses your Windows user name, and the e-mail `unknown@localhost`. Versions that are already saved keep that name.

Now press **Save a version**. A small window opens.

1. Type a short message in **What changed? (message)**. For example: *First version*.
2. Leave **Reason for change (optional)** empty, unless your team asks for a reason.
3. Press **Save**.

![The Save a version window. 1 the message, 2 the reason, 3 Save, 4 Cancel.](../img/commit-dialog.png "The window for a new version.")

Alfred says **Saved a version.** The branch in the status bar now shows `main`. The list of changes says **Nothing has changed.** This means that nothing differs from your last version.

> **Tip:** A good message says what you did, in a few words. You will read it again in the list of versions.

## 5. Change a file and look at the change

Open one of your files in its own program, such as Word. Change it and save it there. Go back to Alfred. Open **Changes**. The file is listed as **Changed**. Click it.

You do not need to press a button to refresh. **Changes** looks again by itself when you come back to the Alfred window, and every few seconds while it is on screen.

![The What changed table. 1 Where, 2 Kind, 3 Before, 4 After, 5 Words.](../img/diff.png "A change in a text file: the words that changed are marked.")

The part **What changed** shows a table. It tells you **Where** the change is, its **Kind**, what it said **Before** and what it says **After**. **Before** is the text in the last saved version. **After** is the text in your file now. The column **Words** marks the words that changed. For a Word file, Alfred says which paragraph changed. For a spreadsheet, it says which row.

Save this change as a second version, as in step 4.

## 6. Read the history

Press **Versions**. This is the list of every saved version, newest first. Click a version to see what changed in it.

![The Versions screen. 1 the search box, 2 Show all branches, 3 the branch graph, 4 one version.](../img/versions.png "The Versions screen. The newest version is first.")

Under the list of versions, you see the files that the version you selected changed. Click a file to see what changed in it. A file that this version did not change is not in that list.

## 7. Get an old file back

Select the old version in **Versions**. Look under the list of versions. There is the list of files that this version changed. Select the file. Five buttons appear. Two of them get an old file back:

![The file buttons. 1 Save a copy of this version, 2 Go back to this version (replace), 3 Who changed this?, 4 Lock, 5 Unlock.](../img/versions-file-actions.png "The buttons for one file of a version.")

- **Save a copy of this version** puts the old file in a new folder next to your project. The new folder is named after your project, with the word *restored* and the id of the version. Your own files are not touched. This is the safe choice.
- **Go back to this version (replace)** puts the old file over the file in your folder. Alfred asks first: *Replace the file with the older version? Your current changes to it are lost.* Press OK only if you are sure.

> **Careful:** **Go back to this version (replace)** can lose work that you did not save as a version. Save a version first, or use **Save a copy of this version**.

## 8. Try an idea on a branch

A [branch](words.md#branch) is a separate line of work. Use one to try an idea without touching your main work.

Press **Branches**.

![The Branches screen. 1 Switch, 2 Merge into current, 3 New branch name, 4 Create from current version.](../img/branches.png "The Branches screen. The branch you are on is marked current.")

1. Type a name in **New branch name**. For example: `experiment`.
2. Press **Create from current version**. The new branch begins at the version you are on. Your files do not change.
3. Press **Switch** beside the new branch. Your files now match this branch.
4. Change a file, and save a version, as before.

To go back, press **Switch** beside `main`. Your files change back. The idea lives only on `experiment`.

If you like the idea, press **Merge into current** beside `experiment` while you are on `main`. A [merge](words.md#merge) brings the changes of one branch into another. Alfred shows the files that will change. Press **Start merge**.

![The Merge screen. 1 the files that will change, 2 Start merge.](../img/merge.png "The Merge screen lists the files that will change.")

Alfred says **Merge finished.** If both branches changed the same file, Alfred shows **Conflicting files**. Choose for each file, then press **Finish merge**. See [Alfred, screen by screen](alfred.md#branches-separate-lines-of-work).

If Alfred asks *Some files have uncommitted changes. Carry them to the other branch?* when you switch, it means that you have changes that are not saved. Press OK to take them along. Press Cancel to stop and save first.

## 9. Make Alfred yours

Press **Settings**.

![The Settings screen. 1 Theme, 2 Your details, 3 Save settings.](../img/settings.png "The Settings screen.")

- **Theme** chooses light, dark or black (OLED). **System** follows Windows.
- **Language** (bottom left of the window) chooses English, Tamil or Hindi. The change applies at once.
- **Author name** and **Author e-mail** are saved with each version that you make. You set them in step 4.

## What you have done

You opened a folder, saved versions, looked at a change, got a file back and tried a branch. These are the steps of daily work.

Next:

- [Alfred, screen by screen](alfred.md) explains every button and message.
- [How do I...?](how-do-i.md) answers common questions.
- If Alfred shows a message that you do not understand, see [When something goes wrong](problems.md).
