---
title: HTTP requests
description: "Every HTTP address of the Lucerna Presenter API: reading the state, doing actions, the picture of the slide, drawing, and the pages for browsers."
---
The HTTP interface is at `http://HOST:7380`. It speaks plain HTTP 1.1, without encryption. An [OpenAPI 3.1 file](openapi.json) describes it for other tools.

## All addresses

| Method | Address | PIN | What it does |
| --- | --- | --- | --- |
| `GET` | [`/api/state`](#get-apistate) | No | Gives the show's state |
| `GET` | [`/api/action`](#get-apiaction) | Yes | Does an action, given in the address |
| `POST` | [`/api/action`](#post-apiaction) | Yes | Does an action, given as JSON |
| `GET` | [`/api/picture`](api-drawing.html#get-apipicture) | Yes | Gives the live slide as a picture |
| `POST` | [`/api/draw`](api-drawing.html#post-apidraw) | Yes | Draws on the live slide |
| `GET` | [`/api`](#pages-for-browsers) | No | A short description of the API, as text |
| `GET` | [`/`](#pages-for-browsers) | No | The phone remote |
| `GET` | [`/stage`](#pages-for-browsers) | No | A stage screen |
| `GET` | [`/draw`](#pages-for-browsers) | No | Drawing from a phone or tablet |

Anything else gets `404`. Every answer has the header `Cache-Control: no-store`.

## GET /api/state

Gives the whole state of the show as `application/json`. [State](api-state.html) explains every field.

```
curl http://HOST:7380/api/state
```

```json
{
  "version": 41,
  "live": true,
  "aside": null,
  "black": false,
  "slide_cleared": false,
  "cursor": { "item": 4, "slide": 0 },
  "next": { "item": 4, "slide": 1 },
  "current_text": "Blessed assurance, Jesus is mine!\nO what a foretaste of glory divine!",
  "run_of_show": "Sunday morning"
}
```

This example is shortened. The real answer has all fields, every time.

## GET /api/action

Does one [action](api-actions.html), with the PIN and all parameters in the address. It suits buttons that can only open a web address.

```
curl "http://HOST:7380/api/action?pin=PIN&action=goto&item=4&slide=1"
```

| Parameter | Needed | Meaning |
| --- | --- | --- |
| `pin` | Unless it's in an `X-Pin` header | The PIN |
| `action` | Yes | The action's name |
| Others | Depends on the action | See [Actions](api-actions.html) |

Spaces can be `%20` or `+`. Write other special characters, such as `&`, `#` and letters with accents, the usual way for addresses, as `%26`, `%23` and so on, in UTF-8.

> A `GET` here changes the show. Don't put these addresses where a browser or a link checker opens them by itself.

## POST /api/action

Does one action, given as a JSON object. The `Content-Type` header doesn't matter.

```
curl -X POST http://HOST:7380/api/action \
  -H "X-Pin: PIN" \
  -d '{"action": "goto", "item": 4, "slide": 1}'
```

The body can be up to 4,096 bytes. There is one action in each request.

## Answers to an action

| Status | Body | Meaning |
| --- | --- | --- |
| `200` | `{"ok":true}` | Understood and passed on. [What an answer means](api.html#what-an-answer-means) has the details. |
| `400` | A sentence, such as `unknown action "fly"` | The action can't be read. [Errors](api.html#errors) lists them all. |
| `403` | `Wrong or missing PIN` | The PIN is wrong or missing. |

All of these are sent as `text/plain`, also the JSON of a `200`. If your program only reads JSON when the type says so, go by the status instead.

## Pages for browsers

These are the pages that phones and tablets open. They use the same API.

| Address | What it is |
| --- | --- |
| `/` | The [phone remote](ref-connections.html#phone-remote). It asks for the PIN once and keeps it in the browser. |
| `/stage` | A [stage screen](ref-connections.html#stage-screen). It needs no PIN. |
| `/draw` | [Drawing](ref-connections.html#drawing) on the live slide. It asks for the PIN. |
| `/api` | A short description of the API in the version that runs, as plain text. |
