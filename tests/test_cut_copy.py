#!/usr/bin/env python3
"""cut.py's stream-copy and --segments join paths, checked on the decoded frames they produce.

    python3 tests/test_cut_copy.py      # this group alone
    python3 tests/test_all.py           # every group

The fixtures are small and built once here: an HEVC source with B-frames (the Core Media shape
the carry-forward fixes are about), an H.264 source whose audio starts 0.379 s after its video,
and a WAV. Frames are identified by PSNR against the source's own frames rather than by hash,
because a re-encoded join cannot reproduce a frame bit for bit; testsrc2 changes on every frame,
so the right frame and its neighbours are tens of dB apart.
"""
import importlib
import json
import math
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest
from fractions import Fraction
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
from _fixtures import MULTI_PROBED, OUT, SCRIPTS, make_multistream, script, sh, written_track  # noqa: E402
from _common import decision, ffmpeg_encoders, probe  # noqa: E402
probe_mod = sys.modules["_common.probe"]  # the module (the package re-exports probe() under its name)

sys.path.insert(0, str(SCRIPTS))
import cut  # noqa: E402

DIR = OUT.sub("cut_copy")
FPS = 30
W, H = 64, 36


def gray_frames(path):
    """Every frame of `path`, decoded and scaled to a 64x36 grey thumbnail."""
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", str(path), "-fps_mode", "passthrough", "-vf", f"scale={W}:{H},format=yuv420p,extractplanes=y",
                          "-f", "rawvideo", "-"], stdout=subprocess.PIPE, check=True).stdout
    n = W * H
    return [raw[i:i + n] for i in range(0, len(raw), n)]


def psnr(a, b):
    mse = sum((x - y) ** 2 for x, y in zip(a, b)) / len(a)
    return 99.0 if mse == 0 else 10 * math.log10(255 * 255 / mse)


def frame_pts(path):
    out = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "frame=pts_time",
                          "-of", "csv=p=0", str(path)], stdout=subprocess.PIPE, text=True, check=True).stdout
    return [float(x.split(",")[0]) for x in out.split()]


def md5_frames(path):
    """Every decoded frame's MD5, in presentation order: a stream copy reproduces them exactly."""
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", str(path), "-map", "0:v:0", "-fps_mode", "passthrough",
                          "-f", "framemd5", "-"], stdout=subprocess.PIPE, text=True, check=True).stdout
    return [line.split(",")[-1].strip() for line in raw.splitlines() if line and not line.startswith("#")]


def steps(path):
    pts = sorted(frame_pts(path))
    return {round(b - a, 4) for a, b in zip(pts, pts[1:])}


def stderr_of_decode(path):
    return subprocess.run(["ffmpeg", "-v", "error", "-i", str(path), "-f", "null", "-"],
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True).stderr.strip()


def cut_json(*args):
    return json.loads(script("cut.py", *args, "--json").stdout)


class CutJoinTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        DIR.mkdir(parents=True, exist_ok=True)
        cls.hevc = DIR / "hevc.mp4"
        if not cls.hevc.exists():
            # keyframes every 2 s (keyint 60), 4 B-frames, hvc1 as Core Media writes it
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s=320x180:r={FPS}:d=12",
               "-f", "lavfi", "-i", "sine=f=440:d=12", "-c:v", "libx265",
               "-x265-params", "bframes=4:b-pyramid=1:keyint=60:min-keyint=60:scenecut=0:log-level=error",
               "-tag:v", "hvc1", "-c:a", "aac", "-shortest", cls.hevc)
        cls.hevc25 = DIR / "hevc25.mp4"
        if not cls.hevc25.exists():
            # the shape a join-length check misjudged: 25 fps, keyint 50, 4 B-frames, 48 kHz AAC
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=12",
               "-f", "lavfi", "-i", "sine=f=440:d=12:sample_rate=48000", "-c:v", "libx265",
               "-x265-params", "bframes=4:keyint=50:min-keyint=50:scenecut=0:log-level=error",
               "-tag:v", "hvc1", "-c:a", "aac", "-shortest", cls.hevc25)
        cls.late = DIR / "late_audio.mp4"
        if not cls.late.exists():
            # baseline profile, so a re-encoded part (x264 high) can never match a copied one
            base = DIR / "late_base.mp4"
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s=320x180:r={FPS}:d=8",
               "-f", "lavfi", "-i", "sine=f=440:d=8", "-c:v", "libx264", "-profile:v", "baseline", "-g", str(FPS),
               "-c:a", "aac", base)
            sh("ffmpeg", "-y", "-v", "error", "-i", base, "-itsoffset", "0.379", "-i", base,
               "-map", "0:v", "-map", "1:a", "-c", "copy", cls.late)
        cls.wav = DIR / "tone.wav"
        if not cls.wav.exists():
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=f=300:d=6:sample_rate=44100",
               "-c:a", "pcm_s16le", cls.wav)
        cls.rot = DIR / "rot.mp4"
        if not cls.rot.exists():
            sh("ffmpeg", "-y", "-v", "error", "-display_rotation", "90", "-i", cls.hevc, "-c", "copy", cls.rot)
        cls.subs = DIR / "subs.mp4"
        if not cls.subs.exists():
            srt = DIR / "subs.srt"
            srt.write_text("1\n00:00:00,500 --> 00:00:09,000\nhello\n", encoding="utf-8")
            sh("ffmpeg", "-y", "-v", "error", "-i", cls.hevc, "-i", srt, "-map", "0", "-map", "1",
               "-c", "copy", "-c:s", "mov_text", cls.subs)
        cls.noise = DIR / "hevc_noise.mp4"
        if not cls.noise.exists():
            # the same pictures with a non-periodic audio track, so a cross-correlation has one peak
            sh("ffmpeg", "-y", "-v", "error", "-i", cls.hevc, "-f", "lavfi", "-i", "anoisesrc=seed=7:d=12:a=0.3:r=48000",
               "-map", "0:v", "-map", "1:a", "-c:v", "copy", "-c:a", "aac", "-shortest", cls.noise)
        cls.offset = DIR / "hevc_offset.mp4"
        if not cls.offset.exists():
            # a source whose timestamps start at 10 s
            sh("ffmpeg", "-y", "-v", "error", "-i", cls.hevc, "-c", "copy", "-output_ts_offset", "10", cls.offset)
        cls.long = DIR / "long_audio.mp4"
        if not cls.long.exists():
            # sound that outlasts the picture by 0.3 s (a music bed padded to the container), g30
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s=320x180:r={FPS}:d=6",
               "-f", "lavfi", "-i", "sine=f=440:d=6.3:sample_rate=48000", "-c:v", "libx264", "-g", "30",
               "-c:a", "aac", cls.long)
        cls.tail = DIR / "tail_audio.mp4"
        if not cls.tail.exists():
            # the same, by 20 ms: an ordinary AAC tail, under one frame
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s=320x180:r={FPS}:d=6",
               "-f", "lavfi", "-i", "sine=f=440:d=6.02:sample_rate=48000", "-c:v", "libx264", "-g", "30",
               "-c:a", "aac", cls.tail)
        cls.long_offset = DIR / "long_audio_offset.mov"
        if not cls.long_offset.exists():
            # PCM, so both streams start at 10 s on every FFmpeg: a copied AAC track's priming
            # starts the file 21 ms before its video on 6.1 and not on later versions
            sh("ffmpeg", "-y", "-v", "error", "-i", cls.long, "-c:v", "copy", "-c:a", "pcm_s16le",
               "-output_ts_offset", "10", cls.long_offset)
        # the copy-join sources:
        # x264 B-frames (a closed GOP), x265 with open-gop=0, and x265's default open GOP in HLG
        x264bf = ("-c:v", "libx264", "-g", "60", "-bf", "3", "-x264-params", "scenecut=0")
        cls.h264bf = DIR / "h264bf.mp4"
        if not cls.h264bf.exists():
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s=320x180:r={FPS}:d=12",
               "-f", "lavfi", "-i", "sine=f=440:d=12:sample_rate=48000", *x264bf, "-c:a", "aac", "-shortest", cls.h264bf)
        cls.hevc25c = DIR / "hevc25c.mp4"
        if not cls.hevc25c.exists():
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=12",
               "-f", "lavfi", "-i", "sine=f=440:d=12:sample_rate=48000", "-c:v", "libx265",
               "-x265-params", "bframes=4:keyint=50:min-keyint=50:scenecut=0:open-gop=0:log-level=error",
               "-tag:v", "hvc1", "-c:a", "aac", "-shortest", cls.hevc25c)
        cls.beep = DIR / "beep_bf.mp4"
        if not cls.beep.exists():
            # a 40 ms beep at every k + 0.5 s, so every onset has silence before it to measure from
            beep = "aevalsrc='if(between(mod(t\\,1)\\,0.5\\,0.54)\\,0.8*sin(2*PI*1000*t)\\,0)':s=48000:d=12"
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s=320x180:r={FPS}:d=12",
               "-f", "lavfi", "-i", beep, *x264bf, "-c:a", "aac", "-shortest", cls.beep)
        cls.beep_pcm = DIR / "beep_pcm.mov"
        if not cls.beep_pcm.exists():
            # the same pictures with the beeps as PCM in a .mov: a copy join of it put the sound of
            # each later part off its picture (16 and 53 ms) with every frame exact
            sh("ffmpeg", "-y", "-v", "error", "-i", cls.beep, "-c:v", "copy", "-c:a", "pcm_s16le", cls.beep_pcm)
        cls.long60 = DIR / "long60.mp4"
        if not cls.long60.exists():
            # a minute of B-frame H.264, so the packet reads around a segment seek
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s=64x36:r={FPS}:d=60",
               "-f", "lavfi", "-i", "sine=f=440:d=60:sample_rate=48000", *x264bf, "-c:a", "aac", "-shortest", cls.long60)
        cls.hlg = DIR / "hlg_open.mp4"
        if not cls.hlg.exists():
            # the iPhone "High Efficiency" shape: 10-bit HLG HEVC with an open GOP at every keyframe
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s=320x180:r={FPS}:d=6",
               "-f", "lavfi", "-i", "sine=f=440:d=6:sample_rate=48000", "-pix_fmt", "yuv420p10le", "-c:v", "libx265",
               "-x265-params", "bframes=4:keyint=60:min-keyint=60:scenecut=0:log-level=error:"
                               "colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc",
               "-color_primaries", "bt2020", "-color_trc", "arib-std-b67", "-colorspace", "bt2020nc",
               "-tag:v", "hvc1", "-c:a", "aac", "-shortest", cls.hlg)
        cls.nob = DIR / "nob.mp4"
        if not cls.nob.exists():
            # H.264 with no B-frames at 30 fps, keyframes every 2 s: a copy cut in decode order is exact
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s=320x180:r={FPS}:d=12",
               "-f", "lavfi", "-i", "sine=f=440:d=12:sample_rate=48000", "-c:v", "libx264", "-bf", "0", "-g", "60",
               "-x264-params", "scenecut=0", "-c:a", "aac", "-shortest", cls.nob)
        cls.nob60 = DIR / "nob60.mp4"
        if not cls.nob60.exists():
            # the iPhone "Most Compatible" shape: H.264 with no B-frames, here at 60 fps and 44.1 kHz
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=60:d=12",
               "-f", "lavfi", "-i", "sine=f=440:d=12:sample_rate=44100", "-c:v", "libx264", "-bf", "0", "-g", "120",
               "-x264-params", "scenecut=0", "-c:a", "aac", "-shortest", cls.nob60)
        cls.src_frames = gray_frames(cls.hevc)
        cls.long_frames = gray_frames(cls.long)

    def assertFrameIs(self, frame, expected, msg="", src_frames=None):
        """`frame` is source frame `expected`: its best match within 5 frames, at 40 dB or more,
        and 10 dB clear of the next best."""
        src_frames = self.src_frames if src_frames is None else src_frames
        lo, hi = max(0, expected - 5), min(len(src_frames), expected + 6)
        scores = sorted(((psnr(frame, src_frames[i]), i) for i in range(lo, hi)), reverse=True)
        (best, idx), (second, _) = scores[0], scores[1]
        self.assertEqual(idx, expected, f"{msg}: best match {idx} at {best:.1f} dB")
        self.assertGreaterEqual(best, 40.0, msg)
        self.assertGreaterEqual(best - second, 10.0, msg)

    def assertFrameExact(self, frame, expected, msg=""):
        """A stream copy decodes bit-identically: `frame` is source frame `expected` exactly."""
        self.assertEqual(psnr(frame, self.src_frames[expected]), 99.0, msg)

    # ------------------------------------------------------------------ single-segment copies
    def test_an_mp4_copy_starts_its_picture_at_the_requested_time(self):
        """Core Media HEVC once gave 3.7 s of sound with no picture: make_zero showed the keyframe's
        pre-roll. With --edit-list the copy keeps its edit list, which hides it."""
        out = DIR / "copy_4.3.mp4"
        data = cut_json(self.hevc, "--start", "4.3", "--duration", "3", "--tolerance", "-1", "--edit-list", "-o", out)
        self.assertEqual(data["mode"], "copy")
        self.assertEqual(data["reencode_reason"], [])
        self.assertTrue(data["edit_list"])
        self.assertFalse(data["start_snapped"])
        self.assertIs(data["keyframe_snapped"], data["start_snapped"], "3.0: keyframe_snapped is start_snapped")
        self.assertAlmostEqual(data["stored_preroll_seconds"], 0.3, places=3, msg="4.3 s back to the keyframe at 4.0")
        self.assertIn("edit list", " ".join(data["notes"]))
        self.assertLessEqual(abs(data["av_start_skew_seconds"]), 1 / FPS)
        frames = gray_frames(out)
        self.assertFrameExact(frames[0], 129, "first presented frame is the source frame at 4.3 s")
        # the end still lands on a packet boundary: bounded, and the last frame is the source's own
        over = probe(str(out))["video"]["duration"] - 3.0
        self.assertGreaterEqual(over, -1e-6)
        self.assertLessEqual(over, 6 / FPS)
        # the frames past the requested end are not contiguous (B-frames whose references were not
        # copied are dropped: measured 218, 221, 223), so the last one is located by its own pts
        last_pts = frame_pts(out)[-1]
        self.assertFrameExact(frames[-1], 129 + round(last_pts * FPS), "last frame, at its own presented time")

    def test_a_dry_run_mp4_copy_reports_the_edit_list_it_plans(self):
        data = cut_json(self.hevc, "--start", "4.3", "--duration", "2", "--dry-run", "--edit-list", "-o", DIR / "never.mp4")
        self.assertTrue(data["edit_list"])
        self.assertIsNone(data["start_snapped"], "a planned copy has not landed anywhere yet")
        self.assertEqual(data["commands"][0].count("-avoid_negative_ts"), 0)

    def test_an_mp4_copy_keeps_its_edit_list_by_default_and_shifts_to_zero_under_no_edit_list(self):
        """3.0.0: the edit list is the default (the picture starts where asked); --no-edit-list is
        every 2.x release's -avoid_negative_ts make_zero, so the picture starts at the keyframe and
        the report says the start moved. The A/V start skew this can leave is reported, not
        repaired, and the note names both remedies."""
        default = cut_json(self.hevc, "--start", "4.3", "--duration", "2", "--dry-run", "-o", DIR / "never.mp4")
        self.assertTrue(default["edit_list"])
        self.assertEqual(default["commands"][0].count("-avoid_negative_ts"), 0)
        data = cut_json(self.hevc, "--start", "4.3", "--duration", "2", "--dry-run", "--no-edit-list", "-o", DIR / "never.mp4")
        self.assertIn("-avoid_negative_ts make_zero", data["commands"][0])
        self.assertFalse(data["edit_list"])
        self.assertIsNone(data["stored_preroll_seconds"])
        out = DIR / "copy_4.3_make_zero.mp4"
        data = cut_json(self.hevc, "--start", "4.3", "--duration", "3", "--tolerance", "-1", "--no-edit-list", "-o", out)
        self.assertEqual((data["mode"], data["edit_list"], data["stored_preroll_seconds"]), ("copy", False, None))
        self.assertTrue(data["start_snapped"], "the picture starts at the keyframe at 4.0, 0.3 s early")
        self.assertTrue(data["keyframe_snapped"])
        self.assertFalse(any("pre-roll is stored" in n for n in data["notes"]), data["notes"])
        self.assertFrameExact(gray_frames(out)[0], 120, "make_zero shows the keyframe's pre-roll")
        skew = data["av_start_skew_seconds"]
        self.assertIsNotNone(skew)
        if abs(skew) > 0.1:
            self.assertTrue(any("without --no-edit-list" in n and "--accurate" in n for n in data["notes"]), data["notes"])

    def test_an_edit_listed_copy_past_tolerance_blames_the_end_not_the_start(self):
        """The start is exact, so offering another --start as the lossless alternative would be
        wrong: only the end overshoots (+4 to +5 frames on this fixture)."""
        out = DIR / "copy_tight.mp4"
        proc = script("cut.py", self.hevc, "--start", "4.3", "--duration", "3", "--tolerance", "0.05", "--edit-list", "-o", out, "--json")
        data = json.loads(proc.stdout)
        self.assertEqual(data["reencode_reason"], ["tolerance"])
        self.assertIsNone(data["lossless_alternative"])
        self.assertIsNone(data["nearest_keyframes"])
        self.assertIn("starts where asked", proc.stderr)

    def test_an_off_grid_start_presents_the_next_source_frame(self):
        out = DIR / "copy_4.31.mp4"
        data = cut_json(self.hevc, "--start", "4.31", "--duration", "2", "--tolerance", "-1", "--edit-list", "-o", out)
        self.assertFalse(data["start_snapped"])
        self.assertFrameExact(gray_frames(out)[0], 130, "the first frame at or after 4.31 s is 4.333 s")

    def test_a_start_just_before_a_keyframe_is_reported_as_snapped(self):
        """The demuxer seeks by decode time: the keyframe at 10.0 (dts 9.833) is taken for 9.9, so
        the copy's picture starts three frames late. That is a snap, and it says so."""
        out = DIR / "copy_9.9.mp4"
        data = cut_json(self.hevc, "--start", "9.9", "--duration", "1", "--tolerance", "-1", "--edit-list", "-o", out)
        self.assertEqual(data["mode"], "copy")
        self.assertTrue(data["start_snapped"])
        self.assertIsNone(data["stored_preroll_seconds"])
        self.assertFrameExact(gray_frames(out)[0], 300)

    def test_a_source_that_starts_at_ten_seconds_cuts_the_same_frame(self):
        out = DIR / "copy_offset.mp4"
        data = cut_json(self.offset, "--start", "4.3", "--duration", "2", "--tolerance", "-1", "--edit-list", "-o", out)
        self.assertTrue(data["edit_list"])
        # --start is relative to the file's start and packet times are absolute: the report must
        # still find the keyframe at 4.0 (14.0 in the file)
        self.assertFalse(data["start_snapped"])
        self.assertAlmostEqual(data["stored_preroll_seconds"], 0.3, places=3)
        self.assertFrameExact(gray_frames(out)[0], 129)
        # cutting that result again: the VFR sampler must read its stored pre-roll, or a seek to its
        # start skips the keyframe (negative pts) and finds too few frames to judge
        again = cut_json(out, "--start", "0.5", "--duration", "1", "--vfr-guard", "sampled", "--dry-run",
                         "-o", DIR / "never_again.mp4")
        self.assertEqual(again["vfr_check"]["measured"], "sampled_cfr")

    def test_an_edit_listed_source_cut_again_starts_where_asked(self):
        first = DIR / "copy_again_1.mp4"
        cut_json(self.hevc, "--start", "4.3", "--duration", "4", "--tolerance", "-1", "--edit-list", "-o", first)
        out = DIR / "copy_again_2.mp4"
        data = cut_json(first, "--start", "1", "--duration", "2", "--tolerance", "-1", "--edit-list",
                        "--vfr-guard", "sampled", "-o", out)
        # the VFR sampler reads the stored pre-roll too (a seek to 0 skipped its keyframe and found
        # too few frames to judge, forcing a re-encode)
        self.assertEqual((data["vfr_check"]["measured"], data["mode"]), ("sampled_cfr", "copy"))
        self.assertFalse(data["start_snapped"])
        self.assertFrameExact(gray_frames(out)[0], 159, "1 s into a cut that starts at 4.3 s")

    def test_the_copy_keeps_audio_in_step_with_the_picture(self):
        out = DIR / "copy_noise.mp4"
        cut_json(self.noise, "--start", "4.3", "--duration", "2", "--tolerance", "-1", "--edit-list", "-o", out)
        rate = 8000

        def pcm(path, *pre):
            raw = subprocess.run(["ffmpeg", "-v", "error", *pre, "-i", str(path), "-t", "0.5", "-ac", "1", "-ar", str(rate),
                                  "-f", "s16le", "-"], stdout=subprocess.PIPE, check=True).stdout
            return [int.from_bytes(raw[i:i + 2], "little", signed=True) for i in range(0, len(raw) - 1, 2)]
        # the source from 0.1 s before the cut, decoded the same way; the output's first 0.2 s
        # should sit 0.1 s (800 samples) into it
        ref = pcm(self.noise, "-ss", "4.2")
        got = pcm(out)[:int(0.2 * rate)]

        def corr(lag):
            return sum(a * b for a, b in zip(got, ref[lag:lag + len(got)]))
        lag = max(range(700, 901), key=corr)
        self.assertLessEqual(abs(lag - 800), 8, f"audio is {lag - 800} samples off the picture (±1 ms allowed)")

    def test_an_m4v_copy_keeps_its_edit_list_like_mp4_and_mov(self):
        """CodeRabbit on #313 read .m4v as outside the edit-list contract. It is the same MP4 family
        as .mp4/.mov everywhere else in the repo, and its copy keeps the edit list too (H.264;
        the ipod muxer behind .m4v takes no HEVC)."""
        src = DIR / "h264_bf_for_m4v.mp4"
        if not src.exists():
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=8",
               "-f", "lavfi", "-i", "sine=f=440:d=8", "-c:v", "libx264", "-bf", "3", "-g", "60", "-c:a", "aac",
               "-shortest", src)
        seen = {}
        for ext in ("mp4", "m4v", "mov"):
            data = cut_json(src, "--start", "3.3", "--end", "5.3", "--edit-list", "-o", DIR / f"el_family.{ext}")
            seen[ext] = (data["mode"], data["edit_list"], data["stored_preroll_seconds"], data["start_snapped"])
        self.assertEqual(seen["mp4"][:2], ("copy", True), seen)
        self.assertEqual(seen["m4v"], seen["mp4"], seen)
        self.assertEqual(seen["mov"], seen["mp4"], seen)
        self.assertGreater(seen["m4v"][2], 0.5, "the keyframe's pre-roll is stored behind the edit list")

    def test_an_unmeasured_start_is_never_reported_as_exact(self):
        """No packet at or after the start in the probed window: the start is unknown, so it is
        not claimed exact and no pre-roll is reported."""
        self.assertEqual(cut.copy_presentation(4.3, (4.0, 3.9, None), True, 30.0),
                         {"start_snapped": True, "stored_preroll_seconds": None})
        self.assertEqual(cut.copy_presentation(4.3, (4.0, 3.9, 4.3), True, 30.0),
                         {"start_snapped": False, "stored_preroll_seconds": 0.3})

    def test_judging_a_copy_by_its_video_is_noted_even_when_it_then_reencodes(self):
        """The late-audio source's container outlasts its video by 0.379 s, so an edit-listed copy
        is judged by the video; that explanation survives the tolerance re-encode that follows
        (--tolerance 0 re-encodes every copy, since abs(delta) >= 0). Under --no-edit-list the copy
        is judged by the container, as in every 2.x release."""
        # to the end of the file, where the late audio runs 0.379 s past the video
        data = cut_json(self.late, "--start", "0.5", "--tolerance", "0", "--edit-list",
                        "-o", DIR / "late_judged.mp4")
        self.assertIn("tolerance", data["reencode_reason"])
        self.assertTrue(any("judged by the video" in n for n in data["notes"]), data["notes"])
        data = cut_json(self.late, "--start", "0.5", "--tolerance", "0", "--no-edit-list", "-o", DIR / "late_judged_default.mp4")
        self.assertIn("tolerance", data["reencode_reason"])
        self.assertFalse(any("judged by the video" in n for n in data["notes"]), data["notes"])

    def test_a_millisecond_off_keyframe_start_is_seeked_to_the_microsecond(self):
        """A keyframe at 61/30 = 2.0333 s: --start 00:00:02:01@30 is that frame, but -ss rounded
        to the millisecond (2.033) fell before it, so the copy snapped back to the keyframe at 0
        and re-encoded. -ss and -t now carry six decimals, and the copy starts on the keyframe."""
        src = DIR / "g61.mp4"
        if not src.exists():
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s=320x180:r={FPS}:d=8",
               "-f", "lavfi", "-i", "sine=f=440:d=8:sample_rate=48000", "-c:v", "libx264", "-g", "61", "-bf", "0",
               "-x264-params", "scenecut=0", "-c:a", "aac", "-shortest", src)
        dry = cut_json(src, "--start", "00:00:02:01@30", "--end", "4", "--dry-run", "-o", DIR / "never_g61.mkv")
        self.assertIn("-ss 2.033333", dry["commands"][0])
        out = DIR / "copy_g61.mkv"
        data = cut_json(src, "--start", "00:00:02:01@30", "--end", "4", "-o", out)
        self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []))
        self.assertFalse(data["start_snapped"], "the start is the keyframe at 2.0333 s")
        self.assertEqual(md5_frames(out)[0], md5_frames(src)[61])

    def test_av_skew_names_the_edit_list_only_where_it_would_help(self):
        meta = {"video": {"start_time": 0.0, "fps": 30.0}, "audio": {"start_time": -0.122}}
        self.assertNotIn("edit-list", cut.av_skew(meta)[1])
        # the note is printed only under --no-edit-list, and --edit-list beside it is refused: the
        # advice is to drop the flag, not to add its opposite
        self.assertIn("without --no-edit-list", cut.av_skew(meta, True)[1])
        self.assertNotIn("with --edit-list", cut.av_skew(meta, True)[1])
        self.assertEqual(cut.av_skew(meta, True)[0], -0.122)

    def test_a_source_whose_audio_starts_late_is_not_reported_as_a_skewed_cut(self):
        """The late-audio source's sound starts 0.355 s after its picture by design: a cut from 0
        keeps that, and is not a stream copy that began on packets the streams do not share. The
        skew is still reported; the warning compares it with the source's own at the start."""
        for extra in ((), ("--accurate",)):
            data = cut_json(self.late, "--start", "0", "--end", "2", "--tolerance", "-1", *extra,
                            "-o", DIR / f"late_skew{len(extra)}.mp4")
            self.assertGreater(data["av_start_skew_seconds"], 0.3, extra)
            self.assertFalse(any("do not share" in n for n in data["notes"]), (extra, data["notes"]))
        self.assertAlmostEqual(cut.source_skew(str(self.late), probe(str(self.late)), 0.0), 0.355, delta=0.03)
        self.assertEqual(cut.source_skew(str(self.late), probe(str(self.late)), 4.3), 0.0)
        skew, note = cut.av_skew({"video": {"start_time": 0.0, "fps": 30.0}, "audio": {"start_time": 0.5}}, expected=0.5)
        self.assertEqual((skew, note), (0.5, None))
        self.assertIn("in the source there", cut.av_skew({"video": {"start_time": 0.0, "fps": 30.0},
                                                          "audio": {"start_time": 0.0}}, expected=0.5)[1])

    def test_an_audio_extraction_keeps_a_late_sounds_offset(self):
        """#462 A46: a single-range audio extraction rebased the sound to its own first sample
        (asetpts=PTS-STARTPTS), so a cut 0-2 of a sound that starts 0.355 s after its picture came out
        1.72 s long with the sound 0.355 s early, where --segments --accurate padded it. Every
        re-encoded extension of one range now pads it from 0 too: a sample-exact .wav (through
        --accurate and through the PCM container's own re-encode) and a .flac."""
        meta = probe(str(self.late))
        late = meta["audio"]["start_time"] - meta["video"]["start_time"]
        self.assertGreater(late, 0.3, "fixture: the sound starts after the picture")
        for name, extra in (("late_extract.wav", ["--accurate"]), ("late_extract_pcm.wav", []),
                            ("late_extract.flac", ["--accurate"])):
            out = DIR / name
            if out.exists():
                out.unlink()
            data = cut_json(self.late, "--start", "0", "--end", "2", *extra, "-o", out)
            self.assertEqual(data["status"], "completed", data)
            self.assertAlmostEqual(data["output_duration"], 2.0, delta=0.001, msg=name)
            proc = subprocess.run(["ffmpeg", "-hide_banner", "-nostats", "-i", str(out), "-af",
                                   "silencedetect=noise=-50dB:d=0.05", "-f", "null", "-"], capture_output=True, text=True)
            onset = [float(x) for x in re.findall(r"silence_end: ([0-9.]+)", proc.stderr)]
            self.assertTrue(onset, f"{name}: no leading silence, the sound was moved to 0")
            self.assertAlmostEqual(onset[0], late, delta=0.03, msg=name)

    def test_a_copied_audio_extraction_says_it_left_out_a_late_sounds_lead(self):
        """#515: a stream copy of the sound (-o .m4a without --accurate) starts at its first packet,
        so the silence before a late sound was left out and the extraction was early against its
        picture, with nothing in the result but a length 0.355 s short. A copy cannot add silence;
        it is kept (within --tolerance, as a start that snaps is) and an audio_lead_dropped warning
        says how much went, for one range and for the --segments part it happened in, in a dry run
        as in the run. A range that starts after the sound, and --accurate, which pads it, say none."""
        meta = probe(str(self.late))
        lead = meta["audio"]["start_time"] - (meta.get("start_time") or 0.0)
        self.assertGreater(lead, 0.3, "fixture: the sound starts after the file's origin")

        def leads(doc):
            return [w for w in (doc.get("diagnostics") or {}).get("warnings") or [] if w["code"] == "audio_lead_dropped"]
        for args, seconds, segments in ((["--start", "0", "--end", "2"], lead, [1]),
                                        (["--start", "0.1", "--end", "2"], lead - 0.1, [1]),
                                        (["--segments", "3-4,0-1"], lead, [2])):
            for dry in ([], ["--dry-run"]):
                with self.subTest(args=args, dry=bool(dry)):
                    out = DIR / "late_lead.m4a"
                    data = cut_json(self.late, *args, *dry, "-o", out, "--overwrite")
                    self.assertEqual(data["mode"], "copy", data.get("reencode_reason"))
                    found = leads(data)
                    self.assertEqual(len(found), 1, (data.get("diagnostics"), data["notes"]))
                    w = found[0]
                    self.assertAlmostEqual(w["seconds"], seconds, delta=0.001)
                    self.assertEqual([s["index"] for s in w["segments"]], segments)
                    if not dry:
                        # what the warning says is what the file holds: the sound from its first sample
                        got = probe(str(out))["duration"]
                        self.assertAlmostEqual(got, data["requested_duration"] - seconds, delta=0.05)
        for args in (["--start", "1", "--end", "2"], ["--start", "0", "--end", "2", "--accurate"]):
            with self.subTest(args=args):
                self.assertEqual(leads(cut_json(self.late, *args, "-o", DIR / "late_lead.m4a", "--overwrite")), [])
        # #542 review: the run judges the written length, which is short by a few ms less than the
        # lead, so a --tolerance between the two keeps the copy and warns; the dry run left the
        # warning out for any lead of --tolerance or more. It says it, and that a run may re-encode
        ref = cut_json(self.late, "--start", "0", "--end", "2", "-o", DIR / "late_lead_ref.m4a", "--overwrite")
        short = ref["requested_duration"] - ref["output_duration"]
        self.assertLess(short, lead, "fixture: the copy is short by less than the lead")
        between = (short + lead) / 2
        for tol, mode in ((between, "copy"), (short / 2, "hybrid")):
            real = cut_json(self.late, "--start", "0", "--end", "2", "--tolerance", f"{tol:.6f}", "-o", DIR / "late_lead.m4a", "--overwrite")
            dry = cut_json(self.late, "--start", "0", "--end", "2", "--tolerance", f"{tol:.6f}", "--dry-run", "-o", DIR / "late_lead.m4a", "--overwrite")
            with self.subTest(tolerance=tol):
                self.assertEqual(real["mode"], mode, real.get("reencode_reason"))
                self.assertEqual(len(leads(real)), 1 if mode == "copy" else 0, real.get("diagnostics"))
                self.assertEqual(len(leads(dry)), 1, dry.get("diagnostics"))
                self.assertTrue(any("re-encodes and pads it instead" in n for n in dry["notes"]), dry["notes"])

    def test_remove_drops_a_leftover_with_no_picture_and_says_so(self):
        """#462 A51: --remove 1-6 of a file whose sound runs 0.3 s past its 6 s picture left 6.0-6.3,
        sound with no frame, and then refused it as "segment 6.000-6.300s is shorter than one frame",
        a segment the caller never gave. That leftover is not kept, with a note; a removal that leaves
        nothing else is refused as such. The same file as Matroska, whose streams state no duration
        but a DURATION tag (the stream's end): the picture's end was read from `duration` alone, so
        the leftover was kept without a note and --remove 0-6 wrote the sound alone."""
        meta = probe(str(self.long))
        self.assertGreater(meta["audio"]["duration"] - meta["video"]["duration"], 0.25, "fixture: sound outlasts picture")
        mkv = DIR / "remove_long.mkv"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-i", self.long, "-map", "0:v:0", "-map", "0:a:0",
           "-c", "copy", mkv)
        mkv_meta = probe(str(mkv))
        self.assertIsNone(mkv_meta["video"]["duration"], "fixture: Matroska states no stream duration")
        self.assertIsNotNone(mkv_meta["video"]["tagged_duration"], "fixture: only the DURATION tag")
        for src, ext in ((self.long, ".mp4"), (mkv, ".mkv")):
            with self.subTest(container=ext):
                out = DIR / f"remove_sound_tail{ext}"
                if out.exists():
                    out.unlink()
                data = cut_json(src, "--remove", "1-6", "--accurate", "--preset", "ultrafast", "-o", out)
                self.assertEqual(data["status"], "completed", data)
                self.assertEqual((data["requested_start"], data["requested_end"]), (0.0, 1.0))
                self.assertTrue(any("holds sound but no frame of the picture" in n for n in data["notes"]), data["notes"])
                proc = script("cut.py", src, "--remove", "0-6", "-o", DIR / f"remove_all_but_sound{ext}", "--json",
                              expect_fail=True)
                err = json.loads(proc.stdout)["error"]
                self.assertEqual(err["kind"], "input")
                self.assertIn("only sound with no picture", err["message"])
        # to an audio output the sound after the picture is kept, as it was
        wav = DIR / "remove_sound_tail.wav"
        if wav.exists():
            wav.unlink()
        data = cut_json(self.long, "--remove", "1-6", "-o", wav)
        self.assertEqual(len(data["requested_segments"]), 2, data)

    def test_a_reencode_never_carries_the_copy_skew_note(self):
        """The note is about a stream copy that began on packets the two streams do not share. A
        re-encode starts both streams where the source has them (the re-cut pads the audio to each
        segment's origin), so its skew is reported without the note -- which told an --accurate
        run to re-run with --accurate."""
        data = cut_json(self.late, "--segments", "0-2,4-6", "--accurate", "-o", DIR / "late_accurate_join.mp4")
        self.assertEqual(data["mode"], "accurate")
        self.assertIsNotNone(data["av_start_skew_seconds"])
        self.assertFalse(any("do not share" in n for n in data["notes"]), data["notes"])

    def test_a_snapped_copy_is_compared_with_the_source_where_it_landed(self):
        """--start 0.3 snaps back to the keyframe at 0 and writes the copy --start 0 writes, sound
        0.379 s after the picture as in the source there: no note. It was compared with the source
        at 0.3 s and told it began on packets the streams do not share. (--no-edit-list: with the
        3.0 default edit list the start does not snap at all.)"""
        a = cut_json(self.late, "--start", "0", "--end", "4", "--no-edit-list", "-o", DIR / "late_from0.mp4")
        b = cut_json(self.late, "--start", "0.3", "--end", "4", "--no-edit-list", "-o", DIR / "late_from03.mp4")
        self.assertEqual((b["mode"], b["start_snapped"]), ("copy", True))
        self.assertAlmostEqual(a["av_start_skew_seconds"], b["av_start_skew_seconds"], delta=0.001)
        self.assertFalse(any("do not share" in n for n in a["notes"] + b["notes"]), (a["notes"], b["notes"]))

    def test_av_skew_is_measured_and_named_past_the_threshold(self):
        skew, note = cut.av_skew({"video": {"start_time": 0.0, "fps": 30.0}, "audio": {"start_time": 0.5}})
        self.assertEqual(skew, 0.5)
        self.assertIn("--accurate", note)
        self.assertEqual(cut.av_skew({"video": {"start_time": 0.0, "fps": 30.0}, "audio": {"start_time": 0.02}}), (0.02, None))
        self.assertEqual(cut.av_skew({"video": {"start_time": 0.0, "fps": 30.0}}), (None, None))

    def test_an_accurate_reencode_starts_the_picture_at_zero(self):
        """#336: make_zero on the re-encode shifted the picture by the AAC priming (21 ms,
        or the negative B-frame decode time, about 66 ms) and left the sound at 0. fit --fps
        then changed the frame count. A start on a frame presents that frame at 0. A start
        between frames begins on the next source frame and may keep up to one frame of
        timestamp (FFmpeg 6.1 presents it at 0; 7.1, Homebrew and the Windows build keep
        about 0.033 s). Audio-only --accurate keeps make_zero, which is the priming
        codec_frame reports."""
        plan = cut_json(self.hevc, "--start", "1", "--end", "3", "--accurate", "--dry-run",
                        "-o", DIR / "accurate_zero_plan.mp4")
        self.assertNotIn("-avoid_negative_ts", plan["commands"][0])
        audio_plan = cut_json(self.hevc, "--start", "1", "--end", "3", "--accurate", "--dry-run",
                              "-o", DIR / "accurate_zero_plan.m4a")
        self.assertIn("-avoid_negative_ts make_zero", audio_plan["commands"][0])
        out = DIR / "accurate_zero.mp4"
        data = cut_json(self.hevc, "--start", "1", "--end", "3", "--accurate", "--preset", "ultrafast", "-o", out)
        meta = probe(str(out))
        vstart = meta["video"]["start_time"] or 0.0
        astart = meta["audio"]["start_time"] or 0.0
        self.assertLess(abs(vstart), 0.5 / FPS, vstart)
        # one AAC frame of audio leading the picture is the priming packet a container
        # stores at a negative time; the picture starting after the sound is the bug
        self.assertLess(abs(astart - vstart), 1024 / 48000 + 0.005, (vstart, astart))
        pts = frame_pts(out)
        self.assertAlmostEqual(pts[0], 0.0, delta=0.5 / FPS)
        self.assertEqual(len(pts), 60, "2 s at 30 fps, starting on a frame")
        self.assertFrameIs(gray_frames(out)[0], 30, "the frame at 1.0 s, presented at 0")
        self.assertLess(abs(data["duration_delta_seconds"]), 0.5 / FPS, data["duration_delta_seconds"])
        mid = DIR / "accurate_midframe.mp4"
        cut_json(self.hevc, "--start", "1.016", "--duration", "2", "--accurate", "--preset", "ultrafast", "-o", mid)
        # 1.5 frames still excludes the priming shift (about 21 ms, or a B-frame decode
        # time near 66 ms) while allowing the one-frame grid newer ffmpeg keeps.
        self.assertGreaterEqual(frame_pts(mid)[0], -0.001)
        self.assertLess(frame_pts(mid)[0], 1.5 / FPS,
                        "a between-frames start may keep up to one frame of grid offset")
        self.assertFrameIs(gray_frames(mid)[0], 31, "1.016 s falls between frames; the next one starts the file")
        fitted = DIR / "accurate_zero_fit.mp4"
        script("fit.py", out, "--fps", "30", "--preset", "ultrafast", "-o", fitted)
        self.assertEqual(len(frame_pts(fitted)), 60, "fit --fps keeps the frame the cut started at 0")
        if "prores_ks" in ffmpeg_encoders():
            mov = DIR / "accurate_zero.mov"
            cut_json(self.hevc, "--start", "1", "--duration", "2", "--accurate", "--codec", "prores", "-o", mov)
            got = probe(str(mov))
            self.assertLess(abs(got["video"]["start_time"] or 0.0), 0.5 / FPS)
            self.assertLess(abs((got["audio"]["start_time"] or 0.0) - (got["video"]["start_time"] or 0.0)),
                            1024 / 48000 + 0.005)

    def test_accurate_keeps_the_frames_before_a_keyframe(self):
        """--accurate seeked straight to the start, and by decode time -ss 9.9 lands on the
        keyframe at 10.0; the three frames before it were lost."""
        out = DIR / "accurate_9.9.mp4"
        data = cut_json(self.hevc, "--start", "9.9", "--end", "10.1", "--accurate", "-o", out)
        self.assertEqual(data["mode"], "accurate")
        frames = gray_frames(out)
        self.assertEqual(len(frames), 6)
        self.assertFrameIs(frames[0], 297, "first frame of 9.9-10.1")
        self.assertFrameIs(frames[-1], 302, "last frame of 9.9-10.1")

    # ------------------------------------------------------------------ the source codec
    def test_a_reencoded_cut_of_an_sdr_hevc_source_stays_hevc(self):
        """A re-encode goes through x264 whatever the SDR source, so trimming an iPhone HEVC
        clip with --accurate hands back H.264. With --keep-hevc it keeps HEVC, 8-bit and tagged BT.709."""
        out = DIR / "accurate_hevc.mp4"
        data = cut_json(self.hevc, "--start", "4.3", "--duration", "1", "--accurate", "--keep-hevc", "--preset", "ultrafast",
                        "-o", out)
        self.assertTrue(data["reencoded"])
        v = probe(str(out))["video"]
        self.assertEqual(v["codec"], "hevc")
        self.assertEqual(v["pix_fmt"], "yuv420p")
        self.assertEqual((v["color_primaries"], v["color_transfer"], v["color_space"]), ("bt709", "bt709", "bt709"))
        self.assertEqual(stderr_of_decode(out), "")

    def test_codec_h264_still_overrides_the_source_codec(self):
        out = DIR / "accurate_h264.mp4"
        data = cut_json(self.hevc, "--start", "4.3", "--duration", "1", "--codec", "h264", "--keep-hevc",
                        "--preset", "ultrafast", "-o", out)
        self.assertIn("codec", data["reencode_reason"])
        self.assertEqual(probe(str(out))["video"]["codec"], "h264")

    def test_a_reencoded_cut_of_an_sdr_hevc_source_stays_hevc_unless_no_keep_hevc(self):
        """3.0.0: a re-encode of an SDR HEVC source stays HEVC by default; --no-keep-hevc gives
        every 2.x release's x264, and --keep-hevc is still accepted. The dry run plans the same
        encoders the real runs use."""
        out = DIR / "accurate_hevc_default.mp4"
        data = cut_json(self.hevc, "--start", "4.3", "--duration", "1", "--accurate", "--preset", "ultrafast", "-o", out)
        self.assertEqual(data["reencode_reason"], ["requested"])
        self.assertEqual(probe(str(out))["video"]["codec"], "hevc")
        self.assertEqual(stderr_of_decode(out), "")
        plan = cut_json(self.hevc, "--start", "4.3", "--duration", "1", "--accurate", "--dry-run", "-o", DIR / "plan_hevc.mp4")
        self.assertIn("libx265", " ".join(plan["commands"]))
        plan = cut_json(self.hevc, "--start", "4.3", "--duration", "1", "--accurate", "--no-keep-hevc", "--dry-run",
                        "-o", DIR / "plan_hevc.mp4")
        self.assertIn("libx264", " ".join(plan["commands"]))
        self.assertNotIn("libx265", " ".join(plan["commands"]))
        plan = cut_json(self.hevc, "--start", "4.3", "--duration", "1", "--accurate", "--keep-hevc", "--dry-run",
                        "-o", DIR / "plan_hevc.mp4")
        self.assertIn("libx265", " ".join(plan["commands"]))

    # ------------------------------------------------------------------ the join fallback
    def test_mismatched_parts_are_recut_from_the_source_with_exact_boundaries(self):
        """The live bug: a copied HEVC segment next to a re-encoded one used to be joined by the
        concat demuxer -- H.264 after HEVC decoded with errors from a run that exited 0. The join
        now re-cuts both segments from the source in one encode."""
        out = DIR / "mixed.mp4"
        # 0-2 starts on the keyframe at 0 and copies; 5.1 snaps back to the keyframe at 4, 1.1 s
        # past the 0.3 s tolerance, so it re-encodes
        data = cut_json(self.hevc, "--segments", "0-2,5.1-7", "--tolerance", "0.3", "-o", out)
        self.assertEqual(data["reencode_reason"], ["tolerance", "concat_fallback"])
        self.assertTrue(data["reencoded"])
        self.assertEqual(data["mode"], "hybrid")
        self.assertEqual(data["segment_precision"], ["frame", "frame"])
        self.assertEqual((data["precision"], data["least_exact_precision"]), ("frame", "frame"))
        self.assertFalse(data["keyframe_snapped"])
        self.assertFalse(data["start_snapped"], "every segment was re-cut, so every start is where asked")
        self.assertEqual(stderr_of_decode(out), "")
        self.assertEqual(probe(str(out))["video"]["codec"], "hevc", "3.0: the re-cut join of an HEVC source stays HEVC")
        pts = frame_pts(out)
        self.assertEqual(len(pts), 60 + 57)
        deltas = [round(b - a, 4) for a, b in zip(pts, pts[1:])]
        self.assertEqual(set(deltas), {round(1 / FPS, 4)}, "no pts gap at the join")
        m = probe(str(out))
        self.assertLessEqual(abs(m["video"]["duration"] - m["audio"]["duration"]), 1 / FPS + 0.03)
        frames = gray_frames(out)
        self.assertFrameIs(frames[0], 0, "first frame of segment 0")
        self.assertFrameIs(frames[59], 59, "last frame of segment 0")
        self.assertFrameIs(frames[60], 153, "first frame of segment 1 (5.1 s)")
        self.assertFrameIs(frames[116], 209, "last frame of segment 1")

    def test_a_delayed_audio_track_keeps_its_offset_through_the_fallback(self):
        out = DIR / "late_join.mp4"
        data = cut_json(self.late, "--segments", "0-2,4.5-6", "--tolerance", "0.3", "-o", out)
        self.assertIn("concat_fallback", data["reencode_reason"], "the premise: the parts must not match")
        log = subprocess.run(["ffmpeg", "-v", "info", "-i", str(out), "-af", "silencedetect=n=-40dB:d=0.05",
                              "-f", "null", "-"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True).stderr
        starts = [float(v) for v in re.findall(r"silence_start: (-?[0-9.]+)", log)]
        ends = [float(v) for v in re.findall(r"silence_end: (-?[0-9.]+)", log)]
        self.assertTrue(starts and ends, log)
        self.assertAlmostEqual(starts[0], 0.0, delta=0.02)
        self.assertAlmostEqual(ends[0], 0.379, delta=0.02)
        m = probe(str(out))
        self.assertLessEqual(abs(m["video"]["duration"] - m["audio"]["duration"]), 1 / FPS + 0.03)

    # ------------------------------------------------------------------ a segment past the video's end
    def assertHeldJoin(self, out, data):
        """`--segments 4-6.3,0-2` of long_audio: 2.3 s then 2 s, with no hole. Output frames 0-59
        are source 120-179, 60-68 hold source frame 179 for the sound that runs on, and 69-128 are
        source 0-59."""
        pts = frame_pts(out)
        self.assertEqual(len(pts), 69 + 60, data.get("notes"))
        self.assertEqual({round(b - a, 4) for a, b in zip(pts, pts[1:])}, {round(1 / FPS, 4)}, "no hole in the video")
        frames = gray_frames(out)

        def best(frame, candidates):
            return max(candidates, key=lambda i: psnr(frame, self.long_frames[i]))
        self.assertEqual(best(frames[0], range(115, 126)), 120)
        for i in (59, 60, 64, 68):
            self.assertEqual(best(frames[i], range(170, 180)), 179, f"output frame {i} holds the last picture")
            self.assertGreaterEqual(psnr(frames[i], self.long_frames[179]), 35.0)
        self.assertEqual(best(frames[69], range(0, 6)), 0, "the next segment starts on its own first frame")
        self.assertEqual(best(frames[128], range(54, 60)), 59)
        self.assertIn("concat_fallback", data["reencode_reason"])

    def test_a_segment_past_the_video_end_holds_its_last_frame_in_a_copy_join(self):
        """The copy join placed the next segment after the 0.3 s of sound with no picture, leaving a
        0.355 s hole in the video, and reported mode copy. A copy cannot add a frame, so the join
        is re-cut from the source with the last frame held for the sound."""
        out = DIR / "held_copy.mp4"
        data = cut_json(self.long, "--segments", "4-6.3,0-2", "--vfr-guard", "sampled", "-o", out)
        self.assertEqual(data["mode"], "hybrid")
        self.assertTrue(any("past the end of the video" in n for n in data["notes"]), data["notes"])
        self.assertNotIn("vfr_check", data, "a held join cannot copy, so the frame timing is not sampled")
        self.assertHeldJoin(out, data)

    def test_a_repeat_of_a_held_segment_in_last_place_is_not_held(self):
        """The hold is decided by position: the same range twice, first and last, holds only the
        first. 69 + 60 + 60 frames, not 69 + 60 + 69."""
        out = DIR / "held_repeat.mp4"
        cut_json(self.long, "--segments", "4-6.3,0-2,4-6.3", "--accurate", "-o", out)
        self.assertEqual(len(frame_pts(out)), 69 + 60 + 60)

    def test_a_segment_past_the_video_end_holds_its_last_frame_when_accurate(self):
        """--accurate re-encoded each part and then copy-joined them, with the same hole."""
        out = DIR / "held_accurate.mp4"
        data = cut_json(self.long, "--segments", "4-6.3,0-2", "--accurate", "-o", out)
        self.assertEqual(data["mode"], "accurate")
        self.assertHeldJoin(out, data)

    def test_the_video_end_is_measured_from_the_files_own_start(self):
        """A source whose timestamps start at 10 s: stream start_time is raw, segment times are
        relative to the file, so the video's end is 6.0 here, not 16.0."""
        out = DIR / "held_offset.mp4"
        data = cut_json(self.long_offset, "--segments", "4-6.3,0-2", "--accurate", "-o", out)
        self.assertHeldJoin(out, data)

    def test_a_sound_tail_under_a_frame_ends_the_segment_with_its_picture(self):
        """20 ms of sound past the picture is trimmed, not held for: a 60 + 60 frame join with no
        fractional hole, and the trim is named. requested_segments keeps what was asked (clamped
        to the media's duration, as in every 2.x release); duration_delta_seconds shows the trim."""
        out = DIR / "tail_trim.mp4"
        data = cut_json(self.tail, "--segments", "4-6.02,0-2", "--accurate", "-o", out)
        pts = frame_pts(out)
        self.assertEqual(len(pts), 120)
        self.assertEqual({round(b - a, 4) for a, b in zip(pts, pts[1:])}, {round(1 / FPS, 4)})
        self.assertEqual(data["requested_segments"][0], [4.0, 6.02])
        self.assertAlmostEqual(data["requested_duration"], 4.02, places=6)
        self.assertAlmostEqual(data["expected_duration"], 4.02, places=6)
        # the trim shows in the delta against the request (120 frames are 4.0 s against 4.02 s
        # asked), give or take an AAC frame of the joined sound, which FFmpeg versions pad differently
        self.assertAlmostEqual(data["duration_delta_seconds"], data["output_duration"] - 4.02, places=6)
        self.assertLess(abs(data["duration_delta_seconds"]), 1 / FPS + 1024 / 48000)
        self.assertTrue(any("ends with the video" in n for n in data["notes"]), data["notes"])

    def test_an_accurate_join_has_no_hole_at_its_joins(self):
        """--accurate used to re-encode each part on its own and copy-join them: each part's AAC ran
        an encoder frame past its picture and the concat demuxer placed the next part after it, a
        23 ms hole at every join of every --accurate --segments run. One encode through the concat
        filter has none, and it is what was asked for, not a fallback."""
        out = DIR / "accurate_join.mp4"
        data = cut_json(self.hevc, "--segments", "0-2,4-6", "--accurate", "-o", out)
        self.assertEqual(data["reencode_reason"], ["requested"])
        self.assertEqual(data["mode"], "accurate")
        pts = frame_pts(out)
        self.assertEqual(len(pts), 120)
        self.assertEqual({round(b - a, 4) for a, b in zip(pts, pts[1:])}, {round(1 / FPS, 4)})
        frames = gray_frames(out)
        self.assertFrameIs(frames[59], 59, "last frame of segment 0")
        self.assertFrameIs(frames[60], 120, "first frame of segment 1 (4.0 s)")

    def _retagged(self):
        """The #316 source: 10 s untagged, then 10 s tagged bt470bg/tv, with the SPS repeated in-band,
        stream-copied together, so a later segment's decode crosses a colour-tag change at 10 s."""
        out = DIR / "retagged.mp4"
        if out.exists():
            return out
        if "libx264" not in ffmpeg_encoders():
            self.skipTest("this ffmpeg has no libx264")
        part = ("-c:v", "libx264", "-preset", "ultrafast", "-g", "60", "-x264-params", "repeat-headers=1",
                "-pix_fmt", "yuv420p")
        a, b, lst = DIR / "retag_a.mp4", DIR / "retag_b.mp4", DIR / "retag.txt"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=10",
           "-f", "lavfi", "-i", "sine=f=440:d=10", *part, "-c:a", "aac", "-shortest", a)
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=10",
           "-f", "lavfi", "-i", "sine=f=660:d=10", *part, "-colorspace", "bt470bg", "-color_range", "tv",
           "-c:a", "aac", "-shortest", b)
        lst.write_text(decision.concat_list_line(str(a)) + "\n" + decision.concat_list_line(str(b)) + "\n", encoding="utf-8")
        sh("ffmpeg", "-y", "-v", "error", "-f", "concat", "-safe", "0", "-i", lst, "-c", "copy", out)
        return out

    def test_an_accurate_join_across_a_colour_tag_change_completes(self):
        """#316: a segment that is not the first input and starts before a mid-stream colour-tag
        change made FFmpeg 8.1 rebuild the graph at that input and deadlock at 0% CPU until
        --timeout. The run completes within a short limit and has the length asked for. Where this
        FFmpeg does not hang, the second test below still pins the flag that prevents it."""
        src = self._retagged()
        out = DIR / "retagged_join.mp4"
        data = cut_json(src, "--segments", "0-3,9.5-13", "--accurate", "--preset", "ultrafast", "--timeout", "60", "-o", out)
        self.assertEqual(data["status"], "completed")
        self.assertEqual(data["mode"], "accurate")
        self.assertLess(abs(data["output_duration"] - 6.5), 1 / FPS + 1024 / 48000, data["output_duration"])
        self.assertEqual(len(frame_pts(out)), 195)
        self.assertEqual(stderr_of_decode(out), "")
        # the output's tags are the tool's own (bt709), whatever the source's later segment said
        self.assertEqual(probe(str(out))["video"].get("color_space"), "bt709")

    def test_every_segment_input_of_an_accurate_join_keeps_the_graph_format(self):
        """The planned command puts -reinit_filter 0 before every segment's -i (#316), so it holds
        on an FFmpeg where the colour-tag change does not deadlock (6.1) as on the one where it does."""
        src = self._retagged()
        data = cut_json(src, "--segments", "0-3,9.5-13,5-6", "--accurate", "--dry-run", "-o", DIR / "retagged_plan.mp4")
        cmd = shlex.split(data["commands"][0])
        inputs = [i for i, tok in enumerate(cmd) if tok == "-i"]
        self.assertEqual(len(inputs), 3, cmd)
        for i in inputs:
            self.assertEqual(cmd[i - 2:i], ["-reinit_filter", "0"], cmd)

    def test_the_last_segment_past_the_video_end_is_left_alone(self):
        """No join follows the last segment, so its sound-only tail is what the source had: no hold,
        no pre-check fallback."""
        out = DIR / "held_last.mp4"
        data = cut_json(self.long, "--segments", "0-2,4-6.3", "--accurate", "-o", out)
        self.assertNotIn("concat_fallback", data["reencode_reason"])
        self.assertFalse(any("past the end of the video" in n for n in data["notes"]))
        self.assertEqual(data["requested_segments"][1], [4.0, 6.3])
        self.assertEqual(len(frame_pts(out)), 60 + 60, "the picture ends where the source's does; no frame is held")

    def test_a_rotated_source_joins_in_display_orientation(self):
        out = DIR / "rot_join.mp4"
        data = cut_json(self.rot, "--segments", "0-2,5.1-7", "--tolerance", "0.3", "-o", out)
        self.assertIn("concat_fallback", data["reencode_reason"])
        m = probe(str(out))
        self.assertEqual((m["video"]["width"], m["video"]["height"]), (180, 320))
        self.assertEqual(m["video"]["rotation"], 0)
        self.assertEqual(len(frame_pts(out)), 60 + 57)
        self.assertEqual(stderr_of_decode(out), "")

    def test_subtitles_are_dropped_by_the_fallback_and_reported(self):
        out = DIR / "subs_join.mp4"
        data = cut_json(self.subs, "--segments", "0-2,5.1-7", "--tolerance", "0.3", "-o", out)
        self.assertIn("concat_fallback", data["reencode_reason"])
        self.assertTrue(data["dropped_non_av_streams"])
        self.assertEqual(probe(str(out))["subtitle_streams"], 0)

    def test_more_segments_than_one_call_takes_are_joined_in_chunks(self):
        out = DIR / "many.mp4"
        # 40 segments of 0.2 s; those not on a keyframe re-encode, so the parts are mixed
        segs = ",".join(f"{i * 0.3:.1f}-{i * 0.3 + 0.2:.1f}" for i in range(40))
        data = cut_json(self.hevc, "--segments", segs, "--tolerance", "0.1", "--keep-hevc", "--preset", "ultrafast", "-o", out)
        self.assertIn("concat_fallback", data["reencode_reason"])
        self.assertEqual(sum("concat=n=32:" in c for c in data["commands"]), 1)
        self.assertEqual(sum("concat=n=8:" in c for c in data["commands"]), 1)
        self.assertEqual(stderr_of_decode(out), "")
        self.assertEqual(len(frame_pts(out)), 40 * 6)
        starts = dict(line.split(",")[:2] for line in subprocess.run(
            ["ffprobe", "-v", "error", "-show_entries", "stream=codec_type,start_time", "-of", "csv=p=0", str(out)],
            stdout=subprocess.PIPE, text=True, check=True).stdout.split())
        self.assertLessEqual(abs(float(starts["video"]) - float(starts["audio"])), 0.005, "chunking adds no A/V offset")
        tag = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=codec_tag_string",
                              "-of", "csv=p=0", str(out)], stdout=subprocess.PIPE, text=True, check=True).stdout.strip()
        self.assertEqual(tag, "hvc1", "the Matroska chunks' HEVC keeps the tag Apple players need")

    def test_a_chunked_hdr_join_keeps_the_hvc1_tag_by_default(self):
        """A defect fix on by default: an HDR source re-cuts as HEVC Main10 with no flag, and a join
        of more than 32 segments copied its Matroska chunks into the MP4 as hev1, which Apple
        players refuse. The final copy restates the chunks' hvc1."""
        out = DIR / "many_hlg.mp4"
        segs = ",".join(f"{i * 0.15:.2f}-{i * 0.15 + 0.1:.2f}" for i in range(36))
        data = cut_json(self.hlg, "--segments", segs, "--preset", "ultrafast", "-o", out)
        self.assertIn("concat_fallback", data["reencode_reason"])
        self.assertEqual(sum("concat=n=32:" in c for c in data["commands"]), 1, "the join was chunked")
        self.assertEqual(stderr_of_decode(out), "")
        stream = json.loads(subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
                                            "stream=codec_name,codec_tag_string,pix_fmt,color_transfer", "-of", "json",
                                            str(out)], stdout=subprocess.PIPE, text=True, check=True).stdout)["streams"][0]
        self.assertEqual((stream["codec_name"], stream["codec_tag_string"], stream["pix_fmt"], stream["color_transfer"]),
                         ("hevc", "hvc1", "yuv420p10le", "arib-std-b67"))

    def test_an_upper_case_mov_or_mp4_output_is_still_an_mpeg4_output(self):
        """An iPhone IMG_0001.MOV keeps its suffix in the default output name, and the join's
        container checks compared it with ".mov" case-sensitively: a chunked join into .MOV wrote
        hev1 with the index at the end, and a copy join into .MP4 lost +faststart."""
        from _fixtures import _is_faststart
        out = DIR / "many_hlg_upper.MOV"
        segs = ",".join(f"{i * 0.15:.2f}-{i * 0.15 + 0.1:.2f}" for i in range(36))
        data = cut_json(self.hlg, "--segments", segs, "--preset", "ultrafast", "-o", out)
        self.assertEqual(sum("concat=n=32:" in c for c in data["commands"]), 1, "the join was chunked")
        tag = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=codec_tag_string",
                              "-of", "csv=p=0", str(out)], stdout=subprocess.PIPE, text=True, check=True).stdout.strip()
        self.assertEqual(tag, "hvc1")
        self.assertTrue(_is_faststart(out), "the chunked join into .MOV is faststart")
        copied = DIR / "keyframe_join_upper.MP4"
        data = cut_json(self.h264bf, "--segments", "0-2,4-6", "-o", copied)
        self.assertEqual(data["mode"], "copy")
        self.assertTrue(_is_faststart(copied), "the copy join into .MP4 is faststart")

    # ------------------------------------------------------------------ an exact stream-copy join
    def test_keyframe_aligned_bframe_segments_join_frame_exact(self):
        """The copy join used to add the next GOP's keyframe and P-frame to every part (an
        input -t stops in decode order) and show them: 186 frames for 180, with holes, reported as
        mode copy. Each part now ends at its end keyframe's dts and keeps its edit list."""
        out = DIR / "keyframe_join.mp4"
        data = cut_json(self.h264bf, "--segments", "0-2,4-6,8-10", "-o", out)
        self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []))
        self.assertEqual(data["segment_precision"], ["packet", "packet", "packet"])
        src = md5_frames(self.h264bf)
        self.assertEqual(md5_frames(out), src[0:60] + src[120:180] + src[240:300])
        self.assertEqual(steps(out), {round(1 / FPS, 4)})
        self.assertEqual((data["join_check"]["packets"], data["join_check"]["expected_packets"]), (180, 180))
        self.assertTrue(data["join_check"]["ok"])
        self.assertEqual(data["segment_end_snap_seconds"], [0.0, 0.0, 0.0])

    def test_closed_gop_hevc_segments_join_frame_exact(self):
        """The same on HEVC with a closed GOP: 150 frames, each the source's own."""
        out = DIR / "keyframe_join_hevc.mp4"
        data = cut_json(self.hevc25c, "--segments", "0-2,4-6,8-10", "-o", out)
        self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []))
        self.assertEqual(probe(str(out))["video"]["codec"], "hevc")
        src = md5_frames(self.hevc25c)
        self.assertEqual(md5_frames(out), src[0:50] + src[100:150] + src[200:250])
        self.assertEqual(steps(out), {0.04})
        self.assertTrue(data["join_check"]["ok"])

    def test_a_60fps_source_without_bframes_stays_an_exact_copy(self):
        """With no B-frames each part's AAC runs up to one audio frame (23 ms at 44.1 kHz) past its
        picture, and the concat demuxer places the next part after it, so the frame before a join
        shows longer than 1/60 s -- past half a frame, which a stricter check would have sent to a
        re-encode. The frames are the source's own, as a copy join of this footage always was."""
        out = DIR / "nob60_join.mp4"
        data = cut_json(self.nob60, "--segments", "0-2,4-6,8-10", "-o", out)
        self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []))
        src = md5_frames(self.nob60)
        self.assertEqual(md5_frames(out), src[0:120] + src[240:360] + src[480:600])
        self.assertTrue(data["join_check"]["ok"])
        self.assertGreater(data["join_check"]["max_step_seconds"], 1.5 / 60, "the premise: a step past half a frame")

    def test_a_matroska_join_is_checked_and_recut_when_it_is_wrong(self):
        """Matroska parts keep the old cut (make_zero, -t end-start, no end snap), which carries the
        next GOP's keyframe and P-frame into each part. Nothing predicts that; the join check
        measures it, and the join is re-cut, keeping the failed measurement."""
        out = DIR / "mkv_join.mkv"
        data = cut_json(self.h264bf, "--segments", "0-2,4-6,8-10", "-o", out)
        self.assertIn("concat_fallback", data["reencode_reason"])
        self.assertFalse(data["join_check"]["ok"])
        self.assertEqual(data["join_check"]["expected_packets"], 180)
        # the documented keys only: no internal audio_ok left behind when the audio was not checked
        self.assertEqual(set(data["join_check"]), {"packets", "expected_packets", "max_step_seconds", "audio_offset_ms",
                                                    "audio_parts_checked", "ok"})
        self.assertIsNone(data["join_check"]["audio_offset_ms"])
        self.assertTrue(any("checked and failed" in n for n in data["notes"]), data["notes"])
        self.assertIsNone(data["segment_end_snap_seconds"])
        self.assertEqual(len(frame_pts(out)), 180)
        for step in steps(out):  # Matroska stores whole milliseconds: 33 or 34
            self.assertAlmostEqual(step, 1 / FPS, delta=0.001)

    def test_an_open_gop_source_is_joined_by_one_reencode(self):
        """In an open GOP the frames just before a keyframe decode after it, so a part cut in
        decode order loses them (144 frames for 150). The join was 672 ms long and said mode
        copy; it is now re-cut from the source, with the right frames and no gaps."""
        out = DIR / "open_gop_join.mp4"
        # If #533 recurs, let cut stop its own FFmpeg child and retain that child's logs.
        # A relative report name in a temporary cwd also works on Windows without escaping a drive letter.
        with tempfile.TemporaryDirectory(prefix="ffskill_open_gop_") as directory:
            cut_diagnostics = ""
            try:
                proc = script("cut.py", self.hevc25.resolve(), "--segments", "0-2,4-6,8-10",
                              "--timeout", "60", "-o", out.resolve(), "--json", cwd=directory,
                              env=dict(os.environ, FFREPORT="file=%p-%t.log:level=32"))
                cut_diagnostics = proc.stderr[-4000:]
                data = json.loads(proc.stdout)
                self.assertTrue(data["reencoded"])
                self.assertIn("concat_fallback", data["reencode_reason"])
                self.assertTrue(any("open GOP" in n for n in data["notes"]), data["notes"])
                self.assertIsNone(data["segment_end_snap_seconds"])
                self.assertEqual(len(frame_pts(out)), 150)
                self.assertEqual(steps(out), {0.04})
                frames, src = gray_frames(out), gray_frames(self.hevc25)
                for got, want in ((0, 0), (49, 49), (50, 100), (99, 149), (100, 200), (149, 249)):
                    self.assertFrameIs(frames[got], want, f"output frame {got}", src_frames=src)
            except (AssertionError, subprocess.CalledProcessError) as exc:
                reports = sorted(Path(directory).glob("ffmpeg-*.log"), reverse=True)
                if reports:
                    logs = [report.read_text(encoding="utf-8", errors="replace") for report in reports]
                    log = next((entry for entry in logs if "concat=n=3" in entry), logs[0])
                    raise AssertionError(f"{exc}\nCut diagnostics:\n{cut_diagnostics}\nFFmpeg report (tail):\n{log[-6000:]}") from None
                raise

    def test_an_exact_copy_join_keeps_every_beep_on_its_picture(self):
        """The old join put the beep 67 ms, then 133 ms, after its picture in the second and
        third segments. Each beep (at k + 0.5 s) now starts on the pts of output frame
        (k + 0.5) * 30."""
        out = DIR / "beep_join.mp4"
        data = cut_json(self.beep, "--segments", "0-2,4-6,8-10", "-o", out)
        self.assertEqual(data["mode"], "copy")
        log = subprocess.run(["ffmpeg", "-v", "info", "-i", str(out), "-af", "silencedetect=n=-30dB:d=0.3",
                              "-f", "null", "-"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True).stderr
        onsets = [float(v) for v in re.findall(r"silence_end: (-?[0-9.]+)", log)][:6]
        pts = sorted(frame_pts(out))
        self.assertEqual(len(onsets), 6, log)
        for onset, frame in zip(onsets, (15, 45, 75, 105, 135, 165)):
            self.assertAlmostEqual(onset, pts[frame], delta=0.005, msg=f"beep at frame {frame}")

    def test_a_join_whose_sound_drifts_off_its_picture_fails_the_check_and_is_recut(self):
        """B-frame H.264 with PCM in a .mov: every frame of the copy join was the source's own and
        the video check passed, but the sound of the second and third parts landed 16 and 53 ms
        after their pictures (reported mode copy). The audio check matches each part's audio
        packets to the source's and fails the join; the re-cut keeps every beep on its picture."""
        out = DIR / "beep_pcm_join.mov"
        data = cut_json(self.beep_pcm, "--segments", "0-2,4-6,8-10", "-o", out)
        check = data["join_check"]
        self.assertEqual((check["packets"], check["expected_packets"]), (180, 180), "the pictures were right")
        self.assertFalse(check["ok"])
        self.assertEqual(check["audio_parts_checked"], 3)
        self.assertLess(abs(check["audio_offset_ms"][0]), 1.0)
        self.assertGreater(max(abs(o) for o in check["audio_offset_ms"]), 10.0)
        self.assertEqual(data["reencode_reason"], ["concat_fallback"])
        self.assertTrue(any("sound is" in n and "against its picture" in n for n in data["notes"]), data["notes"])
        log = subprocess.run(["ffmpeg", "-v", "info", "-i", str(out), "-af", "silencedetect=n=-30dB:d=0.3",
                              "-f", "null", "-"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True).stderr
        onsets = [float(v) for v in re.findall(r"silence_end: (-?[0-9.]+)", log)][:6]
        pts = sorted(frame_pts(out))
        self.assertEqual(len(onsets), 6, log)
        for onset, frame in zip(onsets, (15, 45, 75, 105, 135, 165)):
            self.assertAlmostEqual(onset, pts[frame], delta=0.005, msg=f"beep at frame {frame}")

    def test_a_clean_join_passes_the_audio_check_part_by_part(self):
        """The same pictures with AAC: each part's sound is within a millisecond of its picture
        (0.3 ms of AAC framing), so the copy stands, and every part was measured."""
        out = DIR / "beep_join_audio.mp4"
        data = cut_json(self.beep, "--segments", "0-2,4-6,8-10", "-o", out)
        self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []))
        self.assertTrue(data["join_check"]["ok"])
        self.assertEqual(data["join_check"]["audio_parts_checked"], 3)
        for off in data["join_check"]["audio_offset_ms"]:
            self.assertLess(abs(off), 1.0)

    def test_the_audio_check_hashes_the_stream_the_join_copied(self):
        """FFmpeg's default selection copies the audio stream with the most channels: here a
        6-channel PCM a:1 beside a stereo AAC a:0. The check hashed a:0, matched nothing, and
        passed a join whose sound drifted (16 and 53 ms in the PCM .mov) as an exact copy. It now
        hashes the source stream shaped like the joined file's audio, so every part is measured."""
        src = DIR / "beep_two_audio.mov"
        if not src.exists():
            sh("ffmpeg", "-y", "-v", "error", "-i", self.beep, "-map", "0:v", "-map", "0:a", "-map", "0:a", "-c:v", "copy",
               "-c:a:0", "aac", "-ac:a:0", "2", "-c:a:1", "pcm_s16le", "-ac:a:1", "6", src)
        data = cut_json(src, "--segments", "0-2,4-6,8-10", "-o", DIR / "beep_two_audio_join.mov")
        check = data["join_check"]
        self.assertEqual(check["audio_parts_checked"], 3, check)
        self.assertEqual(check["ok"], data["mode"] == "copy")

    def test_the_audio_check_measures_aac_out_of_mpeg_ts(self):
        """MPEG-TS carries AAC with a 7-byte ADTS header that the copy into MP4 strips, so no source
        packet hash ever matched and every part was silently unmeasured. The source's packets are
        hashed without the header."""
        mp4, ts = DIR / "bf_noise.mp4", DIR / "bf_noise.ts"
        if not ts.exists():
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s=320x180:r={FPS}:d=12", "-f", "lavfi",
               "-i", "anoisesrc=seed=7:d=12:a=0.3:r=48000", "-c:v", "libx264", "-g", "60", "-bf", "3",
               "-x264-params", "scenecut=0", "-c:a", "aac", "-shortest", mp4)
            sh("ffmpeg", "-y", "-v", "error", "-i", mp4, "-c", "copy", ts)
        if subprocess.run(["ffprobe", "-v", "error", "-show_format", str(ts)], stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE).returncode != 0:
            # the johnvansickle static ffprobe builds (5.1.1, 7.0.2) segfault on any MPEG-TS file
            self.skipTest("this ffprobe cannot read MPEG-TS")
        data = cut_json(ts, "--segments", "0-2,4-6,8-10", "-o", DIR / "bf_noise_ts_join.mp4")
        # 3.0.0: the default sampled guard measures a constant TS as constant (a seek into TS lands
        # mid-GOP; the window used to count the frame it skipped as dropped and re-encode)
        self.assertEqual(data["vfr_check"]["measured"], "sampled_cfr", data["vfr_check"])
        check = data["join_check"]
        self.assertIsNotNone(check, data["notes"])
        self.assertEqual(check["audio_parts_checked"], 3, check)
        self.assertTrue(all(abs(o) < 1.0 for o in check["audio_offset_ms"]), check)

    def test_an_adts_header_is_left_out_of_the_hashed_payload(self):
        dump = "\n00000000: fff1 5080 2a5f fc21 0a0b 0c                 ...\n"
        self.assertEqual(cut._adts_payload(dump), bytes([0x21, 0x0A, 0x0B, 0x0C]))
        with_crc = "\n00000000: fff0 5080 2a5f fc00 0021 0a                 ...\n"
        self.assertEqual(cut._adts_payload(with_crc), bytes([0x21, 0x0A]))
        self.assertEqual(cut._adts_payload("\n00000000: 2111 0a0b                 ..\n"), bytes([0x21, 0x11, 0x0A, 0x0B]))

    def test_a_start_inside_the_reorder_delay_lands_where_ffmpeg_seeks(self):
        """The MP4 demuxer seeks over raw decode times (ffprobe's dts plus the reorder delay), so
        -ss 3.99 on B-frame H.264 began at the keyframe at 2.0, not at the one at 4.0 (dts 3.933)
        that "the largest dts at or before the start" predicted: the copy was reported unsnapped
        with its picture 2 s early. seek_keyframe measures the landing with the seek ffmpeg makes."""
        landing = cut.seek_keyframe(str(self.h264bf), 3.99)
        self.assertEqual(landing[0], 2.0, "the premise: the seek lands a GOP early")
        self.assertEqual(cut.seek_keyframe(str(self.h264bf), 4.0)[0], 4.0)
        src = md5_frames(self.h264bf)
        out = DIR / "bf_3.99.mp4"
        data = cut_json(self.h264bf, "--start", "3.99", "--end", "8", "--tolerance", "3", "--no-edit-list", "-o", out)
        self.assertEqual(data["mode"], "copy")
        self.assertEqual(md5_frames(out)[0], src[60], "the copy begins at the keyframe at 2.0")
        self.assertTrue(data["start_snapped"])
        out = DIR / "bf_3.99_el.mp4"
        data = cut_json(self.h264bf, "--start", "3.99", "--end", "8", "--tolerance", "3", "--edit-list", "-o", out)
        self.assertEqual(data["mode"], "copy")
        self.assertFalse(data["start_snapped"])
        self.assertAlmostEqual(data["stored_preroll_seconds"], 2.0, delta=0.001)
        self.assertTrue(any("pre-roll is stored" in n for n in data["notes"]), data["notes"])

    def test_a_later_start_inside_the_reorder_delay_is_planned_not_tried(self):
        """The same landing in a join: 3.95 lands on the keyframe at 2.0, which the plan now knows,
        so the join is re-cut before a copy is tried (the copy failed its check with 180 packets
        for 120), and a tolerance re-cut names the keyframes it could have used."""
        data = cut_json(self.h264bf, "--segments", "0-2,3.95-6", "-o", DIR / "bf_join_3.95.mp4")
        self.assertEqual((data["mode"], data["join_check"]), ("hybrid", None))
        self.assertEqual(data["reencode_reason"], ["tolerance", "concat_fallback"])
        self.assertIn(4.0, data["nearest_keyframes"])
        data = cut_json(self.h264bf, "--segments", "0-2,3.95-6", "--tolerance", "3", "-o", DIR / "bf_join_3.95t.mp4")
        self.assertEqual((data["mode"], data["join_check"]), ("hybrid", None))
        self.assertTrue(any("segment 2 starts between keyframes" in n for n in data["notes"]), data["notes"])

    def test_a_segments_tolerance_reencode_names_the_nearest_keyframes(self):
        """As every 2.x release did, a --segments cut that re-encodes because a keyframe was too far
        lists the keyframes near each such segment's start (nearest_keyframes), so the caller can
        move the cut; the plan judged the starts before any part was cut, and listed none."""
        data = cut_json(self.nob, "--segments", "1-3.5,5-7.2", "-o", DIR / "nob_far.mp4")
        self.assertEqual(data["mode"], "hybrid")
        self.assertIn("tolerance", data["reencode_reason"])
        for k in (0.0, 2.0, 4.0, 6.0):
            self.assertIn(k, data["nearest_keyframes"])
        self.assertIsNone(data["lossless_alternative"], "a single cut's key, as in 2.x")

    def test_the_packets_read_around_segments_plan_as_the_whole_file_does(self):
        """A minute of B-frame video, segments in its middle: video_packets reads one window
        around them (seeking to it), and every plan it gives is the whole-file read's."""
        segs = [(30.0, 32.0), (40.0, 41.9)]
        src = str(self.long60)
        windowed = cut.video_packets(src, segs, 0.5, 60.0)
        whole = cut.video_packets(src)
        self.assertEqual(windowed.spans[0][:2], (20.0, 51.9), "one merged window, [start - 10, end + 10]")
        self.assertLess(len(windowed), len(whole) * 0.6)
        self.assertTrue(set(windowed) <= set(whole), "the window's packets are the file's")
        fps = probe(src)["video"]["fps"]
        for s, e in segs:
            want = cut.plan_part(whole, s, e, 0.5, 60.0, fps)
            got = cut.plan_part(windowed, s, e, 0.5, 60.0, fps)
            for key in ("reason", "start_pts", "end_pts", "t"):
                self.assertEqual(got[key], want[key], key)
        out = DIR / "long60_join.mp4"
        data = cut_json(self.long60, "--segments", "30-32,40-41.9", "-o", out)
        self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []))
        frames = md5_frames(self.long60)
        self.assertEqual(md5_frames(out), frames[900:960] + frames[1200:1260])
        self.assertEqual(data["segment_end_snap_seconds"], [0.0, 0.1])
        self.assertEqual([p.name for p in DIR.iterdir() if ".ffskill-" in p.name], [],
                         "the checked join was renamed into place, nothing left beside it")

    def test_a_checked_join_is_renamed_into_place_not_copied(self):
        """cut.py run with shutil.copyfile failing: the checked join is renamed into place, so the
        run still writes the source's own frames and leaves nothing beside the output."""
        no_copy = (
            "import shutil, sys\n"
            "sys.path.insert(0, sys.argv[1])\n"
            "def refuse(*a, **k):\n"
            "    raise OSError('copied')\n"
            "shutil.copyfile = refuse\n"
            "import cut\n"
            "sys.argv = ['cut.py'] + sys.argv[2:]\n"
            "sys.exit(cut.main())\n")
        out = DIR / "renamed_join.mp4"
        proc = sh(sys.executable, "-c", no_copy, SCRIPTS, self.h264bf, "--segments", "0-2,4-6", "-o", out,
                  "--overwrite", "--json")
        data = json.loads(proc.stdout)
        self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []))
        src = md5_frames(self.h264bf)
        self.assertEqual(md5_frames(out), src[0:60] + src[120:180])
        self.assertEqual([p.name for p in DIR.iterdir() if p.name.startswith(".renamed_join")], [])

    def test_an_end_within_tolerance_snaps_to_the_keyframe_after_it(self):
        """0-1.8 ends 0.2 s before the keyframe at 2.0: the part runs to that keyframe, so the
        join is 60 + 60 of the source's frames. start_snapped describes the starts only; the
        end's move is reported per segment."""
        out = DIR / "end_snap_join.mp4"
        data = cut_json(self.h264bf, "--segments", "0-1.8,4-6", "-o", out)
        self.assertEqual(data["mode"], "copy")
        self.assertFalse(data["start_snapped"])
        self.assertEqual(data["segment_end_snap_seconds"], [0.2, 0.0])
        src = md5_frames(self.h264bf)
        self.assertEqual(md5_frames(out), src[0:60] + src[120:180])

    def test_an_end_past_tolerance_reencodes_and_the_join_falls_back(self):
        """0-1.0 is 1.0 s from the next keyframe, past a 0.3 s tolerance: that part
        re-encodes, the parts differ, and the join is re-cut with exact boundaries."""
        out = DIR / "end_far_join.mp4"
        data = cut_json(self.h264bf, "--segments", "0-1.0,4-6", "--tolerance", "0.3", "-o", out)
        self.assertEqual(data["reencode_reason"], ["tolerance", "concat_fallback"])
        self.assertIsNone(data["segment_end_snap_seconds"])
        self.assertEqual(len(frame_pts(out)), 30 + 60)
        self.assertEqual(steps(out), {round(1 / FPS, 4)})
        frames, src = gray_frames(out), gray_frames(self.h264bf)
        for got, want in ((29, 29), (30, 120), (89, 179)):
            self.assertFrameIs(frames[got], want, f"output frame {got}", src_frames=src)

    def test_a_segment_in_the_last_gop_is_not_a_tolerance_reencode(self):
        """10-11 starts on the last keyframe (10.0) and ends before the video does: no
        keyframe follows it to snap the end to. That is not a tolerance miss (it was reported as
        one, even under --tolerance -1, "no keyframe within -1.00s"): the end stays where asked
        and the join check judges the copy. On B-frame video a part cut mid-GOP in decode order
        is not exact (main's copy showed 82 frames for 78), so the join is re-cut from source."""
        for extra in ((), ("--tolerance", "-1")):
            with self.subTest(tolerance=extra):
                out = DIR / f"last_gop_join{len(extra)}.mp4"
                data = cut_json(self.h264bf, "--segments", "0-2,10-11", *extra, "-o", out)
                self.assertEqual(data["reencode_reason"], ["concat_fallback"])
                self.assertEqual(len(frame_pts(out)), 60 + 30)
                self.assertEqual(steps(out), {round(1 / FPS, 4)})

    def test_a_short_segment_across_a_bframe_keyframe_never_cuts_a_negative_length(self):
        """-ss 1.95 lands on the keyframe at 2.0 (its dts, 1.933, is before 1.95). That
        keyframe cannot also end the part: its dts is before the start, so -t would be negative.
        The end is snapped among keyframes decoded after the landing, and none is near 2.085.
        The re-cut starts between frames: cut off the frame grid, its pictures sat half a frame
        off the output's and FFmpeg 6.1 duplicated one (65 frames); FFmpeg 7.0 encoded at 25 fps."""
        out = DIR / "short_across_key.mp4"
        data = cut_json(self.h264bf, "--segments", "1.95-2.085,3.985-5.985", "-o", out)
        self.assertEqual(data["reencode_reason"], ["tolerance", "concat_fallback"])
        self.assertEqual(stderr_of_decode(out), "")
        frames = gray_frames(out)
        self.assertEqual(len(frames), 4 + 60)
        self.assertFrameIs(frames[0], 59, "the first frame at or after 1.95", src_frames=gray_frames(self.h264bf))

    def test_a_source_without_bframes_cuts_its_parts_as_2x_did(self):
        """No-B-frame H.264 cuts exactly in decode order, so its parts are cut as in every 2.x
        release (make_zero, -t end-start, no end snap) and the join is the frames 2.5.1 wrote:
        #306's keyframe plan re-encoded 0-1.0, moved the end of 0-1.8 to 2.0 and of 0-2.4 back
        to 2.0, and re-cut a mid-GOP second start. Each part starts at the keyframe at or before
        its start; each end is where asked (ends half a frame off the frame grid)."""
        src = md5_frames(self.nob)
        for segs, want in (("0-0.985,4-5.985", src[0:30] + src[120:180]),
                           ("0-1.785,4-5.985", src[0:54] + src[120:180]),
                           ("0-2.385,4-5.985", src[0:72] + src[120:180]),
                           ("0.315-1.985,4.415-5.985", src[0:60] + src[120:180])):
            with self.subTest(segments=segs):
                out = DIR / f"nob_{segs}.mp4"
                data = cut_json(self.nob, "--segments", segs, "-o", out)
                self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []), data["notes"])
                self.assertEqual(md5_frames(out), want)
                self.assertTrue(data["join_check"]["ok"])
                self.assertEqual(data["join_check"]["expected_packets"], len(want))
                self.assertEqual(data["segment_end_snap_seconds"], [None, None], "a no-B part's end is not snapped")

    def test_a_no_bframe_join_one_frame_plus_its_gap_long_passes_the_check(self):
        """0-1.795: the part's sound runs past its last frame and the next part's picture starts
        after its sound, so the step at the join is 56.7 ms at 30 fps -- past #306's fixed bound
        (a frame + one AAC frame, 54.7 ms), which re-encoded a join 2.5.1 copied exactly. The
        step predicted from the parts is what the joined file shows."""
        out = DIR / "nob_step_join.mp4"
        data = cut_json(self.nob, "--segments", "0-1.795,4-5.985", "-o", out)
        self.assertEqual(data["mode"], "copy")
        self.assertGreater(data["join_check"]["max_step_seconds"], 1 / FPS + 1024 / 48000, "the premise")
        self.assertTrue(data["join_check"]["ok"])

    def test_an_end_snaps_to_the_keyframe_after_it_never_before(self):
        """B-frame H.264: 0-2.385 ends 0.385 s past the keyframe at 2.0 and 1.615 s before the
        one at 4.0. #306 snapped it back to 2.0, dropping requested frames under mode copy; an end
        only moves forward, so with the default 0.5 s tolerance the join is re-cut, and with
        --tolerance 2 the part runs to 4.0."""
        out = DIR / "end_forward_recut.mp4"
        data = cut_json(self.h264bf, "--segments", "0-2.385,6-7.985", "-o", out)
        self.assertEqual(data["reencode_reason"], ["tolerance", "concat_fallback"])
        self.assertEqual(len(frame_pts(out)), 72 + 60)
        out = DIR / "end_forward_copy.mp4"
        data = cut_json(self.h264bf, "--segments", "0-2.385,6-7.985", "--tolerance", "2", "-o", out)
        self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []))
        self.assertEqual(data["segment_end_snap_seconds"], [1.615, 0.015])
        src = md5_frames(self.h264bf)
        self.assertEqual(md5_frames(out), src[0:120] + src[180:240])

    def test_a_later_start_between_bframe_keyframes_is_recut_without_a_copy(self):
        """An edit-listed part that starts between keyframes stores the frames before its start as
        hidden pre-roll, and the concat demuxer crushes them into sub-millisecond steps at the
        join: the copy always failed its check. It is re-cut directly, with exact boundaries."""
        out = DIR / "mid_gop_second_start.mp4"
        data = cut_json(self.h264bf, "--segments", "0-1.985,4.415-5.985", "-o", out)
        self.assertEqual(data["reencode_reason"], ["concat_fallback"])
        self.assertTrue(any("starts between keyframes" in n for n in data["notes"]), data["notes"])
        self.assertIsNone(data["join_check"], "no copy join was tried")
        self.assertEqual(len(frame_pts(out)), 60 + 47)
        frames, src = gray_frames(out), gray_frames(self.h264bf)
        for got, want in ((59, 59), (60, 133), (106, 179)):
            self.assertFrameIs(frames[got], want, f"output frame {got}", src_frames=src)

    def test_an_hdr_open_gop_join_is_reencoded_as_hdr(self):
        """iPhone HEVC is open-GOP HLG. A detector that let it through would
        stream-copy it, so the re-encode is asserted first; then that it kept HEVC, 10 bits and
        the HLG transfer rather than flattening the picture."""
        out = DIR / "hlg_join.mp4"
        data = cut_json(self.hlg, "--segments", "0-2,4-6", "-o", out)
        self.assertTrue(data["reencoded"])
        self.assertIn("concat_fallback", data["reencode_reason"])
        stream = json.loads(subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
                                            "stream=codec_name,pix_fmt,color_transfer", "-of", "json", str(out)],
                                           stdout=subprocess.PIPE, text=True, check=True).stdout)["streams"][0]
        self.assertEqual((stream["codec_name"], stream["pix_fmt"], stream["color_transfer"]),
                         ("hevc", "yuv420p10le", "arib-std-b67"))

    def test_the_last_segment_past_the_video_end_stays_an_exact_copy(self):
        """On the copy path, the last part runs to the end of the file (-t e-s, nothing after it
        to leak), and the join is the source's own 60 + 60 frames."""
        out = DIR / "held_last_copy.mp4"
        data = cut_json(self.long, "--segments", "0-2,4-6.3", "-o", out)
        self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []))
        src = md5_frames(self.long)
        self.assertEqual(md5_frames(out), src[0:60] + src[120:180])
        self.assertAlmostEqual(probe(str(out))["video"]["duration"], 4.0, delta=0.001)
        self.assertEqual(data["segment_end_snap_seconds"], [0.0, None])

    def test_a_sound_tail_under_a_frame_stays_an_exact_copy(self):
        """On the copy path, the first part ends at the end of the file with its sound one AAC
        frame at most past its picture; the concat demuxer places the next part after the sound,
        so its last frame shows up to that long. The frames are exact and the check accepts it."""
        out = DIR / "tail_copy.mp4"
        data = cut_json(self.tail, "--segments", "4-6.02,0-2", "-o", out)
        self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []))
        src = md5_frames(self.tail)
        self.assertEqual(md5_frames(out), src[120:180] + src[0:60])
        self.assertTrue(data["join_check"]["ok"])
        self.assertLess(data["join_check"]["max_step_seconds"], 1 / FPS + 1024 / 48000)

    def test_a_failed_concat_copy_is_reported_as_the_reencode_it_became(self):
        """2.x re-encoded the join when the concat demuxer's stream copy failed but still reported
        mode copy, reencoded false and packet precision. The failure is simulated (cut.py run
        with its concat-copy command failing): a keyframe-aligned video join and a WAV join, both
        of which copy when nothing fails."""
        mock_concat = (
            "import subprocess, sys\n"
            "sys.path.insert(0, sys.argv[1])\n"
            "import cut\n"
            "real = cut.run\n"
            "def run(cmd, *a, **k):\n"
            "    cmd = [str(c) for c in cmd]\n"
            "    if '-f' in cmd and cmd[cmd.index('-f') + 1] == 'concat' and '-c' in cmd and cmd[cmd.index('-c') + 1] == 'copy':\n"
            "        return subprocess.CompletedProcess(cmd, 1, '', 'simulated concat failure')\n"
            "    return real(cmd, *a, **k)\n"
            "cut.run = run\n"
            "sys.argv = ['cut.py'] + sys.argv[2:]\n"
            "sys.exit(cut.main())\n")
        for src, segs, out, precision in ((self.h264bf, "0-2,4-6", DIR / "concat_failed.mp4", "frame"),
                                          (self.wav, "1-2,3-4.5", DIR / "concat_failed.wav", "sample")):
            with self.subTest(out=out.name):
                proc = sh(sys.executable, "-c", mock_concat, SCRIPTS, src, "--segments", segs, "-o", out,
                          "--overwrite", "--json")
                data = json.loads(proc.stdout)
                self.assertIn("concat with stream copy failed", proc.stderr, "the premise: the copy join failed")
                self.assertEqual((data["mode"], data["reencoded"]), ("hybrid", True))
                self.assertEqual(data["reencode_reason"], ["concat_fallback"])
                self.assertEqual(data["precision"], precision)
                self.assertFalse(data["keyframe_snapped"])
                self.assertFalse(data["start_snapped"])

    def test_the_recut_cuts_on_the_frame_grid_and_states_the_sources_rate(self):
        """Each segment of the re-cut runs from the first frame at or after its start to the first
        at or after its end, for both streams; the video trim sits half a frame before those
        points; and the output rate is the source's r_frame_rate (FFmpeg 7.0 otherwise wrote 25
        fps). No encode runs: the command is read."""
        cmds = []
        meta = {"video": {"fps": 29.97, "r_frame_rate": "30000/1001", "start_time": 0.0}, "audio": {"codec": "aac"}}
        with mock.patch.object(cut, "run", lambda cmd, **kw: cmds.append([str(c) for c in cmd])), \
                mock.patch.object(cut, "file_origin", lambda src: 0.0), tempfile.TemporaryDirectory() as tmp:
            cut.join_from_source("src.mp4", [(1.0, 2.0)], os.path.join(tmp, "out.mp4"), meta, 18, "medium", tmp)
        (cmd,) = cmds
        graph = cmd[cmd.index("-filter_complex") + 1]
        # seeked to 0 with a 1 s margin: frame 30 (1.001 s) starts it, frame 60 (2.002 s) ends it
        a, b = 30 * 1001 / 30000, 60 * 1001 / 30000
        half = 0.5 * 1001 / 30000
        self.assertIn(f"trim=start={a - half:.6f}:end={b - half:.6f},setpts=PTS-{a:.6f}/TB", graph)
        self.assertIn(f"atrim=start={a:.6f}:end={b:.6f},asetpts=PTS-{a:.6f}/TB", graph)
        self.assertEqual(cmd[cmd.index("-r") + 1], "30000/1001")

    def test_a_time_given_in_milliseconds_is_read_back_to_its_frame(self):
        """#653, velisa/timebase@1 TB-3: frame 57 of 30000/1001 starts at 1.9019 s, and "1.902" is
        that frame written to the millisecond. A start there keeps it and an end there leaves it
        out, as 1.9019 does, and the result still says what was asked."""
        # the shared helper is not what moves it: fit.py and the other tools that cut on a frame
        # read a length such as 1.0014 as the frame after it, as before
        self.assertEqual(decision.grid_at_or_after(1.902, 0.0, 30000 / 1001), 58 * 1001 / 30000)
        src = DIR / "ntsc.mp4"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=30000/1001:d=4",
           "-c:v", "libx264", "-g", "30", "-pix_fmt", "yuv420p", src)
        for flag, exact, millis in (("--start", "1.9019", "1.902"), ("--end", "1.9019", "1.902")):
            counts = []
            for value in (exact, millis):
                out = DIR / "ntsc_ms.mp4"
                extra = ("--end", "3") if flag == "--start" else ("--start", "0")
                cut_json(src, flag, value, *extra, "--accurate", "--overwrite", "-o", out)
                counts.append(len(frame_pts(out)))
            self.assertEqual(counts[0], counts[1], f"{flag} {millis} is the frame {flag} {exact} is")
        # consecutive frames 57 and 58 written as 1.902 and 1.935: the second rounds DOWN, and is still the
        # frame it reads back to, so the cut is the one frame and not a sub-frame refusal
        out = DIR / "ntsc_ms.mp4"
        doc = cut_json(src, "--start", "1.902", "--end", "1.935", "--accurate", "--overwrite", "-o", out)
        self.assertEqual(len(frame_pts(out)), 1)
        self.assertEqual((doc["requested_start"], doc["requested_end"]), (1.902, 1.935))
        # a time that is not within half a millisecond of a frame is not moved: still a sub-frame cut, refused
        proc = script("cut.py", src, "--start", "1.9", "--end", "1.92", "--accurate", "--overwrite", "-o", out, expect_fail=True)
        self.assertIn("shorter than one frame", proc.stderr)

    def test_a_position_given_in_milliseconds_is_its_frame_in_the_tools_that_take_one(self):
        """The siblings of #653: freeze.py --at, broll.py --at and a speedramp.py segment bound read
        1.902 as the frame after the one at 1.9019 (30000/1001), so the hold, the cutaway and the
        speed change each began a frame late. The same command is built for the millisecond time
        as for the exact one, and a time half a frame away is left alone."""
        src = DIR / "ntsc_av.mp4"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=30000/1001:d=4", "-f", "lavfi", "-i", "sine=d=4",
           "-c:v", "libx264", "-g", "30", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", src)
        graph = lambda tool, *argv: json.loads(script(tool, src, *argv, "--dry-run", "--json", "-o", DIR / "ms_out.mp4").stdout)["commands"][-1]
        for tool, argv in (("freeze.py", lambda t: ("--at", t, "--hold", "1")),
                           ("broll.py", lambda t: ("--insert", src, "--at", t, "--end", "3")),
                           ("speedramp.py", lambda t: ("--segment", f"0-{t}:1.0", "--segment", f"{t}-4:2.0"))):
            self.assertEqual(graph(tool, *argv("1.902")), graph(tool, *argv("1.9019")), tool)
            self.assertNotEqual(graph(tool, *argv("1.92")), graph(tool, *argv("1.9019")), tool)
        out = DIR / "ms_freeze.mp4"
        script("freeze.py", src, "--at", "1.902", "--hold", "1", "--overwrite", "-o", out)
        was, got = gray_frames(src), gray_frames(out)[70]  # a frame from the middle of the hold
        self.assertGreater(psnr(got, was[57]), psnr(got, was[58]) + 3, "the held frame is the one at 1.9019 s")

    def test_a_wav_join_stays_a_lossless_copy(self):
        """PCM has no extradata at all; a "missing means incompatible" rule would have sent every
        multi-segment WAV cut to a re-encode."""
        out = DIR / "tone_join.wav"
        data = cut_json(self.wav, "--segments", "1-2,3-4.5", "-o", out)
        self.assertEqual(data["mode"], "copy")
        self.assertEqual(data["reencode_reason"], [])

    def test_the_audio_only_fallback_writes_one_pcm_stream_of_the_exact_length(self):
        out = DIR / "tone_recut.wav"
        if out.exists():
            out.unlink()  # called in-process, without the CLI's --overwrite
        with tempfile.TemporaryDirectory() as tmp:
            cut.join_from_source(str(self.wav), [(1.0, 2.0), (3.0, 4.5)], str(out), probe(str(self.wav)), 18, "medium", tmp)
        streams = json.loads(subprocess.run(["ffprobe", "-v", "error", "-show_entries", "stream=codec_type,codec_name,duration_ts",
                                             "-of", "json", str(out)], stdout=subprocess.PIPE, text=True, check=True).stdout)["streams"]
        self.assertEqual([s["codec_type"] for s in streams], ["audio"])
        self.assertEqual(streams[0]["codec_name"], "pcm_s16le")
        self.assertEqual(int(streams[0]["duration_ts"]), 44100 + 66150)

    def test_a_segment_shorter_than_a_frame_is_refused(self):
        out = DIR / "subframe.mp4"
        proc = script("cut.py", self.hevc, "--segments", "1-1.01,3-4", "-o", out, expect_fail=True)
        self.assertIn("shorter than one frame", proc.stderr)
        self.assertFalse(out.exists())

    def test_the_one_frame_refusal_measures_the_video_end_on_the_cut_clock(self):
        """CodeRabbit on #313: the check took the video stream's length as its end. A source whose video
        starts after the container does (MPEG-TS, here 0.54 s) ends later than that length says, so
        a real last 0.2 s was refused as "shorter than one frame inside the video stream"."""
        src = DIR / "video_starts_late.ts"
        if not src.exists():
            sh("ffmpeg", "-y", "-v", "error", "-itsoffset", "0.5", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=5.5",
               "-f", "lavfi", "-i", "sine=f=440:d=6", "-c:v", "libx264", "-g", "25", "-pix_fmt", "yuv420p",
               "-c:a", "aac", "-t", "6.5", src)
        if subprocess.run(["ffprobe", "-v", "error", "-show_format", str(src)], stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE).returncode != 0:
            # the johnvansickle static ffprobe builds (5.1.1, 7.0.2) segfault on any MPEG-TS file
            self.skipTest("this ffprobe cannot read MPEG-TS")
        meta = probe(str(src))
        v = meta["video"]
        end = cut.video_end(str(src), meta)
        # the premise: the stream's own length falls short of where the video ends on the cut clock
        self.assertGreater(end - v["duration"], 0.3, (end, v["duration"]))
        last = (meta["duration"] - 0.2, meta["duration"] - 0.01)
        out = DIR / "video_starts_late_tail.ts"
        proc = script("cut.py", src, "--start", f"{last[0]:.3f}", "--end", f"{last[1]:.3f}", "--dry-run", "--json", "-o", out)
        self.assertNotIn("shorter than one frame", proc.stderr)
        self.assertEqual(json.loads(proc.stdout)["status"], "completed")
        # less than a frame of picture left before the video's end is still refused
        short = script("cut.py", src, "--start", f"{end - 0.02:.3f}", "--end", f"{end:.3f}", "--dry-run", "--json", "-o", out,
                       expect_fail=True)
        self.assertIn("shorter than one frame", short.stderr)

    def test_a_single_cut_shorter_than_a_frame_is_refused_but_not_to_audio(self):
        """2.5.1 wrote one whole frame for --start 1 --end 1.01 and reported success. The refusal
        is a kind: input before ffmpeg runs; sound has no frame, so an audio output still cuts."""
        out = DIR / "subframe_single.mp4"
        if out.exists():
            out.unlink()
        proc = script("cut.py", self.hevc, "--start", "1", "--end", "1.01", "-o", out, "--json", expect_fail=True)
        self.assertIn("shorter than one frame", proc.stderr)
        doc = json.loads(proc.stdout)
        self.assertEqual(doc["error"]["kind"], "input")
        self.assertEqual(doc["commands"], [])
        self.assertFalse(out.exists())
        data = cut_json(self.hevc, "--start", "1", "--end", "1.01", "-o", DIR / "subframe_single.wav")
        self.assertEqual(data["status"], "completed")
        self.assertAlmostEqual(data["expected_duration"], 0.01, places=3)

    def test_a_gpu_chunk_refusal_reencodes_every_chunk_on_the_cpu(self):
        """Under --hw, run() retries a chunk VideoToolbox refused on the CPU; the chunks then differ,
        and the join encodes them all on the CPU rather than refusing (no real encode here)."""
        encodes, hw_seen = [], []

        def fake_chunk(src, segs, dst, meta, crf, preset, has_v, intermediate=False, **_hold):
            encodes.append(dst)
            hw_seen.append(cut.STATE.hw)

        # first round mixed (one chunk fell back to the CPU), second round all CPU
        sigs = iter([[{"type": "video", "codec_name": "hevc", "extradata_hash": "A"}],
                     [{"type": "video", "codec_name": "hevc", "extradata_hash": "B"}],
                     [{"type": "video", "codec_name": "hevc", "extradata_hash": "C"}],
                     [{"type": "video", "codec_name": "hevc", "extradata_hash": "C"}]])
        segs = [(i * 0.3, i * 0.3 + 0.2) for i in range(40)]
        meta = {"video": {"fps": 30.0}, "audio": None}
        with mock.patch.object(cut, "_join_chunk", fake_chunk), \
                mock.patch.object(cut, "join_signature", lambda p: next(sigs)), \
                mock.patch.object(cut, "run", lambda cmd, **kw: None), \
                mock.patch.object(cut.STATE, "hw", True), \
                mock.patch.object(cut.STATE, "hw_notes", []), \
                mock.patch.object(cut.STATE, "hw_source", "flag"), \
                mock.patch.object(cut.STATE, "commands", ["ffmpeg -i src.mp4 -c:v libx265 -crf 18 chunk.mkv"]), \
                tempfile.TemporaryDirectory() as tmp:
            cut.join_from_source("src.mp4", segs, os.path.join(tmp, "out.mp4"), meta, 18, "medium", tmp)
            self.assertEqual(hw_seen, [True, True, False, False], "two chunks on the GPU, then both again on the CPU")
            self.assertEqual(len(cut.STATE.hw_notes), 1)
            # the result still says the GPU was asked for and why it was not used
            rep = importlib.import_module("_common.emit")._encoder_report(cut.STATE)
            self.assertEqual((rep["hw"]["requested"], rep["hw"]["used"]), (True, False), rep)
            self.assertIn("fell back to the CPU", " ".join(rep["hw"]["notes"]))

    # ------------------------------------------------------------------ signatures (unit, prepared parts)
    def _part(self, name, *args):
        path = DIR / name
        if not path.exists():
            sh("ffmpeg", "-y", "-v", "error", *args, path)
        return str(path)

    def test_part_signatures_tell_joinable_parts_apart(self):
        copy_a = self._part("sig_copy_a.mp4", "-ss", "0", "-i", self.hevc, "-t", "1", "-c", "copy")
        copy_b = self._part("sig_copy_b.mp4", "-ss", "4", "-i", self.hevc, "-t", "1", "-c", "copy")
        h264 = self._part("sig_h264.mp4", "-ss", "4", "-i", self.hevc, "-t", "1", "-c:v", "libx264", "-c:a", "aac")
        hevc_re = self._part("sig_hevc_re.mp4", "-ss", "4", "-i", self.hevc, "-t", "1", "-c:v", "libx265",
                             "-x265-params", "log-level=error", "-tag:v", "hvc1", "-c:a", "aac")
        rot_copy = self._part("sig_rot_copy.mp4", "-ss", "0", "-i", self.rot, "-t", "1", "-c", "copy")
        rot_re = self._part("sig_rot_re.mp4", "-ss", "0", "-i", self.rot, "-t", "1", "-c:v", "libx265",
                            "-x265-params", "log-level=error", "-tag:v", "hvc1", "-c:a", "aac")
        wav_a = self._part("sig_a.wav", "-i", self.wav, "-t", "1", "-c", "copy")
        wav_b = self._part("sig_b.wav", "-ss", "2", "-i", self.wav, "-t", "1", "-c", "copy")
        sig = {p: cut.join_signature(p) for p in (copy_a, copy_b, h264, hevc_re, rot_copy, rot_re, wav_a, wav_b)}
        self.assertTrue(cut.signatures_match([sig[copy_a], sig[copy_b]], ".mp4"), "two copies of one source join")
        self.assertFalse(cut.signatures_match([sig[copy_a], sig[h264]], ".mp4"), "HEVC then H.264")
        # the premise of the same-codec case: the re-encode really carries different extradata
        self.assertNotEqual(sig[copy_a][0]["extradata_hash"], sig[hevc_re][0]["extradata_hash"])
        self.assertFalse(cut.signatures_match([sig[copy_a], sig[hevc_re]], ".mp4"), "a copy and a re-encode of one codec")
        self.assertFalse(cut.signatures_match([sig[rot_copy], sig[rot_re]], ".mp4"), "rotated copy vs rotated re-encode")
        self.assertIsNone(sig[wav_a][0]["extradata_hash"])
        self.assertTrue(cut.signatures_match([sig[wav_a], sig[wav_b]], ".wav"), "PCM parts join without extradata")
        self.assertIsNone(cut.join_signature(str(DIR / "no_such_part.mp4")))

    def test_a_missing_extradata_hash_only_matches_where_the_config_is_in_band(self):
        def sig(codec):
            return [{"type": "audio", "codec_name": codec, "profile": None, "sample_rate": "48000", "channels": 2,
                     "time_base": "1/48000", "extradata_hash": None}]
        self.assertFalse(cut.signatures_match([sig("aac"), sig("aac")], ".mp4"))
        self.assertTrue(cut.signatures_match([sig("aac"), sig("aac")], ".ts"))
        self.assertTrue(cut.signatures_match([sig("pcm_s16le"), sig("pcm_s16le")], ".wav"))
        self.assertTrue(cut.signatures_match([sig("mp3"), sig("mp3")], ".mp3"))
        one = sig("aac")
        other = sig("aac")
        other[0]["extradata_hash"] = "SHA256:ab"
        self.assertFalse(cut.signatures_match([one, other], ".ts"), "a hash on one side only is a mismatch")


