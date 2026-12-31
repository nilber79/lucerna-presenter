---
title: Control from other programs
description: Run Lucerna Presenter from a Stream Deck, Companion, a script or show control, over HTTP, WebSocket or OSC.
---
A Stream Deck, Bitfocus Companion, a lighting desk or a script of your own can run Lucerna over the network.

## Turn it on

In **Outputs**, **Phones and browsers**, turn on **Let them connect**. The page shows the address, such as `http://192.168.1.20:7380`, and the PIN. In the examples below, replace `ADDRESS` and `PIN` with yours.

Lucerna's own description of all this, for the version you have, is at `http://ADDRESS:7380/api`.

| Way | Where | PIN |
| --- | --- | --- |
| Web requests (HTTP) | Port 7380 | Needed to change the show |
| WebSocket | Port 7381 | Needed |
| OSC | UDP port 7382, after you turn on **Take OSC messages** | None: anyone on the network can send |

If you changed the first port, the others are the two after it.

## Stream Deck

Use the **Website** action with **GET request in background**, and an address like one of these:

```
http://ADDRESS:7380/api/action?pin=PIN&action=next
http://ADDRESS:7380/api/action?pin=PIN&action=run_action&which=Start%20of%20service
```

## Companion

Add the **Generic: HTTP** connection and use the same addresses. To light up buttons with what's live, add **Generic: WebSocket** with `ws://ADDRESS:7381/?pin=PIN`. It gets the state below with every change.

## Web requests

| Request | What it does |
| --- | --- |
| `GET /api/state` | Gives the show's state as JSON |
| `GET /api/action` | Does something, with the values in the address: `?pin=PIN&action=goto&item=0&slide=2` |
| `POST /api/action` | The same as JSON: `{"action": "goto", "item": 0, "slide": 2}`, with the PIN in an `X-Pin` header or as `?pin=PIN` |

## WebSocket

Connect to `ws://ADDRESS:7381/?pin=PIN`. Lucerna sends the state at once and after every change. `items` is only there when the run of show changed.

Send actions as the same JSON as above. Each gets `{"ok": true}` or `{"ok": false, "error": "..."}` back.

## OSC

The address is `/lucerna/` and the action's name, with its values in the order of the table below:

```
/lucerna/next
/lucerna/goto 0 2
/lucerna/run_action "Start of service"
```

## Actions

`which` is the name or the id of the thing.

| Action | Values | Notes |
| --- | --- | --- |
| `next`, `previous` | | |
| `goto` | `item`, `slide` | Both count from 0 |
| `black` | `on` | `true` or `false` |
| `clear_slide`, `clear_background`, `clear_all`, `clear_timers` | | |
| `set_variable` | `name`, `value` | |
| `run_action` | `which` | |
| `start_timer`, `reset_timer` | `which` | |
| `pause_timer` | `which` | Pauses it, or lets it go on |
| `timer_on_screen` | `which`, `on` | |
| `play_playlist` | `which` | |
| `stop_music` | | |
| `show_message` | `which` | |
| `hide_messages` | | |
| `show_passage` | `reference` | Such as `John 3:16-18`. Next and previous then go from verse to verse. |
| `overlay` | `which`, `on` | |
| `hide_overlays` | | |
| `use_look` | `which` | |
| `output` | `which`, `on` | |
| `send_command` | `which` | A command made in Setup |
| `tv` | `which`, `on` | A TV or projector, or `all` |
| `tv_input` | `which`, `input` | The HDMI input, from 1 |
| `mute` | `strip`, `on` | The strip is `video`, `music`, `web` or `main` |
| `fader` | `strip`, `db` | From -60 (silent) to 10 |

## State

| Field | What it holds |
| --- | --- |
| `version` | Changes with every change |
| `live`, `black`, `slide_cleared` | `true` or `false` |
| `cursor`, `next` | `{item, slide}` |
| `aside` | The name of a passage shown from outside the run of show |
| `current_text`, `next_text`, `notes` | The words |
| `background`, `media_loop` | What plays |
| `variables` | `{name: value}` |
| `timers` | The running ones: `[{name, time, overtime}]` |
| `run_of_show` | Its name |
| `items` | `[{name, kind, slides: [text]}]` |
| `lists` | Everything `which` can name, each as `[{id, name}]` |

## Pages for browsers

| Address | What it is |
| --- | --- |
| `/` | The phone remote |
| `/stage` | A stage screen |
| `/draw` | Drawing on the live slide |

## The other way around

To have Lucerna send commands to OBS, Companion or other equipment, see [TVs and other equipment](equipment.html#send-commands).
