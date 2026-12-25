"""Pretend equipment for trying Lucerna's commands and TV controls.

Starts an LG TV, a Sony Bravia, a Roku TV, a PJLink projector, a Companion
that runs an OBS, and an X32 sound desk that are only programs, and listens
for web requests, OSC and text. A web page shows
what they are doing and everything that came in. For testing at home: there
is no password on the page, so don't open it to the internet.
"""

import hashlib
import json
import os
import socket
import struct
import threading
import time
from collections import deque
from datetime import datetime
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

PAGE_PORT = 7390
OSC_PORT = 7391
TEXT_PORT = 7392
LG_PORT = 9761
ROKU_PORT = 8060
PJLINK_PORT = 4352
WAKE_PORT = 9
# A real Companion has 8000 and 12321, which other programs often have too.
COMPANION_PORT = 7393
COMPANION_OSC_PORT = 7394
DESK_PORT = 10023

KEYCODE = "LUCERNA1"
SONY_KEY = "lucerna"
PJLINK_PASSWORD = "lucerna"

# How long a TV takes to start, in seconds.
START = 5

PAGE = Path(__file__).with_name("page.html").read_bytes()
MIDI_PAGE = Path(__file__).with_name("midi.html").read_bytes()

lock = threading.RLock()
received = deque(maxlen=200)
count = 0


def log(what, text):
    """Adds a line to the page."""
    global count
    with lock:
        count += 1
        now = datetime.now().strftime("%H:%M:%S")
        received.appendleft({"n": count, "at": now, "to": what, "text": text})
    print(f"{what}: {text}", flush=True)


class Screen:
    """The power and input of a pretend TV."""

    def __init__(self, name):
        self.name = name
        self.power = "off"
        self.hdmi = 1
        self.ready = 0.0

    def now(self):
        with lock:
            if self.power == "starting" and time.monotonic() >= self.ready:
                self.power = "on"
            return self.power

    def turn(self, on):
        with lock:
            if not on:
                self.power = "off"
            elif self.now() == "off":
                self.power = "starting"
                self.ready = time.monotonic() + START

    def state(self):
        return {"power": self.now(), "hdmi": self.hdmi}


lg = Screen("LG TV")
sony = Screen("Sony TV")
roku = Screen("Roku TV")
projector = Screen("Projector")


def serve_tcp(port, answer):
    """Hands every connection to `answer`, each on a thread of its own."""

    def one(connection, sender):
        with connection:
            connection.settimeout(5)
            try:
                answer(connection, sender)
            except OSError:
                pass

    def run():
        with socket.create_server(("", port)) as server:
            while True:
                connection, (sender, _) = server.accept()
                threading.Thread(target=one, args=(connection, sender), daemon=True).start()

    threading.Thread(target=run, daemon=True).start()


def serve_udp(port, take):
    """Hands every packet to `take`."""

    def run():
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as server:
            server.bind(("", port))
            while True:
                packet, (sender, _) = server.recvfrom(65535)
                take(packet, sender)

    threading.Thread(target=run, daemon=True).start()


# LG: AES-128 with a key made of the keycode, over TCP

LG_SALT = bytes.fromhex("6361b80e9bdca6638d0720f2cc568fb9")
LG_KEY = hashlib.pbkdf2_hmac("sha256", KEYCODE.encode(), LG_SALT, 16384, 16)


def lg_open(packet):
    """The command in `packet`, or None if the keycode was another."""
    if len(packet) < 32 or len(packet) % 16:
        return None
    first = Cipher(algorithms.AES(LG_KEY), modes.ECB()).decryptor()
    start = first.update(packet[:16])
    rest = Cipher(algorithms.AES(LG_KEY), modes.CBC(start)).decryptor()
    command, end, _ = rest.update(packet[16:]).partition(b"\r")
    try:
        return command.decode("ascii") if end else None
    except UnicodeDecodeError:
        return None


def lg_lock(answer):
    text = answer.encode() + b"\n"
    fill = 16 - len(text) % 16
    text += bytes([fill]) * fill
    start = os.urandom(16)
    first = Cipher(algorithms.AES(LG_KEY), modes.ECB()).encryptor()
    rest = Cipher(algorithms.AES(LG_KEY), modes.CBC(start)).encryptor()
    return first.update(start) + rest.update(text)


