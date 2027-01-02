---
title: TVs, phones and browsers
description: "Reference for TVs, projectors, groups, the phone remote, the stage screen in a browser, drawing from a phone, the PIN and OSC in Lucerna Presenter."
---
These are the pages under **Equipment** on the Outputs screen.

## TVs and projectors

Lucerna turns TVs and projectors on and off over the network, and sets their input. Pick the kind under **Add a TV or projector**.

| Kind | Fields | How it is controlled |
| --- | --- | --- |
| **LG (webOS)** | IP address, keycode, MAC address | LG's Network IP Control, port 9761 |
| **Sony Bravia** | IP address, pre-shared key, MAC address | Sony's IP control, port 80 |
| **Roku TV** | IP address, MAC address | Roku's external control, port 8060 |
| **PJLink projector** | IP address, password if one is set | PJLink, port 4352 |
| **My own commands** | A [command](ref-commands.html) for **Turn on**, **Turn off** and **Set input** | Whatever the commands send |

[Control TVs and equipment](equipment.html#add-a-tv-or-projector) says what to turn on at the TV itself.

| Field | Meaning |
| --- | --- |
| **IP address** | The TV's address in your network. It has to stay the same. |
| **MAC address** | Wakes the TV when it is off. Take the one for the connection in use, cable or Wi-Fi. |
| **Keycode** | LG: 8 letters and numbers |
| **When turned on** | The input it goes to, or **Leave as it is** |

With **My own commands**, the command for **Set input** is sent whichever input you pick, so make one that goes to the input you use.

| State | Meaning |
| --- | --- |
| **On, HDMI 1** | It answered |
| **Off** | It answered that it is off |
| **Off, or not on this network** | It didn't answer. Many TVs don't when they are off. |
| **Warming up or cooling down** | A projector that takes its time |
| **Told to turn on** | With your own commands, Lucerna can't know more |

### Groups

A group is several TVs that are controlled as one. **Add group**, then drag TVs onto it. A TV can be in more than one. Groups are in the TV button at the top, in actions, and in the [API](api-actions.html#tv), beside the single TVs.

## Phones and browsers

![The page for phones and browsers](img/ref-phones.webp)

| Control | Default | What it does |
| --- | --- | --- |
| **Let them connect** | Off | Lets phones, browsers and programs on your network connect |
| **Phone remote**, **Stage screen**, **Drawing** | | The address of each page, with a button to copy it and one that shows a code to scan. |
| **For programs**, **WebSocket** | | The addresses for the [API](api.html), each with a button to copy it |
| **PIN** | Four digits | Needed for everything that changes the show |
| **New PIN** | | Makes another one. Phones that knew the old one ask for it. |
| **Take OSC messages** | Off | Listens for [OSC](api-osc.html) on UDP port 7382. OSC has no PIN. |

Phones have to be on the same network as the computer. The codes for the phone remote and for drawing contain the PIN, so show them only to people who may run the show.

### Phone remote

<img src="img/remote.webp" alt="The phone remote" width="280">

| Part | What it does |
| --- | --- |
| Slides | Tap one to show it |
| **Back**, **Next** | The same as in Present |
| Clear and black | The same as the [clear buttons](ref-present.html#clear-buttons) |
| **Bible** | Shows a passage by its reference |
| **More** | Actions, timers, messages, overlays and the other things you made |

### Stage screen

Any browser can be a stage screen: a tablet, a phone, or a small computer on a TV. It needs no PIN. The list on the page picks the layout:

| Choice | What it shows |
| --- | --- |
| **Words, to fit this screen** | The live words and the next ones, as large as they fit this screen, held upright too |
| A layout | The same as an output with that [layout](ref-outputs.html#layouts) |

Each browser remembers its own choice. The page connects again by itself when the network was away.

### Drawing

The page shows the live slide. What is drawn there shows at once on every screen that shows slides.

| Gesture or tool | What it does |
| --- | --- |
| One finger | Draws with the tool that is on |
| Two fingers | Zoom and move the slide |
| Tools | The same as [in Present](ref-present.html#drawing) |

Undo takes away only the lines drawn on this phone.

## Firewall

The first time, Windows asks whether Lucerna may use the network. Allow private networks. If you chose no, change it in **Windows Security**, **Firewall & network protection**, **Allow an app through firewall**. [Network and privacy](ref-network.html#ports-that-lucerna-opens) lists the ports.
