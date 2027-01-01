# Alfred: your first ten minutes

In this walkthrough you open a folder in Alfred and save a version. You see what changed. You get an old file back. You try an idea on a branch. Every button and message below is the real text of Alfred. The pictures show a small demo folder.

You need Alfred installed. See [Install](install.md). You do not need a terminal.

## 1. Start Alfred

Open Alfred from the Start menu. The first time, Alfred shows a short **guided tour**. It points at the main buttons, one at a time. Press **Next** to go on. Press **Skip tour** to close it, or **Remind me later** to see it at the next start. You can show it again at any time with **Show the tour again** in **Settings**.

![The guided tour. 1 the button that the tour points at, 2 the step number, 3 Back and Next, 4 Skip tour and Remind me later.](../img/tour.png "The guided tour points at the buttons one by one. Here it is step 11 of 24.")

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

**Send (push)** and **Get (pull)** are grey until you add a shared folder. Point at one and a box tells you where to add it. See [Shared folders: send and get](alfred.md#shared-folders-send-and-get).

![The box at the grey buttons.](../img/sync-soon.png "The box at the grey buttons.")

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

Select the old version in **Versions**. Look under the list of versions. There is the list of files that this version changed. Select the file. Press **Actions** to open its list. Two entries get an old file back:

![The buttons for one file of a version. The Actions button of the file.](../img/versions-file-actions.png "The buttons for one file of a version.")

- **Save a copy of this version** puts the old file in a new folder next to your project. The new folder is named after your project, with the word *restored* and the id of the version. Your own files are not touched. This is the safe choice.
- **Go back to this version (replace)** puts the old file over the file in your folder. Alfred asks first: *Replace the file with the older version? Your current changes to it are lost.* Press OK only if you are sure.

> **Careful:** **Go back to this version (replace)** can lose work that you did not save as a version. Save a version first, or use **Save a copy of this version**.

## 8. Try an idea on a branch

A [branch](words.md#branch) is a separate line of work. Use one to try an idea without touching your main work.

Press **Branches**.

![The Branches screen. 1 Actions for experiment, 2 New branch name, 3 Create from current version.](../img/branches.png "The Branches screen. The branch you are on is marked current.")

1. Type a name in **New branch name**. For example: `experiment`.
2. Press **Create from current version**. The new branch begins at the version you are on. Your files do not change.
3. Open **Actions** beside the new branch and choose **Switch to this branch**. Your files now match this branch.
4. Change a file, and save a version, as before.

To go back, open **Actions** beside `main` and choose **Switch to this branch**. Your files change back. The idea lives only on `experiment`.

If you like the idea, open **Actions** beside `experiment` while you are on `main` and choose **Merge into the current branch**. A [merge](words.md#merge) brings the changes of one branch into another. Alfred shows the files that will change. Press **Start merge**.

![The Merge screen. 1 the files that will change, 2 Start merge.](../img/merge.png "The Merge screen lists the files that will change.")

Alfred says **Merge finished.** If both branches changed the same file, Alfred shows **Conflicting files**. Choose for each file, then press **Finish merge**. See [Alfred, screen by screen](alfred.md#branches-separate-lines-of-work).

If Alfred asks *Some files have uncommitted changes. Carry them to the other branch?* when you switch, it means that you have changes that are not saved. Press OK to take them along. Press Cancel to stop and save first.

## 9. Make Alfred yours

Press **Settings**.

![The Settings screen. 1 Theme, 2 Your details, 3 Save settings.](../img/settings.png "The Settings screen.")

- **Theme** chooses light, dark or black (OLED). **System** follows Windows.
- **Language** (bottom left of the window) chooses English, Tamil or Hindi. The change applies at once.
- **Author name** and **Author e-mail** are saved with each version that you make. You set them in step 4.

## 10. Share the garden club plan

Try these steps with a practice folder. You can right-click an item or press **Shift+F10** instead of opening **Actions**.

1. In **Changes**, right-click a new `draft.tmp` and choose **Never save files of this type**. In **Settings**, check the [rules and ignored files](alfred.md#files-that-are-never-saved).
2. In **Versions**, open **Actions** on the plan and choose **Name this version**. Try `fair-plan` as a milestone, or use a tag for a short label. Remove the name through its own **Actions**. To try a different date, choose **New branch from this version**. Rename or delete the trial branch through its **Actions** after keeping any work you need.
3. Add a trusted USB folder in **Shared folders**. In **Changes**, press **Send (push)**. On the second computer, use **Copy a shared folder to this computer** in **Folders** with an empty destination. Use **Get (pull)** for later changes. Removing a shared folder from the list does not erase it.
4. Before editing `plans/fair.txt`, choose **Lock** in the file's **Actions**. Look under **Settings**, **Project care**, **Locks**. Choose **Unlock** from your lock's **Actions** when done.
5. Need yesterday's plan? [Copy the folder or the whole version](alfred.md#restore-a-folder-or-a-whole-version) elsewhere first. Replacing files can lose unsaved work.
6. In [Project care](alfred.md#project-care), try **Quick check** or **Full check**. Preview **Free disk space** and cancel to leave everything alone. Export the history for a Git user here, or use a version's **Actions** to export just that version as a research package (RO-Crate).

## What you have done

You opened a folder, saved versions, looked at a change, got a file back and tried a branch. These are the steps of daily work.

Next:

- [Alfred, screen by screen](alfred.md) explains every button and message.
- [How do I...?](how-do-i.md) answers common questions.
- If Alfred shows a message that you do not understand, see [When something goes wrong](problems.md).