def answer_lg(connection, _):
    packet = connection.recv(4096)
    # Off or starting, a real one doesn't answer either.
    if lg.now() != "on":
        return
    command = lg_open(packet)
    # What another keycode locked can look like a word by chance.
    known = ("CURRENT_APP", "POWER", "INPUT_SELECT", "APP_LAUNCH")
    if command is None or command.partition(" ")[0] not in known:
        log(lg.name, "A command with the wrong keycode")
        # Locked with the right one, so the sender can't read it.
        connection.sendall(lg_lock("ERROR"))
        return
    name, _, value = command.partition(" ")
    hdmi = value.removeprefix("com.webos.app.").removeprefix("hdmi")
    if name == "CURRENT_APP":
        answer = f"APP:com.webos.app.hdmi{lg.hdmi}"
    elif command == "POWER off":
        lg.turn(False)
        answer = "OK"
    elif name in ("INPUT_SELECT", "APP_LAUNCH") and hdmi.isdigit():
        lg.hdmi = int(hdmi)
        answer = "OK"
    else:
        answer = "ERROR"
    if name != "CURRENT_APP":
        log(lg.name, command)
    connection.sendall(lg_lock(answer))


def take_wake(packet, _):
    """A wake packet is six times 255 and the address sixteen times."""
    if len(packet) < 102 or packet[:6] != b"\xff" * 6:
        return
    # One comes every two seconds until the TV answers: say it once.
    if lg.now() == "off":
        log(lg.name, f"Woken over the network, for {packet[6:12].hex(':').upper()}")
        lg.turn(True)


# PJLink: lines over TCP


def answer_pjlink(connection, _):
    salt = os.urandom(4).hex()
    connection.sendall(f"PJLINK 1 {salt}\r".encode())
    key = hashlib.md5((salt + PJLINK_PASSWORD).encode()).hexdigest()
    first = True
    for line in connection.makefile("r", encoding="ascii", errors="replace", newline="\r"):
        command = line.strip()
        if first:
            if not command.startswith(key):
                log(projector.name, "A command with the wrong password")
                connection.sendall(b"PJLINK ERRA\r")
                return
            command = command[len(key) :]
            first = False
        name, _, value = command.partition(" ")
        power = projector.now()
        if command == "%1POWR ?":
            answer = {"off": "0", "on": "1", "starting": "3"}[power]
        elif command in ("%1POWR 0", "%1POWR 1"):
            projector.turn(value == "1")
            answer = "OK"
        elif name == "%1INPT" and power != "on":
            answer = "ERR3"
        elif command == "%1INPT ?":
            answer = f"3{projector.hdmi}"
        elif name == "%1INPT" and len(value) == 2 and value[0] == "3" and value[1].isdigit():
            projector.hdmi = int(value[1])
            answer = "OK"
        else:
            answer = "ERR1"
        if not command.endswith("?"):
            log(projector.name, command)
        connection.sendall(f"{name}={answer}\r".encode())


# Text and OSC


def shown(packet):
    """`packet` as text, the way Lucerna writes what isn't a letter."""
    out = ""
    for byte in packet:
        named = {10: r"\n", 13: r"\r", 9: r"\t", 92: r"\\"}.get(byte)
        out += named or (chr(byte) if 32 <= byte < 127 else f"\\x{byte:02X}")
    return out


def answer_text(connection, sender):
    text = b""
    try:
        while part := connection.recv(4096):
            text += part
    except TimeoutError:
        pass
    if text:
        log("Text over TCP", f"{shown(text)}   from {sender}")


