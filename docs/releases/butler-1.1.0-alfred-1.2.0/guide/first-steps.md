# First steps: a ten-minute walkthrough

This walkthrough makes a small project, saves it, changes it, looks at the changes and goes back to an earlier version. It uses the command line, and each step has the same effect in Alfred. Open a terminal, such as Windows Terminal or PowerShell, and follow the steps in order.

The example uses a folder called `C:\demo\my-project`. Use any folder you like. The ids and dates you see will differ from the ones shown here.

## 1. Make a project folder

```console
mkdir C:\demo\my-project
cd C:\demo\my-project
```

Put two files in it. In PowerShell you can type this:

```console
"Methods draft." | Set-Content notes.txt
"id,mass_g`n1,4.8" | Set-Content samples.csv
```

## 2. Turn the folder into a repository

```console
butler init
```

```text
Made a repository in C:\demo\my-project
```

Butler made a hidden `.butler` folder. Your two files are untouched.

## 3. Tell Butler who you are

Every version records an author. Set your name and e-mail once per repository:

```console
butler config set user.name "Demo Author"
butler config set user.email "demo@example.org"
```

## 4. See what is waiting to be saved

```console
butler status
```

```text
On branch main
A  notes.txt
A  samples.csv
```

`A` means added: the files are new and Butler has not saved them yet. The letters you will see most are `M` (modified), `D` (deleted), and `!` (ignored, see [Every command](commands.html#status)).

## 5. Save your first version

```console
butler commit -m "First draft of methods"
```

```text
[eb4065af253f] 2 files, 6 new objects
```

The short code in brackets is the version id. The message is what you will read later to know what the version is.

## 6. Name the version

A name is easier to remember than an id:

```console
butler milestone draft-1 -m "sent to supervisor"
```

```text
Milestone draft-1 at eb4065af253f
```

## 7. Change the files

```console
"Methods draft, revised." | Set-Content notes.txt
"id,mass_g`n1,4.8`n2,5.1" | Set-Content samples.csv
butler status
```

```text
On branch main
M  notes.txt
M  samples.csv
```

## 8. Look at the changes before you save them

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

The diff says which line changed and which row was added. A spreadsheet export is compared by row, not by character.

## 9. Save the second version

```console
butler commit -m "Revise storage conditions"
```

```text
[64360dfca14e] 2 files, 6 new objects
```

## 10. Read the history

```console
butler log -n 5
```

```text
64360dfca14e (HEAD -> main) 2026-12-21 21:17 +0530 Demo Author Revise storage conditions
eb4065af253f (milestone: draft-1) 2026-12-21 21:17 +0530 Demo Author First draft of methods
```

`HEAD` is the version you are on now. The milestone `draft-1` is the first version.

## 11. Try an idea on a branch

A branch lets you try something without changing the main line:

```console
butler branch create draft-2
butler switch draft-2
butler switch main
```

```text
Made branch draft-2 at 64360dfca14e
Switched to draft-2
Switched to main
```

`branch create` makes the branch. `switch` moves your files to it. The main line is unchanged.

## 12. Go back to an earlier version

Get the first draft of `notes.txt` into a separate folder, so your current work stays as it is:

```console
butler restore notes.txt --rev HEAD~1 --to C:\demo\restored
```

```text
Restored 1 file(s)
```

`HEAD~1` means one version before `HEAD`. You can also use a milestone name, such as `draft-1`.

To put the old version back in your own folder, you must first save or discard your current changes. Butler refuses otherwise:

```text
error: ...\notes.txt: file has changes that are not committed; commit them, or use --force to overwrite
```

Save first, or add `--force` if you are sure you want to lose the changes in that file.

## Where to go next

You now know the main loop: change, check, save, read, go back. Next:

- Use [Every command](commands.html) to look up any option.
- Use [Alfred, screen by screen](alfred.html) if you prefer buttons to typed commands.
- Read the ideas again on the [start page](index.html) when a word is unfamiliar.
