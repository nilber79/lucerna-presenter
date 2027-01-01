---
title: Picture and drawing
description: "Get a picture of the live slide from Lucerna Presenter, and draw, point and zoom on it from your own program."
---
These two addresses are what the drawing page for phones uses. With them, a program of your own can show the live slide, draw on it, point at it and zoom in.

Both belong to the [HTTP interface](api-http.html) and need the PIN.

## GET /api/picture

Gives the picture that the audience sees, with everything on it, as a JPEG about 960 × 540 pixels large.

```
curl -H "X-Pin: PIN" -D - -o slide.jpg "http://HOST:7380/api/picture?seen=0"
```

| Parameter | Meaning |
| --- | --- |
| `seen` | The `X-Version` of the last picture you got, or 0 for the first. It must come first in the address, so send the PIN in the `X-Pin` header. |

| Status | Meaning |
| --- | --- |
| `200` | A newer picture, as `image/jpeg`. The header `X-Version` has its number. |
| `204` | Nothing newer than `seen`. |
| `403` | The PIN is wrong or missing. |

Lucerna only makes pictures while someone asks for them: until 3 seconds after the last request. So the first request usually gets `204`. Ask again, a few times a second, and send the number of the picture you have each time.

## POST /api/draw

Draws on the live slide. It shows at once on every screen that shows slides.

```
curl -X POST http://HOST:7380/api/draw \
  -H "X-Pin: PIN" \
  -d '{"pen": 7, "steps": [{"do": "line", "start": true, "color": 1, "width": 2, "points": [[0.1, 0.1], [0.9, 0.9]]}]}'
```

| Field | Type | Meaning |
| --- | --- | --- |
| `pen` | Whole number above 0 | A number you choose for your program. It keeps your lines apart from those of others. |
| `steps` | List | What to do, in order. At most 4,000; the rest is left out. |

| Status | Body | Meaning |
| --- | --- | --- |
| `200` | `{"ok":true}` | Passed on. Steps that can't be read are skipped. |
| `400` | `Not a drawing` | It isn't JSON, or `pen` or `steps` is missing. |
| `403` | `Wrong or missing PIN` | The PIN is wrong or missing. |

### Places

A place is `[x, y]`, as shares of the picture from its top left corner. `[0, 0]` is the top left, `[0.5, 0.5]` the middle and `[1, 1]` the bottom right. Places can go a little past the edge; anything below -1 or above 2 is brought back to that.

They count on the picture as it is shown now. If you zoomed in, they are places in the zoomed picture.

### Steps

| `do` | Other fields | What it does |
| --- | --- | --- |
| `line` | `start`, `points`, `color`, `width`, `high` | With `"start": true`, begins a new line at the first point. Without it, goes on with your last line. |
| `erase` | `points` | Takes away the lines at these places. |
| `point` | `at` | Puts the red pointer at a place. `null` takes it off. |
| `zoom` | `by`, `at` | Zooms by a factor around a place. 1.25 comes closer and 0.8 goes back. Allowed are 0.1 to 10 in one step, and the slide can become 8 times as large. |
| `move` | `by` | Moves the zoomed slide by `[x, y]`. |
| `undo` | | Takes your last line away. |
| `clear` | | Takes all lines away. |
| `whole` | | Shows the whole slide again. |

### Looks of a line

| `color` | | `width` | |
| --- | --- | --- | --- |
| 0 | Yellow | 0 | Thin |
| 1 | Red | 1 | Medium |
| 2 | Blue | 2 | Thick |
| 3 | Green | | |
| 4 | White | | |
| 5 | Black | | |

With `"high": true` the line is see-through and wide, like a highlighter.

Lines, pointer and zoom go away when another slide comes up or the slide is cleared. Nothing is saved in the presentation.

### A line in parts

To show a line while it is drawn, send the first part with `start` and the rest without:

```json
{"pen": 7, "steps": [{"do": "line", "start": true, "color": 0, "width": 1, "points": [[0.20, 0.50], [0.25, 0.50]]}]}
```

```json
{"pen": 7, "steps": [{"do": "line", "points": [[0.30, 0.51], [0.35, 0.52]]}]}
```
