"""Package pinned source trees from local git checkouts. No network or pip."""
import argparse
import io
import os
import json
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

HERE = Path(__file__).resolve().parent


def build(source, dest, names, catalog):
    if dest.exists():
        raise SystemExit(f"Refusing to replace {dest}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dest.parent) as work:
        bundle = Path(work) / "extensions"
        bundle.mkdir()
        for file in ("catalog.json", "entry.py", "ff_native.py", "agent.py", "examples.json", "media.json", "projects.json"):
            shutil.copyfile(HERE / file, bundle / file)
        for name in names:
            spec = catalog[name]
            repo = source / spec["repository"]
            archive = subprocess.check_output(["git", "-C", repo, "archive", spec["commit"]])
            out = bundle / name
            with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
                tar.extractall(out, filter="data")
            patch = HERE / "patches" / (name + ".patch")
            if patch.exists():
                subprocess.run(["git", "apply", "--no-index", patch], check=True, cwd=out,
                               env={**os.environ, "GIT_CEILING_DIRECTORIES": str(bundle)})
            (out / ".source-commit").write_text(spec["commit"] + "\n", encoding="ascii")
        bundle.rename(dest)


if __name__ == "__main__":
    catalog = json.loads((HERE / "catalog.json").read_text(encoding="utf-8"))
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="parent of the upstream checkouts")
    parser.add_argument("dest", type=Path, help="new extension directory")
    parser.add_argument("--only", nargs="+", choices=catalog)
    args = parser.parse_args()
    build(args.source, args.dest.resolve(), args.only or catalog, catalog)
