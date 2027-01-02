---
title: "Back up, move and share"
description: Where Lucerna Presenter keeps your files, how to back them up, move a service to another computer, and limit what volunteers can change.
---
## Where your files are

Your runs of show, songs, templates, layouts, overlays and Bibles are in one folder: **Lucerna Presenter** in your **Documents**. **Setup**, **Files** shows it, and can move everything to another folder.

Settings, sign-ins and backups stay on each computer, in its own place for app data:

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\Lucerna Presenter` |
| macOS | `~/Library/Application Support/Lucerna Presenter` |
| Linux | `~/.local/share/Lucerna Presenter` |

Videos and pictures you add in **Library**, **Media** aren't copied. They stay in the folders they're in.

## Back up

Copy the **Lucerna Presenter** folder and your media folders to another drive now and then. Copy `settings.json` from the app data folder too, if you want to keep your outputs, timers and actions.

Lucerna also protects you from smaller accidents:

- It saves while you work, and keeps up to 20 older versions of each run of show in **Backups**, in the app data folder.
- Runs of show and songs you delete go to **Deleted** in the same place.
- If Lucerna ever closes by itself, it starts again with what was on the screens.

## Take a service to another computer

Prepare at home and run it at church:

1. At home, click the run of show's name at the top left, then **Export for another computer…**.
2. Turn on videos and sounds if the other computer doesn't have them. The file gets much bigger with them.
3. Save the file and take it along on a USB stick, or put it in a shared folder. Lucerna also saves a punch list as a PDF: what the other computer still needs, such as a font.
4. At church, click the name at the top left, then **Open a file…**, and choose it. Lucerna shows what it will add first.

Nothing that's already on the other computer is changed. Outputs, TVs, passwords, shortcuts, the calendar and the mixer stay on each computer.

> Keeping the same library on several computers isn't built in yet. Don't edit the same files from two computers at once in a shared cloud folder.

## Limit what volunteers can change

A profile lets someone run the show without being able to break the setup.

1. In **Setup**, **Profiles**, click **+** and name it, such as *Volunteer*.
2. Choose what it can do besides running the show: change slides and the library, change the sound, turn outputs on and off, set up outputs, or set up Lucerna.
3. Set a **PIN** for full access. Without one, anyone can change back.
4. Click **Use it now**.

A button at the top right changes between profiles. The one in use stays when Lucerna starts again.

If you forget the PIN, close Lucerna and delete the line with `full_access_pin` from `settings.json` in the app data folder. So the PIN prevents accidents. It doesn't protect against someone who means harm.

## Appearance and language

**Setup**, **Appearance** has a light look for bright rooms and a dark one for dim booths, English or Spanish, and the font new text starts with. None of this changes what the screens in the room show.

## Privacy

There's no account, and nothing about how you use Lucerna is sent to anyone. The [privacy page](https://github.com/nilber79/lucerna-presenter/blob/main/PRIVACY.md) lists each feature that uses the internet and what it sends.

## Look something up

[Files and formats](ref-files.html) in the reference has every folder and format.
