---
title: MIDI input
description: "Control Lucerna Presenter with MIDI notes, controllers and program changes, or choose a slide by its number."
---
Lucerna listens to every MIDI device and port that is turned on in **Setup**, **Shortcuts**, **MIDI devices**. A message can press a shortcut, or carry the number of a slide.

To send MIDI from Lucerna to other equipment, see [Commands](ref-commands.html#midi).

## Messages as shortcuts

Each shortcut can have one or more MIDI messages besides its keys. In **Setup**, **Shortcuts**, click **+** beside it and press the pad, or click **Enter a MIDI message** and fill in these:

| Part | Values |
| --- | --- |
| Kind | Note, Controller or Program |
| Number | 0 to 127: the note, controller or program |
| Channel | 1 to 16 |

| Kind | Counts as pressed |
| --- | --- |
| Note | On note on with a velocity above 0 |
| Controller | When its value reaches 64 or more |
| Program | On each program change |

All [shortcuts](shortcuts.html) can have messages, including the actions you made yourself.

## Choose a slide by its number

Two entries under **By number** read a number from the message. They suit a sequencer that follows a song.

| Entry | What it does |
| --- | --- |
| **Show a slide by its number** | Shows a slide of the item that is live |
| **Show an item by its number** | Shows the first slide of an item in the run of show |

The number is counted from 1. Where it comes from depends on the kind:

| Kind | Number |
| --- | --- |
| Note | The velocity. Velocity 3 is the third slide. |
| Controller | The value. Value 3 is the third slide. |
| Program | The program number plus 1, because MIDI counts programs from 0 and most equipment shows them from 1. Program 3 on your equipment is the third slide. |

A number that isn't there does nothing, and the event log (<kbd>F9</kbd>) says so.

> The API counts items and slides from 0, and MIDI from 1.

## Devices

Lucerna looks for new devices every 2 seconds, so you can plug one in at any time. Virtual ports of other programs work too, such as loopMIDI on Windows or the IAC driver on macOS.

## MIDI timecode

With the [Timecode](ref-add-ons.html#timecode) add-on, Lucerna also follows MIDI timecode (MTC) from the same devices.
