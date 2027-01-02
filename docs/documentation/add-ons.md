---
title: Use the add-ons
description: "The extras in Lucerna Presenter: captions, chords, Planning Center, polls, lights, NDI, audio effects and more. How to turn each one on and use it."
---
Not every church needs these, so they stay out of the way until you turn them on. All of them are free and come with Lucerna. Go to **Setup**, **Add-ons**, and click a switch.

![The Add-ons page](img/add-ons.webp)

> Most of these are new in version 0.2.13 and haven't been used in many churches yet. Try them at a rehearsal, and [tell us](https://github.com/nilber79/lucerna-presenter/issues) how it goes. Where something was never tried with the real equipment, this page says so.

## Planning Center

Make a run of show from a plan in Planning Center Services.

1. Turn it on and click **Connect…**. You sign in on Planning Center's own page, so Lucerna never sees your password.
2. In **Library**, **All runs of show**, click **From Planning Center…**.
3. Pick a plan and click **Make the run of show**.

Songs you don't have yet come with their words. Videos and pictures attached to the plan can come too. When the plan changes, choose **Update from Planning Center…** in the menu under the run of show's name. What you changed on your slides stays.

Lucerna only reads. It changes nothing in Planning Center.

## Chords

Show the band chords above the words, in any key.

1. In **Prepare**, **Words**, click the button with the note above a song's words.
2. Type chords in square brackets before the letter they're played on, such as `[G]Morning`. You can also paste a chart with the chords above the words.
3. Under **Song details**, pick the key under **Play in**, and a capo if you use one.
4. In **Outputs**, give the band's output the layout **Words with chords**.

The audience never sees the chords. Songs imported from ChordPro, OpenSong, OpenLP and several others bring theirs along. If you imported a song before 0.2.13, import it again to get them.

## Live captions

What is being said appears as text on the screens. Your computer does this itself, and the sound isn't sent anywhere.

1. Turn it on and click **Download**. The speech recognition is about 490 MB, once.
2. Pick the audio input under **Listen to**, and choose the language spoken.
3. Click **Try it here** and speak.
4. During the service, start and stop captions in **Present**, **Messages**.

The best source is a feed from the sound desk with only the people who speak. Some words will be wrong, names most of all, and it takes a fairly quick processor.

## Questions and polls

People send questions and vote with their phones. There's nothing to install and no account.

1. Turn it on. In **Setup**, **Questions and polls**, make your polls.
2. In **Present**, **Messages**, turn on **Take questions**.
3. Click the code button to show the code people scan. Their phones have to be on the same network as Lucerna.

Nothing they send shows on a screen until you click it. A poll's bars grow as votes come in, or appear when you close the voting.

## Visual effects

Snow, rain, confetti, embers, bubbles, light spots and stars. Put one over everything with **Library**, **Templates**, **Overlays**, **New overlay**, or on one slide with **Insert**, **Effect**.

## Metronome

A click for the musicians. In **Present**, open **Sounds** and click **Add metronome**. Then pick the mixes it's heard in. For in-ears only, first [make a mix](sound.html#make-a-separate-mix) that plays on the output your in-ears are on.

It can take its tempo from each song that comes on the screens.

## Audio effects

An equalizer, a compressor and a limiter for every strip and mix. They add an **Effects** button on the Sound screen.

## Lighting (DMX)

Send scenes to stage lights over the network, as sACN or Art-Net.

1. In **Setup**, **Lights**, name your lights and say which channels they listen to.
2. Make scenes: how bright each light is, and its color.
3. Go to a scene from the **Actions** tab in Present, or put it in an action, on a slide or on the calendar.

**Let go** hands the lights back to a lighting desk. This was tried with another DMX program, not with real lights yet.

## Timecode

Slides and actions follow the clock of a recorder, a playback computer or a lighting desk, over an audio cable (LTC) or MIDI timecode. In **Present**, click the timer button above the slides and turn on **Follow the timecode**.

## Fill and key

Lay words over cameras in a video switcher such as an ATEM, without extra hardware in the computer. You need two free display outputs.

1. In **Outputs**, choose a second display under **Key on display**.
2. In the switcher, choose the two as fill and key of a linear key, and turn on **Pre Multiplied Key**.

## NDI and OMT

Send an output over the network to OBS, vMix, a video switcher or another computer, and use what they send as a camera. Turn on **Send with NDI®** or **Send with OMT** in the output's row. With **See-through background**, others can lay your words over their cameras.

- **NDI** needs its own free software on this computer. The add-on shows where to get it.
- **OMT** needs nothing on this computer. vMix 29 works with it, and OBS with OMT's plugin.

Only the picture goes over, not the sound. OMT was tried with its own software. NDI wasn't tried with real NDI equipment yet.

NDI® is a registered trademark of Vizrt NDI AB.

## Blackmagic devices

Give an output to a DeckLink card or an UltraStudio, for SDI and video switchers. It needs Blackmagic's free Desktop Video software. Pick the device and the signal in the output's row. Cameras on such a device show up in **Library**, **Media**. This wasn't tried with a real card yet.

## Look something up

[Add-on settings](ref-add-ons.html) in the reference has every setting of every add-on.
