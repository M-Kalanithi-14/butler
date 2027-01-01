# The terminal in five minutes

You need the terminal only for Butler. If you use Alfred, you can skip this page.

A [terminal](words.md#terminal) is a window where you type a [command](words.md#command) and press Enter. The computer runs the command and writes the answer in the same window. This page shows the five things that you need.

## 1. Open a terminal

On Windows:

<!-- steps -->

1. Press the Windows key.
2. Type `PowerShell`.
3. Press Enter.

A window opens. It shows a line that ends with a `>` sign. This line is the **prompt**. It means: the computer is ready for a command. It also shows the folder that you are in, such as `C:\Users\Asha>`.

A faster way: open the folder in File Explorer, click the address bar, type `powershell` and press Enter. The terminal opens in that folder.

On Linux, press the key combination of your system for the terminal, often Ctrl+Alt+T.

## 2. See where you are

The terminal is always "in" one folder. Commands act on that folder. To see what is in it, type this and press Enter:

```console
dir
```

On Linux, type `ls` instead of `dir`.

The answer is a list of the files and folders. Every command in this guide is shown in a box like the one above. To copy a command, use the **Copy** button on the box. Paste it in the terminal with a right click, or with Ctrl+V.

## 3. Go to a folder

To go into a folder, use `cd`. It means "change directory". A directory is the same thing as a folder.

```console
cd C:\demo\project
```

If the name has a space in it, put it in quotes:

```console
cd "C:\My Documents\project"
```

To go up one level, type `cd ..`. To go to another drive, type its letter and a colon, such as `D:`.

> **Tip:** Type the first letters of a name and press the Tab key. The terminal completes the name for you. Press Tab again for the next match.

## 4. Type a command and read the answer

A Butler command has three parts. Here is one:

```console
butler commit -m "First draft"
```

- `butler` is the program.
- `commit` is the command. It says what to do.
- `-m "First draft"` is an **option**. It changes how the command works. An option begins with a dash. `-m` is the short form of `--message`. Some options need a value after them. Put the value in quotes if it has spaces.

When you press Enter, the program does the work and writes the answer. Read the answer. It tells you what happened. If something went wrong, the answer starts with `error:` and says why. See [When something goes wrong](problems.md).

Every command also has help. Type the command and `--help`:

```console
butler commit --help
```

## 5. Stop a command

Some commands run until you stop them. Press **Ctrl+C** to stop the command that is running. You can also close the window. Butler is built so that a stopped command does not damage your history. If a command stops half way, see [butler recover](commands.md#recover).

## Small helps

- Press the **up arrow** to bring back the last command. Press Enter to run it again.
- Type `cls` to clear the window. On Linux, type `clear`.
- Colours and fonts are not important. You can make the text bigger in the settings of the window.
- A command that you typed wrongly does no harm if it is only a mistake in the name. The terminal says that it does not know the command.

Next, go to [Butler: your first ten minutes](butler-first-steps.md).
