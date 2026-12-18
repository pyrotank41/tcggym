#!/usr/bin/env python3
"""Check the drag-to-install layout of a mounted Mac disk image.

    python3 scripts/check_dmg_layout.py /path/to/mounted/volume

Passes when the volume shows exactly one app and an Applications shortcut to /Applications,
side by side (app on the left) inside the window, over a background picture. Reads the
Finder window settings (.DS_Store) directly, so it needs neither Finder nor extra packages.
Prints what it found and exits 1 with a plain reason when anything is missing.
"""

import os
import plistlib
import re
import struct
import sys


class LayoutError(Exception):
    pass


def record(store, name, code, kind):
    """The data of one .DS_Store record for `name`, or None. Records are stored as:
    name length (UInt32), name (UTF-16BE), code (4 bytes), type (4 bytes), data."""
    key = struct.pack(">I", len(name)) + name.encode("utf-16-be") + code + kind
    at = store.find(key)
    if at < 0:
        return None
    at += len(key)
    if kind == b"blob":
        (length,) = struct.unpack_from(">I", store, at)
        return store[at + 4 : at + 4 + length]
    raise ValueError(kind)


def position(store, name):
    data = record(store, name, b"Iloc", b"blob")
    if data is None or len(data) < 8:
        raise LayoutError(f"The window has no saved position for {name!r}")
    return struct.unpack_from(">II", data)


def plist(store, code):
    data = record(store, ".", code, b"blob")
    if data is None:
        return None
    try:
        return plistlib.loads(data)
    except Exception as e:
        raise LayoutError(f"The window settings ({code.decode()}) are unreadable: {e}")


def check(volume):
    if not os.path.isdir(volume):
        raise LayoutError(f"{volume} is not a mounted volume")
    visible = sorted(n for n in os.listdir(volume) if not n.startswith("."))
    apps = [n for n in visible if n.endswith(".app")]
    if len(apps) != 1 or sorted(apps + ["Applications"]) != visible:
        raise LayoutError(f"Expected one app and Applications, found {visible}")
    app = apps[0]
    if not os.path.isdir(os.path.join(volume, app, "Contents", "MacOS")):
        raise LayoutError(f"{app} is not an app bundle")
    link = os.path.join(volume, "Applications")
    if not os.path.islink(link) or os.readlink(link) != "/Applications":
        raise LayoutError("Applications is not a shortcut to /Applications")

    path = os.path.join(volume, ".DS_Store")
    if not os.path.isfile(path):
        raise LayoutError("No Finder window settings (.DS_Store): the window would open unarranged")
    with open(path, "rb") as f:
        store = f.read()
    if store[4:8] != b"Bud1":
        raise LayoutError(".DS_Store is not a Finder settings file")

    window = plist(store, b"bwsp")
    if window is None:
        raise LayoutError("No saved window size")
    bounds = [float(n) for n in re.findall(r"-?\d+(?:\.\d+)?", str(window.get("WindowBounds", "")))]
    if len(bounds) != 4:
        raise LayoutError(f"Unreadable window bounds: {window.get('WindowBounds')!r}")
    width, height = bounds[2], bounds[3]

    view = plist(store, b"icvp")
    if view is None:
        raise LayoutError("No saved icon view settings")
    if view.get("backgroundType") != 2 or not view.get("backgroundImageAlias"):
        raise LayoutError("The window has no background picture")
    pictures = [n for n in os.listdir(volume) if n.startswith(".background")]
    alias = view["backgroundImageAlias"]
    if not any(n.encode() in alias for n in pictures):
        raise LayoutError(f"The background picture is missing from the volume (found {pictures})")

    ax, ay = position(store, app)
    bx, by = position(store, "Applications")
    for name, x, y in ((app, ax, ay), ("Applications", bx, by)):
        if not (0 < x < width and 0 < y < height):
            raise LayoutError(f"{name} at ({x}, {y}) is outside the {width:g} x {height:g} window")
    if not (ax < bx and abs(ay - by) <= 40):
        raise LayoutError(f"{app} ({ax}, {ay}) should sit left of Applications ({bx}, {by}) on one row")
    return (
        f"Disk image layout OK: {app} at ({ax}, {ay}), Applications at ({bx}, {by}) "
        f"in a {width:g} x {height:g} window with background {pictures[0]}"
    )


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__.strip().splitlines()[2].strip())
    try:
        print(check(sys.argv[1]))
    except LayoutError as e:
        prefix = "::error::" if os.environ.get("GITHUB_ACTIONS") else "error: "
        print(f"{prefix}Disk image layout: {e}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
