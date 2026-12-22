# Alfred, screen by screen

Alfred is the desktop window for Butler. It does the same work as the command line, with buttons instead of typed commands. This page goes through each screen and control, in the order you will meet them.

## The layout

Alfred has a narrow column of buttons on the left and a main area on the right.

- **Folders** is the start screen. It opens a folder or makes a repository.
- **Changes** lists the files that differ from the last version, and holds the buttons to save, send and get versions.
- **Versions** shows the history and the reviews.
- **Branches** lists the lines of work in the folder.
- **Settings** holds the theme and your author details.
- **About** shows the versions of Alfred and Butler and the licence.

At the bottom of the column is a **Language** menu. Alfred is available in English, Hindi and Tamil. Changing it changes every label at once.

The three screens about one folder (**Changes**, **Versions**, **Branches**) need a folder to be open first. That is the first thing to do.

## Folders: open or make a repository

![Alfred welcome screen](../img/welcome.png)

**Welcome to Alfred** is the first screen.

| Control | What it does |
| --- | --- |
| **Folder path** | Type or paste the folder you want, such as `C:\demo\my-project`. |
| **Choose folder...** | Opens the Windows folder picker and puts the folder in the path box. |
| **Open** | Opens the folder. It must already be a repository. |
| **Create repository here** | Turns the folder in the path box into a repository. Your files are not changed. Use this the first time you work on a folder. |
| **Recent folders** | The folders you opened before. Click one to open it. |

If a folder is not yet a repository, **Open** tells you so, and **Create repository here** is the next step.

## Changes: what you have edited

![Alfred changes screen](../img/changes.png)

**Changes** lists every file that is new, changed, removed or in conflict since the last version. Each file has a small icon for its type, and a word that says its state:

| Word | Meaning |
| --- | --- |
| **New** | Added since the last version. |
| **Changed** | Edited since the last version. |
| **Removed** | Deleted since the last version. |
| **Conflict** | Both sides of a merge changed it. You fix it by hand. |

When nothing has changed, the screen says **Nothing has changed.**

