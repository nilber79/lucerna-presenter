"""Writes the licenses of the Rust libraries in the built app to one file.

    python scripts/collect-licenses.py x86_64-pc-windows-msvc out.txt
"""

import json
import pathlib
import subprocess
import sys

target, out = sys.argv[1:]
metadata = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]
    )
)
packages = {p["id"]: p for p in metadata["packages"]}
nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}

# What the app is linked with: not what only builds or tests it.
wanted, left = set(), [i for i, p in packages.items() if p["name"] == "lucerna-desktop"]
while left:
    one = left.pop()
    if one in wanted:
        continue
    wanted.add(one)
    for dep in nodes[one]["deps"]:
        if any(kind["kind"] is None for kind in dep["dep_kinds"]):
            left.append(dep["pkg"])

heads, texts, bare = [], {}, []
for package in sorted((packages[i] for i in wanted), key=lambda p: (p["name"], p["version"])):
    # Lucerna's own parts, but not the changed copies in vendor/.
    if package["source"] is None and "vendor" not in pathlib.Path(package["manifest_path"]).parts:
        continue
    name = f"{package['name']} {package['version']}"
    link = package["repository"] or f"https://crates.io/crates/{package['name']}"
    heads.append(f"{name}: {package['license'] or 'see its own file'}, {link}")
    folder = pathlib.Path(package["manifest_path"]).parent
    found = False
    for file in sorted(folder.iterdir()):
        if file.is_file() and file.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")):
            text = file.read_text(encoding="utf-8", errors="replace").strip()
            texts.setdefault(text, []).append(name)
            found = True
    if not found:
        bare.append(name)

# The codec that lucerna-omt compiles in.
vmx = pathlib.Path(__file__).parent.parent / "vendor/libvmx/LICENSE.txt"
heads.append("libvmx: MIT, https://github.com/openmediatransport/libvmx")
texts.setdefault(vmx.read_text(encoding="utf-8").strip(), []).append("libvmx")

with open(out, "w", encoding="utf-8", newline="\n") as f:
    f.write("The Rust libraries in Lucerna Presenter, with their licenses.\n\n")
    f.write("\n".join(heads))
    for text, names in texts.items():
        f.write("\n\n" + "=" * 78 + "\n" + ", ".join(names) + "\n" + "=" * 78 + "\n\n" + text)
    f.write("\n")
print(f"{len(heads)} libraries, {len(texts)} license texts; without a file of their own: {', '.join(bare)}")
