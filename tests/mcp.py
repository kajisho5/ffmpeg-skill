#!/usr/bin/env python3
"""`ffmpeg-skill mcp`, spoken to as a client speaks: the old handshake and the 2026-07-28 form, each tool,
a progress token, a cancelled call, and what is wrong answered as wrong.

    python3 tests/mcp.py --program target/debug/ffmpeg-skill
"""
import argparse
import base64
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from queue import Empty, Queue

ROOT = Path(__file__).resolve().parent.parent
NEW = {"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28",
                 "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"},
                 "io.modelcontextprotocol/clientCapabilities": {}}}


class Client:
    def __init__(self, program, folder, **env):
        self.p = subprocess.Popen([program, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, cwd=folder,
                                  env=dict(os.environ, **env), text=True, encoding="utf-8", bufsize=1)
        self.got, self.n = Queue(), 0
        threading.Thread(target=lambda: [self.got.put(json.loads(ln)) for ln in self.p.stdout], daemon=True).start()

    def send(self, method, params=None, note=False):
        m = {"jsonrpc": "2.0", "method": method}
        if not note:
            self.n += 1
            m["id"] = self.n
        if params is not None:
            m["params"] = params
        self.p.stdin.write(json.dumps(m) + "\n")
        self.p.stdin.flush()
        return m.get("id")

    def wait(self, i, seconds=120):
        """The answer to request `i`, and the notifications before it."""
        before, end = [], time.time() + seconds
        while time.time() < end:
            try:
                m = self.got.get(timeout=max(0.01, end - time.time()))
            except Empty:
                break
            if m.get("id") == i and "method" not in m:
                return m, before
            before.append(m)
        return None, before

    def ask(self, method, params=None):
        return self.wait(self.send(method, params))[0]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--program", default=str(ROOT / "target" / "debug" / "ffmpeg-skill"))
    args = ap.parse_args()
    program, wrong = str(Path(args.program).resolve()), []

    def check(name, ok, more=""):
        if not ok:
            wrong.append(name)
            print(f"WRONG {name}: {str(more)[:900]}")

    with tempfile.TemporaryDirectory() as t:
        d = Path(t)
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=25:d=6", "-f", "lavfi",
                        "-i", "sine=d=6", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", str(d / "a.mp4")], check=True)
        c = Client(program, d, FFMPEG_SKILL_CACHE=str(d / "cache"))
        # ---- the handshake before 2026-07-28
        r = c.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}})
        check("initialize keeps the client's version", r["result"]["protocolVersion"] == "2025-06-18", r)
        c.send("notifications/initialized", note=True)
        r = c.ask("initialize", {"protocolVersion": "1999-01-01"})
        check("initialize names one it speaks", r["result"]["protocolVersion"] == "2025-11-25", r)
        check("ping", c.ask("ping")["result"] == {})
        r = c.ask("tools/list")["result"]
        check("four tools", [x["name"] for x in r["tools"]] == ["edit", "make_short", "look", "tool"], r)
        check("nothing new in an old answer", "resultType" not in r and "ttlMs" not in r, r)
        # ---- each tool
        call = lambda name, a, **meta: c.ask("tools/call", {"name": name, "arguments": a, **meta})["result"]  # noqa: E731
        r = call("edit", {"inputs": ["a.mp4"], "output": "o.mp4", "wishes": {"from": 1, "to": "0:03", "frame": "1:1", "mute": True}})
        check("edit", not r["isError"] and "360x360, 2.0 s" in r["content"][0]["text"] and (d / "o.mp4").exists(), r)
        r = call("edit", {"inputs": ["a.mp4"], "output": "o.mp4", "wishes": {"first": 1}})
        check("a file that is there stays", r["isError"] and "overwrite" in r["content"][0]["text"], r)
        r = call("edit", {"inputs": ["a.mp4"], "output": "p.mp4", "wishes": {"grayscal": True}})
        check("a wish written nearly right", not r["isError"], r)
        r = call("edit", {"inputs": ["a.mp4"], "output": "q.mp4", "wishes": {"sepia": True}})
        check("a wish there is none of", r["isError"] and "--sepia" in r["content"][0]["text"], r)
        r = call("edit", {"output": "q.mp4"})
        check("no inputs", r["isError"] and "inputs" in r["content"][0]["text"], r)
        r = call("look", {"input": "a.mp4"})
        ok = r["content"][0].get("type") == "image" and base64.b64decode(r["content"][0]["data"])[:3] == b"\xff\xd8\xff"
        check("look answers with the picture", ok and r["content"][0]["mimeType"] == "image/jpeg", str(r)[:300])
        check("look leaves nothing", sorted(p.name for p in d.iterdir()) == ["a.mp4", "cache", "o.mp4", "p.mp4"] or
              sorted(p.name for p in d.iterdir()) == ["a.mp4", "o.mp4", "p.mp4"], [p.name for p in d.iterdir()])
        r = call("make_short", {"input": "a.mp4", "output": "s.mp4", "more": {"captions": "off", "max_seconds": 4, "no_picture": True}})
        check("make_short says why not", "4 s" in r["content"][0]["text"], r)
        (d/"draft.srt").write_text("1\n00:00:01,000 --> 00:00:03,000\n口播素菜\n", encoding="utf-8")
        (d/"terms.txt").write_text("口播素材\n", encoding="utf-8")
        r = call("make_short", {"input":"a.mp4", "more":{"captions":"draft.srt", "language":"zh",
                 "glossary":"terms.txt", "sentences":True, "json":True}})
        hits = json.loads(r["content"][0]["text"])["suggestions"]
        check("local glossary suggestions", not r["isError"] and len(hits) == 1 and
              hits[0]["heard"] == "口播素菜" and hits[0]["suggested"] == "口播素材", r)
        r = call("tool", {"name": "cut", "args": ["a.mp4", "--start", "1", "--end", "2", "-o", "c.mp4"]})
        check("tool", not r["isError"] and (d / "c.mp4").exists(), r)
        r = call("tool", {"name": "cut", "args": ["--help"]})
        check("tool --help", not r["isError"] and "--segments" in r["content"][0]["text"], r)
        r = call("tool", {"name": "rm", "args": []})
        check("no other program", r["isError"] and "no tool" in r["content"][0]["text"], r)
        check("no such method", c.ask("resources/list")["error"]["code"] == -32601)
        # ---- 2026-07-28
        r = c.ask("server/discover", NEW)["result"]
        check("discover", r["resultType"] == "complete" and r["supportedVersions"] == ["2026-07-28"] and "tools" in r["capabilities"] and r["ttlMs"] > 0, r)
        r = c.ask("tools/list", NEW)["result"]
        check("list, new form", r["resultType"] == "complete" and r["cacheScope"] == "public" and len(r["tools"]) == 4, r)
        r = c.ask("tools/call", {"name": "tool", "arguments": {"name": "tools", "args": []}, **NEW})["result"]
        check("call, new form", r["resultType"] == "complete" and "audio" in r["content"][0]["text"], r)
        other = {"_meta": {"io.modelcontextprotocol/protocolVersion": "2031-01-01"}}
        r = c.ask("tools/list", other)["error"]
        check("a version it does not speak", r["code"] == -32022 and r["data"] == {"supported": ["2026-07-28"], "requested": "2031-01-01"}, r)
        # ---- progress, and a call nobody waits for any more
        slow = {"inputs": ["a.mp4"] * 12, "output": "slow.mp4", "wishes": {"size": "3840x2160", "preset": "veryslow"}}
        i = c.send("tools/call", {"name": "edit", "arguments": slow, "_meta": {"progressToken": "x"}})
        time.sleep(3)
        check("other calls go on meanwhile", c.ask("ping") is not None)
        c.send("notifications/cancelled", {"requestId": i, "reason": "enough"}, note=True)
        r, before = c.wait(i, 8)
        check("a cancelled call is not answered", r is None, r)
        steps = [m["params"]["progress"] for m in before if m.get("method") == "notifications/progress"]
        check("progress grows", steps == sorted(set(steps)), steps)
        check("and leaves nothing", not any(p.name.startswith(("slow", ".slow")) for p in d.iterdir()), [p.name for p in d.iterdir()])
        c.p.stdin.write("this is not JSON\n")
        c.p.stdin.flush()
        check("not JSON", c.wait(None, 5)[0]["error"]["code"] == -32700)
        c.p.stdin.close()
        check("ends with its client", c.p.wait(10) == 0)
        # ---- the folders it may use
        c = Client(program, d, FFMPEG_SKILL_ROOTS=str(d / "in"), TMPDIR=str(d / "tmp"))
        (d / "in").mkdir()
        (d / "tmp").mkdir()
        r = c.ask("tools/call", {"name": "edit", "arguments": {"inputs": [str(d / "a.mp4")], "output": str(d / "in" / "z.mp4")}})["result"]
        check("bounds", r["isError"] and "FFMPEG_SKILL_ROOTS" in r["content"][0]["text"], r)
        r = c.ask("tools/call", {"name": "tool", "arguments": {"name": "setup", "args": ["--dir", str(d / "elsewhere"), "--no-ffmpeg"]}})["result"]
        check("bounds hold for setup", r["isError"] and not (d / "elsewhere").exists(), r)
        c.p.stdin.close()
    print("the MCP server answers as it should" if not wrong else f"{len(wrong)} wrong")
    return bool(wrong)


if __name__ == "__main__":
    sys.exit(main())
