---
title: API examples
description: "Ready-made examples for the Lucerna Presenter API: Stream Deck, Companion, curl, PowerShell, Python, JavaScript and QLab."
---
Replace `HOST` and `PIN` with yours. Both are in **Outputs**, **Phones and browsers**.

## Stream Deck

Use the action **Website** from the group System, and turn on **GET request in background**. One address is one button:

| Button | Address |
| --- | --- |
| Next | `http://HOST:7380/api/action?pin=PIN&action=next` |
| Back | `http://HOST:7380/api/action?pin=PIN&action=previous` |
| Black | `http://HOST:7380/api/action?pin=PIN&action=black&on=true` |
| Clear the words | `http://HOST:7380/api/action?pin=PIN&action=clear_slide` |
| Start of service | `http://HOST:7380/api/action?pin=PIN&action=run_action&which=Start%20of%20service` |

## Companion

For buttons that do something:

1. In Companion, add the connection **Generic: HTTP Requests** with the base address `http://HOST:7380`.
2. Give a button a **GET** with the address `/api/action?pin=PIN&action=next`.

For buttons that show what is live:

1. Add the connection **Generic: WebSocket** with the address `ws://HOST:7381/?pin=PIN`.
2. Let it put the message it receives into a variable, and take out the field you need, such as `$.current_text` or `$.black`.

The names in Companion can differ a little between its versions.

## curl

```
curl http://HOST:7380/api/state
curl "http://HOST:7380/api/action?pin=PIN&action=next"
curl -X POST http://HOST:7380/api/action -H "X-Pin: PIN" \
  -d '{"action": "set_variable", "name": "Speaker", "value": "Anna"}'
```

## PowerShell

```powershell
$lucerna = "http://HOST:7380"
$headers = @{ "X-Pin" = "PIN" }

# What is live?
$state = Invoke-RestMethod "$lucerna/api/state"
$state.current_text

# Start a timer
$body = @{ action = "start_timer"; which = "Sermon" } | ConvertTo-Json
Invoke-RestMethod "$lucerna/api/action" -Method Post -Headers $headers -Body $body
```

To send letters with accents from Windows PowerShell 5.1, turn the body into UTF-8 first: `-Body ([Text.Encoding]::UTF8.GetBytes($body))`.

## Python

This needs nothing but Python:

```python
import json
import urllib.request

LUCERNA = "http://HOST:7380"
PIN = "PIN"


def state():
    with urllib.request.urlopen(f"{LUCERNA}/api/state") as answer:
        return json.load(answer)


def act(action, **values):
    body = json.dumps({"action": action, **values}).encode()
    request = urllib.request.Request(
        f"{LUCERNA}/api/action", data=body, headers={"X-Pin": PIN}
    )
    with urllib.request.urlopen(request) as answer:
        return json.load(answer)


# Show the first slide of a song, wherever it is in the run of show.
names = [item["name"] for item in state()["items"]]
act("goto", item=names.index("Amazing Grace"), slide=0)
```

A wrong PIN or action raises `urllib.error.HTTPError`. Its `read()` has the reason.

## Follow the show

This JavaScript runs in a browser and in Node.js 22 or newer. It prints the words on the screens whenever they change, and connects again by itself.

```javascript
let words = null;

function follow() {
  const socket = new WebSocket("ws://HOST:7381/?pin=PIN");

  socket.onmessage = (event) => {
    const message = JSON.parse(event.data);
    if (!("version" in message)) {
      // An answer to an action.
      if (!message.ok) console.error(message.error);
      return;
    }
    const seen = message.live && !message.black && !message.slide_cleared;
    const now = seen ? message.current_text : "";
    if (now !== words) {
      words = now;
      console.log(words || "(no words on the screens)");
    }
  };

  socket.onclose = () => setTimeout(follow, 3000);
}

follow();
```

To do something on the same connection, send it once it is open: `socket.send(JSON.stringify({ action: "next" }))`.

## A lower third from your own page

A page of your own in OBS can show the words in any design. Add it as a browser source, and use the script above with `document.body.textContent = words` in place of `console.log`. If you only need the words over a camera, [NDI or OMT](add-ons.html#ndi-and-omt) does that without a page.

## QLab and other show control

Make a network cue with the type OSC message, to the address of the computer with Lucerna and port 7382:

```
/lucerna/run_action "Start of service"
/lucerna/goto 4 0
/lucerna/clear_all
```

[OSC](api-osc.html) has the types of values and what to check when nothing happens.

## A button that toggles

There is no action for "the other way around". Read the state first, then send the opposite:

```python
act("black", on=not state()["black"])
```
