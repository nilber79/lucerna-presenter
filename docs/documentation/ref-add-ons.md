---
title: Add-on settings
description: "Reference for all add-ons of Lucerna Presenter and each of their settings: captions, chords, Planning Center, polls, lights, timecode, NDI, OMT, Blackmagic and more."
---
Add-ons are parts of Lucerna that stay hidden until you turn them on in **Setup**, **Add-ons**. All are free and come with the program. Turning one off hides it again, and keeps its settings.

[Use the add-ons](add-ons.html) has the steps to get started with each.

## Overview

| Add-on | Adds |
| --- | --- |
| [Planning Center](#planning-center) | **From Planning Center…** in the list of runs of show and in the menu at the top |
| [Chords](#chords) | A button over the words of a song, **Play in** and **Capo**, and the layout **Words with chords** |
| [Live captions](#live-captions) | A line in **Messages** in Present, and a step for actions |
| [Questions and polls](#questions-and-polls) | A page in Setup, and a part of **Messages** in Present |
| [Visual effects](#visual-effects) | **Effect** in the designer and under **New overlay** |
| [Metronome](#metronome) | A button in **Sounds** in Present, and a strip in the mixer |
| [Audio effects](ref-sound.html#audio-effects) | **Effects** on every strip and mix |
| [Lighting (DMX)](#lighting-dmx) | **Lights** in Setup, and scenes in **Actions** in Present |
| [Timecode](#timecode) | A line in **Timers** in Present, **Follow the timecode** in slide timing, and a way to run actions |
| [Fill and key](#fill-and-key) | **Key on display** in each output |
| [NDI®](#ndi) | **Send with NDI®** in each output, and NDI sources in Media |
| [OMT](#omt) | **Send with OMT** in each output, and OMT sources in Media |
| [Blackmagic output](#blackmagic-output) | **Blackmagic device** in each output, and its inputs in Media |

## Planning Center

| Control | What it does |
| --- | --- |
| **Connect…** | Opens Planning Center's own page in your browser, where you sign in and allow Lucerna |
| **Connected to …** | The organization it reads from |
| **Disconnect** | Takes the permission back and deletes it from this computer |

In the window **New run of show from Planning Center**:

| Control | What it does |
| --- | --- |
| Service type | Picks which plans are listed |
| Upcoming, earlier | Plans from today on, or older ones |
| A plan | Shows its rows, and what each becomes: **In your library**, **New song, with its words**, **No words in Planning Center**, **Video or picture** or **Row without slides** |
| **Videos and pictures** | Downloads the files attached to the plan |
| **Make the run of show** | Makes it, and adds new songs to the library |

**Update from Planning Center** lists what changed since, and then changes the run of show. What you changed on your slides stays, and so do the rows you added yourself.

Lucerna only asks for permission to read Services, and changes nothing there. Lucerna Presenter works with Planning Center, and is not made or endorsed by it.

## Chords

| Setting | Where | Values |
| --- | --- | --- |
| Chords button | **Prepare**, **Words** | Shows the chords among the words, or only the words |
| **Play in** | **Song details** | **As written**, or any other key. It moves every chord. |
| **Capo** | **Song details** | **No capo**, or fret 1 to 9. The band's screen then has the chords to finger, and the song still sounds in the key you picked. |
| **Color** | **Setup**, **Add-ons** | The color of chords on the band's screen. **Original** goes back to Lucerna's own. |

Chords are in square brackets before the letter they're played on, such as `[G]Morning [D/F#]light`. A chart with the chords in a line above the words is turned into that when you paste it. The German H and the signs ♯ and ♭ are understood.

The audience never sees chords.

## Live captions

| Setting | Values |
| --- | --- |
| **Download** | The speech recognition: about 490 MB once, and 730 MB on this computer |
| **Listen to** | The audio input. A feed from the sound desk with only the people who speak is best. |
| **Language** | English, Spanish, Portuguese, French, German, Italian, Dutch, Ukrainian, Russian, Korean, Vietnamese, or **Several: work it out**. Captions are in the language that is spoken. |
| **Where** | **Top** or **Bottom** of the slide |
| **Lines** | 1 to 4 |
| **Text size** | 2 to 15 % of the screen's height |
| **Try it here** | Shows what it understands, only on this page |
| **Delete the downloaded speech recognition** | Frees the space |

Start and stop captions in **Present**, **Messages**, or with an action. They go away after 7 seconds of silence.

The computer does all the work itself. Neither the sound nor the text is sent anywhere or kept. **This computer can't keep up; some words are left out** means the processor is too slow or too busy.

Speech recognition: sherpa-onnx with NVIDIA's model Nemotron 3.5 ASR.

## Questions and polls

People use a page on their own phones. They have to be on the same network as this computer.

**Setup**, **Questions and polls**, **Questions and the page**:

| Setting | Values |
| --- | --- |
| **Page** | Its address, `http://HOST:7383`, with a button to copy it, or as a code to scan |
| **Heading** | Your church's name or the event, at the top of the page |
| **Take questions** | Whether questions can be sent now |
| **Ask for a name** | The name is optional for people either way |
| **Where** | Which screens show a question or a poll |
| **Look** | **Lucerna's own**, or a message template |
| **Color** | The bars of a poll, and the name under a question. **Original** goes back to Lucerna's own. |
| Copy, bin | Copies or deletes all questions |

For each poll:

| Setting | Values |
| --- | --- |
| Question | What you ask |
| **Answers** | 2 to 8 |
| **More than one can be picked** | Off by default |
| **Keep the results back until the voting is closed** | The bars then don't show while people vote |
| **Clear the votes** | Everyone can vote again |

In **Present**, **Messages**, you show the code people scan, take questions, show a question on the screens, and open and close the voting. Nothing anyone sends shows by itself.

| Limit | Value |
| --- | --- |
| Length of a question | 280 letters |
| Length of a name | 40 letters |
| Questions from one phone | One in 8 seconds |
| Questions kept | The newest 1,000 |

The page also has an [API](api-audience.html).

## Visual effects

| Setting | Values |
| --- | --- |
| **Kind** | **Snow**, **Rain**, **Confetti**, **Embers**, **Bubbles**, **Light spots**, **Stars** |
| **Amount**, **Size**, **Speed** | More or less than usual |
| **Color** | Where the kind has one. **Original** in the color menu goes back to the colors it came with, such as the mixed ones of confetti. |

Add one on a slide with **Insert**, **Effect**, or over everything as an [overlay](ref-library-media.html#overlays).

## Metronome

Click **Add metronome** in **Present**, **Sounds**, then right-click the button for its settings.

| Setting | Values |
| --- | --- |
| **Tempo** | 30 to 300 beats a minute |
| **Tap** | Click it along with the music |
| **Beats in a bar** | 1 to 12 |
| **Clicks** | **Every beat**, or 2, 3 or 4 times a beat |
| **First beat sounds higher** | On or off |
| **Use each song's tempo** | Takes the tempo from a song's details when it comes on the screens |
| **Heard in** | The mixes the click goes to. At first none, so that nobody hears it by accident. |

## Lighting (DMX)

In **Setup**, **Add-ons**:

| Setting | Values |
| --- | --- |
| **Sends as** | **sACN (E1.31)** or **Art-Net** |
| Address | The IP address of the node, or empty for everyone on the network |

In **Setup**, **Lights**, for each light:

| Setting | Values |
| --- | --- |
| **Name** | |
| **Kind** | **Dimmer**; **Red, green, blue**; the same with white, brightness or both; or **Your own** |
| **Universe** | sACN counts from 1, Art-Net from 0 |
| **First channel** | 1 to 512, as set on the light itself |
| **Channels** | What each channel does: brightness, red, green, blue, white, or always the same value |
| **Flash it** | Lights it for a moment, to see which one it is |

For each scene:

| Setting | Values |
| --- | --- |
| **Lights in this scene** | A light that is off here isn't changed by the scene |
| Brightness, color | For each light |
| **Fades in** | 0 to 60 seconds |
| **Go** | Brings the lights to this scene |

**All lights off** fades everything out in 2 seconds. **Let go** stops sending, so that a lighting desk has the lights again.

## Timecode

| Setting | Values |
| --- | --- |
| **Comes in on** | **MIDI timecode (MTC)**, or the audio input with the timecode cable (LTC). Lucerna finds the channel by itself. |

It understands 24, 25 and 30 frames a second. 29.97 counts as 30. In Present, the line under **Timers** shows the code that comes in. Click it to let slides and actions follow, or to stop that.

## Fill and key

**Key on display**, in an output's row, gives a second display the same picture in white on black. A video switcher uses the two to lay the words over a camera.

| Choice | The fill has |
| --- | --- |
| **No key** | Nothing changes |
| A display | The words on black. The key has the same in white. |
| **With backgrounds** | The backgrounds too |

In the switcher, choose the fill and the key as sources of a linear key, and turn on **Pre Multiplied Key**.

## NDI®

It needs NDI's own free software on this computer. **Get it** opens their page, and **Look again** checks whether it is there.

| Setting in an output's row | Values |
| --- | --- |
| **Send with NDI®** | On or off. The output then doesn't need a display. |
| Frames per second | 25, 30, 50 or 60 |
| **See-through background** | Others can lay the words over their own pictures |

The row also says how many are watching. Sources from others are in **Library**, **Media**, **Cameras and screens**. Only the picture is sent and received, not the sound.

NDI® is a registered trademark of Vizrt NDI AB.

## OMT

Open Media Transport does the same as NDI, without anything to install. It has the same settings, and works with vMix 29 and with OBS with OMT's plugin. The computer's processor has to be from about 2015 or newer.

Each sender takes a free port from 6400 to 6600.

## Blackmagic output

It needs Blackmagic's free Desktop Video software, and a DeckLink card or an UltraStudio. After installing it or connecting a device, start Lucerna again.

| Setting in an output's row | Values |
| --- | --- |
| **Blackmagic device** | The device this output goes to |
| Signal | 720p, 1080i, 1080p or 2160p, at 25 to 60 frames a second. Pick the one your switcher is set to. |
| **Key on its second connector** | For devices that have one: words on one connector and the key on the other |

Cameras on such a device are in **Library**, **Media**. Sound isn't sent.

## What was tried

Most add-ons came with version 0.2.13. Some were never tried with the real equipment: NDI with other NDI programs, Blackmagic with a real device, and lighting with real lights. Try them before a service, and [tell us](https://github.com/nilber79/lucerna-presenter/issues) how it goes.