class SmartCutTests(unittest.TestCase):
    """cut.py --smart: only the partial GOPs at the cut points are re-encoded, the whole GOPs between
    are the source's packets, and the result is frame-exact -- checked here with ffmpeg directly, not
    through the tool's own checks. A source it cannot match falls back to a full re-encode, saying why."""

    @classmethod
    def setUpClass(cls):
        cls.dir = DIR / "smart"
        cls.dir.mkdir(parents=True, exist_ok=True)
        # B-frames (reorder depth 2), a keyframe every second at 30 fps, AAC sound
        cls.bsrc = cls.dir / "gop30_b.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=6",
           "-f", "lavfi", "-i", "sine=f=440:d=6", "-c:v", "libx264", "-g", "30", "-bf", "2", "-pix_fmt", "yuv420p",
           "-c:a", "aac", "-shortest", cls.bsrc)
        # no B-frames, Main profile, BT.709 tags, 30000/1001 in Matroska, no sound. The tags go on the
        # frames (setparams), not in output options: from FFmpeg 7.1 the encoder takes them from the
        # frames, and testsrc2's are untagged, so -color_primaries/-color_trc came out unset there
        cls.nsrc = cls.dir / "ntsc_main.mkv"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30000/1001:d=6",
           "-vf", "setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv",
           "-c:v", "libx264", "-g", "24", "-bf", "0", "-profile:v", "main", "-pix_fmt", "yuv420p", cls.nsrc)
        tags = importlib.import_module("_smartcut").stream_params(str(cls.nsrc)) or {}
        assert (tags.get("color_space"), tags.get("color_primaries"), tags.get("color_transfer")) == ("bt709",) * 3, tags

    def _cut(self, src, out, *args):
        return json.loads(script("cut.py", src, *args, "--smart", "-o", out, "--json").stdout)

    @staticmethod
    def _md5(cmd):
        lines = subprocess.run([str(c) for c in cmd], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True).stdout
        return [ln.split(",")[-1].strip() for ln in lines.splitlines() if ln and not ln.startswith("#")]

    def test_smart_cut_copies_the_whole_gops_and_reencodes_only_the_ends(self):
        out = self.dir / "smart_b.mp4"
        data = self._cut(self.bsrc, out, "--start", "1.3", "--end", "4.6")
        sm = data["smart"]
        self.assertEqual(data["mode"], "smart")
        self.assertTrue(sm["applied"], sm)
        self.assertEqual([(p["kind"], p["start"], p["end"], p["frames"]) for p in sm["parts"]],
                         [("reencode", 1.3, 2.0, 21), ("copy", 2.0, 4.0, 60), ("reencode", 4.0, 4.6, 18)])
        self.assertEqual((sm["reencoded_frames"], sm["copied_frames"]), (39, 60))
        self.assertTrue(data["verified"])
        self.assertIn("smart", data["reencode_reason"])
        for step in ("smart_frames", "smart_packets", "smart_decode", "smart_params"):
            self.assertIn(step, [v["step"] for v in data["verification"]])
        # frame-exact and gap-free: 99 frames, one per 1/30 s
        pts = cut.stream_packet_times(str(out), "v", "pts_time")
        pts = sorted(p for p in pts if p is not None)
        self.assertEqual(len(pts), 99)
        self.assertLess(max(abs(t - pts[0] - i / 30) for i, t in enumerate(pts)), 1 / 60)
        # the copied GOPs decode to the source's own frames 2.0-4.0, bit for bit
        md5 = ["-flags:v", "+bitexact", "-f", "framemd5", "-"]
        src_frames = self._md5(["ffmpeg", "-v", "error", "-ss", "1.98", "-i", self.bsrc, "-map", "0:v", "-frames:v", "60", *md5])
        out_frames = self._md5(["ffmpeg", "-v", "error", "-i", out, "-map", "0:v", *md5])
        self.assertEqual(len(src_frames), 60)
        self.assertEqual(out_frames[21:81], src_frames)
        # the re-encoded parts match the source stream's parameters, and the time base is kept
        self.assertEqual(sm["time_base"], "1/15360")
        params = probe_mod.run([probe_mod.require_tool("ffprobe"), "-v", "error", "-select_streams", "v:0", "-show_entries",
                                "stream=profile,has_b_frames,pix_fmt", "-of", "csv=p=0", str(out)], quiet=True).stdout.strip()
        self.assertEqual(sorted(params.split(",")), ["2", "High", "yuv420p"])
        # #510: its plan checks nothing (smart.checks null), so it names the fallback a real run may take
        plan = json.loads(script("cut.py", self.bsrc, "--start", "1.3", "--end", "4.6", "--smart", "-o", out,
                                 "--json", "--dry-run").stdout)
        self.assertEqual((plan["mode"], plan["possible_reencode_reason"]), ("smart", ["smart_fallback"]))
        self.assertEqual(data["possible_reencode_reason"], [])

    def test_smart_cut_to_the_end_copies_the_last_gop(self):
        """#462 A44: a cut that runs to the end of the video stopped its copy at the last keyframe and
        re-encoded the whole last GOP as a tail, which the module docstring says is left out."""
        data = self._cut(self.bsrc, self.dir / "smart_to_end.mp4", "--start", "1.3")
        sm = data["smart"]
        self.assertTrue(sm["applied"], sm)
        self.assertEqual([(p["kind"], p["start"], p["end"], p["frames"]) for p in sm["parts"]],
                         [("reencode", 1.3, 2.0, 21), ("copy", 2.0, None, 120)])
        self.assertEqual((sm["reencoded_frames"], sm["copied_frames"]), (21, 120))
        self.assertTrue(data["verified"])

    def test_smart_cut_into_matroska_from_an_mp4_source(self):
        """#462 A45: an .mkv output always has Matroska's 1/1000 time base, and the check compared it
        with the MP4 source's 1/15360, so every such cut fell back -- after the whole smart cut had been
        built and checked. Matroska's own time base is what an .mkv is checked against."""
        out = self.dir / "smart_b.mkv"
        data = self._cut(self.bsrc, out, "--start", "1.3", "--end", "4.6")
        sm = data["smart"]
        self.assertTrue(sm["applied"], sm)
        self.assertEqual((data["mode"], sm["time_base"]), ("smart", "1/1000"))
        self.assertEqual(sm["copied_frames"], 60)
        self.assertTrue(data["verified"])

    def test_smart_cut_joins_segments_and_keeps_a_no_b_frame_ntsc_source_on_its_grid(self):
        out = self.dir / "smart_ntsc.mkv"
        data = self._cut(self.nsrc, out, "--segments", "0.5-1.9,2.3-5.1")
        sm = data["smart"]
        self.assertTrue(sm["applied"], sm)
        self.assertEqual([p["segment"] for p in sm["parts"]][0], 1)
        self.assertIn("copy", [p["kind"] for p in sm["parts"]])
        self.assertEqual(sm["matched"]["has_b_frames"], 0)
        self.assertEqual(sm["matched"]["color_primaries"], "bt709")
        frames = sum(p["frames"] for p in sm["parts"])
        self.assertEqual(sm["checks"]["frames"], frames)
        # every frame the two segments hold on the 30000/1001 grid, none lost or repeated at the joins
        expected = sum(len([n for n in range(200) if s - 1e-6 <= n * 1001 / 30000 < e - 1e-6])
                       for s, e in ((0.5, 1.9), (2.3, 5.1)))
        self.assertEqual(frames, expected)

    def test_smart_cut_falls_back_to_a_full_reencode_with_the_reason(self):
        src = self.dir / "yuv444.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=30:d=3",
           "-c:v", "libx264", "-g", "30", "-pix_fmt", "yuv444p", src)
        data = self._cut(src, self.dir / "smart_444.mp4", "--start", "0.4", "--end", "2.2")
        self.assertEqual(data["mode"], "accurate")
        self.assertEqual((data["smart"]["applied"], data["smart"]["reason_code"]), (False, "pix_fmt"))
        self.assertIn("smart_fallback", data["reencode_reason"])
        self.assertTrue(any("--smart fell back" in n for n in data["notes"]))
        proc = script("cut.py", src, "--start", "1", "--smart", "--accurate", "-o", self.dir / "x.mp4", "--json",
                      expect_fail=True)
        self.assertEqual(json.loads(proc.stdout)["error"]["kind"], "input")

    def test_probe_lists_keyframe_candidates_around_a_time(self):
        doc = json.loads(script("probe.py", self.bsrc, "--keyframes-near", "1.3,4", "--keyframe-window", "1.5").stdout)
        a, b = doc["keyframes"]
        self.assertEqual((a["at"], a["before"], a["after"], a["keyframes"]), (1.3, 1.0, 2.0, [0.0, 1.0, 2.0]))
        self.assertEqual((b["before"], b["after"]), (4.0, 4.0))
        self.assertTrue(all(2.5 <= k <= 5.5 for k in b["keyframes"]), b)  # review 434: the window, nothing more

    def _ntsc_mp4(self):
        """3 s of 30000/1001 H.264 in MP4 (time base 1/30000), a keyframe every 24 frames: 0.8008, 1.6016, ..."""
        src = self.dir / "ntsc_g24.mp4"
        if not src.exists():
            sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=30000/1001:d=3",
               "-c:v", "libx264", "-g", "24", "-keyint_min", "24", "-sc_threshold", "0", "-bf", "0", "-pix_fmt", "yuv420p", src)
        return src

    def test_probe_keyframes_keep_microseconds_and_stay_inside_the_window(self):
        """Review 434: a keyframe at 0.8008 s was rounded to 0.801, so a query at 0.8008 named the next
        one as `after`; and the read starts at the keyframe before the window, which was listed."""
        doc = json.loads(script("probe.py", self._ntsc_mp4(), "--keyframes-near", "0.8008,1.2", "--keyframe-window", "0.2").stdout)
        at, between = doc["keyframes"]
        self.assertEqual((at["keyframes"], at["before"], at["after"]), ([0.8008], 0.8008, 0.8008))
        self.assertEqual((between["keyframes"], between["before"], between["after"]), ([], None, None))
        # a keyframe exactly at the window's edge is inside it (a -read_intervals end is exclusive)
        edge = json.loads(script("probe.py", self._ntsc_mp4(), "--keyframes-near", "1.2012", "--keyframe-window", "0.4004").stdout)
        self.assertEqual(edge["keyframes"][0]["keyframes"], [0.8008, 1.6016])
        line = script("probe.py", self._ntsc_mp4(), "--keyframes-near", "0.8008", "--compact").stdout
        self.assertIn("keyframes near 0.8008s: 0.8008/0.8008", line)

    def test_probe_keyframes_include_one_on_the_windows_edge(self):
        """Review 434: ffprobe stops before the packet at its read interval's end, so a keyframe exactly
        on the window's upper edge (4.0 for a query at 2 with a 2 s window) was left out."""
        doc = json.loads(script("probe.py", self.bsrc, "--keyframes-near", "2,3.5", "--keyframe-window", "2").stdout)
        edge, inside = doc["keyframes"]
        self.assertEqual(edge["keyframes"], [0.0, 1.0, 2.0, 3.0, 4.0])
        self.assertEqual(inside["keyframes"], [2.0, 3.0, 4.0, 5.0])
        self.assertEqual((inside["before"], inside["after"]), (3.0, 4.0))

    def test_probe_keyframes_refuses_what_it_cannot_measure(self):
        for extra in (["--keyframes-near", " , "], ["--keyframes-near", "1", "--keyframe-window", "nan"],
                      ["--keyframes-near", "1", "--keyframe-window", "inf"]):
            proc = script("probe.py", self.bsrc, *extra, "--json", expect_fail=True)
            self.assertEqual(json.loads(proc.stdout)["error"]["kind"], "input", extra)
        # the picture probe() reports (V: not a cover picture), and a failed read is a failure, not []
        probe_cli = importlib.import_module("probe")
        result = {"file": "x.mp4", "start_time": 0.0}
        with mock.patch.object(probe_cli, "keyframe_times", return_value=[1.0, 2.0]) as read:
            probe_cli.keyframe_candidates(result, [1.5], 1.0)
        self.assertEqual(read.call_args[0][3], "V:0")
        with mock.patch.object(probe_cli, "keyframe_times", return_value=None), \
                mock.patch.object(probe_cli, "die", side_effect=SystemExit(1)) as die:
            with self.assertRaises(SystemExit):
                probe_cli.keyframe_candidates(result, [1.5], 1.0)
        self.assertEqual(die.call_args[1]["kind"], "ffmpeg")

    def test_smart_cut_of_whole_gops_with_no_sound_reencodes_nothing(self):
        data = self._cut(self._ntsc_mp4(), self.dir / "smart_copy_only.mp4", "--start", "0.8008", "--end", "2.4024")
        sm = data["smart"]
        self.assertTrue(sm["applied"], sm)
        self.assertEqual(([p["kind"] for p in sm["parts"]], sm["reencoded_frames"], sm["copied_frames"]), (["copy"], 0, 48))
        self.assertEqual((data["mode"], data["reencode_reason"]), ("smart", []))

    def test_smart_cut_pads_each_segments_sound_to_its_picture(self):
        """Review 434: sound that ends before a segment's picture pulled the next segment's sound forward."""
        src = self.dir / "short_sound.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=30:d=6",
           "-f", "lavfi", "-i", "sine=f=440:d=3", "-c:v", "libx264", "-g", "30", "-bf", "0", "-pix_fmt", "yuv420p",
           "-c:a", "aac", src)
        out = self.dir / "smart_short_sound.mp4"
        data = self._cut(src, out, "--segments", "0-5,1-3")
        self.assertTrue(data["smart"]["applied"], data["smart"])
        self.assertEqual(data["declick_ms"], 20)  # the smart join fades its joins, and says so
        adur = probe_mod.run([probe_mod.require_tool("ffprobe"), "-v", "error", "-select_streams", "a:0", "-show_entries",
                              "stream=duration", "-of", "csv=p=0", str(out)], quiet=True).stdout.strip()
        self.assertAlmostEqual(float(adur), 7.0, delta=0.1)

    def test_smart_cut_falls_back_where_its_join_would_lose_or_cannot_carry_sound(self):
        # video that starts a second after its sound: the sound before it would be lost
        pic, late = self.dir / "late_picture.mp4", self.dir / "late_video.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=30:d=3",
           "-c:v", "libx264", "-g", "30", "-bf", "0", "-pix_fmt", "yuv420p", pic)
        # a copy keeps the offset (an encode would start the picture at 0 again)
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-itsoffset", "1", "-i", pic, "-f", "lavfi", "-i",
           "sine=f=440:d=4", "-map", "0:v", "-map", "1:a", "-c:v", "copy", "-c:a", "aac", late)
        data = self._cut(late, self.dir / "smart_late.mp4", "--start", "0", "--end", "3")
        self.assertEqual((data["smart"]["applied"], data["smart"]["reason_code"]), (False, "av_offset"), data["smart"])
        # more segments with sound than one join command takes: stated, and in diagnostics.fallbacks
        segs = ",".join(f"{i * 0.15:.2f}-{i * 0.15 + 0.1:.2f}" for i in range(cut.JOIN_CHUNK + 1))
        data = json.loads(script("cut.py", self.bsrc, "--segments", segs, "--smart", "-o", self.dir / "smart_many.mp4",
                                 "--json", "--dry-run").stdout)
        self.assertEqual(data["smart"]["reason_code"], "segments")
        self.assertIn("smart_fallback", [f["code"] for f in data["diagnostics"]["fallbacks"]])

    def test_smart_cut_falls_back_when_the_matched_encode_is_refused(self):
        """Review 434: x264 has no lossless High profile, so --quality 0 failed the run instead of falling back."""
        data = self._cut(self.bsrc, self.dir / "smart_q0.mp4", "--start", "1.3", "--end", "2.6", "--quality", "0")
        self.assertEqual((data["mode"], data["smart"]["reason_code"]), ("accurate", "encode"), data["smart"])
        self.assertIn("lossless", data["smart"]["reason"])

    def test_smart_cut_refuses_an_existing_output_before_rendering(self):
        out = self.dir / "smart_exists.mp4"
        out.write_bytes(b"keep")
        smart_mod = importlib.import_module("_smartcut")
        with mock.patch.object(cut.STATE, "overwrite", False), mock.patch.object(smart_mod, "execute") as execute:
            with self.assertRaises(SystemExit):
                cut.run_smart(mock.Mock(input=str(self.bsrc)), [(1.0, 2.0)], str(out), {"video": {}}, [], False, 6.0)
        execute.assert_not_called()
        self.assertEqual(out.read_bytes(), b"keep")

    def test_smart_check_rejects_a_hash_run_that_failed(self):
        """Review 434: a framemd5 run that exited non-zero after printing matching hashes was accepted."""
        smart_mod = importlib.import_module("_smartcut")
        failed = subprocess.CompletedProcess(["ffmpeg"], 1, stdout="0, 0, 0, 1, 10, abc\n", stderr="error: decode failed\n")
        with mock.patch.object(smart_mod, "run", return_value=failed):
            for call, code in ((lambda: smart_mod.packet_hashes("src.mp4"), "packets"),
                               (lambda: smart_mod.frame_hashes("src.mp4", 1.0, 3), "decode")):
                with self.assertRaises(smart_mod.SmartFallback) as caught:
                    call()
                self.assertEqual(caught.exception.code, code)
                self.assertIn("decode failed", caught.exception.reason)

    def test_smart_decode_check_needs_every_frame_it_asked_for(self):
        """Review 434: two equally short framemd5 lists (a frame that did not decode) passed as a match."""
        smart_mod = importlib.import_module("_smartcut")
        parts = [{"kind": "reencode", "frames": 3, "path": "part.ts", "start": 0.0}]
        with mock.patch.object(smart_mod, "output_pts", return_value=[0.0, 1 / 30, 2 / 30]), \
                mock.patch.object(smart_mod, "packet_hashes", return_value=[(1, "p")] * 3), \
                mock.patch.object(smart_mod, "frame_hashes", return_value=[(1, "f")]):
            with self.assertRaises(smart_mod.SmartFallback) as caught:
                smart_mod.verify("src.mp4", "dst.mp4", parts, {}, Fraction(30), lambda p: 0.0)
        self.assertEqual(caught.exception.code, "decode")


