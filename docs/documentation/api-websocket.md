---
title: WebSocket
description: "Follow every change in Lucerna Presenter as it happens and send actions over one connection: the address, the messages and the answers."
---
The WebSocket sends you the state of the show after every change, so a button can light up at once when something goes live. You can send actions on the same connection.

## Connect

```
ws://HOST:7381/?pin=PIN
```

The port is always the HTTP port plus 1. Without the PIN you can still connect and read, and you can give the PIN with each message instead. Any path works, and no subprotocol is needed.

Up to 32 programs can be connected at the same time. If Lucerna closes or the switch is turned off, the connection ends. Try again every few seconds until it is back.

## What you receive

Every message is one JSON object in a text frame. There are two kinds.

### The state

It comes as soon as you connect, and again after every change. It has the same fields as [`GET /api/state`](api-http.html#get-apistate), with one difference:

> `items` is left out when the run of show hasn't changed since the last message on this connection. Keep the last `items` you got.

You can tell a state from an answer by its `version`. While a timer runs, a state arrives every second.

### The answer to an action

```json
{"ok": true}
```

```json
{"ok": false, "error": "unknown action \"fly\""}
```

Answers come in the order of your messages. They carry no number of their own, and states can come in between.

## What you send

Send one [action](api-actions.html) in each text message:

```json
{"action": "goto", "item": 4, "slide": 1}
```

If the PIN wasn't in the address, or to use another one, add it:

```json
{"action": "next", "pin": "1234"}
```

| Answer | Reason |
| --- | --- |
| `"wrong or missing PIN"` | It comes after half a second, which slows down guessing. |
| `"not JSON: …"` | The message isn't valid JSON. |
| `"unknown action …"` and the like | The same [errors](api.html#errors) as over HTTP. |

A wrong message doesn't end the connection.

## An exchange from start to end

```
→ connect to ws://HOST:7381/?pin=PIN
← {"version": 41, "cursor": {"item": 4, "slide": 0}, "items": […], …}
→ {"action": "next"}
← {"ok": true}
← {"version": 42, "cursor": {"item": 4, "slide": 1}, …}
→ {"action": "fly"}
← {"ok": false, "error": "unknown action \"fly\""}
```

[Examples](api-examples.html#follow-the-show) has complete programs.
