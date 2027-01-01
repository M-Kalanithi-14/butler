# Start here

Butler and Alfred keep every version of your files. You can see what changed. You can get an old file back. This guide is for people who have never used version control. You do not need to know anything first.

## Two programs, one history

- **Alfred** is a window with buttons. Choose it if you like to click.
- **Butler** is a program that you type commands to. Choose it if you like to type, or if you want to automate work.

Both programs read and write the same history. You can use one today and the other tomorrow. Nothing is lost.

> **Tip:** If you are not sure, start with Alfred. You can add Butler later.

## Which pages should I read?

<!-- steps -->

1. Read [What is version control?](what-is-version-control.md). It takes three minutes. It explains the ideas with an everyday example.
2. Follow [Install](install.md). It tells you what to download and how to check it.
3. Choose your program:
    - For Alfred, read [Alfred: your first ten minutes](alfred-first-steps.md).
    - For Butler, read [The terminal in five minutes](terminal.md) first. Then read [Butler: your first ten minutes](butler-first-steps.md).
4. Keep [How do I...?](how-do-i.md) open. It answers common questions, with the Alfred way and the Butler way.

The other pages are for looking things up.

| Page | Use it when |
| --- | --- |
| [Alfred, screen by screen](alfred.md) | You want to know what a button or a message means. |
| [Every command](commands.md) | You want to know what a Butler command or option does. |
| [When something goes wrong](problems.md) | You see a message that you do not understand. |
| [Words explained](words.md) | You meet a word that you do not know. |
| [What is new](whats-new.md) | You want to know what changed in this release. |

## A word about words

Some words in this guide are special. Examples are *repository*, *version* and *branch*. Each one is explained the first time it appears. It is also linked to [Words explained](words.md). Click the link to read the meaning.

## What Butler works with

Butler saves any file. It also reads many kinds of file, so that it can show you what changed. It reads Word, Excel and PowerPoint files, PDF files, pictures, DICOM medical images, CSV tables, JSON files, notebooks and plain text. For any other kind of file, it saves the whole file and says that it cannot show the change in detail.

## Where your files stay

Your files stay in your folder, as they always were. Butler adds one hidden folder, named `.butler`. The history is in it. Do not edit that folder by hand.

> **Note:** The history is on your computer only. Nothing is sent over the internet unless you choose to copy it to another place. See [Sharing](how-do-i.md#share-your-work-with-someone-else).

> **Note:** Which file types Butler reads inside, and how each kind of file is saved: see [File types](https://m-kalanithi-14.github.io/butler/file-types/).
