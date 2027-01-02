---
title: Setup
description: "Reference for the Setup screen of Lucerna Presenter: timers, messages, variables, appearance, language, profiles and files."
---
Setup has the tools for a service and Lucerna's own settings.

| Page | Described in |
| --- | --- |
| **Timers**, **Messages**, **Variables** | Here |
| **Actions** | [Actions and calendar](ref-actions.html) |
| **Commands** | [Commands](ref-commands.html) |
| **Lights**, **Questions and polls** | [Add-on settings](ref-add-ons.html). They are there while the add-on is on. |
| **Appearance**, **Profiles**, **Files** | Here |
| **Shortcuts** | [Keyboard and MIDI shortcuts](shortcuts.html) |
| **Add-ons** | [Add-on settings](ref-add-ons.html) |

On each page, drag a row to change the order. The same order is used in Present. The eye leaves something out of Present without deleting it. Actions and shortcuts can still use it.

## Timers

![Two timers in Setup](img/ref-timers.webp)

| Kind | Settings | What it does |
| --- | --- | --- |
| **Count down** | **from** a length, such as `5:00` or `1:30:00` | Counts to zero and then on into overtime |
| **To a time of day** | **until** a time, and the days | Counts to that time by itself on the days that are lit, and stops an hour after. The switch turns it off. |
| **Count up** | None | Counts up from zero |

Stage screens show every running timer. Show one to the audience in Present, with an action or through the API.

When a timer reaches zero, it can [run an action](ref-actions.html#runs-by-itself).

## Messages

![Two messages in Setup](img/ref-messages.webp)

| Column | Values |
| --- | --- |
| **Name in Lucerna** | What the button says. The room never sees it. |
| **What the screen says** | The words. Variables in braces work. |
| **Where** | **Audience**, **Stage**, or only on outputs you pick |
| **Look** | **Bar at the bottom**, or a template from **Library**, **Templates**, **Messages** |
| **Goes away after** | **Never**, or a number of seconds |
| Screen button | Shows it now |

On the stage, a message is a gold bar. If the output's layout has a box for messages, it shows there instead.

If a message says **Nobody sees …**, no output that is set up would show it.

## Variables

| Control | What it does |
| --- | --- |
| **New variable** | Adds one |
| Name | Click it to change it. Slides with the old name then show the name itself. |
| Value | Click it to change it |
| Bin | Deletes it |

The list under **From the music that plays** has those that fill themselves. [Variables](ref-live-content.html#variables) explains how to use all of them.

## Appearance

| Setting | Values |
| --- | --- |
| Colors | **Dark** (default), **Light** or **Same as the computer** |
| **Font for new text** | Any font on this computer. The default is Inter, which comes with Lucerna. |

The colors change only Lucerna's own windows. The font is for new text boxes, tables, presentations, songs, templates and passages. What you have stays as it is.

### Language

English or Spanish. At first, Lucerna uses the computer's language. Your songs, slides and names stay as you wrote them.

## Profiles

A profile limits what someone can change on this computer. Everyone can run the show: slides, timers, messages, actions and scripture.

| Right | What it allows |
| --- | --- |
| **Change slides and the library** | The run of show, songs, presentations, templates and media: Prepare and Library |
| **Change the sound** | The mixer and the Sound screen |
| **Turn outputs on and off** | Also picking another layout for an output, from Present |
| **Set up outputs** | The Outputs screen: displays, layouts, looks, TVs and phones |
| **Set up Lucerna** | The Setup screen |

**Full access** is always there and can change everything, the profiles too.

| Control | What it does |
| --- | --- |
| **+** | Makes a profile |
| **Use it now** | Changes to it. It stays when Lucerna starts again. |
| **PIN** | Asked for when someone changes to full access. At least 4 characters. |
| **Remove the PIN** | Anyone can then change to full access |

The PIN prevents accidents. It isn't protection against someone who means harm: it is kept in `settings.json`, where anyone who uses the computer can delete it.

## Files

| Control | What it does |
| --- | --- |
| **Your files are in** | The folder with your runs of show, songs, templates, layouts, overlays, Bibles and imported slides |
| **Open the folder** | Opens it in Windows, macOS or Linux |
| **Choose another folder…** | Copies your files to another folder and uses that from then on. The old ones stay. Nothing may be on the screens at that moment. |
| **Back to Documents** | Goes back to the usual place |

If the folder is on another drive or the network and can't be reached, Lucerna says so at the start. Connect it, then start Lucerna again.
