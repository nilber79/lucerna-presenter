# Test devices

Pretend equipment for trying Lucerna's commands and TV controls when nothing real is around: an LG TV, a Sony Bravia, a Roku TV and a PJLink projector, and listeners for web requests, OSC and network text. A web page shows whether each TV is on, its input, and everything that came in.

With Docker, add `compose.yaml` to a stack, or run it on its own:

```
docker compose -f tools/test-devices/compose.yaml up -d
```

Without Docker, with Python 3.10 or newer:

```
pip install cryptography
python tools/test-devices/devices.py
```

Then open `http://<that computer>:7390`. Each card says what to type in Lucerna. There is no password on the page, so keep it on your own network.

MIDI doesn't travel over a network. On the computer with Lucerna, the page can listen to a MIDI loopback through Edge or Chrome when it's opened as `http://localhost:7390`.

They answer the way Lucerna expects, which was written from each maker's documentation. A real TV can still differ.

Lucerna's own test against them, with the devices running on this computer:

```
cargo test -p lucerna-control --test test_devices -- --ignored
```