Click a file to see its changes in **What changed**, further down the same screen (see [Diff](#diff-what-changed)).

The buttons at the bottom:

| Button | What it does |
| --- | --- |
| **Save a version** | Opens the save dialog (see the next section). |
| **Send (push)** | Greyed out in this version of Alfred. Sending versions to a remote folder from Alfred is coming in a later version; the **?** next to it says so. Until then use `butler push` in the command line. |
| **Get (pull)** | Greyed out for the same reason. Use `butler pull` in the command line. |

### Save a version

**Save a version** opens a small dialog.

| Field or button | What it does |
| --- | --- |
| **What changed? (message)** | Required. Say what the version is about, in a short sentence. |
| **Reason for change (optional)** | Why the change was made. In the clinical profile this is required. |
| **Save** | Saves the version and closes the dialog. |
| **Cancel** | Closes the dialog and saves nothing. |

After saving, the file list is empty again and the new version is at the top of **Versions**.

## Versions: the history

![Alfred versions screen](../img/versions.png)

**Versions** lists the newest 100 saved versions, newest first. Each line shows the message, then in brackets the names of the branch or milestone on it and the number of reviews, then the author and the date. The version you clicked is highlighted.

Click a version to show the files it changed. The files appear in the **What changed** section on the same screen.

> **Known problem in Alfred 1.2.0.** Clicking a version in the timeline opens the version just older than it. "Go back to this version" can then restore the wrong version. Nothing is lost: every version stays in history. This is fixed in Alfred 1.2.1. Update Alfred. Until then, do not use **Go back to this version (replace)**; use `butler restore` in the command line instead (see [Every command](commands.html#restore)).

### Automatic saves

Alfred does not make automatic saves and does not list them. Only the `butler watch` command makes them, on a hidden branch, and only the command line can use them.

Saving a version, in Alfred or in the command line, removes the automatic saves of that branch. If you want to keep them, run `butler squash-autosave` in the command line before you save. It turns them into one normal version. See [Every command](commands.html#squash-autosave). The clinical profile refuses automatic saves.

### Reviews

**Reviews** sits below the versions. It shows all reviews until you click a version, and then the reviews of that version, or **No reviews yet.** if there are none. The buttons below appear only after you have clicked a version.

To review a version, first write a **Message**, then press one of the buttons:

| Button | What it does |
| --- | --- |
| **Ask for review** | Asks someone to review this version. |
| **Approve** | Approves this version. The approval is recorded with your name. |
| **Add comment** | Adds a comment without a verdict. |
| **Ask for changes** | Adds a comment that asks for changes. |

## Diff: what changed

Select a file in **Changes** or **Versions** to open its **What changed** section.

![Alfred diff view](../img/diff.png)

The section has these parts:

- **The file list** shows the files the selected version changed.
- **The preview** shows the changes in a way that fits the file: paragraphs for a Word file, rows for a spreadsheet export. The preview cannot change your files.
- **History of this file** lists the earlier versions of the file you selected, so you can see how it developed.

The buttons above the file list work on the selected file. The first two appear only when you picked the file from a version, not from **Changes**:

| Button | What it does |
| --- | --- |
| **Save a copy of this version** | Saves a copy of this file from this version in a new folder next to your project, named after your project folder followed by `restored` and the start of the version id, and leaves your own file as it is. Use it when you want to keep the old version next to the new one. |
| **Go back to this version (replace)** | Replaces your file with the version you selected. Alfred asks first: *Replace the file with the older version? Your current changes to it are lost.* |
| **Lock** | Marks the file as being edited by you, so others see it is taken. |
| **Unlock** | Releases your lock. |

Do not use **Go back to this version (replace)** unless you are sure. If you want to keep your current changes, use **Save a copy of this version** first, or save a version before you go back.

## Branches: separate lines of work

![Alfred branches screen](../img/branches.png)

**Branches** lists the lines of work in the folder. The branch you are on is marked **current**. If the folder has none yet, the screen says **This folder has no branches yet.**

Each branch that you are not on has two buttons:

| Button | What it does |
| --- | --- |
| **Switch** | Moves your files to this branch. |
| **Merge into current** | Brings this branch into the one you are on. If both changed the same part of a file, Alfred shows the conflicts under **Conflicts in:**. Fix them, then save a version. |

To start a new line of work, type a name in **New branch name** and press **Create from current version**. The new branch begins at the version you are on, and it does not change your files.

If you switch while some files have changes that are not saved, Alfred asks: *Some files have uncommitted changes. Carry them to the other branch?* Press OK to take the changes along, or Cancel to stop and save first.

## Settings

![Alfred settings screen](../img/settings.png)

| Control | What it does |
| --- | --- |
| **Theme** | **System** follows Windows. **Light** and **Dark** always use that theme. **Black (OLED)** uses true black, which saves power on OLED screens. Your choice and your language are remembered after a restart. |
| **Author name** | Your name. Every version you save records it. |
| **Author e-mail** | Your e-mail address, recorded with each version. |
| **Save settings** | Saves the name and e-mail. Change them before you save versions. |

The dark theme looks like this:

![Alfred in the dark theme](../img/dark.png)

The black (OLED) theme:

![Alfred in the black OLED theme](../img/oled.png)

## Updates

Alfred can look for a newer version and install it. The controls are in **Settings**, under **Updates**.

| Control | What it does |
| --- | --- |
| **Check for updates automatically** | On by default. Each time Alfred opens, it checks once. When a newer version exists, a quiet banner at the top offers it. The banner has two buttons: **Download and install**, and **Later**, which hides it. It comes back on the next start while the update is still there. Switch this off and Alfred stops checking. The same setting is used by Butler. |
| **Check now** | Checks at once. It shows the new version and its release notes, or says that Alfred is up to date. |
| **Download and install** | Appears when a newer version exists. Nothing is downloaded or installed until you click it. A progress bar shows the download, and Alfred restarts when the new version is in place. |

Alfred installs only a file signed by the Butler release key, and it checks the file's SHA-256 checksum as well. If either check fails, nothing is installed, the installed version stays as it is, and the status line says what went wrong.

A check sends only a request for a small update file on the project's website. It sends no identifiers and no usage data. The update file is downloaded only after you click **Download and install**.

## About

**About** shows the version of Alfred and the version of Butler it uses. It also shows the licence, MIT OR Apache-2.0, and a link to the project page on GitHub.

## Tips for a first week

- Save a version at the end of each working session, with a message you would understand in a year.
- Before you go back to an older version, save a copy of your current file first.
- If you are not sure what a button does, read its label again on this page, then try it on a copy of your folder.
