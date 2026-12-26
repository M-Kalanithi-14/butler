# Words explained

This page explains the special words of the guide, in alphabetical order. In other pages, the first use of a word links here.

## Adapter

A small part of Butler that knows how to read one kind of file, such as Word or CSV. It lets Butler say "paragraph 2 changed" and not only "the file changed". See [adapters](commands.md#adapters).

## Audit log

A record of important actions that cannot be changed afterwards without being noticed. It is used in the clinical profile. See [audit](commands.md#audit).

## Autosave

A safety copy that the program makes while you work. It is not a version. It stays on your computer and is never sent. Old autosaves are removed after a number of days (30 by default). See [Turn on automatic saves](how-do-i.md#turn-on-automatic-saves).

## Blame

A list that shows, for each line, row or paragraph of a file, which version changed it last and who made it. See [blame](commands.md#blame).

## Branch

A separate line of work. You use one to try an idea without touching your main work. The first branch is called `main`. Your files change to match the branch you are on.

## Change

A difference between your files now and your last version. You see the changes before you save.

## Chunk

A small piece of a file. Butler cuts a file into chunks. It stores a chunk only once. When a file changes a little, most chunks stay the same. `0% of chunks reused` means that all chunks are new.

## Clinical profile

A set of stricter rules for work with data about patients. It asks for a reason with every change, keeps an audit log, and checks for personal data before it saves. The check can read certain DICOM header fields, and the column names of CSV files that you marked. It cannot read Word, Excel or PDF files. See [profile](commands.md#profile).

## Clone

To make a working copy from a remote folder. A clone makes one local branch: the one that was current in the remote. See [clone](commands.md#clone).

## Command

A word that you type in the terminal, to tell a program what to do, such as `commit`. See [The terminal in five minutes](terminal.md).

## Commit

The Butler word for saving a version. Alfred says **Save a version**.

## Conflict

A problem in a merge: both branches changed the same part of the same file. You must choose which text to keep.

## Developer Mode

A setting of Windows that lets ordinary accounts make links. Butler needs it to write links on Windows. You find it in Windows Settings, under *For developers*.

## Diff

A comparison of two versions, or of a version and your current files. It says what changed, in a way that fits the file.

## Folder

The place on your computer that holds your files. Also called a directory.

## HEAD

A name for the version that you are on now. `HEAD~1` is the one before it.

## Id

A short code of a version, such as `1d72b5ca4031`. You can use it to name the version. You need at least 8 characters in some commands.

## Link

A file that points to another file. Butler saves a link as its target text and never reads or writes through it. Also called a symbolic link or symlink.

## Locator

The place of a change in a file. `line=2-3 [lines]` means lines 2 to 3 of a text file. `row=2` is a row of a table. `p=3` is paragraph 3. The word in square brackets is the kind of change.

## Lock

A note that says "I am editing this file". It does not stop anyone. It only shows the others. Word, Excel and PowerPoint files are read-only on your computer until you lock them.

## Merge

To join the changes of one branch into another. If both changed the same file, you have a [conflict](#conflict).

## Message

The short note that you write when you save a version. It says what you did.

## Milestone

A name for a version, such as `draft-1`. Use it for the versions that others will read. A milestone and a [tag](#tag) are made in the same way. `butler log` shows them as `milestone: name` and `tag: name`. Use milestones for your own marks. Use tags for names that you want to hand on, for example to Git.

## Object

One stored piece of your history. Files, versions and folder lists are stored as objects. `2 files, 6 new objects` means that 6 new pieces were stored. This is not the number of files.

## Option

A word that starts with a dash, such as `--force`, after a command. It changes how the command works.

## PATH

The list of folders where Windows looks for a program when you type its name in a terminal. The Butler setup adds its folder to PATH.

## Profile

A set of rules for a repository. The only other profile besides the usual one is the [clinical profile](#clinical-profile).

## Proxy

A plain-text copy of a file, such as a PDF or a Word file, that Butler makes so it can compare the text. Alfred says **Via proxy** when it compared this copy.

## Pull

To get the versions of others from a remote. Alfred has this button, but it is switched off. Butler has `butler pull`.

## Push

To send your versions to a remote. Alfred has this button, but it is switched off. Butler has `butler push`.

## Recover

To put the folder back after a step was stopped part-way, for example by a power cut. See [A step was stopped](problems.md#a-step-was-stopped).

## Remote

A folder in another place, such as a second drive, where you keep a copy of your versions. It is a plain folder. No server is needed.

## Repository

A folder that Butler watches. Butler keeps its history in a hidden folder named `.butler` inside it. Your own files stay where they are.

## Retention

How long old autosaves are kept before they are removed.

## Review

A note from a person about a version: they can approve it, comment, or ask for changes. It is recorded with the version.

## SHA-256

A short code that belongs to one exact file. If one byte of the file changes, the code changes. You compare it with the code on the website, to check the download. See [Check the download](install.md#check-the-download-optional).

## Signature

A proof that a file or a version came from the owner of a key. The update files are signed. Butler and Alfred install an update only if the signature is right.

## Stash

Changes that you put aside, so the folder is back at the last version. You can bring them back later.

## Tag

A plain name for a version. It is like a [milestone](#milestone). It may have a note. `butler log` shows it as `tag: name`. Reviews work on both.

## Terminal

A window where you type commands. On Windows, it is PowerShell. See [The terminal in five minutes](terminal.md).

## Update mode

What the program does about a new version: never check, tell you, download, or download and install. See [Install and update](install.md#update).

## Version

A saved picture of the folder at one moment. It has a message and an id.

## Winget and Scoop

Programs that install other programs on Windows. If one of them installed Butler or Alfred, it must also update them.
