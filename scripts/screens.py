#!/usr/bin/env python3
"""Screenshots of every main screen in every theme (spec S17 R1).

    make screens                      # all screens, all themes
    make screens THEMES=light SCREENS="read agenda-week"

Builds nothing: `make screens` builds the debug app first. Each shot runs
the app once with the BLOSSOM_SCREENSHOT* hooks on a demo notes folder made
fresh under target/screens/demo (dates around today, so the agenda has
things to show), with its own config, data and cache folders, so your own
settings and notes are never read or written. PNGs go to
target/screens/<theme>/<screen>.png.

On Wayland the app is run through XWayland (a window that isn't on screen
may stop being redrawn there), at scale 1, with the tiny-skia renderer.
"""

import datetime
import json
import os
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "target" / "screens"
APP = ROOT / "target" / "debug" / "blossom"

THEMES = [
    "light", "dark",
    "solarized-light", "solarized-dark",
    "gray-light", "gray-dark",
]

# name -> extra environment; FILE/HEADING default to the project file's
# first heading. "welcome" runs without a folder.
SCREENS = {
    "welcome": None,
    "read": {},
    "edit": {"BLOSSOM_SCREENSHOT_EDIT": "1"},
    "date-picker": {"BLOSSOM_SCREENSHOT_PICKER": "1"},
    "capture": {"BLOSSOM_SCREENSHOT_CAPTURE": "1"},
    "agenda-week": {"BLOSSOM_SCREENSHOT_AGENDA": "week"},
    "agenda-month": {"BLOSSOM_SCREENSHOT_AGENDA": "month"},
    "agenda-quarter": {"BLOSSOM_SCREENSHOT_AGENDA": "quarter"},
    "agenda-year": {"BLOSSOM_SCREENSHOT_AGENDA": "year"},
    "agenda-card": {"BLOSSOM_SCREENSHOT_AGENDA": "week", "BLOSSOM_SCREENSHOT_AGENDA_CARD": "0"},
    "agenda-files": {"BLOSSOM_SCREENSHOT_AGENDA": "week", "BLOSSOM_SCREENSHOT_AGENDA_MENU": "1"},
    "search-words": {"BLOSSOM_SCREENSHOT_SEARCH": "garden"},
    "search-meaning": {"BLOSSOM_SCREENSHOT_SEARCH": "growing vegetables",
                       "BLOSSOM_SCREENSHOT_MEANING": "1"},
    "settings-appearance": {"BLOSSOM_SCREENSHOT_APPEARANCE": "1"},
    "settings-editor": {"BLOSSOM_SCREENSHOT_APPEARANCE": "1", "BLOSSOM_SCREENSHOT_SECTION": "editor"},
    "settings-agenda": {"BLOSSOM_SCREENSHOT_APPEARANCE": "1", "BLOSSOM_SCREENSHOT_SECTION": "agenda"},
    "settings-notes": {"BLOSSOM_SCREENSHOT_APPEARANCE": "1", "BLOSSOM_SCREENSHOT_SECTION": "notes"},
    "settings-search": {"BLOSSOM_SCREENSHOT_APPEARANCE": "1", "BLOSSOM_SCREENSHOT_SECTION": "search"},
    "settings-import": {"BLOSSOM_SCREENSHOT_APPEARANCE": "1", "BLOSSOM_SCREENSHOT_SECTION": "import"},
    "settings-writing": {"BLOSSOM_SCREENSHOT_APPEARANCE": "1", "BLOSSOM_SCREENSHOT_SECTION": "writing"},
    "new-file": {"BLOSSOM_SCREENSHOT_NEW_FILE": "recipes"},
    "menu-heading": {"BLOSSOM_SCREENSHOT_MENU": "heading"},
    "headings-status": {"BLOSSOM_SCREENSHOT_SORT": "status"},
    "headings-filter": {"BLOSSOM_SCREENSHOT_FILTER": "todo,notes"},
    "headings-journal": {"BLOSSOM_SCREENSHOT_FILE": "journal.org"},
    "code-block": {"BLOSSOM_SCREENSHOT_HEADING": "7"},
    "import-drop": {"BLOSSOM_SCREENSHOT_DROP": "Allotment meeting.eml"},
    "code-edit": {"BLOSSOM_SCREENSHOT_HEADING": "7", "BLOSSOM_SCREENSHOT_EDIT": "1"},
    "menu-file": {"BLOSSOM_SCREENSHOT_MENU": "file"},
    "log": {"BLOSSOM_SCREENSHOT_LOG": "1"},
    "diagram-new": {"BLOSSOM_SCREENSHOT_DIAGRAM": "new"},
    "diagram-edit": {"BLOSSOM_SCREENSHOT_DIAGRAM": "attachments/garden/plan.svg"},
}


def org_date(d, time=None):
    s = d.strftime("%Y-%m-%d %a")
    return f"<{s} {time}>" if time else f"<{s}>"