def osc_word(packet, at):
    end = packet.index(b"\0", at)
    return packet[at:end].decode("utf-8", "replace"), (end // 4 + 1) * 4


def osc_open(packet):
    """The address and the values of an OSC message."""
    address, at = osc_word(packet, 0)
    kinds, at = osc_word(packet, at)
    values = []
    for kind in kinds[1:]:
        if kind in "if":
            values.append(round(struct.unpack_from(f">{kind}", packet, at)[0], 5))
            at += 4
        elif kind == "s":
            word, at = osc_word(packet, at)
            values.append(word)
        else:
            values.append({"T": True, "F": False}.get(kind, f"({kind})"))
    return address, values


def osc_listener(name, act=lambda address, values: None):
    """Logs every message for `name`, with what `act` says came of it."""

    def take(packet, sender):
        try:
            address, values = osc_open(packet)
        except (ValueError, struct.error):
            log(name, f"Not OSC: {shown(packet)}   from {sender}")
            return
        words = " ".join(json.dumps(v, ensure_ascii=False) for v in values)
        came = act(address, values)
        log(name, f"{address}  {words}{f'   {came}' if came else ''}   from {sender}")

    return take


# Companion: buttons by page, row and column, over the web and OSC. Some of
# them run the pretend OBS, as Companion runs a real one.

BUTTONS = [
    ["Lights up", "Lights down", "House music", "Doors open"],
    ["OBS: record", "OBS: stop", "OBS: camera", "OBS: slides"],
]
obs = {"recording": False, "scene": "Camera"}
pressed = {"button": None, "until": 0.0}


def press(path):
    """Presses the button of a path like /location/1/0/2/press."""
    parts = path.strip("/").split("/")
    if len(parts) != 5 or parts[0] != "location" or parts[4] not in ("press", "down", "up"):
        return None
    try:
        page, row, column = map(int, parts[1:4])
        button = BUTTONS[row][column] if page == 1 and min(row, column) >= 0 else None
    except (ValueError, IndexError):
        button = None
    if button is None:
        return "There is no button there"
    if parts[4] == "up":
        return f"Let go of {button}"
    with lock:
        pressed.update(button=button, until=time.monotonic() + 2)
        if button in ("OBS: record", "OBS: stop"):
            obs["recording"] = button == "OBS: record"
        elif button.startswith("OBS: "):
            obs["scene"] = button.removeprefix("OBS: ").capitalize()
    return f"Pressed {button}"


# Sound desk: a Behringer X32 or Midas M32 over OSC

NAMES = {"/ch/01": "Pastor", "/ch/02": "Vocals", "/ch/03": "Piano", "/main/st": "Main"}
desk = {strip: {"name": name, "on": True, "fader": 0.75} for strip, name in NAMES.items()}


def decibels(fader):
    """What the desk writes beside a fader that stands at 0 to 1."""
    if fader <= 0:
        return "off"
    if fader >= 0.5:
        db = fader * 40 - 30
    elif fader >= 0.25:
        db = fader * 80 - 50
    elif fader >= 0.0625:
        db = fader * 160 - 70
    else:
        db = fader * 480 - 90
    return f"{db:+.1f} dB"


def set_desk(address, values):
    strip, _, what = address.partition("/mix/")
    if strip not in desk or what not in ("on", "fader"):
        return "This pretend desk doesn't have that"
    value = values[0] if values else None
    whole = isinstance(value, int) and not isinstance(value, bool)
    name = desk[strip]["name"]
    with lock:
        if what == "on" and whole and value in (0, 1):
            desk[strip]["on"] = value == 1
            return f"{name} {'on' if value else 'muted'}"
        # As on the desk, a fader only takes a decimal number.
        if what == "fader" and isinstance(value, float) and 0 <= value <= 1:
            desk[strip]["fader"] = value
            return f"{name} at {decibels(value)}"
    return "It wants 1 or 0" if what == "on" else "It wants a decimal number from 0.0 to 1.0"


# Web: the page, the Sony TV, the Roku TV and requests of any kind


class Web(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def send(self, code, body, kind="text/plain; charset=utf-8"):
        body = body if isinstance(body, bytes) else body.encode()
        self.send_response(code)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def body(self):
        return self.rfile.read(int(self.headers.get("Content-Length") or 0))


class Main(Web):
    def handle_any(self):
        body = self.body()
        if self.command == "GET" and self.path == "/":
            self.send(200, PAGE, "text/html; charset=utf-8")
        elif self.command == "GET" and self.path == "/midi.html":
            self.send(200, MIDI_PAGE, "text/html; charset=utf-8")
        elif self.command == "GET" and self.path == "/state":
            self.send(200, json.dumps(state()), "application/json")
        elif self.command == "GET" and self.path == "/favicon.ico":
            self.send(404, "")
        elif self.command == "POST" and self.path.startswith("/sony/"):
            self.sony(body)
        else:
            text = f"{self.command} {self.path}"
            header = self.headers.get("Authorization")
            if header:
                text += f"   Authorization: {header}"
            if body:
                text += f"   {body.decode('utf-8', 'replace')}"
            log("Web request", f"{text}   from {self.client_address[0]}")
            self.send(200, "OK")

    do_GET = do_POST = do_PUT = handle_any

    def sony(self, body):
        if self.headers.get("X-Auth-PSK") != SONY_KEY:
            log(sony.name, "A command with the wrong Pre-Shared Key")
            self.send(403, "")
            return
        try:
            asked = json.loads(body)
            method = asked["method"]
            value = (asked.get("params") or [{}])[0]
        except (ValueError, KeyError, TypeError):
            self.send(400, "")
            return
        on = sony.now() == "on"
        result, error = [], None
        if method == "getPowerStatus":
            result = [{"status": "active" if on else "standby"}]
        elif method == "setPowerStatus":
            sony.turn(bool(value.get("status")))
            log(sony.name, "Turn on" if value.get("status") else "Turn off")
        elif not on:
            error = [40005, "Display Is Turned off"]
        elif method == "getPlayingContentInfo":
            result = [{"uri": f"extInput:hdmi?port={sony.hdmi}", "source": "extInput:hdmi"}]
        elif method == "setPlayContent":
            hdmi = str(value.get("uri")).removeprefix("extInput:hdmi?port=")
            if hdmi.isdigit():
                sony.hdmi = int(hdmi)
                log(sony.name, f"Go to HDMI {hdmi}")
            else:
                error = [3, "Illegal Argument"]
        else:
            error = [12, "No Such Method"]
        answer = {"id": asked.get("id", 1)}
        answer.update({"error": error} if error else {"result": result})
        self.send(200, json.dumps(answer), "application/json")


class Roku(Web):
    def do_GET(self):
        on = roku.now() == "on"
        if self.path == "/query/device-info":
            mode = "PowerOn" if on else "Ready"
            answer = f"<device-info><power-mode>{mode}</power-mode></device-info>"
        elif self.path == "/query/active-app":
            answer = (
                f'<active-app><app id="tvinput.hdmi{roku.hdmi}">HDMI {roku.hdmi}</app></active-app>'
            )
        else:
            self.send(404, "")
            return
        self.send(200, answer, "text/xml; charset=utf-8")

    def do_POST(self):
        self.body()
        key = self.path.removeprefix("/keypress/")
        hdmi = key.removeprefix("InputHDMI")
        if key in ("PowerOn", "PowerOff"):
            roku.turn(key == "PowerOn")
        elif hdmi != key and hdmi.isdigit():
            roku.hdmi = int(hdmi)
        log(roku.name, key)
        self.send(200, "")


class Companion(Web):
    def do_POST(self):
        self.body()
        path = self.path.partition("?")[0]
        came = press(path.removeprefix("/api")) if path.startswith("/api/") else None
        log("Companion", f"POST {self.path}   {came or 'It has no such address'}")
        self.send(200 if came and came.startswith(("Pressed", "Let")) else 404, "ok" if came else "")

    def do_GET(self):
        log("Companion", f"GET {self.path}   Buttons need POST")
        self.send(404, "")

    do_PUT = do_GET


def state():
    screens = {"lg": lg, "sony": sony, "roku": roku, "pjlink": projector}
    with lock:
        return {
            "screens": {name: screen.state() for name, screen in screens.items()},
            "buttons": BUTTONS,
            "pressed": pressed["button"] if time.monotonic() < pressed["until"] else None,
            "obs": obs,
            "desk": [
                {**strip, "address": address, "level": decibels(strip["fader"])}
                for address, strip in desk.items()
            ],
            "received": list(received),
        }


def main():
    serve_tcp(LG_PORT, answer_lg)
    serve_tcp(PJLINK_PORT, answer_pjlink)
    serve_tcp(TEXT_PORT, answer_text)
    serve_udp(TEXT_PORT, lambda p, s: log("Text over UDP", f"{shown(p)}   from {s}"))
    serve_udp(OSC_PORT, osc_listener("OSC"))
    serve_udp(COMPANION_OSC_PORT, osc_listener("Companion", lambda address, _: press(address)))
    serve_udp(DESK_PORT, osc_listener("Sound desk", set_desk))
    serve_udp(WAKE_PORT, take_wake)
    for port, device in ((ROKU_PORT, Roku), (COMPANION_PORT, Companion)):
        web = ThreadingHTTPServer(("", port), device)
        threading.Thread(target=web.serve_forever, daemon=True).start()
    print(f"Open http://<this computer>:{PAGE_PORT} in a browser", flush=True)
    ThreadingHTTPServer(("", PAGE_PORT), Main).serve_forever()


if __name__ == "__main__":
    main()
