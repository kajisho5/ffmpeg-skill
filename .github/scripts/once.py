#!/usr/bin/env python3
"""A check runs again only when something it depends on is not what it was when it passed.

    once.py run NAME...   run these checks, each unless it passed before with the very same things, and whatever
                          the one before found
    once.py ask NAME...   todo=true if one of them has to run, todo=false if none has; nothing is run
    once.py check         whether this file still says the truth about the repository
    once.py parts         key=..., what the compiled packages of others are kept under: .github/actions/parts

What a check depends on is its command, the system, the files behind it, as git knows them, and for a comparison the
version that is out, which it compares with (REFERENCE, its tag). The single tools are a library (src/lib.rs) that cannot use the program's other commands (the modules of
src/main.rs): the compiler sees to that. So a change in `make` cannot change what a tool does, and the comparison
has nothing new to say about it. Nor has it where nothing behind it has changed since that version.

Which FFmpeg, Python and Rust a runner brings is not looked at. Once a week, and whenever somebody starts the tests by
hand, everything runs again whatever passed before (EVERYTHING=true), and so meets their new versions.
"""
import hashlib
import json
import os
import platform
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
KEPT = ROOT / ".passed"
OUT = "python .github/scripts/out.py fetch target/out"
P, EDIT = "target/release/ffmpeg-skill", "python tests/edit.py --program target/release/ffmpeg-skill"

# how a runner is made ready counts too: a change there runs everything again
BUILT = ("src", "crates", "templates", "examples", "build.rs", "Cargo.toml", "Cargo.lock", "clippy.toml", "rust-toolchain.toml", ".cargo", ".github/actions")
PROGRAM = (*BUILT, "extensions", "LICENSE")  # skills/ is a page of text in it: "test" reads it, and what reads PAGES
LIBRARY = BUILT  # and none of the program's own commands: see files()
PAGES = ("*.md", "site", "assets", "docs")
MEANT = ("tests/meant.txt",)

# name: (what it is about, files besides, its commands)
CHECKS = {
    "clippy": (PROGRAM, (), ["cargo clippy --release --all-targets -- -D warnings"]),
    "clippy-program": (PROGRAM, (), ["cargo clippy --release -- -D warnings"]),
    "test": (PROGRAM, ("skills",), ["cargo test --release"]),
    "changed": (PROGRAM, ("brand/example-1.jpg",), [f"python tests/changed.py --program {P}"]),
    "edit": (PROGRAM, (), [f"{EDIT} --jobs 4", f"python tests/edit_long.py {P}"]),
    "edit-sample": (PROGRAM, (), [f"{EDIT} --part ordinary,whole,moment,clock,twice,guessed,local --jobs 3"]),
    "mcp": (PROGRAM, (), [f"python tests/mcp.py --program {P}"]),
    "prove": (PROGRAM, (), [
        f"python tests/prove.py --program {P} --jobs 4",
        # mistakes people make, and the same done right: all of the first found, nothing said about the second
        f"python tests/prove_faults.py --program {P} --jobs 4",
    ]),
    # an edit of an edit says one call that does both: it makes the same as the two. A third of the pairs, two minutes;
    # all of them in a round that leaves nothing out, and while src/edit/chain.rs is not what it is in the version that is out
    "chains": (PROGRAM, (), [f"python tests/chains.py --program {P} --jobs 4 --part {{PAIRS}}"]),
    # the same call once more, after one of the files it reads was changed
    "stale": (PROGRAM, (), [f"python tests/stale.py --program {P} --jobs 4"]),
    "issues": (PROGRAM, PAGES, [f"python tests/issues.py --program {P}"]),
    # the benchmark's graders let through what is right, and nothing that only looks like it from outside
    "graders": ((".github/actions", "benchmarks/tasks.py"), (), ["python tests/graders.py --jobs 4"]),
    "odd": (PROGRAM, (), [f"python tests/odd.py --program {P} --count 1500 --jobs 4"]),
    "bounds": (PROGRAM, (), [f"python tests/bounds.py --program {P} --jobs 4"]),
    "npm": (PROGRAM, ("npm", "THIRD_PARTY_NOTICES.txt", *PAGES), [f"python npm/build.py --try {P}"]),
    # drawn text in 24 scripts, mixed scripts and emoji: the font, the line breaks, the pictures
    "text": (LIBRARY, ("tests/text.jsonl.gz",), [
        "cargo build --release --example text",
        "python tests/text.py --program target/release/examples/text",
        f"python tests/emoji.py --program {P}",
    ]),
    "words": (LIBRARY, MEANT, [OUT, "python tests/compare_words.py --before target/out --now target/release --jobs 4"]),
    "compare": (LIBRARY, MEANT, [OUT, "python tests/compare.py --before target/out --now built --shard {SHARD}/6 --every {EVERY}"]),
    "compare-sample": (LIBRARY, MEANT, [OUT, "python tests/compare.py --before target/out --now target/release --shard {SHARD}/2 --every 12"]),
}


