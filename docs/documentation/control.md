---
title: Use a Stream Deck or Companion
description: Run Lucerna Presenter from a Stream Deck, Bitfocus Companion, or a button of your own.
---
A button on a Stream Deck or in Bitfocus Companion can do almost anything that you do in Present. To write a program of your own, see the [API](api.html).

## Turn it on

1. Go to **Outputs**, **Phones and browsers**, and turn on **Let them connect**.
2. Note the address and the PIN. In the examples below, replace `HOST` and `PIN` with yours.
3. If Windows asks about the firewall, allow Lucerna on private networks.

To see whether it works, open `http://HOST:7380/api` in a browser on the other computer.

## Stream Deck

Without any other program:

1. Drag the action **Website** onto a button.
2. Turn on **GET request in background**.
3. Type an address such as this one:

```
http://HOST:7380/api/action?pin=PIN&action=next
```

To run an action you made in Lucerna, write its name. A space is `%20`:

```
http://HOST:7380/api/action?pin=PIN&action=run_action&which=Start%20of%20service
```

[Examples](api-examples.html#stream-deck) has the addresses for the most useful buttons.

## Companion

1. Add the connection **Generic: HTTP Requests**, and use the same addresses.
2. To light up buttons with what is live, add **Generic: WebSocket** with the address `ws://HOST:7381/?pin=PIN`. It gets the [state](api-state.html) with every change.

## Sound desk, lighting desk or QLab

Turn on **Take OSC messages** too. Then send messages such as these to UDP port 7382:

```
/lucerna/next
/lucerna/run_action "Start of service"
```

OSC has no PIN, so leave it off if you don't use it. [OSC](api-osc.html) has every address.

## MIDI pads

A pad controller needs no network. Plug it in, go to **Setup**, **Shortcuts**, click **+** beside what it should do, and press the pad.

## The other way around

To have Lucerna send commands to OBS, Companion or other equipment, see [Control TVs and equipment](equipment.html#send-commands).
