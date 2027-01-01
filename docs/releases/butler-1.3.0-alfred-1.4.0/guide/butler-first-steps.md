# Butler: your first ten minutes

In this walkthrough you make a small project and save versions of it. You see what changed. You try an idea on a branch. You get an old file back. Every answer on this page is what Butler really printed. Your ids and dates will differ.

You need Butler installed (see [Install](install.md)) and a terminal (see [The terminal in five minutes](terminal.md)).

## 1. Make a project folder

Make a folder named `project`. In the examples it lies in `C:\demo\project`. Follow these steps.

1. Open **File Explorer**. Open the drive **C:**.
2. Right-click in the empty space. Choose **New**, then **Folder**. Name it `demo`.
3. Open `demo`. Make a folder in it in the same way. Name it `project`.
4. Open `project`. Make two small files in it. Right-click, choose **New**, then **Text Document**. Name the first one `notes.md`. Name the second one `budget.csv`. Windows asks if you want to change the file name extension. Answer **Yes**.
5. Open `notes.md` in Notepad. Type the two lines below. Save the file.

```text
# Demo
First draft.
```

6. Open `budget.csv` in Notepad. Type these two lines. Save the file.

```text
item,cost
Paper,4
```

Any files will do. If you prefer another place, make the folder there. Then use your own path in place of `C:\demo\project` everywhere below.

Now open a terminal in the folder. This is the easy way.

1. In File Explorer, open the `project` folder.
2. Click the address bar at the top. It shows the path.
3. Type `powershell` and press Enter.

A blue window opens. It is already in your folder. You do not need `cd`. If you opened the terminal in another way, go to the folder with this line. Use your own path.

```console
cd C:\demo\project
```

## 2. Turn the folder into a repository

A [repository](words.md#repository) is a folder that Butler watches. Making one is called *initialising*. Your files stay where they are.

```console
butler init
```

```text
Made a repository in C:\demo\project
```

Butler made a hidden folder named `.butler`. The history will live there.

## 3. Tell Butler who you are

Butler writes your name with each version. Set it once. `--global` means: for your account, in every folder.

```console
butler config set user.name "Demo Author" --global
butler config set user.email demo@example.org --global
butler whoami
```

```text
Demo Author <demo@example.org>
device 85a5db9e952e7cb8e23483033f9dcd36
```

The device id is a code for this computer. It is made once.

If you skip this step, Butler still saves. It uses your Windows user name, and the e-mail `unknown@localhost`. Versions that are already saved keep that name.

## 4. See what waits to be saved

```console
butler status
```

```text
On branch main
A  budget.csv
A  notes.md
```

The letter `A` means *added*: the file is new to Butler. `main` is the name of your first [branch](words.md#branch). You will meet branches in step 10.

## 5. Save your first version

A [version](words.md#version) is a saved picture of the folder. Save one, with a [message](words.md#message) that says what it is.

```console
butler commit -m "First version"
```

```text
[1d72b5ca4031] 2 files, 6 new objects
```

The code in brackets is the **id** of the version. `6 new objects` counts the pieces that Butler stored. See [object](words.md#object). Butler calls saving a version a *commit*. Check the folder again:

```console
butler status
```

```text
On branch main
Nothing changed.
```

## 6. Change a file and look at the change

Open `notes.md` in any editor. Change it to this, and save it:

```text
# Demo
Second draft.
A new line.
```

Now ask what changed:

```console
butler status
butler diff
```

```text
On branch main
M  notes.md
```

```text
modified notes.md (text)
  ~ line=2-3 [lines]
      - First draft.
      + Second draft.
      + A new line.
```

`M` means *modified*. In the answer of `butler diff`, `line=2-3 [lines]` says where the change is. See [locator](words.md#locator). A line that starts with `-` was removed. A line that starts with `+` was added. For a Word or Excel file, Butler says "paragraph 2 changed" or "row 3 added".

## 7. Save the second version

```console
butler commit -m "Revise the notes"
```

```text
[187ccc20abaa] 2 files, 4 new objects
```

## 8. Read the history

```console
butler log
```

```text
187ccc20abaa (HEAD -> main) 2026-12-24 07:18 +0530 (just now) Demo Author Revise the notes
1d72b5ca4031 2026-12-24 07:18 +0530 (just now) Demo Author First version
```

The newest version is on top. `HEAD` is a name for the version that you are on now. `HEAD~1` is the one before it, and `HEAD~2` is two before.

## 9. Give a version a name

An id is hard to remember. A [milestone](words.md#milestone) is a name for a version.

```console
butler milestone draft-1 -m "Ready to share"
```

```text
Milestone draft-1 at 187ccc20abaa
```

From now on you can write `draft-1` wherever an id is wanted.

## 10. Try an idea on a branch

A branch is a separate line of work. Your files change to match the branch you are on. Make a branch, move to it, and change a file there.

```console
butler branch create experiment
butler switch experiment
```

```text
Made branch experiment at 187ccc20abaa
Switched to experiment
```

Add a line `An idea to try.` at the end of `notes.md`, then save it:

```console
butler commit -m "Try an idea"
```

```text
[2fdf008bc7dd] 2 files, 4 new objects
```

Go back to `main`. Open `notes.md`. The new line is gone, because `main` does not have it yet.

```console
butler switch main
```

```text
Switched to main
```

If you like the idea, bring it in. This is a [merge](words.md#merge).

```console
butler merge experiment
```

```text
Fast-forwarded to 2fdf008bc7dd
```

"Fast-forwarded" means that `main` had no changes of its own. So Butler only moved it ahead. If both branches had changed the same file, Butler would stop and ask you to choose. See [merge](commands.md#merge).

If you do not like the idea, do not merge. Switch to `main` and carry on. Delete the branch if you wish. See [branch delete](commands.md#branch-delete).

## 11. Get an old file back

Delete `notes.md` by mistake. `butler status` shows it:

```text
On branch main
D  notes.md
```

`D` means *deleted*. Get the file back from the last version:

```console
butler restore notes.md
```

```text
Restored 1 file(s)
```

To get the file as it was two versions ago, add `--rev`:

```console
butler restore notes.md --rev HEAD~2
```

```text
Restored 1 file(s)
```

The file now holds the text of the first version. Butler shows it as a change (`M`). Save it as a version if you want to keep it.

You cannot restore the file again from another version yet. The file now has a change that is not saved, so Butler refuses. Save a version first. Or add `--force`. With `--force`, the text that you just restored is lost, and so is any other unsaved change to that file.

> **Careful:** If you changed the file and did not save a version, Butler refuses. It says `file has changes that are not committed`. The option `--force` overwrites the file anyway, and your changes are lost. Use it only when you are sure. See [restore](commands.md#restore).

## What you have done

You made a repository, saved versions, read a difference, named a version, tried an idea on a branch, joined it, and got a file back. These are the steps of daily work.

Next:

- [How do I...?](how-do-i.md) answers common questions.
- [Every command](commands.md) lists every command and option.
- To make a copy of your history on a second drive, see [How do I make a copy on a second drive?](how-do-i.md#make-a-copy-on-a-second-drive).
