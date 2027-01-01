---
title: Files and formats
description: "Reference for the folders, files and formats of Lucerna Presenter: what is saved where, backups, export, and every format it can open and import."
---
## Your files

These are in the folder **Lucerna Presenter** in your **Documents**, or in the folder you chose in **Setup**, **Files**.

| Folder or file | What it has |
| --- | --- |
| `*.lucerna` | Runs of show, one file each |
| `Library` | Songs and presentations, one `.lucpres` file each |
| `Library/Templates` | Templates (`.luctemplate`) |
| `Library/Layouts` | Layouts you made or changed |
| `Library/Overlays` | Overlays |
| `Library/Bibles` | Translations you added |
| `Library/Slides` | Pictures of imported slide decks |
| `Library/Pictures` | Pictures you pasted |
| `Media` | What you downloaded with **Find online** |

You can copy, back up and restore these files like any others while Lucerna is closed.

Videos and pictures from your own folders aren't here. They stay where they are, and the files above only say where that is.

## Application data

What belongs to this computer is in another folder:

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\Lucerna Presenter` |
| macOS | `~/Library/Application Support/Lucerna Presenter` |
| Linux | `~/.local/share/Lucerna Presenter` |

| Folder or file | What it has |
| --- | --- |
| `settings.json` | All settings: outputs, timers, messages, actions, commands, TVs, playlists, variables, shortcuts, profiles, the calendar and the mixer |
| `session.json` | What was open and on the screens, to go on after a crash |
| `usage.jsonl` | The list behind **Song usage** |
| `audience.json` | Questions and votes |
| `Backups` | Up to 20 earlier versions of each run of show |
| `Deleted` | Runs of show, songs and designs you deleted |
| `recovery` | Changes that couldn't be saved yet |
| `Crash reports` | The last 20 reports |
| `My words.txt` | Words you added to the dictionary |
| `web` | Sign-ins and cookies of web pages |
| `speech-1` | The downloaded speech recognition |
| `updates` | A downloaded update |

Passwords of TVs and commands are in `settings.json` as plain text, so don't share that file. The sign-in to Planning Center is in the system's own store for passwords.

### Edit settings.json by hand

Close Lucerna first, because it writes the file again while it runs. Keep a copy. These can only be changed there:

| Name | Meaning |
| --- | --- |
| `remote_port` | The port for phones and the [API](api.html#addresses-and-ports). The default is 7380. |
| `full_access_pin` | Delete this line if you forgot the PIN for full access |

## Saving

A change is saved one second later. A file is written under another name first and then put in the place of the old one, so a power cut never leaves half a file.

To get an earlier version back, close Lucerna, take the file from `Backups`, copy it to your **Lucerna Presenter** folder, and open it with **Open a file…**.

## Export for another computer

**Export for another computer…** makes one `.lucshow` file of a run of show. It is in the run of show menu and in **Library**, **All runs of show**.

| Choice | What it does |
| --- | --- |
| **Videos and sounds** | Puts these files in too. Pictures always go along. |
| **What you start by hand in Present** | Takes along every timer, action, message, overlay, playlist, sound button and variable that shows in Present. Otherwise, only what slides and rows start by themselves. |

| Goes along | Stays on each computer |
| --- | --- |
| The run of show with its songs and presentations | Outputs |
| Templates, layouts, overlays and looks that are used | TVs, and passwords of commands |
| Pictures | Shortcuts |
| Actions, timers, playlists and commands that are used | The calendar and the mixer |

Beside the file, Lucerna saves a punch list as a PDF. It says what the other computer still needs, such as a font, an output with a certain name, or the internet.

On the other computer, **Open a file…** first shows what will be added. Nothing there is changed or replaced. What differs from yours is added beside it under another name.

## Formats that Lucerna makes

| Extension | What it is | Form |
| --- | --- | --- |
| `.lucerna` | A run of show | JSON |
| `.lucpres` | A song or presentation in the library | JSON |
| `.luctemplate` | A template, layout or overlay | JSON |
| `.lucshow` | An exported run of show | A ZIP file with `contents.json` and the files |
| `.pdf` | A printout or punch list | PDF, Letter size |
| `.csv` | Song usage | Text, UTF-8 |

The JSON files have a `schema_version`. Newer versions of Lucerna read files of older ones. Don't count on the form staying the same if you write programs for it, and use the [API](api.html) where you can.

## What can be imported

### Songs

| From | Files |
| --- | --- |
| ProPresenter 4 to 7 | `.pro4` `.pro5` `.pro6` `.pro` `.pro6x` `.probundle` `.proplaylist` |
| EasyWorship 6 and newer | `Songs.db`, with `SongWords.db` in the same folder |
| OpenLP | `songs.sqlite` |
| OpenLyrics | `.xml` `.openlyrics` |
| OpenSong | Files without an extension |
| FreeShow | `.show` `.project` |
| MediaShout | `.xml` `.mdb` |
| VideoPsalm | `.json` `.vpc` |
| Quelea | `.qsp` |
| SongBeamer | `.sng` |
| ChordPro | `.cho` `.crd` `.chopro` `.chordpro` |
| Text | `.txt` |
| Spreadsheets | `.csv` |

Chords come along from ChordPro, OpenSong, OpenLP and several others.

### Slides

| From | Files | Come in as |
| --- | --- | --- |
| PowerPoint | `.pptx` | Slides you can change, or pictures |
| PowerPoint, other | `.ppt` `.ppsx` `.pps` `.potx` | Pictures. This needs PowerPoint or LibreOffice. |
| LibreOffice | `.odp` | Pictures. This needs LibreOffice. |
| Keynote | `.key` | Pictures. This needs Keynote, so a Mac. Elsewhere, save it as a PDF first. |
| PDF | `.pdf` | Pictures |

Charts and diagrams from PowerPoint don't come along as slides. Import the file as pictures to keep them.

## Media

| Kind | Files |
| --- | --- |
| Video | `.mp4` `.m4v` `.mov` `.mkv` `.webm` `.avi` `.wmv` `.mpg` `.mpeg` `.ts` |
| Picture | `.jpg` `.jpeg` `.png` `.gif` `.bmp` `.webp` `.tif` `.tiff` |
| Sound | `.mp3` `.wav` `.flac` `.ogg` `.opus` `.m4a` `.aac` `.aif` `.aiff` `.wma` |

Whether a video plays also depends on how it was made. An `.mp4` with H.264 video and AAC sound plays everywhere.