class SourceCodecArgsTests(unittest.TestCase):
    """source_codec_video_args routes by the source (pure: no encode runs)."""
    SDR_HEVC = {"video": {"codec": "hevc", "bt2020_or_hdr": False}}
    HDR_HEVC = {"video": {"codec": "hevc", "bt2020_or_hdr": True, "color_space": "bt2020nc",
                          "color_primaries": "bt2020", "color_transfer": "smpte2084"}}
    SDR_H264 = {"video": {"codec": "h264", "bt2020_or_hdr": False}}
    # BT.2020 primaries on an SDR curve: routed through the HDR (Main10, tags kept) path
    BT2020_SDR_HEVC = {"video": {"codec": "hevc", "bt2020_or_hdr": True, "color_space": "bt2020nc",
                                 "color_primaries": "bt2020", "color_transfer": "bt709"}}

    def encoder(self, meta, codec=None, hw=False, swaps=None, keep_hevc=True):
        """The encoder line, run through the real VideoToolbox routing with this machine's platform
        and encoder list mocked, so the test means the same on any host."""
        with mock.patch.object(decision.STATE, "codec", codec), mock.patch.object(decision.STATE, "hw", hw), \
                mock.patch.object(decision.STATE, "hw_swaps", [] if swaps is None else swaps), \
                mock.patch.object(decision.STATE, "hw_notes", []), \
                mock.patch.object(decision, "hw_platform_reason", lambda: None), \
                mock.patch.object(decision, "ffmpeg_encoders", lambda: {"libx264", "libx265", "hevc_videotoolbox", "h264_videotoolbox"}):
            args = decision.source_codec_video_args(meta, 18, "ultrafast", keep_hevc=keep_hevc)
        return args[args.index("-c:v") + 1], args

    def test_sdr_hevc_is_encoded_as_h264_without_keep_hevc(self):
        """The 2.x default: video_args()'s x264 line, on the CPU and on VideoToolbox."""
        enc, args = self.encoder(self.SDR_HEVC, keep_hevc=False)
        self.assertEqual(enc, "libx264")
        self.assertNotIn("-tag:v", args)
        enc, _ = self.encoder(self.SDR_HEVC, hw=True, keep_hevc=False)
        self.assertEqual(enc, "h264_videotoolbox")

    def test_an_hdr_or_bt2020_source_gets_video_args_line_with_or_without_keep_hevc(self):
        for meta in (self.HDR_HEVC, self.BT2020_SDR_HEVC):
            for hw in (False, True):
                with mock.patch.object(decision.STATE, "codec", None), mock.patch.object(decision.STATE, "hw", hw), \
                        mock.patch.object(decision.STATE, "hw_swaps", []), mock.patch.object(decision.STATE, "hw_notes", []), \
                        mock.patch.object(decision, "hw_platform_reason", lambda: None), \
                        mock.patch.object(decision, "ffmpeg_encoders", lambda: {"libx264", "libx265", "hevc_videotoolbox", "h264_videotoolbox"}):
                    plain = decision.video_args(meta, 18, "ultrafast")
                self.assertEqual(self.encoder(meta, hw=hw, keep_hevc=True)[1], plain, (meta, hw))
                self.assertEqual(self.encoder(meta, hw=hw, keep_hevc=False)[1], plain, (meta, hw))

    def test_cut_passes_keep_hevc_to_the_encoder_and_composes_with_hw(self):
        """cut.py's own re-encode line: --keep-hevc with --hw gives VideoToolbox HEVC with its CPU
        fallback recorded; without the flag, --hw gives VideoToolbox H.264."""
        for keep, expected in ((True, "hevc_videotoolbox"), (False, "h264_videotoolbox")):
            swaps = []
            with mock.patch.object(cut, "KEEP_HEVC", keep), mock.patch.object(decision.STATE, "codec", None), \
                    mock.patch.object(decision.STATE, "hw", True), mock.patch.object(decision.STATE, "hw_swaps", swaps), \
                    mock.patch.object(decision.STATE, "hw_notes", []), \
                    mock.patch.object(decision, "hw_platform_reason", lambda: None), \
                    mock.patch.object(decision, "ffmpeg_encoders", lambda: {"libx264", "libx265", "hevc_videotoolbox", "h264_videotoolbox"}):
                args = cut.video_encode_args({"video": dict(self.SDR_HEVC["video"], fps=30.0)}, 18, "ultrafast")
            self.assertEqual(args[args.index("-c:v") + 1], expected)
            self.assertEqual(len(swaps), 1, "run() can put the CPU line back if the GPU refuses")
            cpu = swaps[0][1]
            self.assertEqual(cpu[cpu.index("-c:v") + 1], "libx265" if keep else "libx264")

    def test_sdr_hevc_is_encoded_as_hevc_8bit_bt709(self):
        enc, args = self.encoder(self.SDR_HEVC)
        self.assertEqual(enc, "libx265")
        self.assertEqual(args[args.index("-pix_fmt") + 1], "yuv420p")
        self.assertEqual(args[args.index("-tag:v") + 1], "hvc1")

    def test_sdr_hevc_goes_to_videotoolbox_with_a_cpu_fallback_when_hw_is_on(self):
        swaps = []
        enc, args = self.encoder(self.SDR_HEVC, hw=True, swaps=swaps)
        self.assertEqual(enc, "hevc_videotoolbox")
        self.assertEqual(args[args.index("-bsf:v") + 1],
                         "hevc_metadata=colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1")
        self.assertEqual(len(swaps), 1, "run() can put the CPU line back if the GPU refuses")
        gpu, cpu = swaps[0]
        self.assertEqual(gpu, args)
        self.assertEqual(cpu[cpu.index("-c:v") + 1], "libx265")

    def test_a_codec_flag_wins_over_the_source(self):
        enc, _ = self.encoder(self.SDR_HEVC, codec="h264")
        self.assertEqual(enc, "libx264")

    def test_sdr_h264_is_still_encoded_as_h264(self):
        enc, args = self.encoder(self.SDR_H264)
        self.assertEqual(enc, "libx264")
        self.assertNotIn("-tag:v", args)

    def test_hdr_hevc_stays_main10_with_its_own_tags(self):
        enc, args = self.encoder(self.HDR_HEVC)
        self.assertEqual(enc, "libx265")
        self.assertEqual(args[args.index("-pix_fmt") + 1], "yuv420p10le")
        self.assertEqual(args[args.index("-color_trc") + 1], "smpte2084")
        self.assertIn("hdr10-opt=1", args[args.index("-x265-params") + 1])


