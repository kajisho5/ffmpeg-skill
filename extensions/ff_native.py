"""Shared V5 transport used only by the optional compatibility packages."""
import functools
import json
import os
from pathlib import Path
import subprocess

ENGINE = os.environ["FFMPEG_SKILL_ENGINE"]
ROOT = Path(ENGINE).parent


@functools.lru_cache(maxsize=1)
def contract():
    proc = subprocess.run([ENGINE, "contract", "--json"], capture_output=True, timeout=60, check=True)
    doc = json.loads(proc.stdout)
    if doc.get("status") != "completed" or not doc.get("tools"):
        raise RuntimeError(f"cannot read capabilities of {ENGINE}")
    return doc


def tools():
    return {item["name"]: item for item in contract()["tools"]}


def supports(root, required):
    return Path(root).expanduser().resolve() == ROOT and set(required) <= tools().keys()


def flags(name):
    return {flag for opt in tools()[name]["options"] for flag in opt["names"]}


def call(tool, *args):
    if tool == "_contract":
        return [ENGINE, "contract", "--json"] + (["--diagnose"] if "doctor" in args else [])
    if tool not in tools():
        raise ValueError(f"{ENGINE} does not provide {tool}")
    result = [ENGINE, tool, *args]
    if "--json" not in args and "--help" not in args:
        result.append("--json")
    return result


def compute(operation, **data):
    req = json.dumps(data, allow_nan=False).encode()
    proc = subprocess.run([ENGINE, operation, "-", "--json"], input=req, capture_output=True, timeout=30)
    doc = json.loads(proc.stdout)
    if proc.returncode or doc.get("status") != "completed" or doc.get("operation") != operation:
        raise ValueError(doc.get("error", {}).get("message", f"{operation} failed"))
    return doc["result"]


def counts(meta):
    measured = compute("qc/streams", input=meta)["input"]
    if None in measured.values():
        raise ValueError("stream counts were not measured")
    return dict(meta, data_streams=measured["data"], subtitle_streams=measured["subtitle"])


def loudness(doc):
    """Expose V4 measurement names to older readers without changing V5 data.

    Each block describes a different signal. Never fill the measured output
    from the input, or turn an unmeasurable value into zero.
    """
    result = dict(doc)
    for key in ("measured", "result"):
        block = doc.get(key)
        if not isinstance(block, dict):
            continue
        fields = dict(block)
        for current, legacy in (("lufs", "input_i"), ("tp", "input_tp"), ("lra", "input_lra")):
            if current in block:
                if legacy in block and block[legacy] != block[current]:
                    raise ValueError(f"inconsistent loudness values in {key}: {legacy}/{current}")
                fields[legacy] = block[current]
        result[key] = fields
    return result
