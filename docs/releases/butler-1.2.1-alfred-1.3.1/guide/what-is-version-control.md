# What is version control?

Version control keeps a record of how your files change. You can look back at any earlier moment. This page explains the idea with one example. It takes about three minutes.

## An everyday example

Asha writes a report in Word. She saves it as `report.docx`. Her manager asks for changes. She is afraid to lose the old text. So she saves a copy named `report-new.docx`. Next week she has `report-new2.docx`, then `report-final.docx`, then `report-final-really.docx`.

Now she has a problem. Which file is the right one? What did she change between the second and the third? Where is the paragraph that she deleted on Tuesday?

Version control solves this. Asha keeps one file, `report.docx`. When she reaches a good moment, she saves a **version**. A [version](words.md#version) is a saved picture of the whole folder at one moment. It has a short message, such as "Added the budget table". Later she can:

- see all her versions in a list, newest first;
- see what changed between two versions;
- get an old file back, or a whole old folder;
- try a risky idea, and throw it away if it fails.

She never needs `report-final-really.docx` again.

## The words you will meet

You will see a few special words. Each is explained here once. All of them are also in [Words explained](words.md).

- A [repository](words.md#repository) is a folder that Butler watches. Butler keeps its history in a hidden folder named `.butler` inside it. Your own files stay where they are.
- A [version](words.md#version) is one saved picture of the folder.
- A [message](words.md#message) is the short note that you write with a version. It says what you did.
- A [change](words.md#change) is a difference between your files now and your last version. You see the changes before you save.
- A [branch](words.md#branch) is a separate line of work. You use one to try an idea without touching your main work.
- A [merge](words.md#merge) joins a branch back into another.

## The save cycle

Using version control is a small loop.

<!-- steps -->

1. Work on your files, as you always do.
2. Look at the changes. The program lists the files that differ from your last version.
3. Save a version, with a message.
4. Go back to step 1.

Save a version when you have done something that you would be sad to lose. Many people save at the end of each working session.

## What version control does not do

- It does not save your work while you edit, unless you turn on [automatic saves](words.md#autosave). A version exists only after you save it.
- It does not replace a backup. The history is on your computer. If the disk breaks, the history breaks with it. Make a copy on another drive. See [How do I make a copy on a second drive?](how-do-i.md#make-a-copy-on-a-second-drive).
- It does not edit your files for you, except when you ask it to go back to an older version.

## Is it safe?

Saving a version never changes your files. It only adds to the history. Going back to an older version can replace a file. Both programs refuse, or ask you first, when that could lose work. Every such place in this guide has a **Careful** box.

Next, go to [Install](install.md).