def ramp(n, step, start=0):
    return [start + i * step for i in range(n)]


class FrameTimingTests(unittest.TestCase):
    """classify_frame_timing on fixed timestamps: no encodes, the rules one at a time."""

    def classify(self, windows, tb="1/30"):
        return probe_mod.classify_frame_timing(windows, tb)["measured"]

    def test_exact_thirtieths_are_constant(self):
        self.assertEqual(self.classify([ramp(60, 1), ramp(60, 1, 300)]), "sampled_cfr")

    def test_ntsc_rounding_to_a_600_timescale_is_constant(self):
        """29.97 fps in 1/600 ticks is 20.02 ticks a frame: mostly 20-tick intervals with a 21
        about every 50 frames. That rounding is not variable timing."""
        pts = [round(n * 600 * 1001 / 30000) for n in range(180)]
        deltas = [b - a for a, b in zip(pts, pts[1:])]
        self.assertEqual(set(deltas), {20, 21})
        self.assertEqual(deltas.count(21), 4)
        self.assertEqual(self.classify([pts[:90], pts[90:]], "1/600"), "sampled_cfr")

    def test_a_stretched_first_interval_at_the_file_start_is_not_evidence(self):
        first = [0] + ramp(59, 1, 3)       # the first frame held for three frame times
        self.assertEqual(self.classify([first, ramp(60, 1, 300)]), "sampled_cfr")

    def test_the_same_interval_second_in_the_file_is_vfr(self):
        second = [0, 1] + ramp(58, 1, 4)
        self.assertEqual(self.classify([second, ramp(60, 1, 300)]), "vfr")

    def test_a_stretched_first_interval_in_a_later_window_is_vfr(self):
        later = [300] + ramp(59, 1, 303)
        self.assertEqual(self.classify([ramp(60, 1), later]), "vfr")

    def test_one_dropped_frame_in_one_window_is_vfr(self):
        dropped = ramp(30, 1, 300) + ramp(30, 1, 331)
        self.assertEqual(self.classify([ramp(60, 1), dropped]), "vfr")

    def test_one_dropped_frame_at_a_fine_time_base_is_vfr(self):
        dropped = ramp(30, 512, 153600) + ramp(30, 512, 153600 + 31 * 512)    # 1/15360, as MP4 writes 30 fps
        self.assertEqual(self.classify([ramp(60, 512), dropped], "1/15360"), "vfr")

    def test_jitter_is_vfr(self):
        jitter = [n * 33 + (0 if n % 2 else 7) for n in range(60)]   # 1/1000 s ticks: 26 and 40 ms
        self.assertEqual(self.classify([jitter], "1/1000"), "vfr")

    def test_windows_at_different_rates_are_vfr(self):
        self.assertEqual(self.classify([ramp(60, 2), ramp(60, 1, 300)], "1/60"), "vfr")

    def test_variable_timing_between_the_windows_is_not_seen(self):
        """The documented limit: the clean windows are all the classifier gets."""
        self.assertEqual(self.classify([ramp(60, 1), ramp(60, 1, 900)]), "sampled_cfr")

    def test_bframe_decode_order_classifies_like_presentation_order(self):
        shown = ramp(60, 1)
        stored = [shown[0]] + [shown[i + d] for i in range(1, 57, 3) for d in (2, 0, 1)] + shown[58:]
        self.assertEqual(sorted(stored), shown, "the premise: the same frames, out of order")
        self.assertEqual(self.classify([stored, ramp(60, 1, 300)]), self.classify([shown, ramp(60, 1, 300)]))
        self.assertEqual(self.classify([stored, ramp(60, 1, 300)]), "sampled_cfr")

    def test_fewer_than_twenty_intervals_is_inconclusive(self):
        result = probe_mod.classify_frame_timing([ramp(20, 1)], "1/30")
        self.assertEqual((result["measured"], result["deltas"]), ("inconclusive", 18))

    def test_missing_and_repeated_timestamps_are_skipped(self):
        pts = ramp(60, 1)
        pts[10:10] = [None, float("nan"), 10]
        self.assertEqual(self.classify([pts, ramp(60, 1, 300)]), "sampled_cfr")

    def test_a_read_that_stops_mid_reorder_keeps_only_complete_frames(self):
        """Decode order I0 P3 B1 B2 P6 (stop): frames 4 and 5 were never read. Only the pts up to
        the last dts read are all present."""
        packets = [{"pts": 0, "dts": -2}, {"pts": 3, "dts": -1}, {"pts": 1, "dts": 0}, {"pts": 2, "dts": 1},
                   {"pts": 6, "dts": 2}]
        self.assertEqual(sorted(probe_mod.complete_pts(packets)), [0, 1, 2])

    def test_windows_are_spread_over_the_file_from_its_first_packet(self):
        self.assertEqual(probe_mod.timing_window_starts(60.0, 0.0), [0.0, 13.5, 27.0, 40.5, 54.0])
        self.assertEqual(probe_mod.timing_window_starts(60.0, 10.0), [10.0, 23.5, 37.0, 50.5, 64.0])
        self.assertEqual(probe_mod.timing_window_starts(13.0, 0.0), [0.0, 7.0])
        self.assertEqual(probe_mod.timing_window_starts(4.0, 0.0), [0.0])

    def test_a_window_that_seeks_back_reads_only_from_its_start(self):
        """A long GOP: every read seeks back to the keyframe at 0, whose first interval is stretched
        (an edit-list start). Only the file-start window may ignore that interval, so the later
        windows must drop what precedes their own start."""
        pts = [0] + ramp(599, 1, 3)                        # 1/30 ticks: 20 s, the first frame held 3x
        doc = json.dumps({"packets": [{"pts": p, "dts": p} for p in pts], "streams": [{"time_base": "1/30"}]})
        ran = subprocess.CompletedProcess([], 0, doc, "")
        with mock.patch.object(probe_mod, "run", lambda cmd, **kw: ran):
            result = probe_mod.measure_frame_timing("x.mp4", 20.0, 0.0)
        self.assertEqual((result["measured"], result["windows"]), ("sampled_cfr", 3))

    def test_an_ffprobe_failure_is_inconclusive(self):
        failed = subprocess.CompletedProcess([], 1, "", "boom")
        with mock.patch.object(probe_mod, "run", lambda cmd, **kw: failed):
            self.assertEqual(probe_mod.measure_frame_timing("x.mp4", 30.0, 0.0)["measured"], "inconclusive")


