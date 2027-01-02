---
title: API state
description: "Every field of the state that Lucerna Presenter gives to other programs: what is live, timers, variables, the run of show, lists and stage layouts."
---
The state is one JSON object that says what is live, what comes next, what there is to start, and what stage screens show. You get it from [`GET /api/state`](api-http.html#get-apistate), and from the [WebSocket](api-websocket.html) after every change. All fields are always there, except `items` over the WebSocket.

## All fields

| Field | Type | Meaning |
| --- | --- | --- |
| `version` | Number | Goes up with every change of anything else here. It starts again when Lucerna starts. |
| [`live`](#what-is-live) | True or false | Whether something has been put up |
| [`aside`](#what-is-live) | Text or `null` | The name of something shown from outside the run of show, such as a Bible passage |
| [`black`](#what-is-live) | True or false | Whether the screens are black |
| [`slide_cleared`](#what-is-live) | True or false | Whether the words were cleared |
| [`cursor`](#what-is-live) | Object or `null` | The live slide, as `{"item": 4, "slide": 0}` |
| [`next`](#what-is-live) | Object or `null` | The slide that comes next, in the same form |
| [`current_text`](#words) | Text | The words of the live slide |
| [`next_text`](#words) | Text | The words of the next slide |
| [`notes`](#words) | Text | The stage notes of the live slide |
| [`background`](#background-and-playlist) | Text or `null` | The file name of the video or picture behind the slide |
| [`media_loop`](#background-and-playlist) | Text or `null` | The playlist in the background and its place |
| [`variables`](#variables) | Object | Every variable with its value |
| [`timers`](#timers) | List | The timers that run |
| [`run_of_show`](#run-of-show) | Text or `null` | The name of the open run of show |
| [`items`](#run-of-show) | List | Its rows, with the words of every slide |
| [`lists`](#lists) | Object | Everything that actions can name |
| [`stage_message`](#stage-screens) | Text | The message on the stage, or an empty text |
| [`stage_layouts`](#stage-screens) | List | What each stage layout shows now |

## What is live

| Situation | `live` | `cursor` | `slide_cleared` | `black` | `aside` |
| --- | --- | --- | --- | --- | --- |
| Nothing was put up yet | `false` | `null` | `false` | `false` | `null` |
| A slide is live | `true` | Its place | `false` | `false` | `null` |
| The slide was cleared | `true` | Still its place | `true` | `false` | `null` |
| The screens are black | `true` | Its place | As before | `true` | `null` |
| A Bible passage is up | `true` | `null` | `false` | `false` | `"John 3 BSB"` |
| Everything was cleared | `true` | Still its place | `true` | `false` | `null` |

So whether the audience sees words is not `live` alone. They do when `live` is `true` and both `black` and `slide_cleared` are `false`.

`item` and `slide` count from 0. `next` is `null` after the last slide and while a passage is up.

## Words

`current_text`, `next_text` and `notes` are plain text. Lines are parted by `\n`, and two text boxes on a slide by an empty line. They are empty when there are no words, such as on a slide with only a picture.

`current_text` and `next_text` are the words that stage screens show.

## Background and playlist

```json
"background": "Embers.mp4",
"media_loop": "Welcome loop, 1 of 4"
```

`background` has only the file's name, not its folder. `media_loop` is filled while a playlist plays in the background. It is a sentence in Lucerna's language, for people to read.

## Variables

An object with the name and the value of every variable, in text:

```json
"variables": {
  "Speaker": "Pastor James",
  "Media time left": "0:42",
  "Temperature": "54°F"
}
```

Your own variables are there, and these that fill themselves. They are empty when there is nothing to say.

| Name | Value |
| --- | --- |
| `Media length`, `Media time left` | How long the video on the screens is, and how long it still plays |
| `Music title`, `Music artist`, `Music album` | The song that plays |
| `Music credits` | Title, artist and album in one line |
| `Music length`, `Music time left` | How long that song is, and how long it still plays |
| `Weather`, `Temperature`, `Weather high`, `Weather low`, `Weather place` | The weather, if a place is set |

## Timers

Only timers that run are listed:

```json
"timers": [
  { "name": "Sermon", "time": "29:59", "overtime": false }
]
```

| Field | Type | Meaning |
| --- | --- | --- |
| `name` | Text | The timer's name |
| `time` | Text | The time as shown, such as `29:59`, or `-0:12` when it is over |
| `overtime` | True or false | Whether a countdown has passed zero |

Paused timers and timers that weren't started aren't here. All timers are in `lists`.

## Run of show

```json
"run_of_show": "Sunday morning",
"items": [
  { "name": "Gathering", "kind": "presentation", "slides": [] },
  { "name": "Welcome", "kind": "presentation", "slides": ["Welcome home today", "New here?\n\nStop by the welcome desk."] },
  { "name": "Blessed Assurance", "kind": "song", "slides": ["Blessed assurance, Jesus is mine!"] }
]
```

| Field | Type | Meaning |
| --- | --- | --- |
| `name` | Text | The row's name |
| `kind` | Text | `song` or `presentation`. Anything that isn't a song is `presentation`. |
| `slides` | List of texts | The words of each slide, in order. A slide without words is an empty text. |

The position in the list, from 0, is the `item` of [`goto`](api-actions.html#goto). Headings, actions and playlists in the run of show are rows too. They have no slides.

## Lists

Everything that `which` in an [action](api-actions.html) can name:

| Field | Holds | Used by |
| --- | --- | --- |
| `actions` | Your actions | `run_action` |
| `timers` | All timers | `start_timer`, `pause_timer`, `reset_timer`, `timer_on_screen` |
| `playlists` | Playlists | `play_playlist` |
| `messages` | Messages | `show_message` |
| `overlays` | Overlays | `overlay` |
| `looks` | Looks | `use_look` |
| `commands` | Commands | `send_command` |
| `tvs` | TVs, projectors and groups of them | `tv`, `tv_input` |
| `outputs` | Outputs, with `on`: whether each one is on | `output` |
| `scripture` | `true` if a Bible is installed, so that `show_passage` can work | |

Each list but `scripture` has entries of this form:

```json
"timers": [
  { "id": 1, "name": "Service starts" },
  { "id": 2, "name": "Sermon" }
],
"outputs": [
  { "id": 1, "name": "Audience", "on": true }
]
```

An output's `on` is `true` only while it shows on its display. One that waits for a display that is unplugged is `false`.

## Stage screens

These fields are for the stage screen in the browser. They describe each layout as it should look at this moment, so a program of your own can draw it too.

`stage_message` is the message for the stage. `stage_layouts` has one entry for each layout:

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | Text | `slides`, `stage-words`, `stage-slides`, `timers`, `clock`, or `custom:` and the name of a layout of yours. The layout for chords is there while that add-on is on. |
| `name` | Text | The layout's name |
| `background` | Color | The color behind it |
| `chord_color` | Color or `null` | The color of chords |
| `message_box` | True or false | Whether one of its boxes shows messages. If not, show `stage_message` in a bar of your own. |
| `boxes` | List | What is on it, from back to front |

Colors are text in the form `#071629`. Each box has these fields:

| Field | Type | Meaning |
| --- | --- | --- |
| `x`, `y`, `width`, `height` | Number | Its place, as shares of the screen's width and height |
| `turn` | Number | How far it is turned, in degrees |
| `text` | Text | The words in it now |
| `chords` | List or `null` | Words with chords: a list of lines, and each line a list of pairs such as `["G", "Morning "]` |
| `clock` | Text or `null` | The form of a clock. Your program fills in the time itself. |
| `slide` | True or false | Whether the box shows the whole slide |
| `late` | True or false | Whether a timer in it is over its time |
| `size` | Number | The size of the text, as a share of the screen's height |
| `color` | Color | The text's color |
| `bold`, `italic` | True or false | |
| `outline`, `outline_width` | Color or `null`, number | The outline of the letters. Its width is a share of the text's size. |
| `fill` | Color or `null` | The color of the box |
| `border`, `border_width` | Color or `null`, number | The box's border. Its width is a share of the screen's height. |
| `corner_radius` | Number | How round its corners are |
| `align` | Text | `left`, `center` or `right` |
| `valign` | Text | `start` (top), `center` or `end` (bottom) |

| `clock` | Example |
| --- | --- |
| `seconds` | 10:30:05, on a 12-hour clock without AM and PM |
| `short` | 10:30, in the same way |
| `seconds_am_pm`, `short_am_pm` | 10:30:05 AM, 10:30 AM |
| `seconds_24`, `short_24` | 10:30:05, 10:30, on a 24-hour clock |
| `day` | Sunday, January 3 |
| `date` | January 3, 2027 |
