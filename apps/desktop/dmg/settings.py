# Layout of the Mac disk image: the app next to an Applications shortcut, drag to install.
# dmgbuild writes the Finder window settings (.DS_Store) itself, without Finder or AppleScript,
# so the layout is the same on a headless build machine. Used by scripts/mac-dmg.sh:
#   dmgbuild -s settings.py -D app=/path/to/TCGgym.app -D here=/path/to/this/folder TCGgym out.dmg
import os.path
import plistlib

app = defines["app"]  # noqa: F821 (dmgbuild provides defines)
here = defines["here"]  # noqa: F821
name = os.path.basename(app)
with open(os.path.join(app, "Contents", "Info.plist"), "rb") as info:
    icon_file = plistlib.load(info).get("CFBundleIconFile", "icon.icns")

format = "ULFO"  # LZFSE compression, macOS 10.11 and later
filesystem = "HFS+"
files = [app]
symlinks = {"Applications": "/Applications"}
hide_extensions = [name]
icon = os.path.join(app, "Contents", "Resources", icon_file)
if not icon.endswith(".icns"):
    icon += ".icns"

# background.png and background@2x.png come from background.swift. dmgbuild joins them.
background = os.path.join(here, "background.png")
# The window size includes its title bar, so it is taller than the 660 x 400 background.
window_rect = ((200, 120), (660, 428))
default_view = "icon-view"
show_status_bar = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
icon_size = 128
text_size = 13
# Icon centres in window points. background.swift draws the arrow between them.
icon_locations = {name: (170, 180), "Applications": (490, 180)}
