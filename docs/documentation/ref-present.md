---
title: Present
description: "Reference for the Present screen of Lucerna Presenter: run of show, slides, operator view, clear buttons, panels, background bar, drawing and slide timing."
---
Present runs the service. It has four parts: the run of show at the left, the slides of the open item in the middle, the operator view at the right, and a bar at the bottom while something plays.

![The Present screen](img/present.webp)

## Run of show

Each row is an item. A click opens it in the middle and changes nothing on the screens. The live item has a gold frame.

| Row | Second line |
| --- | --- |
| Song, presentation | The number of slides |
| Video | Its slide plays the video |
| Action | The number of steps, and whether Next runs it |
| Playlist | Whether Next runs it |
| Heading | None. It's a title over the rows below it. |

### Add

**+** adds something below the selected row. Type to search. The tabs **Library**, **Media**, **Actions** and **Playlists** show what you have.

| Under **Or make something new** | What it does |
| --- | --- |
| **New song** | Makes a song and opens it in Prepare |
| **New presentation** | Makes a presentation with one slide |
| **Find a song online…** | See [Find a song online](ref-library.html#find-a-song-online) |
| **Heading** | Adds a title over the rows below |
| **Video from another folder…** | Adds a video or picture file |
| **Slides from a folder of pictures…** | Makes a slide of each picture, in the order of their names. When a picture file changes, its slide changes too. |

You can also drop files from your computer on the list.

### Menu of a row

Right-click a row. Some entries are only there for some kinds.

| Entry | What it does |
| --- | --- |
| **Show the first slide** | Goes live with it |
| **Edit in Prepare**, **Edit** | Opens the item where it's edited |
| **Run it**, **Play it** | Runs the action or plays the playlist now |
| **Next runs it, then waits** | Next runs the row and stops there. Press Next again to go on. |
| **Next runs it and goes on** | Next runs the row and shows the slide after it at the same time |
| **Next passes it, run by hand** | Next goes past the row |
| **Rename** | For a song or presentation kept in the library: **Rename, in the library too** |
| **Save as PDF** | Saves this item for printing |
| **Duplicate** | Adds a copy below |
| **Keep in the library** | Saves an item to the library that was only in this run of show |
| **Move up**, **Move down** | The same as dragging |
| **Remove** | Takes the row out. A live item can't be removed until you clear the slide. |

## Slides

| Button above the slides | What it does |
| --- | --- |
| Pencil | Opens the item in Prepare |
| Timer | Opens [slide timing](#slide-timing) |
| Grid | Shows slides as pictures |
| List | Shows slides as a list with their words |
| **T** | Shows only the words |
| **−**, **+** | The size of the slides, from 40 % to 300 % |

| Frame | Meaning |
| --- | --- |
| Gold | Live |
| Blue | Comes next |

A label in the corner says what is behind a slide: **IMAGE**, **VIDEO**, **CAMERA**, **SCREEN**, **WEB**, **ONLINE VIDEO**, **ONLINE SLIDES** or **LYRIC VIDEO**.

### Arrangement

Over a song's slides are its parts, in the order you sing them. Click one to go to its first slide. **×** takes one out, and **Add after live** puts one in after the live part. This changes this run of show, not the song in the library.

### Menu of a slide

Right-click a slide.

| Entry | What it does |
| --- | --- |
| **Edit in Prepare** | Opens the slide |
| **Go to the next slide** | **Off**, **After** a time, **When the video ends** or **When the sound ends**. A time is typed as `7`, `0.01` or `1:30`. |
| **When it comes on** | Steps that run each time the slide comes up. **Add a step** offers the same [steps](ref-actions.html#steps) as actions. |
| **Play sound** | A sound that starts with the slide |
| **Transition** | How the slide takes over from the one before |
| **Background** | The background behind it, or behind the whole song |

Changes made here are saved in the run of show.

## Operator view

The previews show what each output shows now. Under each preview is the output's name and its switch. Right-click a preview for its layout and its settings.

| Button | What it does |
| --- | --- |
| Pen | [Draws](#drawing) on the live slide |
| Squares | Arranges the previews: which outputs show, their order, and half or full width. **Next slide** can be added too. |

If an output says **Display lost**, its display was unplugged. The show goes on, and the output comes back with the display.

## Clear buttons

A gold button means there is something to clear.

| Button | Clears | Key |
| --- | --- | --- |
| Picture | The background: video, picture or web page | |
| **T** | The slide, on the stage too. The background keeps playing. | <kbd>C</kbd> |
| Speech bubble | All messages and captions | |
| Layers | All overlays | |
| Notes | Music and sounds | |
| Timer | Timers on the audience's screens. They go on counting on the stage. | |
| Crossed-out screen | Nothing. It turns the screens black until you press it again. | <kbd>B</kbd> |
| **Clear all** | Slide, background, messages, overlays, timers and music. Running actions stop. Clocks and timers on the stage go on. | |

After clearing, Next goes on with the slide after the one that was live.

## Panels

Five tabs are under the clear buttons. **Set these up…** goes to where the things in the tab are made. Drag a row to change the order, here or there.

### Timers

| Button | What it does |
| --- | --- |
| Back to the start | Sets the timer back |
| Screen | Shows it to the audience, or takes it off. Stage screens always show running timers. |
| Play, pause | Starts it, pauses it or lets it go on |

A timer to a time of day says **not counting now** on days that aren't picked. With the [Timecode](ref-add-ons.html#timecode) add-on, the incoming timecode is the last line here.

### Actions

Click one to run it. While it runs, you see the step it's at, and can stop it. **Waiting for you: click to go on** means the action has the step **Wait for me to go on**. [Light scenes](ref-add-ons.html#lighting-dmx) are here too.

### Messages

Click one to show it, and again to take it off. Live captions, questions and polls are here when their add-ons are on.

### Overlays

Click one to show it, and again to take it off.

### Sounds

Buttons for short sounds. **Add sounds**, or drag sound files there. Right-click a button to rename it, move it or remove it. **Add metronome** is here with the [Metronome](ref-add-ons.html#metronome) add-on.

## Background bar

The bar at the bottom shows what plays in the background, and the music.

| Control | What it does |
| --- | --- |
| Progress bar | Click to jump there |
| Play, pause | |
| Back, next | The one before or after it in the playlist, or the page before or after in a web presentation |
| Loop | Starts over at the end. In a playlist, after the last one. |
| Shuffle | Plays the playlist in random order |
| Playlist button | Plays a playlist |
| Book | Opens the [passage box](#passage-box) |
| Faders, at the right | Opens the [mixer](ref-sound.html) over the slides |

YouTube and Vimeo videos have the progress bar, pause and loop too.

## Passage box

Press <kbd>S</kbd>, or click the book. You need a [Bible](ref-library-media.html#bibles) first.

| Control | What it does |
| --- | --- |
| Box | Type a reference, such as `john 3 16`, `1 cor 13` or `ps 23 1-3`, and press <kbd>Enter</kbd> to show it. Or type some words of a verse. |
| Book, chapter, verse | A click picks a verse. A double-click shows it. |
| <kbd>Shift</kbd>+click | Picks several verses |
| **Show** | Shows what is picked. With several, **Show … verses together** puts them on one slide. |
| **Add to run of show** | Makes an item of it instead |
| <kbd>←</kbd>, <kbd>→</kbd> | The verse before and the verse after, while a passage is up |
| **Take it off** | Ends the passage |
| <kbd>Esc</kbd> | Closes the box. The passage stays. |

Passages don't change the run of show. After a passage, Next goes on where you were.

## Drawing

The pen in the operator view opens the live slide large, with these tools. What you draw shows at once on every output with the layout **Slides**.

| Tool | What it does |
| --- | --- |
| Pen | Draws a line |
| Highlighter | Draws a wide, see-through line |
| Eraser | Takes away the lines it touches |
| Pointer | A red dot follows the mouse |
| Zoom | A click comes closer, and dragging moves the slide. The mouse wheel zooms with any tool. The slide can become up to 8 times as large. |
| Color | Yellow, red, blue, green, white or black |
| Width | Thin, medium or thick |
| Undo, bin | Takes away the last line, or all lines |
| Code | Shows a code, so that someone can [draw from a phone](ref-connections.html#drawing) |
| **Done** | Goes back to the slides |

Lines and zoom go away when another slide comes up or the slide is cleared. Nothing is saved.

## Slide timing

The timer button above the slides opens a strip that lets slides follow a recording.

| Control | What it does |
| --- | --- |
| **Choose a recording…** | The sound to play along. Without one, the slides go with the video behind them, or with the time since the first slide. |
| **Record** | Shows the first slide and starts the sound. Change slides as usual, and Lucerna remembers the moments. |
| **Stop and keep** | Ends the recording |
| **Play** | Starts the sound and the slides |
| **Record again**, **Delete the times** | Starts over, or takes the times away |
| Time under a slide | When it comes on. Type a time such as `1:02.5`. |
| **Move all**, **−**, **+** | Moves every slide but the first, in steps of 0.1 second |
| **Start when the first slide is shown** | The sound starts with the first slide, without a click on Play |
| **Use the song's line times** | For songs found online whose words came with the time of each line |
| **Follow the timecode** | With the [Timecode](ref-add-ons.html#timecode) add-on. Type the timecode the item starts at, such as `01:00:12:15`. |

If you click another slide while it plays, the sound goes on and the slides wait for you. **Follow again** gives them back to the recording.
