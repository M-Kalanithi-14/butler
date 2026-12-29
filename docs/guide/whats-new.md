# What is new

## Butler 1.3.0 and Alfred 1.4.0 (not yet published)

This is the first [Linux release](install.md#install-on-linux) of Butler and Alfred. Install Butler with `install.sh`, then run `butler install alfred` for the window. You can also use the Alfred AppImage. If you installed a Debian or RPM package, use your package manager to update it.

Butler commands that ask for confirmation now decline without a terminal unless you give `--yes`. Piping `y` no longer confirms a command.

Butler 1.3.0 and Alfred 1.4.0 repair the gaps in the clinical audit log. They cannot restore entries that earlier versions missed.

Open **Actions** beside an item, right-click it or press **Shift+F10**. The list tells you why a grey entry is unavailable. For example, the garden club can now do all this in Alfred:

- Leave `draft.tmp` out of saves and check the [rules](alfred.md#files-that-are-never-saved) in Settings.
- Give a version the milestone `fair-plan` or a tag. Start a branch there to try a new date. Rename it or delete it when you finish.
- [Send versions to a shared folder](alfred.md#shared-folders-send-and-get) on a USB drive. Copy the project to a second computer, then use **Get (pull)** for later changes. Removing the folder from the list keeps its files.
- Lock `plans/fair.txt` while you check the date. Find your lock in **Settings**, under **Project care**, and unlock it afterwards.
- Copy the `plans` folder or the whole version elsewhere. If you choose to replace files instead, read the list of unsaved changes first.
- In [Project care](alfred.md#project-care), run a quick or full check, preview a clean-up or export the history for a Git user. For just the fair plan and its description, export the version as a research package (RO-Crate).

The [guided tour](alfred-first-steps.md) shows where to start. Tamil and Hindi translations still need a native speaker's review.

## Repaired in Butler 1.2.1 and Alfred 1.3.1

These two versions repair two security faults. Please update. See [Update](install.md#update).

**Files outside your project or in the hidden `.butler` folder.**

- **What was wrong.** A saved version from a shared folder (`butler clone` or `butler pull`) or a project someone gave you could put files in either place. In older versions of Butler, `butler pull` could also replace existing files there. These files could start a program you had not chosen.
- **What happens now.** Butler and Alfred check the paths before they write or remove your files. If one path is harmful, they stop and name it. Your working files, branches and tags stay as they were. After a refused `butler pull`, the data (packs) and names already fetched from the shared folder stay in `.butler`.
- **What you still have to do.** Files that came in earlier stay. If you used a shared folder or a project folder that you do not trust, look for files that you do not know beside and above your project folder. Do not open them.

**Programs used to compare files.**

- **What was wrong.** Comparing files could start a program you had not chosen.
- **What happens now.** Butler and Alfred ignore the project's choice of program for PDF text. You can [choose the program in your own settings](commands.md#config-set). Approval of a project's extra comparison program (an adapter) now covers every file in its folder.
- **What you still have to do.** If you compared files in a project you do not trust before updating, run a virus check on your computer. Old adapter approvals no longer count. If you use a project adapter, check its files before you [approve it again](commands.md#adapters-trust). Even after updating, only use projects and shared folders from people you know and trust.

**Update checks.** Butler and Alfred ignore `update.auto_check` in a project's settings. Choose [how to check for updates](install.md#the-four-choices) in your own settings.

## New in Butler 1.2.0 and Alfred 1.3.0

The rest of this page lists what was new in Butler 1.2.0 and Alfred 1.3.0, compared with Butler 1.1.0 and Alfred 1.2.2. Each item says where to read more. Alfred and Butler have the same features in this release, so the two lists match.

## New in both programs

- **Search the history.** Find a word in every version, also inside Word, Excel and PowerPoint files. Butler: [`search`](commands.md#search). Alfred: **Text to find** in [Versions](alfred.md#versions-the-history).
- **Who changed this?** See which version and person last changed each line, row or paragraph. Butler: [`blame`](commands.md#blame). Alfred: **Who changed this?** in the **Actions** list of a file.
- **Undo a version.** Make a new version that undoes an older one. Nothing is deleted. Butler: [`revert`](commands.md#revert). Alfred: **Revert this version** in the **Actions** list of a version.
- **Copy one change.** Take one version from another branch onto yours. Butler: [`pick`](commands.md#pick). Alfred: **Copy this change to the current branch** in the **Actions** list of a version.
- **Put changes aside.** Butler: [`stash`](commands.md#stash). Alfred: **Stash changes**, and **Restore stashed changes** in the **Actions** list of a stash.
- **Edit the last message.** Butler: [`commit --amend`](commands.md#commit). Alfred: **Edit last message** in the **Actions** list of a version. It is refused once the version is shared, reviewed or signed.
- **A merge screen in Alfred.** Alfred shows the files that will change, and helps you choose for each conflict. See [Merge](alfred.md#merge). Butler has [`merge`](commands.md#merge) and [`resolve`](commands.md#resolve). `resolve --keep mine` or `--keep theirs` takes one side whole.
- **The branch graph.** Alfred draws each version as a dot and each branch as a coloured line, beside the list of versions. Butler draws the same picture as a PNG file with [`graph`](commands.md#graph).
- **Automatic saves.** Safety copies while you work. They stay on your computer, they are never sent, and they stay after you save a version. Butler: [`watch`](commands.md#watch) and [`autosaves`](commands.md#autosaves). Alfred: **Autosave while I work** in [Settings](alfred.md#autosave-while-i-work), and the **Autosaves** list in Versions.
- **Old automatic saves are removed.** After 30 days by default. You can change the number of days from 1 to 3650, or turn the removal off. Butler: `retention.autosave_days` and `retention.enabled` in [`config`](commands.md#config). Alfred: [Old automatic saves](alfred.md#old-automatic-saves).
- **Update choices.** You choose: never check, tell me, download then tell me, or download and install. See [Install and update](install.md#update).
- **Time in brackets.** Each date shows how long ago it was, for example *2 hours ago*.
- **Safe folder changes.** A command that changes your folder checks for files that other programs have open. It writes, then removes, and puts everything back if a step fails. After a power cut, Butler and Alfred offer to put the folder back. Butler: [`recover`](commands.md#recover). Alfred: the banner *was stopped part-way*. See [A step was stopped](problems.md#a-step-was-stopped).
- **Links.** Symbolic links are saved and written back as links. On Windows this needs Developer Mode. See [Use links in your folder](how-do-i.md#use-links-in-your-folder).
- **A guide for beginners.** This guide was rewritten. It has a page for each program, a page of tasks and a page of words.
- **Ask a question or share feedback.** One link replaces the old *Send feedback*. It opens a Google Form. Questions get a reply by e-mail.

## New in Butler 1.2.0

- **An installer with a window.** `Butler_<version>_x64-setup.exe` installs Butler for everyone or only for you, and adds it to PATH. See [Install and update](install.md#install-butler-with-the-setup).
- **One line in PowerShell.** On Windows, one line installs Butler for you only, with no administrator rights. Add `-Alfred` to install Alfred too. The same line updates it. See [Install with one line in PowerShell](install.md#install-with-one-line-in-powershell).
- **The Explorer menu.** [`butler shell install`](commands.md#shell) adds Butler to the right-click menu.
- **`butler update --check`** says whether a newer version exists. `--yes` installs without asking, and `--force` replaces a file that Scoop or winget installed.
- **`butler path`** adds Butler to PATH, removes it, and restores the old PATH from a backup. The setup uses it.

## New in Alfred 1.3.0

- **A guided tour.** On the first start, Alfred points at the main buttons, one at a time. You can show it again from **Settings** or **About**.
- **A fresher look.** A clear menu, one main action per screen, a short hint under each title, and helpful text when a list is empty. Light, dark and black (OLED).
- **Languages.** English, Tamil and Hindi, in this order. Tamil and Hindi are not yet checked by a native speaker, and Alfred warns you when you choose them.
- **The File Explorer menu** can be added in **Settings**.
- **Closing during a step.** If you close Alfred while it saves, it finishes the step first.
- `butler remote add` now refuses the project itself, a folder inside it and a folder that holds `.butler` (a project of somebody).

## Repaired

- **Alfred asks, and waits for your answer.** This was repaired in Alfred 1.2.2.
- **Folders of other systems.** Butler no longer saves or writes `.git`, `.hg` or `.svn` folders. See [A Butler folder inside a Git folder](problems.md#a-butler-folder-inside-a-git-folder).
- **Names that differ only in letter case** are refused. See [Two names that differ only in letter case](problems.md#two-names-that-differ-only-in-letter-case).
- **An empty message is refused.** `butler commit --amend` now names the changed files that go into the version.
- **Correction for Butler 1.2.0.** `butler clone` and `butler pull` left out files in `.git`, `.hg` and `.svn`. They did not stop a shared folder from placing files outside your project or in `.butler`. Butler 1.2.1 adds checks for those paths.
- **Clean-up is safer.** `butler gc` stops and deletes nothing when it cannot read the list of branches.
- **Alfred saves only to the branch that it shows.** If another window or a command changed the branch, Alfred tells you first and keeps your message.
- **Locks on Linux and macOS.** `butler lock` gave write permission to all users of the computer. Now only you get it.

## Known limits

- The clinical check of personal data reads only certain DICOM header fields and the column names of CSV files. It does not read Word, Excel or PDF files.
- The installers are not code-signed.