def demo(folder):
    """A small notes folder: a project file, an inbox, a journal, a diagram."""
    t = datetime.date.today()
    day = lambda n: t + datetime.timedelta(days=n)
    if folder.exists():
        shutil.rmtree(folder)
    (folder / "attachments" / "garden").mkdir(parents=True)
    (folder / "garden.org").write_text(f"""#+TITLE: Garden
* TODO Plant the tomatoes :garden:
SCHEDULED: {org_date(day(0))} DEADLINE: {org_date(day(5))}
Six plants by the south wall, 50 cm apart.
- [X] Buy compost
- [ ] Dig the bed
- [ ] Set the stakes
[[file:attachments/garden/plan.svg]]
* TODO Build the raised bed [1/3] :garden:project:
SCHEDULED: {org_date(day(-10))} DEADLINE: {org_date(day(20))}
** DONE Order timber
** TODO Cut the boards
** TODO Assemble
* Seed list :garden:
Beans, peas, carrots and two kinds of lettuce.
* Water the seedlings
{org_date(day(1), "07:30-08:00")}
* Watering timer
The relay script on the shed's Raspberry Pi:
#+begin_src python
def water(minutes=10):
    \"\"\"Open the valve for a while.\"\"\"
    relay.on()
    sleep(minutes * 60)  # seconds
    relay.off()
#+end_src
: valve on GPIO 17
""")
    (folder / "inbox.org").write_text(f"""* TODO Call the plumber :home:
DEADLINE: {org_date(day(-1))}
* TODO Read about composting
* Ideas for the shed
A rain barrel under the gutter.
* Meeting with the allotment group
{org_date(day(2), "18:00-19:30")}
""")
    (folder / "journal.org").write_text(f"""* {t.year}
** {t.strftime('%Y-%m')} {t.strftime('%B')}
*** {org_date(t)[1:-1]}
**** Planted the first beans
""")
    scene = {
        "type": "excalidraw", "version": 2, "source": "blossom", "files": {},
        "appState": {"viewBackgroundColor": "#ffffff"},
        "elements": [
            {"id": "r1", "type": "rectangle", "x": 40, "y": 40, "width": 220,
             "height": 90, "angle": 0, "strokeColor": "#1e1e1e",
             "backgroundColor": "transparent", "fillStyle": "solid",
             "strokeWidth": 2, "strokeStyle": "solid", "roughness": 0,
             "opacity": 100, "roundness": None,
             "boundElements": [{"id": "t1", "type": "text"}], "isDeleted": False,
             "version": 1},
            {"id": "t1", "type": "text", "x": 105, "y": 72, "width": 90,
             "height": 25, "angle": 0, "strokeColor": "#1e1e1e",
             "backgroundColor": "transparent", "fillStyle": "solid",
             "strokeWidth": 2, "strokeStyle": "solid", "roughness": 0,
             "opacity": 100, "text": "Raised bed", "fontSize": 20,
             "fontFamily": 2, "textAlign": "center", "verticalAlign": "middle",
             "containerId": "r1", "lineHeight": 1.25, "isDeleted": False,
             "version": 1},
            {"id": "t2", "type": "text", "x": 320, "y": 40, "width": 260,
             "height": 100, "angle": 0, "strokeColor": "#2f9e44",
             "backgroundColor": "transparent", "fillStyle": "solid",
             "strokeWidth": 2, "strokeStyle": "solid", "roughness": 0,
             "opacity": 100,
             "text": "|md\n# Plan\n- **tomatoes** by the wall\n- *beans* on canes\n|",
             "fontSize": 20, "fontFamily": 2, "textAlign": "left",
             "verticalAlign": "top", "containerId": None, "lineHeight": 1.25,
             "isDeleted": False, "version": 1},
        ],
    }
    (folder / "attachments" / "garden" / "plan.excalidraw").write_text(json.dumps(scene))


def shot(theme, name, extra, folder, home):
    out = OUT / theme / f"{name}.png"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.unlink(missing_ok=True)  # an old picture must not pass for a new one
    env = {k: v for k, v in os.environ.items()
           if not k.startswith("BLOSSOM_") and k != "WAYLAND_DISPLAY"}
    env.update({
        "XDG_CONFIG_HOME": str(home / "config"),
        "XDG_DATA_HOME": str(home / "data"),
        "XDG_CACHE_HOME": str(home / "cache"),
        "XDG_STATE_HOME": str(home / "state"),
        "ICED_BACKEND": "tiny-skia",
        "WINIT_X11_SCALE_FACTOR": "1",
        "BLOSSOM_THEME": theme,
        "BLOSSOM_SCREENSHOT": str(out),
    })
    args = [str(APP)]
    if extra is not None:
        env.setdefault("BLOSSOM_SCREENSHOT_FILE", "garden.org")
        env.setdefault("BLOSSOM_SCREENSHOT_HEADING", "0")
        env.update(extra)
        args.append(str(folder))
    try:
        subprocess.run(args, env=env, timeout=60, capture_output=True, check=False)
    except subprocess.TimeoutExpired:
        return f"{theme}/{name}: timed out"
    return None if out.exists() else f"{theme}/{name}: no screenshot"


def main():
    if not APP.exists():
        sys.exit("screens: build the app first (make screens does)")
    themes = os.environ.get("THEMES", "").split() or THEMES
    names = os.environ.get("SCREENS", "").split() or list(SCREENS)
    unknown = [n for n in names if n not in SCREENS]
    if unknown:
        sys.exit(f"screens: unknown screens {unknown}; known: {' '.join(SCREENS)}")
    jobs = []
    for theme in themes:
        # One folder and home per theme, so parallel runs don't share state.
        folder = OUT / "demo" / theme
        home = OUT / "home" / theme
        demo(folder)
        if home.exists():
            shutil.rmtree(home)
        jobs += [(theme, n, SCREENS[n], folder, home) for n in names]
    # Runs in one theme share a folder, so each theme's shots run in turn;
    # themes run side by side.
    by_theme = {}
    for j in jobs:
        by_theme.setdefault(j[0], []).append(j)
    def run_theme(js):
        return [e for e in (shot(*j) for j in js) if e]
    with ThreadPoolExecutor(max_workers=min(4, len(by_theme))) as pool:
        problems = [e for es in pool.map(run_theme, by_theme.values()) for e in es]
    done = len(jobs) - len(problems)
    print(f"screens: {done} of {len(jobs)} in {OUT}")
    for p in problems:
        print("  " + p)
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
