---
title: Sound
description: "Reference for the mixer in Lucerna Presenter: strips, mixes, devices, trim, timing, and the ranges of the equalizer, compressor and limiter."
---
The Sound screen is Lucerna's mixer. The same strips open over the slides in Present, with the button at the lower right.

![The Sound screen](img/sound.webp)

Sound goes from a source through its strip to one or more mixes, and each mix plays on a device.

## Sources

| Strip | What goes through it |
| --- | --- |
| **Video** | Videos on slides and in the background |
| **Music** | Playlists with only music, sounds on slides, and sound buttons |
| **Web pages** | Web pages, YouTube and Vimeo |
| **Metronome** | The click, with the [Metronome](ref-add-ons.html#metronome) add-on |

| Control | What it does |
| --- | --- |
| Fader | -60 dB, which is silent, to +10 dB. Double-click for 0 dB. |
| Meter | How loud it is now |
| **Mute** | Silences the strip without moving the fader |
| **Effects** | With the [Audio effects](#audio-effects) add-on |
| **Output To** | The mixes this source plays in. Gold is on. |

## Mixes

A mix is one set of sound for one place, such as the room, a recording or the livestream. **Main** is always there. You can add up to five more.

| Control | What it does |
| --- | --- |
| **Add mix** | Adds one |
| Name | Click it to change it |
| Device | **System default**, or a device by name. If a device is unplugged, the mix plays on the system default until it is back. |
| **Outputs** | Which two of the device's outputs, when it has more than two |
| Fader, meter, **Mute** | As above |
| Remove | Takes the mix away. Main can't be removed. |

**Look for devices again** finds a device you just plugged in.

**System default** follows the computer's own setting, which can change when someone plugs in a headset. Pick the device by name for a service.

## This slide's sound

**Trim** makes the video or page of the live slide louder or quieter, from -24 to +12 dB, before it gets to its strip. It is saved with the run of show. A video played with **Play now** has no trim.

## Timing

Moves the sound of videos against the picture, in steps of 10 milliseconds, up to half a second earlier or later. Play a test video with a flash and a beep. If the beep comes before the flash, press **+**. If it comes after, press **−**.

One setting counts for all videos and all mixes.

## Audio effects

With the **Audio effects** add-on, each strip and each mix has an equalizer, a compressor and a limiter. They work in this order, before the fader.

### Equalizer

| Setting | Range | Default |
| --- | --- | --- |
| **Low cut** | Off, or 20 to 400 Hz | Off |
| **Low** | 20 to 20,000 Hz, ±15 dB | 100 Hz, 0 dB |
| **Low mid** | 20 to 20,000 Hz, ±15 dB | 400 Hz, 0 dB |
| **High mid** | 20 to 20,000 Hz, ±15 dB | 2,500 Hz, 0 dB |
| **High** | 20 to 20,000 Hz, ±15 dB | 8,000 Hz, 0 dB |
| **Narrowness (Q)** | 0.3 to 10 | |

Drag a dot in the curve, or type the numbers. A double-click on a dot puts it back to 0 dB. **Reset equalizer** does that for all.

### Compressor

| Setting | Range | Default |
| --- | --- | --- |
| **Starts at (threshold)** | -60 to 0 dB | -20 dB |
| **Strength (ratio)** | 1 : 1 to 20 : 1 | 3 : 1 |
| **Turns down within (attack)** | 1 to 200 ms | 10 ms |
| **Lets go within (release)** | 20 to 2,000 ms | 200 ms |
| **Gain after** | 0 to 24 dB | 0 dB |

### Limiter

| Setting | Range | Default |
| --- | --- | --- |
| **Never louder than** | -30 to 0 dB | -1 dB |

**Turned down now** shows how much the compressor and the limiter take away at the moment.

## If the mixer can't start

Then sound plays straight to the device of Main, and the page says so. Faders and mutes still work, but other mixes, effects and the metronome don't.