def gop_packets(fps=30, keyint=60, gops=6, delay=2, leading=0):
    """Synthetic packets in decode order, as (pts, dts, key): each GOP's keyframe first, then its
    other frames by pts; dts runs `delay` frames behind. `leading` frames before each keyframe
    after the first decode after it (an open GOP's leading pictures)."""
    order = []
    for g in range(gops):
        k = g * keyint
        order.append((k, True))
        if g and leading:
            order += [(k - leading + j, False) for j in range(leading)]
        last = k + keyint - (leading if g < gops - 1 else 0)
        order += [(n, False) for n in range(k + 1, last)]
    return [(n / fps, (i - delay) / fps, key) for i, (n, key) in enumerate(order)]


class CopyJoinPlanTests(unittest.TestCase):
    """The copy-join helpers on synthetic packet lists: where a copied part ends, open-GOP detection,
    and the check of the joined file."""

    def test_a_closed_gop_keyframe_is_not_open(self):
        packets = gop_packets()
        self.assertFalse(cut.gop_is_open(packets, 60))
        self.assertFalse(cut.gop_is_open(packets, 0))

    def test_leading_pictures_after_a_keyframe_make_it_open(self):
        packets = gop_packets(leading=3)
        i = next(i for i, p in enumerate(packets) if p[2] and abs(p[0] - 2.0) < 1e-9)
        self.assertTrue(cut.gop_is_open(packets, i))
        self.assertFalse(cut.gop_is_open(packets, 0), "the first keyframe has nothing before it")

    def test_a_keyframe_at_the_end_of_the_file_is_not_open(self):
        packets = gop_packets()[:61]
        self.assertTrue(packets[60][2])
        self.assertFalse(cut.gop_is_open(packets, 60))

    def test_a_missing_timestamp_in_the_gop_counts_as_open(self):
        packets = gop_packets()
        packets[62] = (None, packets[62][1], False)
        self.assertTrue(cut.gop_is_open(packets, 60))
        packets = gop_packets()
        packets[62] = (packets[62][0], None, False)
        self.assertTrue(cut.gop_is_open(packets, 60))

    def test_the_part_ends_at_the_end_keyframes_dts(self):
        packets = gop_packets()
        plan = cut.plan_part(packets, 0.0, 1.8, 0.5, 12.0, 30)
        self.assertIsNone(plan["reason"])
        self.assertEqual((plan["start_pts"], plan["end_pts"]), (0.0, 2.0))
        self.assertAlmostEqual(plan["t"], 2.0 - 2 / 30, delta=0.001)
        self.assertLess(plan["t"], 2.0 - 2 / 30, "the keyframe's own packet stays out of the part")

    def test_an_end_keyframe_decoded_before_the_start_is_not_a_candidate(self):
        """-ss 1.95 lands on the keyframe at 2.0 (dts 1.933): that keyframe would give -t < 0, and
        the next one (4.0) is 1.9 s from the end, past tolerance."""
        packets = gop_packets()
        plan = cut.plan_part(packets, 1.95, 2.1, 0.5, 12.0, 30)
        self.assertEqual(plan["start_pts"], 2.0)
        self.assertEqual(plan["reason"], "tolerance")
        plan = cut.plan_part(packets, 1.95, 3.9, 0.5, 12.0, 30)
        self.assertEqual(plan["end_pts"], 4.0)
        self.assertGreater(plan["t"], 0)
        # 2.0 is nearer 2.3, but the copy starts from it: the end is the keyframe after
        plan = cut.plan_part(packets, 1.95, 2.3, 1.8, 12.0, 30)
        self.assertEqual((plan["reason"], plan["end_pts"]), (None, 4.0))

    def test_a_start_just_before_the_end_keyframes_dts_is_not_cut(self):
        """Keyframes 5 ms apart: a start 0.05 ms before the next keyframe's dts lands on the one
        before, and -t to that dts would round to nothing."""
        packets = [(0.0, 0.0, True), (0.005, 0.005, True), (0.010, 0.010, False)]
        plan = cut.plan_part(packets, 0.00495, 0.005, -1, 1.0, 200)
        self.assertEqual(plan["reason"], "tolerance")

    def test_each_end_is_judged_on_its_own(self):
        """A start 0.4 s early and an end 0.4 s early used to cancel out in the part's length."""
        packets = gop_packets()
        self.assertEqual(cut.plan_part(packets, 2.4, 5.9, 0.3, 12.0, 30)["reason"], "tolerance")
        self.assertEqual(cut.plan_part(packets, 2.0, 5.6, 0.3, 12.0, 30)["reason"], "tolerance")
        self.assertIsNone(cut.plan_part(packets, 2.0, 5.8, 0.3, 12.0, 30)["reason"])

    def test_an_end_snaps_to_the_first_keyframe_at_or_after_it(self):
        """Never to an earlier one, which would drop requested frames: 2.4 is nearer 2.0 than 4.0,
        and the part still runs to 4.0, or re-encodes when 4.0 is past the tolerance."""
        packets = gop_packets()
        plan = cut.plan_part(packets, 0.0, 2.4, 2.0, 12.0, 30)
        self.assertEqual((plan["reason"], plan["end_pts"]), (None, 4.0))
        self.assertEqual(cut.plan_part(packets, 0.0, 2.4, 0.5, 12.0, 30)["reason"], "tolerance")
        self.assertEqual(cut.plan_part(packets, 0.0, 2.0, 0.5, 12.0, 30)["end_pts"], 2.0, "a keyframe at the end is the end")
        plan = cut.plan_part(packets, 0.0, 11.0, 0.5, 12.0, 30)
        self.assertEqual((plan["reason"], plan["end_pts"], plan["t"]), (None, None, 11.0), "no keyframe after it: as asked")

    def test_without_an_end_snap_only_the_start_is_judged(self):
        packets = gop_packets()
        plan = cut.plan_part(packets, 4.3, 5.1, 0.5, 12.0, 30, snap_end=False)
        self.assertEqual((plan["reason"], plan["start_pts"], plan["end_pts"], plan["t"]), (None, 4.0, None, 5.1 - 4.3))
        self.assertEqual(plan["end_bound"], 5.1)
        self.assertEqual(cut.plan_part(packets, 4.6, 5.1, 0.5, 12.0, 30, snap_end=False)["reason"], "tolerance")

    def test_reorders_is_true_only_when_a_frame_is_presented_before_one_decoded_ahead(self):
        self.assertFalse(cut.reorders(gop_packets()), "dts behind pts, but presented in decode order")
        ipbb = [(n / 30, (i - 1) / 30, n == 0) for i, n in enumerate((0, 3, 1, 2, 6, 4, 5))]
        self.assertTrue(cut.reorders(ipbb))
        self.assertFalse(cut.reorders([(None, 0.0, True), (0.1, 0.1, False)]))

    def test_reorders_is_judged_within_each_read_window(self):
        """Two windows of a no-B source: the second starts later, and an overlap a seek re-read is
        not a reorder either -- video_packets drops it -- but the order across a gap is not
        compared at all."""
        packets = cut._Packets([(1.0, 1.0, True), (1.1, 1.1, False), (0.5, 0.5, True), (0.6, 0.6, False)])
        packets.breaks = {1}
        self.assertFalse(cut.reorders(packets))
        self.assertTrue(cut.reorders(list(packets)))

    def test_only_a_later_edit_listed_part_starting_between_keyframes_hides_pre_roll(self):
        packets = gop_packets()
        plans = [cut.plan_part(packets, s, e, 0.5, 12.0, 30) for s, e in ((0.3, 2.0), (4.0, 6.0), (8.2, 10.0))]
        self.assertEqual(cut.hidden_preroll_start(packets, plans, True), 3, "the first part's pre-roll is not at a join")
        self.assertIsNone(cut.hidden_preroll_start(packets, plans, False), "make_zero parts show it")
        plans = [cut.plan_part(packets, s, e, 0.5, 12.0, 30) for s, e in ((0.3, 2.0), (4.0, 6.0))]
        self.assertIsNone(cut.hidden_preroll_start(packets, plans, True))

    def test_a_part_that_ends_with_the_video_is_cut_to_its_length(self):
        packets = gop_packets()
        plan = cut.plan_part(packets, 10.0, 12.0, 0.5, 12.0, 30)
        self.assertIsNone(plan["reason"])
        self.assertIsNone(plan["end_pts"])
        self.assertEqual(plan["t"], 2.0)

    def fake_ffprobe(self, keys, fps=30, length=600.0):
        """A run() that answers video_packets' ffprobe for a closed-GOP source with keyframes at
        `keys` (seconds): a -read_intervals window seeks to the keyframe at or before its start
        and reads up to its end. Returns (run, the intervals asked for)."""
        n_frames = int(length * fps)
        key_frames = {int(round(k * fps)) for k in keys}
        packets = [(n / fps, n / fps, n in key_frames) for n in range(n_frames)]
        asked = []

        def run(cmd, **kw):
            if "-read_intervals" not in cmd:
                asked.append(None)
                sel = packets
            else:
                lo, hi = cmd[cmd.index("-read_intervals") + 1].split("%")
                asked.append((lo, hi))
                first = 0
                if lo:
                    first = max(i for i, p in enumerate(packets) if p[2] and p[1] <= float(lo))
                sel = [p for p in packets[first:] if not hi or p[1] <= float(hi)]
            text = "\n".join(f"{p:.6f},{d:.6f},{'K_' if k else '__'}" for p, d, k in sel)
            return subprocess.CompletedProcess(cmd, 0, text, "")
        return run, asked

    def test_packets_are_read_in_windows_widened_until_the_plan_has_its_gops(self):
        """Keyframes every 30 s: around 100-102 the first window (+-10 s) holds the keyframe at
        90 but not the one after the end (120); x4 still not the GOP after it (150); x16 does.
        Nothing before the first window's start is read, and the result is cached."""
        run, asked = self.fake_ffprobe([k * 30.0 for k in range(20)])
        with mock.patch.object(cut, "run", run), mock.patch.object(cut, "file_origin", lambda src: 0.0), \
                mock.patch.dict(cut._PACKETS, clear=True):
            packets = cut.video_packets("long.mp4", [(100.0, 102.0)], 0.5, 600.0)
            self.assertEqual(asked, [("90.000000", "112.000000"), ("60.000000", "142.000000"),
                                     ("", "262.000000")])
            plan = cut.plan_part(packets, 100.0, 102.0, -1, 600.0, 30)
            self.assertEqual((plan["start_pts"], plan["end_pts"]), (90.0, 120.0))
            self.assertFalse(cut.gop_is_open(packets, plan["end_index"]))
            cut.video_packets("long.mp4", [(100.0, 102.0)], 0.5, 600.0)
            self.assertEqual(len(asked), 3, "cached on (source, windows)")

    def test_a_gop_longer_than_every_window_reads_the_whole_file(self):
        """Keyframes at 0 and 1000 s only: no widened window holds the GOP after the end keyframe,
        so the fourth widening is followed by one read of the whole file."""
        run, asked = self.fake_ffprobe([0.0, 1000.0], length=1200.0)
        with mock.patch.object(cut, "run", run), mock.patch.object(cut, "file_origin", lambda src: 0.0), \
                mock.patch.dict(cut._PACKETS, clear=True):
            packets = cut.video_packets("long.mp4", [(500.0, 502.0)], 0.5, 1200.0)
        self.assertEqual(len(asked), 5)
        self.assertIsNone(asked[-1], "no -read_intervals: the whole file")
        self.assertEqual(asked[0], ("490.000000", "512.000000"))
        self.assertEqual(len(packets), 1200 * 30)

    def test_the_first_window_never_seeks_and_windows_merge(self):
        self.assertEqual(cut.packet_windows([(3.0, 5.0), (20.0, 22.0), (50.0, 51.0)], 10.0, 120.0),
                         ((None, 32.0), (40.0, 61.0)))
        self.assertEqual(cut.packet_windows([(3.0, 5.0)], 10.0, 12.0), ((None, None),), "the whole file")
        self.assertEqual(cut.packet_windows([(100.0, 110.0)], 10.0, 115.0), ((90.0, None),), "to the end")

    def test_a_gop_cut_off_by_a_read_window_is_not_judged_closed(self):
        """A window that ends inside a GOP has not shown whether a leading picture follows: the
        next packet in the list is a later window's keyframe, not the end of this GOP."""
        packets = cut._Packets(gop_packets()[:70] + gop_packets()[180:250])
        packets.breaks = frozenset({69})
        self.assertTrue(cut.gop_is_open(packets, 60))
        self.assertFalse(cut.gop_is_open(packets, 70), "a GOP read whole is still judged")

    def test_the_expected_packets_are_the_sources_in_each_range(self):
        packets = gop_packets()
        self.assertEqual(cut.expected_packets(packets, [(0.0, 2.0), (4.0, 6.0), (10.0, None)]), 60 + 60 + 60)

    def test_an_exact_join_passes_the_check(self):
        pts = [n / 30 for n in range(180)]
        check = cut.check_join(pts, [60, 60, 60], 30, True, [1 / 30, 1 / 30])
        self.assertTrue(check["ok"])
        self.assertAlmostEqual(check["max_step_seconds"], 1 / 30, places=6)

    def test_bframe_packet_order_sorts_to_an_exact_join(self):
        # I P B B, as decoded: every P before the two B-frames it references
        pts = [n / 30 for i in range(0, 180, 3) for n in (i + 2, i, i + 1)]
        self.assertNotEqual(pts, sorted(pts))
        self.assertTrue(cut.check_join(pts, [180], 30, True)["ok"])

    def test_one_extra_packet_fails_the_check(self):
        pts = [n / 30 for n in range(180)] + [2.0]
        check = cut.check_join(pts, [60, 60, 60], 30, True, [1 / 30, 1 / 30])
        self.assertFalse(check["ok"])
        self.assertEqual((check["packets"], check["expected_packets"]), (181, 180))

    def test_one_missing_frame_fails_the_check(self):
        pts = [n / 30 for n in range(180) if n != 90]
        self.assertFalse(cut.check_join(pts, [60, 60, 60], 30, True, [1 / 30, 1 / 30])["ok"])

    def test_each_join_step_is_held_to_the_step_its_parts_predict(self):
        """The step at a join is what the parts predict (their container ends and picture starts),
        within a millisecond: 56.7 ms at 30 fps for an exact no-B-frame join passes, and a hole of
        one audio packet more fails, however long the audio packets are (#306 allowed a frame plus
        one audio frame, so a large PCM packet let a hole through). Steps inside a part are a
        frame."""
        join = 1 / 30 + 0.0133 + 0.0100
        exact = [n / 30 for n in range(54)] + [53 / 30 + join + n / 30 for n in range(60)]
        check = cut.check_join(exact, [54, 60], 30, True, [join])
        self.assertTrue(check["ok"])
        self.assertAlmostEqual(check["max_step_seconds"], join, places=6)
        hole = [n / 30 for n in range(54)] + [53 / 30 + join + 0.0213 + n / 30 for n in range(60)]
        self.assertFalse(cut.check_join(hole, [54, 60], 30, True, [join])["ok"])
        self.assertFalse(cut.check_join(exact, [54, 60], 30, True, [join + 0.0015])["ok"], "1 ms is the slack")
        self.assertTrue(cut.check_join(exact, [54, 60], 30, True, [join + 0.0009])["ok"])
        self.assertFalse(cut.check_join(exact, [54, 60], 30, True)["ok"], "unpredicted, a join step is held to 1.5 frames")
        inside = [n / 30 for n in range(54)] + [53 / 30 + 0.06 + n / 30 for n in range(60)]
        self.assertTrue(cut.check_join(inside, [54, 60], 30, True, [0.06])["ok"], "the premise: predicted at the join")
        self.assertFalse(cut.check_join(inside, [50, 64], 30, True, [1 / 30])["ok"], "a long step inside a part fails")

    def test_a_join_step_is_predicted_from_the_parts_containers_and_pictures(self):
        """(this part's container end - its last picture) + (the next part's first picture - its
        container start), read from each part's format and video packets."""
        docs = {"a": {"streams": [], "format": {"start_time": "0.000000", "duration": "1.813333"}},
                "b": {"streams": [], "format": {"start_time": "0.000000", "duration": "2.000000"}}}
        pts = {"a": [n / 30 for n in range(54)], "b": [0.01 + n / 30 for n in range(60)]}
        with mock.patch.object(cut, "_part_probe", docs.get), \
                mock.patch.object(cut, "stream_packet_times", lambda path, st, entry, limit=None: pts[path]):
            (step,) = cut.predicted_join_steps(["a", "b"])
        self.assertAlmostEqual(step, (1.813333 - 53 / 30) + 0.01, places=6)
        with mock.patch.object(cut, "_part_probe", lambda path: None), \
                mock.patch.object(cut, "stream_packet_times", lambda *a, **k: []):
            self.assertEqual(cut.predicted_join_steps(["a", "b", "c"]), [None, None])

    def test_a_checked_join_is_placed_under_the_outputs_lock(self):
        """The checked join is written beside the parts and placed afterwards; placing it must
        respect another run's lock on the output, as an ffmpeg write does."""
        with tempfile.TemporaryDirectory() as tmp:
            src, dst = os.path.join(tmp, "joined.mp4"), os.path.join(tmp, "out.mp4")
            Path(src).write_bytes(b"new")
            Path(dst).write_bytes(b"theirs")
            Path(tmp, ".out.mp4.ffskill-lock").write_text(str(os.getpid()))
            with mock.patch.object(cut.STATE, "overwrite", True), self.assertRaises(SystemExit):
                cut.place_output(src, dst)
            self.assertEqual(Path(dst).read_bytes(), b"theirs")

    def audio_join(self, drift, silent=False):
        """check_join_audio on a synthetic two-part join: part 1 is source 0-2 s, part 2 source 4-6 s
        placed at 2 s, its sound `drift` seconds late against its picture."""
        src_a = [(i * 0.02, "z" if silent else f"h{i}") for i in range(-50, 600)]
        out_a = ([(p, h) for p, h in src_a if 0 <= p < 2 - 1e-9]
                 + [(p - 2.0 + drift, h) for p, h in src_a if 4 - 1e-9 <= p < 6 - 1e-9])
        vpts = [n / 30 for n in range(120)]

        def hashes(path, lo=None, hi=None, **_):
            if path == "out.mp4":
                return out_a
            return [(p, h) for p, h in src_a if (lo is None or p >= lo) and (hi is None or p <= hi)]
        with mock.patch.object(cut, "audio_packet_hashes", hashes), mock.patch.object(cut, "file_origin", lambda src: 0.0), \
                mock.patch.object(cut, "stream_packet_times", lambda *a, **k: vpts):
            return cut.check_join_audio("src.mp4", "out.mp4", [0.0, 4.0], [60, 60])

    def test_the_audio_check_measures_each_parts_sound_against_its_picture(self):
        check = self.audio_join(0.016)
        self.assertEqual(check["audio_offset_ms"], [0.0, 16.0])
        self.assertEqual(check["audio_parts_checked"], 2)
        self.assertFalse(check["audio_ok"])
        self.assertTrue(self.audio_join(0.004)["audio_ok"], "within 5 ms")
        self.assertFalse(self.audio_join(-0.006)["audio_ok"], "early sound fails too")

    def test_a_part_whose_packets_repeat_is_unmeasured_not_failed(self):
        check = self.audio_join(0.05, silent=True)
        self.assertEqual(check["audio_offset_ms"], [None, None])
        self.assertEqual((check["audio_parts_checked"], check["audio_ok"]), (0, True))

    def test_a_checked_join_is_renamed_into_place_under_the_outputs_lock(self):
        """place_output(move=True) renames the hidden sibling the join was written to (no copy of
        the whole file) and still refuses while another run holds the output's lock."""
        with tempfile.TemporaryDirectory() as tmp:
            dst = os.path.join(tmp, "out.mp4")
            src = cut.sibling_temp(dst, "join")
            self.assertEqual(os.path.dirname(src), tmp)
            self.assertTrue(os.path.basename(src).startswith(".out.ffskill-join-") and src.endswith(".mp4"))
            Path(src).write_bytes(b"new")
            Path(dst).write_bytes(b"theirs")
            lock = Path(tmp, ".out.mp4.ffskill-lock")
            lock.write_text(str(os.getpid()))
            with mock.patch.object(cut.STATE, "overwrite", True), self.assertRaises(SystemExit):
                cut.place_output(src, dst, move=True)
            self.assertEqual(Path(dst).read_bytes(), b"theirs")
            lock.unlink()
            with mock.patch.object(cut.STATE, "overwrite", True), \
                    mock.patch("shutil.copyfile", side_effect=AssertionError("copied")), \
                    mock.patch("shutil.copyfileobj", side_effect=AssertionError("copied")):
                cut.place_output(src, dst, move=True)
            self.assertEqual(Path(dst).read_bytes(), b"new")
            self.assertFalse(os.path.exists(src))

    def test_without_constant_timing_only_the_count_is_checked(self):
        pts = [n / 30 + (0.5 if n >= 60 else 0) for n in range(120)]
        check = cut.check_join(pts, [60, 60], 30, False, [1 / 30])
        self.assertTrue(check["ok"])
        self.assertIsNone(check["max_step_seconds"])


