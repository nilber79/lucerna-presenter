---
title: How Lucerna works
description: "The ideas behind Lucerna Presenter: runs of show, items, slides, layers, outputs, layouts, templates and looks, and how they fit together."
---
This page explains how the parts of Lucerna fit together. Read it once, and the rest of the documentation is easier to follow.

## From the library to the room

1. The **library** keeps your songs and presentations.
2. A **run of show** is the plan for one service. It is a list of items, in order: songs, presentations, videos, playlists, actions and headings.
3. Each item has **slides**. One slide at a time is **live**.
4. **Outputs** show what is live. There is one for each display, and each has a **layout** that says how it shows things.

You plan in **Prepare**, and run the service in **Present**. What you do in one never disturbs the other: an edit reaches the screens only when you say so.

## Layers

What the audience sees is made of layers, from the back to the front:

| Layer | What is on it | Clear it with |
| --- | --- | --- |
| Background | A color, gradient, picture, video, camera or web page | The picture button |
| Slide | The words and everything else on the slide | <kbd>C</kbd>, or the text button |
| Messages | Messages, questions, polls and live captions | The speech bubble button |
| Overlays | Logos, lower thirds and effects | The layers button |
| Timers | Timers you show to the audience | The timer button |
| Black | Nothing but black, over all the others | <kbd>B</kbd> |

Messages and overlays share one place: the one you showed last lies on top.

Each layer stays until you clear it or replace it. That is why a video keeps playing while the verses of a song change, and why a logo stays while slides go by. Music is separate from all of them.

**Black** hides everything without clearing it.

## Songs and presentations

A **presentation** is a list of slides you design one by one.

A **song** is made of parts, such as *Verse 1* and *Chorus*. An **arrangement** puts the parts in order, and Lucerna makes the slides. You type the chorus once, however often you sing it.

Both are kept in the library when you make them. A run of show has its own copy, so last month's service doesn't change when you edit a song today.

## Templates, layouts, overlays and looks

These four are easy to mix up:

| | Decides | Made in |
| --- | --- | --- |
| **Template** | How your slides look: font, colors, places, background | **Library**, **Templates** |
| **Layout** | What one output shows, and how: whole slides, or large words with a clock | **Outputs**, **Layouts** |
| **Overlay** | What lies over the slides and stays there | **Library**, **Templates**, **Overlays** |
| **Look** | How all outputs are set together: which are on, and with which layout | **Outputs**, **Looks** |

## The audience and the stage

An output with the layout **Slides** shows slides just as they were designed. In these pages, *the audience* means every output like that.

All other layouts are for the stage. They take the words from the live slide and draw them their own way, with the next words, notes, timers or a clock.

Messages, overlays and timers each say whether they are for the audience, for the stage or for both.

## Doing things by themselves

- An **action** is a list of steps that runs with one click.
- A **step on a slide** runs when that slide comes up.
- The **calendar** runs actions at a time of day.
- A **shortcut** ties a key, a pad or a MIDI message to something.
- The **[API](api.html)** lets other programs do all of that from outside.

## What is saved, and where

Lucerna saves by itself, about a second after each change. Songs, runs of show and designs are files in your **Lucerna Presenter** folder, and you can copy them to another computer. Everything about this computer, such as displays, TVs and passwords, stays on it. [Files and formats](ref-files.html) lists every folder.
