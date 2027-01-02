---
title: OSC
description: "Control Lucerna Presenter with OSC messages: the port, the addresses, the types of values and what to watch for."
---
Lucerna takes OSC 1.0 messages over UDP. Turn on **Take OSC messages** in **Outputs**, **Phones and browsers** first.

## Where to send

Send to UDP port 7382 of the computer with Lucerna. The port is always the HTTP port plus 2. Lucerna never answers over OSC and sends no feedback.

> OSC has no PIN. While it is on, anyone on the network can run the show with it.

## Addresses

The address is `/lucerna/` and the name of the [action](api-actions.html). The values follow in the order listed for each action.

```
/lucerna/next
/lucerna/goto 4 1
/lucerna/run_action "Start of service"
/lucerna/fader "music" -12.0
```

A slash can stand for the underscore, for programs that build addresses in steps. `/lucerna/clear/all` is the same as `/lucerna/clear_all`.

| Action | Values, in order |
| --- | --- |
| `goto` | `item` `slide` |
| `black` | `on` |
| `set_variable` | `name` `value` |
| `show_passage` | `reference` |
| `timer_on_screen`, `output`, `overlay`, `tv` | `which` `on` |
| `tv_input` | `which` `input` |
| `mute` | `strip` `on` |
| `fader` | `strip` `db` |
| `run_action`, `start_timer`, `pause_timer`, `reset_timer`, `play_playlist`, `show_message`, `use_look`, `send_command` | `which` |
| All others | None |

## Types

| OSC type | Tag | Read as |
| --- | --- | --- |
| Integers | `i`, `h` | A number. For `on`, 0 is off and anything else is on. For `which`, it is the `id`. |
| Decimals | `f`, `d` | A number |
| Text | `s` | A name, a text, or a number written as text |
| True and false | `T`, `F` | `on` |

Values beyond those an action needs are ignored. Bundles are taken apart and every message in them is carried out at once; their time tags don't count.

## Buttons that send 0 when let go

Many controllers send `1` when a button is pressed and `0` when it is let go. Lucerna doesn't look at extra values, so `/lucerna/next 1` and then `/lucerna/next 0` goes on **two** slides. Set such a button to send only when it is pressed.

## When nothing happens

There is no answer, so check these in turn:

1. Is **Take OSC messages** on, and **Let them connect** too?
2. Does the message go to port 7382, over UDP?
3. Does the firewall let UDP through to Lucerna?
4. Does the same action work over [HTTP](api-http.html#get-apiaction)? The answer there names mistakes.