class VfrGuardTests(unittest.TestCase):
    """cut.py's VFR guard on real files: the default average check, the measured timing under
    --vfr-guard sampled, the reasons, and --vfr-guard off."""

    @classmethod
    def setUpClass(cls):
        DIR.mkdir(parents=True, exist_ok=True)
        cls.fp = DIR / "vfr_false_positive.mp4"
        if not cls.fp.exists():
            # every frame 1/30 s apart, but the last one held 8x: the average rate drops to 29.3
            # against a nominal 30, the shape that tripped the old whole-file check
            base = DIR / "vfr_fp_base.mp4"
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=30:d=10", "-f", "lavfi", "-i", "sine=d=10",
               "-c:v", "libx264", "-bf", "0", "-g", "30", "-video_track_timescale", "600", "-c:a", "aac", base)
            sh("ffmpeg", "-y", "-v", "error", "-i", base, "-c", "copy", "-bsf:v",
               "setts=duration=if(eq(N\\,299)\\,DURATION*8\\,DURATION)", "-video_track_timescale", "600", cls.fp)
        cls.drop = DIR / "vfr_dropped.mp4"
        if not cls.drop.exists():
            # one frame in every ten dropped, the gaps kept: genuinely variable timing
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=30:d=10", "-f", "lavfi", "-i", "sine=d=10",
               "-vf", "select='not(eq(mod(n\\,10)\\,5))'", "-fps_mode", "vfr", "-c:v", "libx264", "-bf", "0", "-g", "30",
               "-c:a", "aac", cls.drop)
        cls.short = DIR / "vfr_short.mp4"
        if not cls.short.exists():
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=30:d=0.5", "-c:v", "libx264", "-bf", "0", cls.short)
        cls.late_drops = DIR / "vfr_late_drops.mp4"
        if not cls.late_drops.exists():
            # one keyframe for 20 s, frames dropped only after 14 s: every window seeks back to 0
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=30:d=20",
               "-vf", "select='not(gt(t\\,14)*eq(mod(n\\,10)\\,5))'", "-fps_mode", "vfr",
               "-c:v", "libx264", "-bf", "0", "-g", "1000", "-x264-params", "scenecut=0", cls.late_drops)
        cls.tone = DIR / "vfr_tone.wav"
        if not cls.tone.exists():
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=d=4", cls.tone)

    def test_an_average_rate_below_nominal_is_not_vfr(self):
        self.assertTrue(probe(str(self.fp))["video"]["variable_frame_rate_suspected"], "the premise: the old check trips")
        data = cut_json(self.fp, "--start", "0", "--duration", "2", "--vfr-guard", "sampled", "-o", DIR / "vfr_fp_cut.mp4")
        self.assertEqual((data["vfr_check"]["measured"], data["vfr_check"]["guard"]), ("sampled_cfr", "sampled"))
        self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []))

    def test_dropped_frames_force_a_reencode(self):
        data = cut_json(self.drop, "--start", "0", "--duration", "2", "--vfr-guard", "sampled", "-o", DIR / "vfr_drop_cut.mp4")
        self.assertEqual(data["vfr_check"]["measured"], "vfr")
        self.assertEqual(data["reencode_reason"], ["vfr"])
        self.assertTrue(data["reencoded"])
        self.assertEqual(data["precision"], "frame")

    def test_dropped_frames_late_in_a_long_gop_are_seen(self):
        """Each window reads from its own start, not from the keyframe the read seeks back to."""
        data = cut_json(self.late_drops, "--start", "0", "--duration", "2", "--vfr-guard", "sampled", "--dry-run",
                        "-o", DIR / "never_late.mp4")
        self.assertEqual(data["vfr_check"]["windows"], 3)
        self.assertEqual(data["vfr_check"]["measured"], "vfr")

    def test_vfr_guard_off_keeps_the_copy_and_says_so(self):
        data = cut_json(self.drop, "--start", "0", "--duration", "2", "--vfr-guard", "off", "--tolerance", "-1",
                        "-o", DIR / "vfr_drop_copy.mp4")
        self.assertEqual((data["vfr_check"]["measured"], data["vfr_check"]["guard"]), ("vfr", "off"))
        self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []))
        self.assertTrue(any("--vfr-guard off" in n for n in data["notes"]), data["notes"])

    def test_a_vfr_guard_off_join_is_checked_by_its_packet_count_only(self):
        """Variable timing has no step to hold a join to, so --vfr-guard off keeps the copy and the
        join check counts packets only."""
        data = cut_json(self.drop, "--segments", "0-2,4-6", "--vfr-guard", "off", "--tolerance", "-1",
                        "-o", DIR / "vfr_drop_join.mp4")
        self.assertEqual((data["mode"], data["reencode_reason"]), ("copy", []))
        self.assertIsNone(data["join_check"]["max_step_seconds"])
        self.assertTrue(data["join_check"]["ok"])
        self.assertEqual(data["join_check"]["packets"], data["join_check"]["expected_packets"])

    def test_too_few_frames_to_measure_reencodes(self):
        data = cut_json(self.short, "--start", "0", "--duration", "0.3", "--vfr-guard", "sampled",
                        "-o", DIR / "vfr_short_cut.mp4")
        self.assertEqual(data["vfr_check"]["measured"], "inconclusive")
        self.assertEqual(data["reencode_reason"], ["vfr_inconclusive"])
        self.assertEqual(data["precision"], "frame")

    def test_a_dry_run_measures_and_reports(self):
        data = cut_json(self.drop, "--start", "0", "--duration", "2", "--vfr-guard", "sampled", "--dry-run",
                        "-o", DIR / "never_vfr.mp4")
        self.assertEqual(data["vfr_check"]["measured"], "vfr")
        self.assertEqual(data["reencode_reason"], ["vfr"])

    def test_nothing_is_measured_when_nothing_would_copy(self):
        audio = cut_json(self.tone, "--start", "1", "--duration", "1", "-o", DIR / "vfr_tone_cut.wav")
        self.assertNotIn("vfr_check", audio)
        audio = cut_json(self.tone, "--start", "1", "--duration", "1", "--vfr-guard", "sampled", "-o", DIR / "vfr_tone_cut2.wav")
        self.assertNotIn("vfr_check", audio)
        accurate = cut_json(self.drop, "--start", "0", "--duration", "1", "--accurate", "--vfr-guard", "sampled",
                            "-o", DIR / "vfr_drop_acc.mp4")
        self.assertNotIn("vfr_check", accurate)
        self.assertEqual(accurate["reencode_reason"], ["requested"])


    # ---- --vfr-guard average: 2.5.1's guard (every 2.x release's default), with the sample reported

    def test_the_default_guard_is_sampled(self):
        """3.0.0: --vfr-guard defaults to sampled, so the suspected-but-constant source copies and a
        dropped-frame source re-encodes on the measured timing."""
        data = cut_json(self.fp, "--start", "0", "--duration", "2", "--dry-run", "-o", DIR / "vfr_fp_default_plan.mp4")
        self.assertEqual((data["vfr_check"]["measured"], data["vfr_check"]["guard"]), ("sampled_cfr", "sampled"))
        self.assertEqual(data["reencode_reason"], [])
        data = cut_json(self.drop, "--start", "0", "--duration", "2", "--dry-run", "-o", DIR / "never_vfr_default.mp4")
        self.assertEqual((data["vfr_check"]["measured"], data["vfr_check"]["guard"], data["reencode_reason"]),
                         ("vfr", "sampled", ["vfr"]))

    def test_a_short_constant_clip_copies_under_average(self):
        """2.5.1 copied it; the sampled guard re-encodes it (11 intervals, 20 needed to judge)."""
        self.assertFalse(probe(str(self.short))["video"]["variable_frame_rate_suspected"])
        data = cut_json(self.short, "--start", "0", "--duration", "0.3", "--vfr-guard", "average", "-o", DIR / "vfr_short_default.mp4")
        self.assertEqual((data["mode"], data["reencode_reason"], data["precision"]), ("copy", [], "packet"))
        self.assertNotIn("vfr_check", data, "the average check passed it, so nothing is sampled")

    def test_a_suspected_but_constant_source_reencodes_under_average_and_says_sampled_would_copy(self):
        """2.5.1 re-encoded it, and --vfr-guard average still does; the sample shows the timing is
        constant, and the note names the guard that would have copied it."""
        out = DIR / "vfr_fp_default.mp4"
        proc = script("cut.py", self.fp, "--start", "0", "--duration", "2", "--vfr-guard", "average", "-o", out, "--json")
        self.assertIn("variable-frame-rate", proc.stderr)
        data = json.loads(proc.stdout)
        self.assertEqual((data["mode"], data["reencode_reason"], data["precision"]), ("accurate", ["vfr"], "frame"))
        self.assertEqual((data["vfr_check"]["measured"], data["vfr_check"]["guard"]), ("sampled_cfr", "average"))
        self.assertTrue(any("--vfr-guard sampled" in n for n in data["notes"]), data["notes"])

    def test_a_dropped_frame_source_reencodes_under_average_without_the_note(self):
        data = cut_json(self.drop, "--start", "0", "--duration", "2", "--dry-run", "--vfr-guard", "average",
                        "-o", DIR / "never_vfr_average.mp4")
        self.assertEqual(data["reencode_reason"], ["vfr"])
        self.assertEqual((data["vfr_check"]["measured"], data["vfr_check"]["guard"]), ("vfr", "average"))
        self.assertFalse(any("--vfr-guard" in n for n in data["notes"]), data["notes"])

    def test_the_vfr_copy_flag_is_gone(self):
        """--vfr-copy never shipped: --vfr-guard off replaced it."""
        proc = script("cut.py", self.drop, "--vfr-copy", "--dry-run", "-o", DIR / "never_vfr_copy.mp4", expect_fail=True)
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("--vfr-copy", proc.stderr)