def tracked(*paths):
    out = subprocess.run(["git", "ls-files", "-s", "--", *paths], cwd=ROOT, capture_output=True, text=True, encoding="utf-8", check=True).stdout
    return {line.split("\t", 1)[1]: line.split()[1] for line in out.splitlines()}


def commands_of_the_program():
    """The modules of src/main.rs: what the library cannot see."""
    return re.findall(r"^mod (\w+);", (ROOT / "src/main.rs").read_text(encoding="utf-8"), re.M)


def scripts(path, seen):
    """A script and every script of this repository that it imports."""
    if path in seen or not path.is_file():
        return seen
    seen.add(path)
    for line in path.read_text(encoding="utf-8").splitlines():
        m = re.match(r"\s*(?:from (\w+) import|import ([\w, ]+))", line)
        for name in re.split(r"[ ,]+", (m[1] or m[2]).strip()) if m else ():
            for d in (path.parent, ROOT / "tests", ROOT / "benchmarks", ROOT / "site"):
                scripts(d / f"{name}.py", seen)
    return seen


def own_files():
    """Where the program's own commands lie, which the library cannot see."""
    return tuple(f"src/{m}{end}" for m in commands_of_the_program() for end in (".rs", "/"))


def but_its_version(path, text=None):
    """A file as it is but for the program's own version: a release changes that line and nothing that is checked."""
    text = (ROOT / path).read_text(encoding="utf-8") if text is None else text
    text, times = re.subn(r'(^name = "ffmpeg-skill-rs"\nversion = )"[^"]+"', r"\1", text, flags=re.M)
    assert times == 1, f"{path} names the program's version {times} times"
    return hashlib.sha256(text.encode()).hexdigest()


def files(name):
    about, more, does = CHECKS[name]
    had = tracked(*about, *more)
    had.update({f: but_its_version(f) for f in ("Cargo.toml", "Cargo.lock") if f in had})
    if about is LIBRARY:
        apart = own_files()
        named = set()  # a file of the program that the library holds as text
        for f in had:
            if f.startswith("src/") and f.endswith(".rs") and not f.startswith(apart):
                for to in re.findall(r'include_(?:str|bytes)!\(\s*"([^"]+)"', (ROOT / f).read_text(encoding="utf-8")):
                    named.add(os.path.relpath((ROOT / f).parent / to, ROOT).replace(os.sep, "/"))
        had = {f: h for f, h in had.items() if not f.startswith(apart) or f in named}
    own = set()
    for line in does:
        for word in line.split():
            if word.endswith(".py"):
                scripts(ROOT / word, own)
    return had | tracked(*(p.relative_to(ROOT).as_posix() for p in own)) if own else had


def told(name, every=None):
    """The commands of a check, with this round's numbers in them. `every` = "1": those of a round that has all cases."""
    pairs = "1/1" if every == "1" or name == "chains" and all_pairs() else "1/3"
    return [line.format(SHARD=os.environ.get("SHARD", ""), EVERY=every or os.environ.get("EVERY", ""), PAIRS=pairs) for line in CHECKS[name][2]]


