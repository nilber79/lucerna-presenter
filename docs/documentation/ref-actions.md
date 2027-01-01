---
title: Actions and calendar
description: "Reference for actions and the calendar in Lucerna Presenter: every step, everything that can run an action, and how events repeat."
---
An action does several things with one click. The calendar does things at a time of day. Both use the same steps.

## Actions

**Setup**, **Actions**. Make one with **+**. Open **Steps** at the left, and click what it should do. Each click adds a step at the end.

![An action and its steps](img/action.webp)

| Control | What it does |
| --- | --- |
| **Run**, **Stop** | Runs it, or stops it |
| A step | Drag it to another place. Click it to change what it does. |
| Play on a step | Does only this step, to try it |
| **×** on a step | Removes it |
| **Only run in order** | The steps then only run from the top. No step can be run by itself in Present. |
| **Make a copy**, **Delete this action** | |

Steps run one after the other without a pause, except for the two **Wait** steps. A step that can't be done says why, and the action goes on with the next one.

## Steps

### Slides

| Step | Settings |
| --- | --- |
| **Show a slide** | The row in the run of show and the slide's number |
| **Next slide**, **Back a slide** | |
| **Clear the slide** | |
| **Clear everything** | |
| **Black on or off** | On or off |
| **Open a run of show** | Which one. Nothing shows yet. |
| **Start a run of show** | Which one. It opens and shows the first slide. |
| **Show a presentation** | One from the library |
| **Show a Bible passage** | The reference |

### Media

| Step | Settings |
| --- | --- |
| **Play a playlist** | The playlist, or a folder |
| **Play a video or picture** | The file |
| **Pause or play the background** | |
| **Clear the background** | |

### Sound

| Step | Settings |
| --- | --- |
| **Play a sound** | The file |
| **Pause or play the music** | |
| **Next song** | |
| **Fade out the music** | |
| **Set a fader** | Video, Music, Web, Metronome or Main, and the level: -60 dB (silent) to +10 dB |
| **Mute or unmute** | The same strips |
| **Start or stop the metronome** | With the [Metronome](ref-add-ons.html#metronome) add-on |

### Timers

| Step | Settings |
| --- | --- |
| **Start a timer** | The timer. It starts from the beginning. |
| **Pause or go on with a timer** | The timer |
| **Reset a timer** | The timer |
| **Show a timer to the audience** | The timer, on or off |

### Screens

| Step | Settings |
| --- | --- |
| **Show a message** | The message |
| **Take messages off** | |
| **Show or take off an overlay** | The overlay, on or off |
| **Take overlays off** | |
| **Turn an output on or off** | The output, on or off |
| **Change the look** | The look |
| **Change an output's layout** | The output and the layout |
| **Start or stop live captions** | With the [Live captions](ref-add-ons.html#live-captions) add-on |
| **Open a poll** | With the [Questions and polls](ref-add-ons.html#questions-and-polls) add-on. It can close the voting too. |

### Equipment

| Step | Settings |
| --- | --- |
| **Send a command** | The [command](ref-commands.html) |
| **Turn a TV on or off** | A TV, a group or all TVs |
| **Set a TV's input** | The TV or the group, and HDMI 1 to 6 |
| **Change the lights** | The scene, or all lights off, with the [Lighting](ref-add-ons.html#lighting-dmx) add-on |

### Other

| Step | Settings |
| --- | --- |
| **Wait** | A number of seconds |
| **Wait for me to go on** | The action stops until you click it in Present |
| **Set a variable** | The variable and its new value |
| **Run another action** | The action. An action can't start one that is running already, so two can't run each other forever. |

## Runs by itself

**Add something that runs it** has these:

| Setting | The action runs |
| --- | --- |
| **When a timer reaches zero** | When that timer gets there |
| **When a playlist ends** | After its last file. Not while it loops. |
| **When a video ends** | When that video has played to its end |
| **When Lucerna starts** | Each time the program starts |
| **At a timecode** | When that timecode comes, with the [Timecode](ref-add-ons.html#timecode) add-on |

An action can have several of them.

## Other ways to run one

| From | How |
| --- | --- |
| Present | The [Actions](ref-present.html#actions) panel |
| The run of show | As a row of its own, with Next or by hand |
| A slide | [When it comes on](ref-present.html#menu-of-a-slide) |
| A key, a pad or MIDI | [Shortcuts](shortcuts.html) |
| The calendar | [Events](#calendar) |
| A phone | **More** in the [phone remote](ref-connections.html#phone-remote) |
| Another program | [`run_action`](api-actions.html#run_action) in the API |

## Calendar

**Library**, **Calendar** shows your runs of show on their dates, and what Lucerna does by itself. Double-click a day to add an event.

| Setting | Values |
| --- | --- |
| **Name** | What the calendar shows |
| **Time** | The time of day on this computer |
| **Repeats** | **Only once**, **Every week**, **Every other week**, **Every 4 weeks**, or on the first, second, third, fourth or last such day of the month |
| Days | The days of the week it runs on |
| **Starting**, **Date** | The first day, or the only one |
| **What it does** | One or more [steps](#steps). **Run an action** is the most useful one. |
| Switch | Turns the event off without deleting it |

| Control | What it does |
| --- | --- |
| **Do it now, to try it** | Does everything in it now |
| **Skip it this time** | Leaves out one day |
| **Delete this event, on every day** | Deletes it |

Lucerna has to be open at that time. An event that is up to a minute late still runs, such as when the computer was busy. What was missed for longer is left out, and never done later. The bar at the top says what is coming within the hour.
