---
title: Control TVs and equipment
description: Turn TVs and projectors on from Lucerna Presenter, and send commands to OBS, Companion and other equipment.
---
Lucerna can turn your TVs on and set their input, and send commands to other programs and equipment. All of it goes over your network, so the equipment has to be on the same one as the computer.

## Add a TV or projector

In **Outputs**, **TVs and projectors**, choose what it is under **Add a TV or projector**. Then type its IP address and, for some, a key. Each kind has to be made ready once, on the TV itself:

| Kind | What to do on it |
| --- | --- |
| **LG** | In Settings, go to Network and type 82888 on the remote. Turn on Network IP Control and generate the keycode. Turn on Wake on LAN. The keycode shows only once, so write it down. Older models don't have this. |
| **Sony Bravia** | In Settings, Network, Home network, IP control, set Authentication to Normal and Pre-Shared Key, and choose a key. Turn on Remote start. |
| **Roku** | In Settings, System, Advanced system settings, Control by mobile apps, turn it on. Turn on Fast TV start. |
| **PJLink projector** | Turn on PJLink in its network settings, with a standby mode that keeps the network on. |
| **My own commands** | For everything else. Make the commands first, as described below. |

Menus differ a little between models.

- The **MAC address** wakes a TV that's off. It's in the TV's network settings. Take the one for the connection in use, cable or Wi-Fi.
- Have your router always give the TV the same IP address. Otherwise Lucerna loses it one day.

## Use them

The TV button in the bar at the top turns TVs on and off and sets their input. Actions, the calendar and phones can do it too, so the TVs can come on by themselves on Sunday morning.

To control several as one, click **Add group** and drag TVs onto it.

## Send commands

In **Setup**, **Commands**, make a command and choose what it sends:

| Kind | For |
| --- | --- |
| **OBS** | Change scenes, start and stop recording or streaming, mute a source |
| **Companion** | Press a button, or set its custom variables |
| **Web request (HTTP)** | Equipment and services with a web address for each command |
| **OSC** | Sound desks, lighting desks and show control |
| **MIDI** | Notes, control changes and program changes |
| **Network text (TCP or UDP)** | Equipment that takes lines of text |

Click **Send now** to try it. Then use it in an action, on a slide or on the calendar.

A variable in braces, such as `{Speaker}`, sends its value.

### Connect to OBS

1. In OBS, open **Tools**, **WebSocket Server Settings**, and turn the server on.
2. Click **Show Connect Info** there and copy the password.
3. In Lucerna, make a command of the kind OBS. Type `localhost` if OBS is on the same computer, or the other computer's IP address, and paste the password.
4. Choose what it does. The scene's name has to be exactly as it is in OBS.

To let a Stream Deck or Companion run Lucerna instead, see [Use a Stream Deck or Companion](control.html).

## Look something up

[Commands](ref-commands.html) in the reference has every field of a command, and [TVs, phones and browsers](ref-connections.html) all settings for TVs.
