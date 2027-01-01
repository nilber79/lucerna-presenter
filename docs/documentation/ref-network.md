---
title: Network and privacy
description: "Reference for firewalls and privacy: every port Lucerna Presenter opens, everything it connects to in your network, and every internet service it uses."
---
Lucerna works without the internet. This page lists every connection it can make, for whoever looks after the network.

## Ports that Lucerna opens

All are closed in a new installation.

| Port | Protocol | For | Open while |
| --- | --- | --- | --- |
| 7380 | TCP | Phones, stage screens, [HTTP API](api-http.html) | **Let them connect** is on |
| 7381 | TCP | [WebSocket API](api-websocket.html) | **Let them connect** is on |
| 7382 | UDP | [OSC](api-osc.html) | **Take OSC messages** is on |
| 7383 | TCP | [Audience page](api-audience.html) | The add-on **Questions and polls** is on |
| 6400 to 6600 | TCP | OMT, one for each output that sends | **Send with OMT** is on |
| 47391 | TCP, this computer only | Signing in to Planning Center | During the sign-in, at most 10 minutes |

The first three follow [`remote_port`](ref-files.html#edit-settingsjson-by-hand). NDI opens ports of its own, which NDI's documentation lists.

## Equipment that Lucerna connects to

Only what you set up yourself:

| Equipment | Port |
| --- | --- |
| LG TVs | TCP 9761, and a Wake on LAN packet over UDP |
| Sony TVs | TCP 80, and a Wake on LAN packet |
| Roku TVs | TCP 8060, and a Wake on LAN packet |
| PJLink projectors | TCP 4352 |
| OBS | TCP 4455, unless you set another |
| Companion | TCP 8000, unless you set another |
| sACN lighting | UDP 5568 |
| Art-Net lighting | UDP 6454 |
| Web requests, OSC and network text | Whatever you type in the command |

NDI and OMT sources are found with mDNS, UDP 5353.

## Internet services

Each is used only for the feature beside it.

| Feature | Service | What is sent |
| --- | --- | --- |
| [Updates](ref-window.html#updates) | GitHub | Nothing besides the question. Can be turned off. |
| [Find a song online](ref-library.html#find-a-song-online) | LRCLIB | The words you search for |
| [Bibles](ref-library-media.html#bibles) | GitHub | Which translation you pick |
| [Find online](ref-library-media.html#find-online) | Pixabay, Pexels | The words you search for, and your own key |
| | Lessons.church | Which lesson you open |
| [Weather](ref-live-content.html#weather) | Open-Meteo | The place you picked |
| [Web pages](ref-library-media.html#web-pages) | The website itself | What a browser sends |
| SongSelect Lyric Videos | CCLI | You sign in on their own page |
| [Cells from the web](ref-live-content.html#cells-from-a-file-or-the-web) | The address you typed | Nothing besides the question |
| [Live captions](ref-add-ons.html#live-captions) | GitHub, once | Nothing besides the question |
| [Planning Center](ref-add-ons.html#planning-center) | Planning Center | Which plans you open |

There is no Lucerna account and no Lucerna server. Nothing about how you use the program is sent to anyone, and crash reports stay on your computer. The [privacy page](https://github.com/nilber79/lucerna-presenter/blob/main/PRIVACY.md) says more.

## Recommended network

- Use a cable for the computer with Lucerna.
- Give it, and every TV, the same IP address each time. Most routers call this a DHCP reservation.
- Keep the PIN and OSC off guest networks. Phones for questions and polls have to reach port 7383, so let only that one through if your guest Wi-Fi is separate.
