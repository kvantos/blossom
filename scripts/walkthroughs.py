#!/usr/bin/env python3
"""Plays every walkthrough in docs/walkthroughs on a fresh demo folder
(spec S17 R3–R6) and reports how many clicks and key presses each took.

    make walkthroughs                      # all of them
    make walkthroughs WALK="move-to-file"  # some

Each run gets its own demo notes folder and config, data and cache folders
under target/walkthroughs/, so your own settings and notes are never
touched; its screenshots go to target/walkthroughs/<name>/.

A script with the line `# needs: meaning model` searches by meaning. Its
run gets links to the models you downloaded (in Blossom's data folder), so
nothing is downloaded; with none there, the script is skipped, not failed.
"""

import os
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from screens import APP, ROOT, demo  # noqa: E402

OUT = ROOT / "target" / "walkthroughs"
NEEDS_MODEL = "# needs: meaning model"


def models_dir():
    """Your Blossom models folder, as the app finds it (Linux and macOS)."""
    if sys.platform == "darwin":
        base = Path.home() / "Library" / "Application Support"
    else:
        base = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local" / "share")
    return base / "blossom" / "models"


# A model's folder name starts with its id; the config names it like this.
# The English model comes first: it is the default.
MODEL_NAMES = [
    ("bge-small-en-v1.5-", "english"),
    ("multilingual-e5-small-", "multilingual"),
    ("bge-base-en-v1.5-", "english-base"),
    ("all-MiniLM-L6-v2-", "english-mini"),
    ("multilingual-e5-base-", "multilingual-base"),
]


def use_your_model(home):
    """Links your downloaded models into a run's data folder and picks one
    in its config; False if you have none."""
    found = [m for m in models_dir().glob("*") if m.is_dir()] if models_dir().is_dir() else []
    name = next((n for prefix, n in MODEL_NAMES
                 if any(m.name.startswith(prefix) for m in found)), None)
    if name is None:
        return False
    into = home / "data" / "blossom" / "models"
    into.mkdir(parents=True, exist_ok=True)
    for m in found:
        (into / m.name).symlink_to(m, target_is_directory=True)
    config = home / "config" / "blossom"
    config.mkdir(parents=True, exist_ok=True)
    (config / "config.toml").write_text(f'[semantic]\nmodel = "{name}"\n')
    return True
SCRIPTS = ROOT / "docs" / "walkthroughs"


def play(script):
    name = script.stem
    work = OUT / name
    if work.exists():
        shutil.rmtree(work)
    folder, home = work / "notes", work / "home"
    demo(folder)
    if NEEDS_MODEL in script.read_text() and not use_your_model(home):
        return None, (f"walkthrough {name}: skipped, it needs the model for search by "
                      "meaning (download it once from Settings → Search)")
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
    failed = skipped = 0
    for s in scripts:
        ok, report = play(s)
        print(report)
        skipped += ok is None
        failed += ok is False
    ran = len(scripts) - skipped
    extra = f", {skipped} skipped" if skipped else ""
    print(f"walkthroughs: {ran - failed} of {ran} passed{extra}; screenshots in {OUT}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