def git(*a):
    return subprocess.run(["git", *a], cwd=ROOT, capture_output=True, text=True, encoding="utf-8")


def out_here(tag):
    """The version that is out, fetched when this copy does not have it."""
    if git("rev-parse", "-q", "--verify", f"refs/tags/{tag}").returncode:
        git("fetch", "-q", "--depth", "1", "origin", f"refs/tags/{tag}:refs/tags/{tag}")


def all_pairs():
    tag, chain = os.environ.get("REFERENCE", ""), "src/edit/chain.rs"
    if os.environ.get("EVERYTHING") == "true" or not tag:
        return True
    out_here(tag)
    return git("rev-parse", "-q", "--verify", f"{tag}:{chain}").stdout.strip() != tracked(chain)[chain]


def parts():
    """What decides how the packages others wrote are compiled: which they are, how the manifests ask for them, and Rust."""
    rust = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True).stdout
    had = tracked("Cargo.toml", "Cargo.lock", "crates/*/Cargo.toml", ".cargo", "rust-toolchain.toml")
    had.update({f: but_its_version(f) for f in ("Cargo.toml", "Cargo.lock")})
    whole = hashlib.sha256(json.dumps([rust, sorted(had.items())]).encode()).hexdigest()
    return f"parts-{platform.system()}-{platform.machine()}-{whole[:32]}"


def key(name, every=None):
    whole = [name, platform.system(), platform.machine(), os.environ.get("REFERENCE", "") if CHECKS[name][1] is MEANT else "", told(name, every), sorted(files(name).items())]
    return hashlib.sha256(json.dumps(whole).encode()).hexdigest()


def as_it_is_out(name):
    """Whether all that a comparison depends on is what it was in the version it compares with."""
    tag = os.environ.get("REFERENCE", "")
    if CHECKS[name][1] is not MEANT or not tag:
        return False
    out_here(tag)
    was = {line.split("\t", 1)[1]: line.split()[2] for line in git("ls-tree", "-r", tag).stdout.splitlines()}
    was.update({f: but_its_version(f, git("show", f"{tag}:{f}").stdout) for f in ("Cargo.toml", "Cargo.lock") if f in was})
    now = files(name)
    about = (*CHECKS[name][0], *MEANT)
    # what is gone since counts as well: src and crates of that version have nothing this one has not
    gone = [f for f in was if f not in now and (f in about or f.startswith(tuple(a + "/" for a in about))) and not f.startswith(own_files())]
    return bool(was) and not gone and all(was.get(f) == h for f, h in now.items())


def passed(name):
    if os.environ.get("EVERYTHING") == "true":
        return None
    if as_it_is_out(name):
        return {"same": os.environ["REFERENCE"]}
    for every in (None, "1"):  # a round with every case answers for one with every third
        try:
            return json.loads((KEPT / key(name, every)).read_text(encoding="utf-8"))
        except (OSError, ValueError):
            pass
    return None


def run(name):
    before = passed(name)
    if before and "same" in before:
        print(f"{name}: nothing it depends on has changed since {before['same']}, which it compares with. Not run.")
        return 0
    if before:
        print(f"{name}: passed at {before['commit'][:7]} (run {before['run']}), and nothing it depends on has changed since. Not run again.")
        return 0
    for line in told(name):
        words = line.split()
        print(f"$ {line}", flush=True)
        begun = time.time()
        done = subprocess.run([sys.executable if words[0] == "python" else words[0], *words[1:]], cwd=ROOT)
        print(f"  {time.time() - begun:.0f} s", flush=True)
        if done.returncode:
            return done.returncode
    KEPT.mkdir(exist_ok=True)
    head = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    note = {"check": name, "commit": os.environ.get("COMMIT") or head, "run": os.environ.get("GITHUB_RUN_ID", "-"), "when": int(time.time())}
    (KEPT / key(name)).write_text(json.dumps(note), encoding="utf-8")
    old = sorted(KEPT.iterdir(), key=lambda p: json.loads(p.read_text(encoding="utf-8"))["when"])
    for p in old[:-300]:
        p.unlink()
    return 0


