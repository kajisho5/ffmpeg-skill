"""Linux integration test: python3 tests/edit_long.py target/release/ffmpeg-skill

Measure Linux wait4 peak RSS (the highest of the editor and its waited-for
children, not their sum) and check the last audible marker of an hour-long synthetic recording.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def check(app, folder, option, value):
    name = option[2:] + ".mp4"
    start = time.monotonic()
    with (folder / "report").open("wb") as report:
        with subprocess.Popen([app, "edit", "hour.mp4", "-o", name, option, value, "--json"],
                              cwd=folder, stdout=report) as proc:
            _, status, usage = os.wait4(proc.pid, 0)
            proc.returncode = os.waitstatus_to_exitcode(status)
            assert proc.returncode == 0, (proc.returncode, (folder / "report").read_text()[-600:])
    doc = json.loads((folder / "report").read_bytes())
    assert doc.get("passed") is True, str(doc)[:800]
    print(option, "peak RSS (KiB)", usage.ru_maxrss, "seconds", round(time.monotonic()-start), flush=True)
    assert 0 < usage.ru_maxrss < 256 * 1024, usage.ru_maxrss
    streams = json.loads(subprocess.check_output(["ffprobe", "-v", "error", "-show_entries",
        "stream=codec_type,duration", "-of", "json", name], cwd=folder))["streams"]
    assert sorted(s["codec_type"] for s in streams) == ["audio","video"]
    assert all(abs(float(s["duration"])-3600) < .04 for s in streams), streams
    for t in (0, 1800, 3598):
        data = subprocess.check_output(["ffmpeg","-v","error","-ss",str(t),"-i",name,
            "-t","1.9","-ac","1","-ar","8000","-f","s16le","-"],cwd=folder)
        samples = memoryview(data).cast("h")
        # The tone stops 1 s into every two-second period.
        end = max(i for i,x in enumerate(samples) if abs(x)>300)/8000
        assert abs(end-1)<.025, (name,t,end)


def main(app):
    if not sys.platform.startswith("linux"):
        raise SystemExit("Peak RSS is measured in KiB on Linux. Run this test there.")
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        subprocess.run(["ffmpeg","-v","error","-f","lavfi","-i","color=gray:s=160x90:r=2:d=3600",
            "-f","lavfi","-i","sine=f=440:r=16000:d=3600",
            "-af","asetnsamples=n=160,volume=eval=frame:volume='lt(mod(t,2),1)'",
            "-c:a","alac","-c:v","libx264","-preset","ultrafast","hour.mp4"],cwd=folder,check=True)
        for flag, value in [("--gain","3"),("--lufs","-14")]:
            check(app,folder,flag,value)


if __name__ == "__main__":
    main(Path(sys.argv[1]).absolute())