class ProbedStreamTests(unittest.TestCase):
    """A258 and its siblings: a tool that measured v:0 / a:0 (keyframes, start skew, the crop
    rectangle against the frame size) let FFmpeg's default selection choose what it wrote, which
    is the largest picture and the track with the most channels."""

    @classmethod
    def setUpClass(cls):
        DIR.mkdir(parents=True, exist_ok=True)
        cls.multi = make_multistream(DIR / "multi_streams.mkv")
        cls.multi_subs = make_multistream(DIR / "multi_streams_subs.mkv", subtitle=True)

    def assertProbedStreams(self, out):
        m = probe(str(out))
        self.assertEqual((m["video"]["width"], m["video"]["height"]), MULTI_PROBED["size"])
        self.assertEqual(m["stream_counts"], {"video": 1, "audio": 1})
        self.assertEqual(written_track(out), "a:0")

    def test_a_cut_writes_the_picture_and_sound_it_probed(self):
        # Matroska in, MP4 out: a Matroska output's copy of this x264 source lands past the
        # tolerance and re-encodes, and the stream copy is the path under test first
        for name, extra, copied in (("copy", [], True), ("accurate", ["--accurate"], False),
                                    ("segments", ["--segments", "0-1,2-3"], None),
                                    ("segments_accurate", ["--segments", "0-1,2-3", "--accurate"], False)):
            with self.subTest(name):
                out = DIR / f"multi_cut_{name}.mp4"
                span = [] if "--segments" in extra else ["--start", "1", "--end", "3"]
                d = cut_json(str(self.multi), *span, *extra, "-o", str(out), "--overwrite")
                self.assertEqual(d["status"], "completed")
                if copied is not None:
                    self.assertEqual(d["reencoded"], not copied, d.get("reencode_reason"))
                self.assertProbedStreams(out)
        out = DIR / "multi_cut.wav"
        cut_json(str(self.multi), "--start", "1", "--end", "3", "-o", str(out), "--overwrite")
        self.assertEqual(written_track(out), "a:0")

    def test_a_copy_of_several_streams_keeps_the_subtitle_track_the_container_holds(self):
        """With explicit maps the default selection's subtitle stream goes too, so a copy of a
        source with several tracks maps the first one where the container takes it as it is
        (mov_text into MP4) and reports it dropped where it does not (SubRip into MP4)."""
        mp4 = DIR / "multi_streams_subs.mp4"
        sh("ffmpeg", "-y", "-v", "error", "-i", self.multi_subs, "-map", "0", "-c", "copy", "-c:s", "mov_text", mp4)
        for src, holds in ((mp4, True), (self.multi_subs, False)):
            with self.subTest(source=src.suffix):
                out = DIR / f"multi_cut_subs{src.suffix}.mp4"
                d = cut_json(str(src), "--start", "1", "--end", "3", "-o", str(out), "--overwrite")
                self.assertFalse(d["reencoded"], d.get("reencode_reason"))
                self.assertProbedStreams(out)
                self.assertEqual(probe(str(out))["subtitle_streams"], int(holds))
                self.assertEqual(d["dropped_non_av_streams"], not holds)

    def test_crop_keeps_the_subtitle_of_a_one_picture_one_sound_file(self):
        """Explicit -map turns ffmpeg's default selection off, subtitles included: crop of an MKV
        with one picture, one sound and a text subtitle dropped the subtitle (#484 review). With
        one of each the default selection is kept, as before."""
        srt = DIR / "one_each.srt"
        srt.write_text("1\n00:00:00,000 --> 00:00:01,000\nhello\n", encoding="utf-8")
        src = DIR / "one_each.mkv"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=2",
           "-f", "lavfi", "-i", "sine=d=2", "-i", srt, "-map", "0", "-map", "1", "-map", "2",
           "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-c:s", "srt", src)
        out = DIR / "one_each_crop.mkv"
        script("crop.py", src, "--x", "0", "--y", "0", "--width", "80", "--height", "60", "-o", out, "--overwrite")
        self.assertEqual(probe(str(out))["subtitle_streams"], 1)

    def test_crop_of_several_tracks_carries_the_subtitle_in_the_output_format(self):
        """With several audio tracks the streams are mapped explicitly, the subtitle with them:
        into MP4 it must be converted (mov_text), since FFmpeg 6.1 has no default MP4 subtitle
        encoder ("Encoder not found" before the -c:s, #484 review)."""
        srt = DIR / "several.srt"
        srt.write_text("1\n00:00:00,000 --> 00:00:01,000\nhello\n", encoding="utf-8")
        src = DIR / "several.mkv"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=2",
           "-f", "lavfi", "-i", "sine=d=2", "-f", "lavfi", "-i", "sine=d=2:f=880", "-i", srt,
           "-map", "0", "-map", "1", "-map", "2", "-map", "3",
           "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-c:s", "srt", src)
        for ext, codec in ((".mp4", "mov_text"), (".mkv", "subrip")):
            with self.subTest(ext=ext):
                out = DIR / f"several_crop{ext}"
                script("crop.py", src, "--x", "0", "--y", "0", "--width", "80", "--height", "60", "-o", out, "--overwrite")
                codecs = sh("ffprobe", "-v", "error", "-select_streams", "s", "-show_entries", "stream=codec_name",
                            "-of", "csv=p=0", out).stdout.split()
                self.assertEqual(codecs, [codec])

    def test_a_picture_edit_that_keeps_the_timeline_keeps_the_subtitle_track(self):
        """#520: a re-encode of the picture that moves no frame kept or dropped the source's
        subtitle track depending on the tool. fit.py and color.py kept an MP4's mov_text track;
        crop.py and stabilize.py left it to the default stream selection, which in FFmpeg 6.1 has
        no MP4 subtitle encoder, and dropped it (a note said so). Every such tool now keeps it
        through run_keeping_subtitles(), converted where the container takes text in another
        format (SubRip in Matroska), and reports dropped_non_av_streams: false."""
        srt = DIR / "keep_sub.srt"
        srt.write_text("1\n00:00:00,500 --> 00:00:01,500\nhello\n", encoding="utf-8")
        src = DIR / "keep_sub.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=2",
           "-f", "lavfi", "-i", "sine=d=2", "-i", srt, "-map", "0", "-map", "1", "-map", "2",
           "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-c:s", "mov_text", src)
        self.assertEqual([s.get("codec") for s in probe(str(src))["subtitle_stream_details"]], ["mov_text"], "fixture")
        tools = [("crop", ["--x", "0", "--y", "0", "--width", "80", "--height", "60"]),
                 ("fit", ["--aspect", "1:1", "--fit", "crop"]), ("color", ["--correct"]), ("denoise", [])]
        if "vidstabdetect" in sh("ffmpeg", "-hide_banner", "-filters").stdout:
            tools.append(("stabilize", []))
        for name, args in tools:
            for ext, codec in ((".mp4", "mov_text"), (".mkv", "subrip")):
                with self.subTest(tool=name, ext=ext):
                    out = DIR / f"keep_sub_{name}{ext}"
                    doc = json.loads(script(f"{name}.py", src, *args, "--fast", "-o", out, "--overwrite", "--json").stdout)
                    self.assertIs(doc["dropped_non_av_streams"], False)
                    self.assertNotIn("subtitles", (doc.get("source_carry") or {}).get("dropped") or [])
                    codecs = sh("ffprobe", "-v", "error", "-select_streams", "s", "-show_entries", "stream=codec_name",
                                "-of", "csv=p=0", out).stdout.split()
                    self.assertEqual(codecs, [codec])

    def test_a_refused_data_stream_does_not_cost_the_subtitles_beside_it(self):
        """#539: run_keeping_subtitles() retried without every subtitle and data stream when any of
        them failed the first attempt, so a source with a text track and a data stream the
        container refuses lost the track too: an MP4 with a mov_text track and a start timecode
        (tmcd) written to Matroska, which takes no data stream, and on FFmpeg 6.1.1 to MP4 as well
        (a copied tmcd track is refused there). The helper now drops the data stream alone first,
        as export.py's ladder does, in every tool that uses it (crop, color, denoise and loudness
        here)."""
        srt = DIR / "sub_tc.srt"
        srt.write_text("1\n00:00:00,500 --> 00:00:01,500\nkept cue\n", encoding="utf-8")
        src = DIR / "sub_tc.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=2",
           "-f", "lavfi", "-i", "sine=d=2", "-i", srt, "-map", "0", "-map", "1", "-map", "2",
           "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-c:s", "mov_text",
           "-timecode", "01:00:00:00", src)
        kinds = sh("ffprobe", "-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0", src).stdout.split()
        # how many data tracks the muxer writes beside the timecode depends on the FFmpeg version
        # (two on 9.0.2): the test needs one text track and a data stream, not a count
        self.assertEqual(kinds.count("subtitle"), 1, "fixture: one text track")
        self.assertGreaterEqual(kinds.count("data"), 1, "fixture: a timecode (tmcd) data track")
        tools = [("crop", ["--x", "0", "--y", "0", "--width", "80", "--height", "60"]), ("color", ["--correct"]),
                 ("denoise", []), ("loudness", [])]
        for name, args in tools:
            for ext, codec in ((".mp4", "mov_text"), (".mkv", "subrip")):
                with self.subTest(tool=name, ext=ext):
                    out = DIR / f"sub_tc_{name}{ext}"
                    fast = [] if name == "loudness" else ["--fast"]
                    doc = json.loads(script(f"{name}.py", src, *args, *fast, "-o", out, "--overwrite", "--json").stdout)
                    codecs = sh("ffprobe", "-v", "error", "-select_streams", "s", "-show_entries", "stream=codec_name",
                                "-of", "csv=p=0", out).stdout.split()
                    self.assertEqual(codecs, [codec], doc.get("diagnostics"))
                    text = sh("ffmpeg", "-v", "error", "-i", out, "-map", "0:s:0", "-f", "srt", "-").stdout
                    self.assertIn("kept cue", text)
                    self.assertNotIn("subtitles", (doc.get("source_carry") or {}).get("dropped") or [])
                    written = sh("ffprobe", "-v", "error", "-select_streams", "d", "-show_entries", "stream=index",
                                 "-of", "csv=p=0", out).stdout.split()
                    # what the result says is what the file holds: no data stream is in a Matroska
                    # file, and an MP4 holds the source's (copied, or the muxer's own timecode track)
                    # or fewer, which is then said
                    self.assertEqual(doc["dropped_non_av_streams"], len(written) < kinds.count("data"),
                                     doc.get("diagnostics"))
                    if ext == ".mkv":
                        self.assertEqual(written, [])
                    for fb in [f for f in (doc.get("diagnostics") or {}).get("fallbacks") or []
                               if f["code"] == "non_av_streams_dropped"]:
                        self.assertEqual(fb["dropped"], ["data"], "only the data stream is retried away")

    def test_crop_and_stabilize_write_the_picture_they_measured(self):
        out = DIR / "multi_crop.mp4"
        script("crop.py", self.multi, "--x", "0", "--y", "0", "--width", "80", "--height", "60", "-o", out, "--overwrite")
        self.assertEqual(written_track(out), "a:0")
        # the probed picture is testsrc2, not the red one: its first frame is not uniformly red
        # (read through -i: a path inside movie= needs filtergraph escaping, a drive colon on Windows)
        yuv = subprocess.run(["ffmpeg", "-v", "error", "-i", str(out), "-frames:v", "1", "-vf",
                              "scale=1:1:flags=area,format=yuv444p", "-f", "rawvideo", "-"],
                             stdout=subprocess.PIPE, check=True).stdout
        self.assertLess(yuv[2], 200, "the frame's average V is the red picture's")
        if "vidstabdetect" in sh("ffmpeg", "-hide_banner", "-filters").stdout:
            out = DIR / "multi_stab.mp4"
            script("stabilize.py", self.multi, "-o", out, "--overwrite")
            self.assertProbedStreams(out)



class DroppedAudioTrackTests(unittest.TestCase):
    """#397: cut writes one audio track, on a stream copy as on a re-encode; a source with more
    says how many did not come along instead of passing as if nothing was lost."""

    @classmethod
    def setUpClass(cls):
        DIR.mkdir(parents=True, exist_ok=True)
        cls.two = DIR / "two_audio.mov"
        if not cls.two.exists():
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s={W}x{H}:r={FPS}:d=6",
               "-f", "lavfi", "-i", "sine=f=440:d=6", "-f", "lavfi", "-i", "sine=f=880:d=6",
               "-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-g", str(FPS), "-c:a", "aac", cls.two)

    def test_a_stream_copy_and_a_re_encode_both_report_the_track_left_out(self):
        for extra in ([], ["--accurate"]):
            with self.subTest(extra=extra):
                out = DIR / ("two_part%s.mov" % ("_acc" if extra else ""))
                d = cut_json(str(self.two), "--start", "1", "--end", "4", *extra, "-o", str(out), "--overwrite")
                self.assertEqual(d["status"], "completed")
                self.assertEqual(d["reencoded"], bool(extra), d.get("mode"))
                self.assertEqual(d["dropped_audio_streams"], 1)
                self.assertIn("audio_tracks_dropped", [w["code"] for w in d["diagnostics"]["warnings"]])
                self.assertTrue(any("2 audio tracks" in n for n in d["notes"]), d["notes"])
                self.assertEqual(len(probe(str(out))["audio_streams"]), 1)

    def test_every_writing_tool_reports_the_tracks_it_left_out(self):
        """The one-track rule is every tool's, so the report is emit()'s, not only cut.py's."""
        d = json.loads(script("fit.py", str(self.two), "--height", "18", "-o", str(DIR / "two_fit.mov"),
                              "--overwrite", "--json").stdout)
        self.assertEqual([w["code"] for w in d["diagnostics"]["warnings"]].count("audio_tracks_dropped"), 1)
        self.assertTrue(any("2 audio tracks" in n for n in d["notes"]), d["notes"])
        # told to drop the sound: nothing was left out by surprise
        d = json.loads(script("proxy.py", str(self.two), "--no-audio", "-o", str(DIR / "two_proxy.mp4"),
                              "--overwrite", "--json").stdout)
        self.assertNotIn("audio_tracks_dropped", [w["code"] for w in (d.get("diagnostics") or {}).get("warnings", [])])

    def test_a_tool_that_picks_among_sources_with_sound_reports_nothing(self):
        """CodeRabbit on #405: grid.py takes the sound of --audio-from only, so the first input's
        track count says nothing about what this output left out."""
        one = DIR / "one_audio_grid.mp4"
        sh("ffmpeg", "-y", "-v", "error", "-i", str(self.two), "-map", "0:v", "-map", "0:a:0", "-c", "copy", one)
        d = json.loads(script("grid.py", str(self.two), str(one), "--cols", "2", "--rows", "1", "--label", "none",
                              "--audio-from", "1", "-o", str(DIR / "two_grid.mp4"), "--overwrite", "--json").stdout)
        self.assertNotIn("audio_tracks_dropped", [w["code"] for w in (d.get("diagnostics") or {}).get("warnings", [])])

    def test_a_single_track_source_reports_nothing(self):
        src = DIR / "one_audio.mp4"
        sh("ffmpeg", "-y", "-v", "error", "-i", str(self.two), "-map", "0:v", "-map", "0:a:0", "-c", "copy", src)
        d = cut_json(str(src), "--start", "1", "--end", "4", "-o", str(DIR / "one_part.mp4"), "--overwrite")
        self.assertEqual(d["dropped_audio_streams"], 0)
        self.assertNotIn("audio_tracks_dropped", [w["code"] for w in (d.get("diagnostics") or {}).get("warnings", [])])


class DryRunOutputTests(unittest.TestCase):
    """#403: a dry run wrote nothing, so what is at the output path is not its result. With a file
    already there (--overwrite), probe(role="output") read that file, and cut.py reported its
    length as `output_duration` (0.0 without one; the contract says null)."""

    @classmethod
    def setUpClass(cls):
        DIR.mkdir(parents=True, exist_ok=True)
        cls.src = DIR / "dry_out_src.mp4"
        if not cls.src.exists():
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s={W}x{H}:r={FPS}:d=6", "-f", "lavfi", "-i", "sine=f=440:d=6",
               "-c:v", "libx264", "-g", str(FPS), "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", cls.src)

    def test_a_dry_run_does_not_report_the_file_already_at_the_output_path(self):
        for label, existing in (("no file there", False), ("an earlier run's file there", True)):
            with self.subTest(case=label):
                out = DIR / f"dry_out_{int(existing)}.mp4"
                out.unlink(missing_ok=True)
                if existing:
                    shutil.copy(self.src, out)  # 6 s, where the plan below is 2 s
                before = out.read_bytes() if existing else None
                d = json.loads(script("cut.py", self.src, "--start", "1", "--end", "3", "-o", out, "--overwrite", "--dry-run", "--json").stdout)
                self.assertTrue(d["dry_run"])
                self.assertIsNone(d["output_duration"])
                self.assertIsNone(d["duration_delta_seconds"])
                self.assertEqual(d["expected_duration"], 2.0)
                self.assertEqual(out.read_bytes() if existing else None, before, "a dry run writes nothing")

    def test_a_planned_copy_says_a_real_run_may_re_encode_it(self):
        """#510: the dry run planned `mode: copy` for a cut the real run re-encodes because its copy
        lands past --tolerance; the dry run reads no packets for one segment, so it cannot place the
        copy. The plan now names what a real run may still re-encode it for, and a real run's
        reason is one of those; a plan that already re-encodes names nothing."""
        src = DIR / "dry_gop_src.mp4"
        if not src.exists():  # one keyframe every 10 s: a copy from 4 s starts at 0
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s={W}x{H}:r={FPS}:d=12", "-f", "lavfi", "-i",
               "sine=f=440:d=12", "-c:v", "libx264", "-g", "300", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", src)
        out = DIR / "dry_gop.mkv"
        cases = (  # extra flags, the plan's mode, what it may still become, tolerance named
            ([], "copy", True),
            (["--tolerance", "-1"], "copy", False),
            (["--accurate"], "accurate", False),
        )
        for extra, mode, tolerance in cases:
            with self.subTest(flags=extra):
                out.unlink(missing_ok=True)
                plan = json.loads(script("cut.py", src, "--start", "4", "--end", "8", "-o", out, *extra, "--dry-run", "--json").stdout)
                self.assertEqual(plan["mode"], mode)
                possible = plan["possible_reencode_reason"]
                self.assertEqual("tolerance" in possible, tolerance, possible)
                self.assertEqual(bool(possible), mode == "copy", possible)
                said = [n for n in plan["notes"] if n.startswith("planned as a stream copy")]
                self.assertEqual(len(said), int(mode == "copy"), plan["notes"])
                if tolerance:
                    self.assertIn("--tolerance", said[0])
                real = json.loads(script("cut.py", src, "--start", "4", "--end", "8", "-o", out, *extra, "--json").stdout)
                self.assertEqual(real["possible_reencode_reason"], [])
                if mode == "copy":
                    # what the real run did is either the planned copy or one of the named reasons
                    self.assertTrue(set(real["reencode_reason"]) <= set(possible), (real["reencode_reason"], possible))
                if tolerance:
                    self.assertEqual((real["mode"], real["reencode_reason"]), ("hybrid", ["tolerance"]))
        out.unlink(missing_ok=True)
        # review of #537: an audio-only copy is judged by its written length too, and its plan left
        # tolerance out (it returned before the dry run's note of what is still unjudged)
        m4a = DIR / "dry_gop.m4a"
        for dry in (True, False):
            m4a.unlink(missing_ok=True)
            doc = json.loads(script("cut.py", src, "--start", "4", "--end", "8", "--tolerance", "0", "-o", m4a, "--json",
                                    *(["--dry-run"] if dry else [])).stdout)
            if dry:
                self.assertEqual(doc["mode"], "copy")
                self.assertIn("tolerance", doc["possible_reencode_reason"])
            else:
                self.assertEqual((doc["mode"], doc["reencode_reason"]), ("hybrid", ["tolerance"]))
        m4a.unlink(missing_ok=True)

    def test_probe_of_an_output_under_dry_run_is_the_stub_whether_or_not_a_file_is_there(self):
        import _common
        from _common import STATE
        self.assertFalse(STATE.dry_run)
        real = _common.probe(str(self.src), role="output")
        self.assertGreater(real["duration"], 5)
        STATE.dry_run = True
        try:
            planned = _common.probe(str(self.src), role="output")
            self.assertEqual((planned.get("dry_run"), planned["duration"], planned["video"]["width"]), (True, 0.0, 0))
            # an input is still read under --dry-run: a plan measures what it is given
            self.assertGreater(_common.probe(str(self.src))["duration"], 5)
        finally:
            STATE.dry_run = False


class CopySpanTests(unittest.TestCase):
    """#620: a stream copy is verified against the span its source's keyframes allow, not against a
    tolerance, and the result says where it landed. GOP 12 at 25 fps puts keyframes every 0.48 s
    (0.96, 1.44, ...), so a start of 1.4 snaps to 0.96 and a start of 1.0 to 0.96 too."""

    @classmethod
    def setUpClass(cls):
        DIR.mkdir(parents=True, exist_ok=True)
        cls.src = DIR / "span_gop12_25.mp4"
        if not cls.src.exists():
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x240:r=25:d=10",
               "-f", "lavfi", "-i", "sine=f=440:d=10", "-c:v", "libx264", "-g", "12", "-keyint_min", "12",
               "-sc_threshold", "0", "-bf", "0", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", cls.src)

    @staticmethod
    def step(doc):
        return next(s for s in doc["verification"] if s["step"] == "copy_span")

    def test_a_copy_reports_where_it_landed_and_is_verified_against_that_span(self):
        out = DIR / "span_single.mp4"
        doc = cut_json(self.src, "--start", "1.4", "--end", "5.3", "--no-edit-list", "-o", out, "--overwrite")
        self.assertEqual((doc["mode"], doc["requested_start"], doc["requested_end"]), ("copy", 1.4, 5.3))
        (lo, hi), = doc["snapped_segments"]
        self.assertAlmostEqual(lo, 0.96, places=3)  # the keyframe before 1.4
        self.assertAlmostEqual(hi, 5.3, places=3)
        step = self.step(doc)
        self.assertEqual((step["ok"], step["provenance"]), (True, "input_premeasurement"))
        self.assertAlmostEqual(step["expected"], hi - lo, places=3)
        self.assertTrue(doc["verified"])
        # against the written file: its frames span the snapped window, a frame's step to spare
        pts = sorted(frame_pts(out))
        self.assertLessEqual(abs((pts[-1] + 0.04 - pts[0]) - (hi - lo)), 0.04 + 1e-6)
        # 0.44 s from the request: more than COPY_DRIFT_WARN, so --accurate is suggested
        warned = [w for w in doc["diagnostics"]["warnings"] if w["code"] == "copy_drift_large"]
        self.assertEqual(len(warned), 1, doc.get("diagnostics"))
        self.assertAlmostEqual(warned[0]["seconds"], 0.44, places=2)
        self.assertIn("--accurate", warned[0]["message"])

    def test_a_copy_that_lands_where_asked_says_so_and_does_not_warn(self):
        doc = cut_json(self.src, "--start", "1.0", "--end", "4.0", "-o", DIR / "span_edit_list.mp4", "--overwrite")
        self.assertTrue(doc["edit_list"])
        self.assertEqual(doc["snapped_segments"], [[1.0, 4.0]])
        self.assertTrue(doc["verified"])
        self.assertNotIn("copy_drift_large", [w["code"] for w in (doc.get("diagnostics") or {}).get("warnings", [])])

    def test_a_segments_copy_is_judged_by_its_snapped_parts_not_by_the_tolerance(self):
        out = DIR / "span_segments.mp4"
        doc = cut_json(self.src, "--segments", "1.0-4.0,6.0-8.0", "-o", out, "--overwrite")
        self.assertEqual(doc["mode"], "copy")
        self.assertEqual([[round(i, 2), round(o, 2)] for i, o in doc["snapped_segments"]], [[0.96, 4.0], [5.76, 8.0]])
        step = self.step(doc)
        # the older step still bounds the total against the request (--tolerance, user_specified)
        total = next(s for s in doc["verification"] if s["step"] == "cut_total_duration")
        self.assertEqual((total["ok"], total["provenance"], total["expected"]), (True, "user_specified", 5.0))
        # 3.04 + 2.24 s of picture: the parts' keyframe spans, not the 5.0 s asked for
        self.assertAlmostEqual(step["expected"], 5.28, places=3)
        self.assertEqual((step["ok"], step["provenance"]), (True, "input_premeasurement"))
        self.assertLess(step["tolerance"], 0.2, "derived from the frame time, not --tolerance's 0.5")
        self.assertEqual(len(frame_pts(out)), 132)  # the frames the keyframes allow

    def test_a_written_file_that_misses_the_snapped_span_is_not_verified(self):
        """The copy is cut for half the length its keyframes allow (the copy command's -t halved
        under --tolerance -1, which keeps what lands): the file is valid, but not the one planned."""
        mock_short = (
            "import sys\n"
            "sys.path.insert(0, sys.argv[1])\n"
            "import cut\n"
            "real = cut.run\n"
            "def run(cmd, *a, **k):\n"
            "    cmd = [str(c) for c in cmd]\n"
            "    if '-t' in cmd and '-c' in cmd and cmd[cmd.index('-c') + 1] == 'copy':\n"
            "        i = cmd.index('-t')\n"
            "        cmd[i + 1] = '%.6f' % (float(cmd[i + 1]) / 2)\n"
            "    return real(cmd, *a, **k)\n"
            "cut.run = run\n"
            "sys.argv = ['cut.py'] + sys.argv[2:]\n"
            "sys.exit(cut.main())\n")
        out = DIR / "span_short.mp4"
        proc = sh(sys.executable, "-c", mock_short, SCRIPTS, self.src, "--start", "1.0", "--end", "5.0",
                  "--tolerance", "-1", "-o", out, "--overwrite", "--json")
        doc = json.loads(proc.stdout)
        self.assertEqual((doc["mode"], doc["status"]), ("copy", "completed"))
        step = self.step(doc)
        self.assertFalse(step["ok"])
        self.assertAlmostEqual(step["expected"], 4.0, places=3)
        self.assertLess(step["measured"], 2.2)
        self.assertEqual(step["attribution"], "unresolved")
        self.assertFalse(doc["verified"])
        self.assertTrue(any("--accurate" in n for n in doc["notes"]))
        # the file on disk is what the step measured
        self.assertLess(probe(str(out))["video"]["duration"], 2.2)

    def test_an_accurate_cut_has_no_snap_to_report(self):
        doc = cut_json(self.src, "--start", "1.4", "--end", "5.3", "--accurate", "-o", DIR / "span_accurate.mp4", "--overwrite")
        self.assertIsNone(doc["snapped_segments"])
        self.assertNotIn("copy_span", [s["step"] for s in doc["verification"]])


if __name__ == "__main__":
    unittest.main(verbosity=2)
