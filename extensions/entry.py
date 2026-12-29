"""Start a pinned local provider without importing from the caller's working directory."""
import importlib
import json
import os
from pathlib import Path
import runpy
import sys


def fail(message):
    print(json.dumps({"status": "failed", "error": {"kind": "dependency", "message": message}}))
    return 2


def main():
    root = Path(__file__).resolve().parent
    providers = json.loads((root / "catalog.json").read_text(encoding="utf-8"))
    name = sys.argv.pop(1)
    provider = providers[name]
    engine = Path(os.environ["FFMPEG_SKILL_ENGINE"])
    paths = [str(root / name / "src"), str(root)]
    sys.path[:0] = paths
    # Some optional inference backends run a package worker in another interpreter.
    os.environ.update(PYTHONPATH=os.pathsep.join(paths), PYTHONSAFEPATH="1", PYTHONDONTWRITEBYTECODE="1",
                      FFMPEG_SKILL_DIR=str(engine.parent), VIDEO_AGENT_FFMPEG_SKILL_DIR=str(engine.parent))
    for key in [name, name + "-skill"]:
        os.environ[key.upper().replace("-", "_") + "_FFMPEG_SKILL_DIR"] = str(engine.parent)
    sys.argv[0] = name
    try:
        if name == "remotion-ffmpeg":
            cmd = sys.argv.pop(1) if len(sys.argv) > 1 else "--help"
            if cmd in ("--help", "-h"):
                print("remotion-ffmpeg", *provider["tools"], "contract")
                return 0
            if cmd not in provider["tools"] + ["contract"]:
                return fail("Unknown Remotion operation")
            where = root / name / "scripts"
            sys.path.insert(0, str(where))
            script = "_contract" if cmd == "contract" else cmd
            runpy.run_path(str(where / (script + ".py")), run_name="__main__")
            return 0
        return importlib.import_module(provider["module"]).main()
    except ModuleNotFoundError as e:
        return fail(f"{name} requires the Python module {e.name}")


if __name__ == "__main__":
    sys.exit(main())
