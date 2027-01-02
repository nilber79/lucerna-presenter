---
title: API actions
description: "Every action that the Lucerna Presenter API takes: its parameters, what it does, and how to send it over HTTP, WebSocket and OSC."
---
These are all 28 actions. They are the same over [HTTP](api-http.html), [WebSocket](api-websocket.html) and [OSC](api-osc.html).

In the examples, `HOST` is the address of the computer with Lucerna and `PIN` is its PIN. Over HTTP with `GET`, parameters go in the address. With `POST` and over WebSocket, the JSON goes in the body or the message. Over OSC, values follow the address in the order they are listed here.

## Parameters they share

| Parameter | How to give it |
| --- | --- |
| `which` | The name or the `id` of something you made in Lucerna. Both are in `lists` of the [state](api-state.html#lists). Capitals make no difference in a name. A number sent as text is taken as a name first, then as an `id`. If two things have the same name, the first one is used. |
| `on` | `true` or `false` in JSON. Everywhere, `1` and `0`, `on` and `off`, and `yes` and `no` work too. |
| Numbers | A number, or a number as text. |

An `id` stays the same when you rename the thing, so it is the safer choice for a button you don't want to touch again. Every `id` belongs to one computer: another computer can have other numbers. The number of a deleted action, timer, playlist, message, overlay, command or TV isn't given to a new one, so an old button can't start something else.

## Overview

| Action | Parameters | What it does |
| --- | --- | --- |
| [`next`](#next) |  | Goes to the next slide. |
| [`previous`](#previous) |  | Goes back one slide. |
| [`goto`](#goto) | `item`, `slide` | Puts one particular slide on the screens. |
| [`show_passage`](#show_passage) | `reference` | Shows a Bible passage from the translation in use, without changing the run of show. |
| [`black`](#black) | `on` | Turns the screens black, or brings them back. |
| [`clear_slide`](#clear_slide) |  | Takes the slide's words off. |
| [`clear_background`](#clear_background) |  | Takes the background off. |
| [`clear_all`](#clear_all) |  | Clears slide, background, messages, overlays, timers and music, and stops running actions. |
| [`clear_timers`](#clear_timers) |  | Takes timers off the audience's screens. |
| [`run_action`](#run_action) | `which` | Runs an action made in **Setup**, **Actions**. |
| [`set_variable`](#set_variable) | `name`, `value` | Gives a variable a value. |
| [`send_command`](#send_command) | `which` | Sends a command made in **Setup**, **Commands** to other equipment. |
| [`start_timer`](#start_timer) | `which` | Starts a timer from the beginning. |
| [`pause_timer`](#pause_timer) | `which` | Pauses a running timer, or lets a paused one go on. |
| [`reset_timer`](#reset_timer) | `which` | Stops a timer and sets it back to its start. |
| [`timer_on_screen`](#timer_on_screen) | `which`, `on` | Shows a timer to the audience, or takes it off. |
| [`play_playlist`](#play_playlist) | `which` | Plays a playlist. |
| [`stop_music`](#stop_music) |  | Fades out the music and stops it. |
| [`mute`](#mute) | `strip`, `on` | Mutes a strip of the mixer, or lets it be heard again. |
| [`fader`](#fader) | `strip`, `db` | Sets a strip's fader. |
| [`show_message`](#show_message) | `which` | Shows a message made in **Setup**, **Messages**, to the audience, the stage or both, as it is set there. |
| [`hide_messages`](#hide_messages) |  | Takes every message off, and audience questions and polls with them. |
| [`overlay`](#overlay) | `which`, `on` | Shows an overlay, or takes it off. |
| [`hide_overlays`](#hide_overlays) |  | Takes every overlay off. |
| [`output`](#output) | `which`, `on` | Turns an output on or off. |
| [`use_look`](#use_look) | `which` | Sets all outputs the way a look has them. |
| [`tv`](#tv) | `which`, `on` | Turns a TV, a projector or a group of them on or off. |
| [`tv_input`](#tv_input) | `which`, `input` | Puts a TV, a projector or a group on an HDMI input. |

## Slides

### `next` {#next}

Goes to the next slide. After the last slide of an item it goes on to the following item. If nothing is live, it puts the first slide up.

An action or playlist row that is set to run with Next runs, just as it does for the operator.

```
GET   http://HOST:7380/api/action?pin=PIN&action=next
JSON  {"action": "next"}
OSC   /lucerna/next
```

### `previous` {#previous}

Goes back one slide.

```
GET   http://HOST:7380/api/action?pin=PIN&action=previous
JSON  {"action": "previous"}
OSC   /lucerna/previous
```

### `goto` {#goto}

Puts one particular slide on the screens.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `item` | number | The row in the run of show, counted from 0. Headings, actions and playlists count too: use the position in `items` of the [state](api-state.html#run-of-show). |
| `slide` | number | The slide in that item, counted from 0. |

A row or slide that doesn't exist is ignored, and so is a heading, because it has no slides.

```
GET   http://HOST:7380/api/action?pin=PIN&action=goto&item=4&slide=1
JSON  {"action": "goto", "item": 4, "slide": 1}
OSC   /lucerna/goto 4 1
```

### `show_passage` {#show_passage}

Shows a Bible passage from the translation in use, without changing the run of show.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `reference` | text | A reference, the way you type it in Present: `John 3:16` or `john 3 16-18`. |

While a passage is up, `next` and `previous` go from verse to verse, `cursor` is `null` and `aside` holds the passage's name.

```
GET   http://HOST:7380/api/action?pin=PIN&action=show_passage&reference=John%203%3A16-17
JSON  {"action": "show_passage", "reference": "John 3:16-17"}
OSC   /lucerna/show_passage "John 3:16-17"
```

## Clear

### `black` {#black}

Turns the screens black, or brings them back.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `on` | true or false | `true` for black, `false` to show everything again. |

Nothing is cleared: what was on the screens is still there afterward.

```
GET   http://HOST:7380/api/action?pin=PIN&action=black&on=true
JSON  {"action": "black", "on": true}
OSC   /lucerna/black 1
```

### `clear_slide` {#clear_slide}

Takes the slide's words off. The background keeps playing.

```
GET   http://HOST:7380/api/action?pin=PIN&action=clear_slide
JSON  {"action": "clear_slide"}
OSC   /lucerna/clear_slide
```

### `clear_background` {#clear_background}

Takes the background off. The words stay.

```
GET   http://HOST:7380/api/action?pin=PIN&action=clear_background
JSON  {"action": "clear_background"}
OSC   /lucerna/clear_background
```

### `clear_all` {#clear_all}

Clears slide, background, messages, overlays, timers and music, and stops running actions.

`live` stays `true` and the cursor stays where it was, so `next` goes on with the following slide.

```
GET   http://HOST:7380/api/action?pin=PIN&action=clear_all
JSON  {"action": "clear_all"}
OSC   /lucerna/clear_all
```

### `clear_timers` {#clear_timers}

Takes timers off the audience's screens. They keep counting on stage screens.

```
GET   http://HOST:7380/api/action?pin=PIN&action=clear_timers
JSON  {"action": "clear_timers"}
OSC   /lucerna/clear_timers
```

## Actions, variables and commands

### `run_action` {#run_action}

Runs an action made in **Setup**, **Actions**. An action that is running starts over.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `which` | text or number | The name or the `id` of the action. Capitals make no difference. |

```
GET   http://HOST:7380/api/action?pin=PIN&action=run_action&which=Pre-service
JSON  {"action": "run_action", "which": "Pre-service"}
OSC   /lucerna/run_action Pre-service
```

### `set_variable` {#set_variable}

Gives a variable a value. Every slide, message and stage screen that uses it changes at once.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `name` | text | The variable's name, without braces. |
| `value` | text or number | The new value. An empty text empties it. |

A variable that doesn't exist yet is made.

```
GET   http://HOST:7380/api/action?pin=PIN&action=set_variable&name=Speaker&value=Anna
JSON  {"action": "set_variable", "name": "Speaker", "value": "Anna"}
OSC   /lucerna/set_variable Speaker Anna
```

### `send_command` {#send_command}

Sends a command made in **Setup**, **Commands** to other equipment.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `which` | text or number | The name or the `id` of the command. Capitals make no difference. |

The answer doesn't say whether the equipment took it. Lucerna shows problems to the operator.

```
GET   http://HOST:7380/api/action?pin=PIN&action=send_command&which=House%20lights%20down
JSON  {"action": "send_command", "which": "House lights down"}
OSC   /lucerna/send_command "House lights down"
```

## Timers

### `start_timer` {#start_timer}

Starts a timer from the beginning.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `which` | text or number | The name or the `id` of the timer. Capitals make no difference. |

```
GET   http://HOST:7380/api/action?pin=PIN&action=start_timer&which=Sermon
JSON  {"action": "start_timer", "which": "Sermon"}
OSC   /lucerna/start_timer Sermon
```

### `pause_timer` {#pause_timer}

Pauses a running timer, or lets a paused one go on.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `which` | text or number | The name or the `id` of the timer. Capitals make no difference. |

```
GET   http://HOST:7380/api/action?pin=PIN&action=pause_timer&which=Sermon
JSON  {"action": "pause_timer", "which": "Sermon"}
OSC   /lucerna/pause_timer Sermon
```

### `reset_timer` {#reset_timer}

Stops a timer and sets it back to its start.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `which` | text or number | The name or the `id` of the timer. Capitals make no difference. |

```
GET   http://HOST:7380/api/action?pin=PIN&action=reset_timer&which=Sermon
JSON  {"action": "reset_timer", "which": "Sermon"}
OSC   /lucerna/reset_timer Sermon
```

### `timer_on_screen` {#timer_on_screen}

Shows a timer to the audience, or takes it off.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `which` | text or number | The name or the `id` of the timer. Capitals make no difference. |
| `on` | true or false | `true` to show it, `false` to take it off. |

Stage screens show running timers either way.

```
GET   http://HOST:7380/api/action?pin=PIN&action=timer_on_screen&which=Sermon&on=true
JSON  {"action": "timer_on_screen", "which": "Sermon", "on": true}
OSC   /lucerna/timer_on_screen Sermon 1
```

## Media and sound

### `play_playlist` {#play_playlist}

Plays a playlist. One with only music plays as music; any other plays as the background.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `which` | text or number | The name or the `id` of the playlist. Capitals make no difference. |

```
GET   http://HOST:7380/api/action?pin=PIN&action=play_playlist&which=Welcome%20loop
JSON  {"action": "play_playlist", "which": "Welcome loop"}
OSC   /lucerna/play_playlist "Welcome loop"
```

### `stop_music` {#stop_music}

Fades out the music and stops it.

```
GET   http://HOST:7380/api/action?pin=PIN&action=stop_music
JSON  {"action": "stop_music"}
OSC   /lucerna/stop_music
```

### `mute` {#mute}

Mutes a strip of the mixer, or lets it be heard again.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `strip` | text | `video`, `music`, `web` or `main`. |
| `on` | true or false | `true` to mute, `false` to unmute. |

The metronome's strip and mixes of your own can't be reached this way.

```
GET   http://HOST:7380/api/action?pin=PIN&action=mute&strip=music&on=true
JSON  {"action": "mute", "strip": "music", "on": true}
OSC   /lucerna/mute music 1
```

### `fader` {#fader}

Sets a strip's fader.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `strip` | text | `video`, `music`, `web` or `main`. |
| `db` | number | The level in decibels, from -60 (silent) to 10. It is rounded to a whole number, and anything outside is brought to the nearest end. |

```
GET   http://HOST:7380/api/action?pin=PIN&action=fader&strip=main&db=-6
JSON  {"action": "fader", "strip": "main", "db": -6}
OSC   /lucerna/fader main -6
```

## Messages and overlays

### `show_message` {#show_message}

Shows a message made in **Setup**, **Messages**, to the audience, the stage or both, as it is set there.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `which` | text or number | The name or the `id` of the message. Capitals make no difference. |

A message with a time under **Goes away after** leaves by itself.

```
GET   http://HOST:7380/api/action?pin=PIN&action=show_message&which=Two%20minutes
JSON  {"action": "show_message", "which": "Two minutes"}
OSC   /lucerna/show_message "Two minutes"
```

### `hide_messages` {#hide_messages}

Takes every message off, and audience questions and polls with them.

```
GET   http://HOST:7380/api/action?pin=PIN&action=hide_messages
JSON  {"action": "hide_messages"}
OSC   /lucerna/hide_messages
```

### `overlay` {#overlay}

Shows an overlay, or takes it off.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `which` | text or number | The name or the `id` of the overlay. Capitals make no difference. |
| `on` | true or false | `true` to show it, `false` to take it off. |

```
GET   http://HOST:7380/api/action?pin=PIN&action=overlay&which=Logo&on=true
JSON  {"action": "overlay", "which": "Logo", "on": true}
OSC   /lucerna/overlay Logo 1
```

### `hide_overlays` {#hide_overlays}

Takes every overlay off.

```
GET   http://HOST:7380/api/action?pin=PIN&action=hide_overlays
JSON  {"action": "hide_overlays"}
OSC   /lucerna/hide_overlays
```

## Outputs and equipment

### `output` {#output}

Turns an output on or off.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `which` | text or number | The name or the `id` of the output. Capitals make no difference. |
| `on` | true or false | `true` to turn it on, `false` to turn it off. |

It works while the outputs are locked in Lucerna's window. An output without a display can't be turned on.

```
GET   http://HOST:7380/api/action?pin=PIN&action=output&which=Audience&on=true
JSON  {"action": "output", "which": "Audience", "on": true}
OSC   /lucerna/output Audience 1
```

### `use_look` {#use_look}

Sets all outputs the way a look has them.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `which` | text or number | The name or the `id` of the look. Capitals make no difference. |

```
GET   http://HOST:7380/api/action?pin=PIN&action=use_look&which=Worship
JSON  {"action": "use_look", "which": "Worship"}
OSC   /lucerna/use_look Worship
```

### `tv` {#tv}

Turns a TV, a projector or a group of them on or off.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `which` | text or number | The name or the `id` of the TV or the group, or `all` for every one. |
| `on` | true or false | `true` to turn it on, `false` to turn it off. |

```
GET   http://HOST:7380/api/action?pin=PIN&action=tv&which=all&on=true
JSON  {"action": "tv", "which": "all", "on": true}
OSC   /lucerna/tv all 1
```

### `tv_input` {#tv_input}

Puts a TV, a projector or a group on an HDMI input.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `which` | text or number | The name or the `id` of the TV or the group. Capitals make no difference. |
| `input` | number | The HDMI input, from 1 to 9. |

```
GET   http://HOST:7380/api/action?pin=PIN&action=tv_input&which=Lobby%20TV&input=2
JSON  {"action": "tv_input", "which": "Lobby TV", "input": 2}
OSC   /lucerna/tv_input "Lobby TV" 2
```