def check():
    """Every command of the program is out of the library's sight, and every check the workflow names is known."""
    lib = set(re.findall(r"^\s*(?:pub(?:\(crate\))? )?mod (\w+)", (ROOT / "src/lib.rs").read_text(encoding="utf-8"), re.M))
    apart = commands_of_the_program()
    assert apart and not lib & set(apart), lib & set(apart)
    assert not re.search(r'#\[path', (ROOT / "src/lib.rs").read_text(encoding="utf-8")), "a module of the library has another place"
    flow = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
    named = {n for m in re.finditer(r"(?:once\.py run|checks:) ([\w -]+)", flow) for n in m[1].split()}
    assert named == set(CHECKS), named ^ set(CHECKS)
    # the steps that need FFmpeg and the program ask for the very checks that are run after them
    for job in re.split(r"\n  (?=\w+:\n)", flow.split("\njobs:\n", 1)[1]):
        asked, done = (re.findall(rf"once\.py {does} (.+?)(?: >> .*)?$", job, re.M) for does in ("ask", "run"))
        assert asked == done, (job[:30], asked, done)
    # nothing shows a version in other places before npm and GitHub both have it
    release = (ROOT / ".github/workflows/release.yml").read_text(encoding="utf-8")
    later = re.split(r"\n      - ", release.split("gh release edit", 1)[1])[1:]
    assert len(later) == 4, later
    for step in later:
        held = "steps.out.outcome == 'success'" in step
        assert held if "cancelled()" in step or "always()" in step else "if: env.STABLE" in step, step
    # a push to main leaves macOS to macos.yml, which a release puts off: then its end has to start that again
    mac = (ROOT / ".github/workflows/macos.yml").read_text(encoding="utf-8")
    assert "workflows: [release]" in mac and "types: [requested, in_progress, completed]" in mac and release.startswith("name: release\n") and "macos: true" in mac
    import out
    assert out.asset("v1.2.3", "win32", "ARM64") == out.asset("v1.2.3", "win32", "AMD64") == "ffmpeg-skill-1.2.3-win32-x64.zip"
    assert out.asset("v1.2.3", "darwin", "arm64") == "ffmpeg-skill-1.2.3-darwin-arm64.tar.gz"
    assert told("chains", "1")[0].endswith("--part 1/1")
    of = {n: files(n) for n in CHECKS}
    for f, all_of, none_of in (("src/make/server.rs", {"test", "edit", "mcp"}, {"compare", "text", "words"}), ("src/tools/cut.rs", set(CHECKS) - {"graders"}, {"graders"}),
                               ("tests/compare_batch.py", {"compare", "compare-sample"}, {"edit", "test"}), ("README.md", {"npm", "issues"}, {"compare", "test"})):
        assert all(f in of[n] for n in all_of) and not any(f in of[n] for n in none_of), f
    assert all(any(f.startswith(".github/actions/") for f in had) for had in of.values())
    assert "benchmarks/tasks.py" in of["edit"] and "tests/odd.py" in of["bounds"] and "src/make/facts.rs" in of["compare"]
    print(f"{len(CHECKS)} checks; {len(apart)} commands the tools cannot use: {', '.join(apart)}")
    return 0


if __name__ == "__main__":
    what, names = (sys.argv[1:2] or [""])[0], sys.argv[2:]
    if what == "check":
        sys.exit(check())
    if what == "parts":
        print(f"key={parts()}")
        sys.exit(0)
    if what not in ("run", "ask") or not names or set(names) - set(CHECKS):
        sys.exit(__doc__)
    if what == "ask":
        open_ = [n for n in names if not passed(n)]
        print(f"todo={'true' if open_ else 'false'}")
        print("to run: " + (", ".join(open_) or "nothing"), file=sys.stderr)
        sys.exit(0)
    bad = [n for n in names if run(n)]
    if bad:
        print(f"did not pass: {', '.join(bad)}")
    sys.exit(1 if bad else 0)
