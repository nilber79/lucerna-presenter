"""Copies the libraries that programs need into the app's bundle.

    python3 scripts/macos/bundle.py <GStreamer's folder> <Lucerna Presenter.app>

Starts from the programs in Contents/MacOS and the plugins in
Contents/PlugIns/gstreamer, follows what each is linked with, and puts every
library that isn't macOS's own in Contents/Frameworks.
"""

import pathlib
import shutil
import subprocess
import sys

gstreamer, app = map(pathlib.Path, sys.argv[1:])
lib = gstreamer / "lib"
contents = app / "Contents"
frameworks = contents / "Frameworks"
frameworks.mkdir(exist_ok=True)


def run(*command):
    return subprocess.run(command, check=True, capture_output=True, text=True).stdout


def linked(file):
    """What a program or library is linked with, as it says it."""
    own = run("otool", "-D", file).splitlines()[1:]
    lines = run("otool", "-L", file).splitlines()[1:]
    names = [line.split(" (")[0].strip() for line in lines if line.startswith("\t")]
    return [name for name in names if name not in own]


def searched(file):
    """The folders it looks in for libraries whose name starts with @rpath."""
    lines = run("otool", "-l", file).splitlines()
    return [
        lines[n + 2].split("path ", 1)[1].rsplit(" (offset", 1)[0]
        for n, line in enumerate(lines)
        if line.strip() == "cmd LC_RPATH"
    ]


programs = [f for f in (contents / "MacOS").iterdir() if f.is_file()]
left = programs + sorted((contents / "PlugIns" / "gstreamer").glob("*.dylib"))
missing = set()
while left:
    file = left.pop()
    for name in linked(file):
        if name.startswith(("/usr/lib/", "/System/")):
            continue
        short = pathlib.PurePath(name).name
        target = frameworks / short
        if not target.exists():
            source = lib / short
            if not source.exists():
                missing.add(f"{name} (for {file.name})")
                continue
            shutil.copy(source, target)
            target.chmod(0o755)
            left.append(target)
        if name != f"@rpath/{short}":
            run("install_name_tool", "-change", name, f"@rpath/{short}", file)
    # Only the bundle, never a GStreamer that happens to be on this computer.
    for folder in dict.fromkeys(searched(file)):
        run("install_name_tool", "-delete_rpath", folder, file)
    if file in programs:
        run("install_name_tool", "-add_rpath", "@executable_path/../Frameworks", file)

if missing:
    sys.exit("Libraries that aren't there:\n" + "\n".join(sorted(missing)))
print(f"{len(list(frameworks.iterdir()))} libraries in the bundle")
