---
title: Main window
description: "Reference for the bar at the top of Lucerna Presenter: the run of show menu, search, TVs, outputs, lock, profiles and updates."
---
The bar at the top is the same on every screen.

| Part, from left to right | What it does |
| --- | --- |
| [Run of show menu](#run-of-show-menu) | Shows what is open, and opens something else |
| **Present**, **Prepare**, **Library**, **Setup**, **Sound**, **Outputs** | The six screens |
| [Update screens](#update-screens) | Puts your edits on the screens. It's only there when something on them was edited. |
| [Magnifying glass](#find-anything) | Finds anything |
| [Save state](#save-state) | **Saved** or **Saving…** |
| TV button | Turns TVs and projectors on and off, sets their input and sends commands |
| Display button | Turns all outputs on or off |
| [Lock](#lock) | Protects the outputs from stray clicks |
| [Profile](#profile) | Changes between profiles. It's there once you made one. |
| **1 of 2 on** | Turns single outputs on or off. In Present, the switches under the previews do this. |
| Clock | The time of day |

![The bar at the top, over the Present screen](img/present.webp)

In a narrow window, the list of pages at the left of **Library**, **Setup** and **Outputs** has only icons. Hold the mouse over one to see its name.

## Run of show menu

Click the name at the top left. The menu lists the runs of show that come up next by date, and the ones you opened lately.

| Entry | What it does |
| --- | --- |
| Search box | Finds a run of show by its name |
| A name in the list | Opens it. What is on the screens stays there. |
| **New** | Makes an empty run of show and goes to Prepare. Type its name right there, at the top left, and press <kbd>Enter</kbd>. |
| **Open a file…** | Opens a `.lucerna` file, or a run of show exported on another computer (`.lucshow`) |
| **See all** | Goes to **Library**, **All runs of show** |
| **New from Planning Center…** | With the [Planning Center](ref-add-ons.html#planning-center) add-on |
| **Update from Planning Center…** | Brings in what changed in the plan |
| **Export for another computer…** | Makes one file with everything this run of show needs. See [Export](ref-files.html#export-for-another-computer). |
| The version, at the bottom | Shows [updates](#updates) |

### Updates

| Text or button | Meaning |
| --- | --- |
| **Lucerna {{ site.lucerna }}, the newest version** | There is nothing newer |
| **Version … is out** | **Download** gets it |
| **Restart and update** | The download is ready. Lucerna closes, updates itself and opens again. On Windows only. |
| **Check for a newer version** | Looks now |
| **Check daily** | On by default. Lucerna looks 20 seconds after it starts and then every 24 hours. |

An update is only used if its checksum is the one published with it.

## Update screens

Edits don't reach the screens while the slide is live. A gold **Update screens** button appears in the bar as soon as you change something on them, also while you type. Click it to show the edits now. Going to another slide and back shows them too.

## Find anything

Press <kbd>Ctrl</kbd>+<kbd>F</kbd>, or click the magnifying glass. Type part of a name or some words of a song. <kbd>↑</kbd> and <kbd>↓</kbd> pick a result, and <kbd>Enter</kbd> uses it.

| Found in | What <kbd>Enter</kbd> does |
| --- | --- |
| In this run of show | Goes to the slide |
| Library | Adds the song or presentation to the run of show |
| Scripture | Shows the passage |
| Actions | Runs it |
| Playlists | Plays it |
| Media, in all your folders and the ones inside them | Shows it as the background |
| Timers | Starts it |
| Messages, Overlays | Shows it |
| Commands | Sends it |
| Lights | Goes to the scene |
| Looks | Uses it |
| Runs of show | Opens it |

## Save state

Lucerna saves one second after the last change. There is nothing to click, though <kbd>Ctrl</kbd>+<kbd>S</kbd> saves at once. If saving fails, a message says why, and the changes are kept in a recovery file.

After a crash or a power cut, Lucerna offers to restore changes that hadn't reached the file.

## Lock

While the lock is closed, a click can't turn outputs on or off or change their settings. Slides still go on, and actions, the calendar and the API can still change outputs. Click the lock again to open it.

## Profile

The button shows the profile in use. Click it to change to another. Changing to **Full access** asks for the PIN, if there is one. [Profiles](ref-setup.html#profiles) says how to make them.

## Measurements

<kbd>F9</kbd> opens a box that says how the video plays, and closes it again. **Copy** puts the numbers on the clipboard for a report. While the box is open, the **Outputs** page also lists the displays and an event log, with **Copy list and log**.

For each output that shows the video, by the output's name:

| Number | Meaning |
| --- | --- |
| New frames, per second | How many pictures of the video reached this output. It should be near the video's own speed, which is in the line **Size**. |
| Longest wait | The longest time between two pictures. At 60 frames a second, 17 ms is even. |
| Came late | Pictures whose wait was more than one and a half times the average |
| Skipped | Pictures of the video that this output never showed |

If it says **No output has shown this video yet**, turn an output on. The small previews in Present aren't counted.
