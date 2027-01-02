---
title: API overview
description: "What the Lucerna Presenter API offers, how to turn it on, its ports, the PIN, errors and limits."
---
Other programs can run Lucerna over your local network: change slides, run actions, start timers, switch outputs, read what is live, and draw on the slide. This section describes every request, message and field.

## Interfaces

All of them do the same [actions](api-actions.html). Pick the one your program speaks.

| Interface | Address | PIN | Use it to |
| --- | --- | --- | --- |
| [HTTP](api-http.html) | `http://HOST:7380` | To change something | Send single requests from a button, a script or a browser |
| [WebSocket](api-websocket.html) | `ws://HOST:7381` | To change something | Get every change as it happens, and send actions on the same connection |
| [OSC](api-osc.html) | UDP port 7382 | None | Connect lighting desks, sound desks and show control |
| [MIDI](api-midi.html) | A MIDI device or port on the computer | None | Use pads, keyboards and sequencers |
| [Audience page](api-audience.html) | `http://HOST:7383` | None | Collect questions and votes from phones |

There is an [OpenAPI 3.1 file](openapi.json) for the HTTP interface. Tools such as Postman, Insomnia and code generators can read it.

The running program also describes itself in short at `http://HOST:7380/api`. Trust that page if it says something else than these do, because it always fits the version you have.

## Turn it on

1. Go to **Outputs**, **Phones and browsers**, and turn on **Let them connect**.
2. Note the address and the PIN on that page.
3. For OSC, also turn on **Take OSC messages**.
4. If Windows asks about the firewall, allow Lucerna on private networks.

Lucerna listens only while it runs and while the switch is on. Both switches are off in a new installation.

## Addresses and ports

`HOST` in these pages is the IP address of the computer with Lucerna. Use `localhost` for a program on the same computer.

| Port | Protocol | For | Can be changed |
| --- | --- | --- | --- |
| 7380 | TCP | HTTP | Yes, with `remote_port` in [`settings.json`](ref-files.html#application-data) |
| 7381 | TCP | WebSocket | Always the HTTP port plus 1 |
| 7382 | UDP | OSC | Always the HTTP port plus 2 |
| 7383 | TCP | Audience page | No |

Lucerna listens on every IPv4 network the computer is connected to. Give the computer a fixed address in your router, so that your buttons keep working.

## The PIN

The PIN is four digits, and is shown in **Outputs**, **Phones and browsers**. **New PIN** replaces it, and from then on the old one is refused everywhere.

Reading the state needs no PIN. Everything that changes the show does, and so does the picture of the live slide.

Give the PIN in one of these ways:

| Interface | Where |
| --- | --- |
| HTTP | In the header `X-Pin: 1234`, or as `pin=1234` in the address. If both are there, the header counts. |
| WebSocket | As `pin=1234` in the address you connect to, or as `"pin"` in each message. |
| OSC, MIDI | There is none. |

## Security

- Traffic isn't encrypted. Everyone who can see your network's traffic can read the PIN and the words on your slides.
- Four digits keep curious people out, not a determined attacker. Use the API on a network you trust, not on guest Wi-Fi.
- Don't forward these ports to the internet. To work from elsewhere, use a VPN.
- Everyone on the network can send OSC while it is on. Leave it off unless you use it.

## Names and ids

Actions, timers, playlists and other things you made are named by their name or by their `id`. Both are in [`lists`](api-state.html#lists). Items and slides in the run of show are named by their position, counted from 0.

## What an answer means

An `ok` says that Lucerna understood the action and passed it on. It doesn't say that the thing you named exists. An action for a timer that isn't there gets `ok` too, and nothing happens. To be sure, look at the state afterward.

Actions are carried out in the order they arrive, at most 50 milliseconds later.

## Errors

| HTTP status | Body | Reason |
| --- | --- | --- |
| 400 | `missing "action"` | There is no `action`. |
| 400 | `unknown action "fly"` | There is no such action. |
| 400 | `"goto" needs a number "slide"` | A parameter is missing, or isn't a number. |
| 400 | `"item" counts from 0` | The number is below 0. |
| 400 | `"run_action" needs "which": a name or an id` | `which` is missing. |
| 400 | `"black" needs "on": true or false` | `on` is missing or can't be read. |
| 400 | `"set_variable" needs a text "name"` | A text is missing. |
| 400 | `"strip" is video, music, web or main` | There is no such strip. |
| 400 | `not JSON: …` | The body isn't valid JSON. |
| 400 | `Not a drawing` | The body of a [drawing](api-drawing.html) can't be read. |
| 403 | `Wrong or missing PIN` | The PIN is wrong or missing. |
| 404 | `Not found` | There is no such address, or not with this method. |

The WebSocket gives the same words as `error`. OSC and MIDI give no answer at all.

## Limits

| What | Limit |
| --- | --- |
| Body of an action | 4,096 bytes |
| Body of a drawing | 256 KB and 4,000 steps |
| WebSocket connections at the same time | 32 |
| Time until an action is carried out | Up to 50 ms |

There is no limit on how often you ask. To follow the show, use the WebSocket instead of asking for the state again and again.

## Use from a web page

Lucerna sends no CORS headers, so a page from another website can't read its answers in a browser. Call the API from a program or your own server, or use the WebSocket, which browsers allow.

## Versions

The API has no version number of its own. New fields and actions can appear in any version of Lucerna, so ignore fields you don't know. These pages apply to Lucerna {{ site.lucerna }}.
