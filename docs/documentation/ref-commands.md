---
title: Commands
description: "Reference for commands in Lucerna Presenter: HTTP requests, Companion, OBS, OSC, MIDI and network text, with every field and its format."
---
A command is a message that Lucerna sends to another program or device. Make them in **Setup**, **Commands**. Send them from the TV button at the top, or with an action, a slide or the calendar.

This page is about what Lucerna sends. To let other programs run Lucerna, see the [API](api.html).

![A command that sends a web request](img/ref-commands.webp)

| Control | What it does |
| --- | --- |
| **Send now** | Sends it, and says **Sent** or what went wrong |
| **Sends** | The kind. The fields below it change with that. |

Lucerna waits up to 4 seconds for an answer. In almost every text field, a [variable](ref-live-content.html#variables) in braces sends its value.

## Web request (HTTP)

| Field | Values |
| --- | --- |
| **Method** | **GET**, **POST** or **PUT** |
| **Address** | The whole address, with `http://` or `https://`. Values of variables are made safe for an address. |
| **Header** | One line, such as `Authorization: Bearer abc`. Only if the equipment asks for it. |
| **Body** | With POST and PUT. Values of variables are made safe for JSON when the body is JSON. |

An answer with a status from 400 on counts as a problem.

## Companion

| Field | Values |
| --- | --- |
| Address | The IP address of the computer with Companion, or `localhost`. The port is 8000 unless you add another, such as `192.168.1.20:8888`. |
| **Button** | Page, row and column, such as `1/0/0`. Rows and columns count from 0, so `1/0/0` is the top left button of page 1. Empty to only set variables. |
| **Does** | **Press the button**, **Hold it down** or **Let it go** |
| **Variables** | Custom variables of Companion that are set before the button is pressed. **Refresh value** gets the value it has now. |

Companion's HTTP API has to be on, in its settings.

## OBS

| Field | Values |
| --- | --- |
| Address | The IP address of the computer with OBS, or `localhost`. The port is 4455 unless you add another. |
| **Password** | From OBS: **Tools**, **WebSocket Server Settings**, **Show Connect Info** |
| **Does** | See below |

| **Does** | More fields |
| --- | --- |
| **Go to a scene** | **Scene**: its name exactly as in OBS |
| **Start recording**, **Stop recording** | |
| **Start streaming**, **Stop streaming** | |
| **Mute a source**, **Unmute a source** | **Source**: its name exactly as in OBS, such as `Mic/Aux` |
| **Start the virtual camera**, **Stop the virtual camera** | |
| **Save the replay buffer** | |

Starting something that runs already, or stopping what has stopped, isn't a problem. OBS 28 or newer has the WebSocket server built in.

## OSC

| Field | Values |
| --- | --- |
| Address | The IP address and port of the equipment, such as `192.168.1.30:53000`. It is sent over UDP. |
| **OSC address** | Such as `/cue/1/start` |
| **Values** | With spaces between them |

| You type | It is sent as |
| --- | --- |
| `1` | A whole number (`i`) |
| `0.5` | A decimal number (`f`) |
| `true`, `false` | A switch (`T`, `F`) |
| `word` | Text (`s`) |
| `"two words"` | Text with spaces |

UDP gives no answer, so **Sent** only means that it left the computer.

## MIDI

| Field | Values |
| --- | --- |
| **Device** | A MIDI device or port on this computer |
| **Message** | **Note, pressed and let go**, **Note on**, **Note off**, **Control change** or **Program change** |
| **Channel** | 1 to 16 |
| **Note**, **Velocity** | 0 to 127 |
| **Controller**, **Value** | 0 to 127 |
| **Program** | 0 to 127. Equipment that counts from 1 shows one more. |

## Network text (TCP or UDP)

| Field | Values |
| --- | --- |
| Address | The IP address and port |
| **Over** | **TCP** or **UDP** |
| **Text** | Exactly this is sent |

Much equipment wants a line end, which you type too:

| You type | It sends |
| --- | --- |
| `\r` | Carriage return |
| `\n` | Line feed |
| `\r\n` | Both |
| `\x1B` | The byte with that number, in two hex digits |
| `\\` | One backslash |

## Passwords

Passwords, headers and keys are kept in `settings.json` on this computer. They are left out when you export a run of show, so type them again on the other one.
