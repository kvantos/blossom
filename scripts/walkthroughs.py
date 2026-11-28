#!/usr/bin/env python3
"""Plays every walkthrough in docs/walkthroughs on a fresh demo folder
(spec S17 R3–R6) and reports how many clicks and key presses each took.

    make walkthroughs                      # all of them
    make walkthroughs WALK="move-to-file"  # some

Each run gets its own demo notes folder and config, data and cache folders
under target/walkthroughs/, so your own settings and notes are never
touched; its screenshots go to target/walkthroughs/<name>/.
"""

import os
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from screens import APP, ROOT, demo  # noqa: E402

OUT = ROOT / "target" / "walkthroughs"
SCRIPTS = ROOT / "docs" / "walkthroughs"


def play(script):
    name = script.stem
    work = OUT / name
    if work.exists():
        shutil.rmtree(work)
    folder, home = work / "notes", work / "home"
    demo(folder)
    env = {k: v for k, v in os.environ.items()
           if not k.startswith("BLOSSOM_") and k != "WAYLAND_DISPLAY"}
    env.update({
        "XDG_CONFIG_HOME": str(home / "config"),
        "XDG_DATA_HOME": str(home / "data"),
        "XDG_CACHE_HOME": str(home / "cache"),
        "XDG_STATE_HOME": str(home / "state"),
        "ICED_BACKEND": "tiny-skia",
        "WINIT_X11_SCALE_FACTOR": "1",
        "BLOSSOM_THEME": "light",
        "BLOSSOM_SCRIPT": str(script),
        "BLOSSOM_SCRIPT_OUT": str(work),
    })
    try:
        r = subprocess.run([str(APP), str(folder)], env=env, timeout=120,
                           capture_output=True, text=True, check=False)
    except subprocess.TimeoutExpired:
        return False, f"walkthrough {name}: timed out"
    lines = [l for l in (r.stdout + r.stderr).splitlines() if l.startswith("walkthrough")]
    ok = r.returncode == 0 and any("passed" in l for l in lines)
    return ok, "\n".join(lines) or f"walkthrough {name}: exit code {r.returncode}"


def main():
    if not APP.exists():
        sys.exit("walkthroughs: build the app first (make walkthroughs does)")
    wanted = os.environ.get("WALK", "").split()
    scripts = sorted(p for p in SCRIPTS.glob("*.txt") if not wanted or p.stem in wanted)
    failed = 0
    for s in scripts:
        ok, report = play(s)
        print(report)
        failed += not ok
    print(f"walkthroughs: {len(scripts) - failed} of {len(scripts)} passed; screenshots in {OUT}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
