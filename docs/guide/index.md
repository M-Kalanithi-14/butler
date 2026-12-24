# Butler and Alfred for beginners

Butler keeps a history of a folder. Every time you save a version, it remembers exactly what the files looked like, so you can see what changed and go back if you need to. It works for any kind of file, but it understands common formats well: a Word document is compared by paragraph, a spreadsheet export by row, and a photo by its picture rather than its bytes.

You do not need to know anything about version control to start. This guide explains the ideas in plain words, then shows you each part of the tool.

## Two programs, one engine

- **Butler** is the engine and the command line. You type commands such as `butler commit`. It is the program that does the work.
- **Alfred** is the desktop window. It does the same things as Butler, with buttons instead of typed commands, and it can be used in English, Hindi or Tamil.

Alfred and Butler read the same folder history, so what you save in one shows up in the other.

## Install

Download both from the release pages: [Butler 1.1.0](https://github.com/M-Kalanithi-14/butler/releases/tag/v1.1.0) and [Alfred 1.2.2](https://github.com/M-Kalanithi-14/butler/releases/tag/alfred-v1.2.2). The files are for Windows, 64-bit.

| You want | Download | What to do |
| --- | --- | --- |
| The window | `Alfred_1.2.2_x64-setup.exe` | Run it and follow the steps. Start Alfred from the Start menu. |
| The command line | `butler-1.1.0-windows-x64.exe` | Rename it to `butler.exe` and put it in a folder on your PATH, or in a folder you open in a terminal. |
| A check of the files | `SHA256SUMS.txt` | It is on each release page. Compare the sum of your download with the one in this file. |

**Windows may warn you.** The installers are not code-signed yet, so Windows SmartScreen can show "Windows protected your PC". Check the SHA-256 sum first. If the sum matches the file in `SHA256SUMS.txt`, choose **More info** and then **Run anyway**.

To check a sum in PowerShell, run `Get-FileHash .\Alfred_1.2.2_x64-setup.exe -Algorithm SHA256` in the folder where you saved the file.

To check that the command line works, open a terminal and run:

```console
butler --version
```

You should see `butler 1.1.0`.

## The ideas in plain words

**Folder.** The normal folder on your computer that holds your files, such as `C:\demo\project`.

**Repository.** A folder that Butler watches. Butler stores its history in a hidden folder called `.butler` inside it. Making one is called *initialising* a repository. Your files stay where they are.

**Version.** A saved picture of the folder at one moment, with a short message such as "First draft of methods". Each version has an id, a short code such as `8df04a36ac63`, that you can use to refer to it. Butler calls saving a version a *commit*.

**Changes.** The files that differ from the last version. You see them before you save. Alfred lists them under **Changes**.

**Diff.** A comparison of two versions, or of a version and your current files. A diff names what changed in a way that fits the file: "paragraph 2 changed" in a Word file, "row 3 added" in a spreadsheet export.

**Branch.** A separate line of work. Use one to try a new idea, such as a second draft or a different analysis, without touching the main line. You can switch between branches. Your files change to match the branch you are on.

**Milestone.** A version with a name you can remember, such as `draft-1` or `submitted`. It is a bookmark on a version. Milestones are useful for the versions other people will read.

**Lock.** A note that says "I am editing this file". Other people who look at the file see the lock. A lock does not stop anyone, but it stops a surprise: two people editing one Word file at the same time.

**Remote.** Another folder where you keep a copy of your versions, such as a backup drive or a folder in a cloud app. You send versions to it with `push` and get versions from it with `pull`. Butler only copies files there; no server is needed.

**Autosave.** While the `butler watch` command runs in a terminal, Butler saves your work by itself after you stop typing for a while. The saves go on a hidden branch. Only the command line makes them: Alfred can neither make nor show them. Your next normal save, in the command line or in Alfred, removes the autosaves of that branch, so run `butler squash-autosave` first if you want to keep them as one version. The clinical profile refuses autosave.

**Review.** A note from someone else about a version: they can approve it, comment on it or ask for changes. Reviews are recorded with the version.

## Where to go next

- [First steps](first-steps.html) walks through a first project in about ten minutes.
- [Every command](commands.html) lists every `butler` command and option, each with an example.
- [Alfred, screen by screen](alfred.html) explains each part of the window.

> **Note:** Which file types Butler reads inside, and how each kind of file is saved: see [File types](https://m-kalanithi-14.github.io/butler/file-types/).
