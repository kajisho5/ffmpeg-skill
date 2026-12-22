#!/usr/bin/env python3
"""End-to-end tests for audio, loudness and waveform.

    python3 tests/test_audio.py       # this group alone
    python3 tests/test_all.py            # every group
"""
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

from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from _fixtures import (MULTI_PROBED, MediaFixtures, OUT, SCRIPTS, _is_faststart, frame_rgb, integrated_lufs,  # noqa: E402
                       make_multistream, script, sh, written_track)
from _common import probe  # noqa: E402
from _common.runner import riff_wave_args  # noqa: E402
from _common.bands import GRIDS  # noqa: E402
from _common.decision import AUDIO_CODECS, KEEP_TOP_BAND  # noqa: E402


class AudioTests(MediaFixtures):
    """Audio, loudness and waveform."""

    # ---------------------------------------------------------------- waveform
    def test_voice_with_denoise_denoises_at_the_strength_asked(self):
        """Audit A136: --voice light --denoise dropped the denoise, and --denoise-strength was not
        read under any --voice (medium and strong kept their own nf=-25)."""
        def chain(*flags):
            doc = json.loads(script("audio.py", self.src, *flags, "-o", OUT / "voice_denoise.mp4", "--dry-run",
                                    "--json").stdout)
            last = doc["commands"][-1]
            return last if isinstance(last, str) else " ".join(map(str, last))
        self.assertIn("highpass=f=80,afftdn=nf=-25:tn=1,", chain("--voice", "light", "--denoise"))
        self.assertIn("highpass=f=80,afftdn=nf=-40:tn=1,", chain("--voice", "light", "--denoise", "--denoise-strength", "40"))
        for level in ("medium", "strong"):
            with self.subTest(level):
                strong = chain("--voice", level, "--denoise", "--denoise-strength", "40")
                self.assertIn("afftdn=nf=-40:tn=1", strong)
                self.assertEqual(strong.count("afftdn="), 1, "one denoise stage, at the strength asked")
        # without --denoise, and with it at the default strength, the chains --voice always wrote
        self.assertNotIn("afftdn", chain("--voice", "light"))
        self.assertEqual(chain("--voice", "medium", "--denoise"), chain("--voice", "medium"))

    def test_selected_channel_stereo_keeps_equal_power_on_both_sides(self):
        import struct
        import wave

        rate = 48000
        tone = [round(8000 * math.sin(2 * math.pi * 440 * n / rate)) for n in range(rate)]
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            for channel in (0, 1):
                with self.subTest(channel=channel):
                    src = Path(tmp) / f"good_{channel}.wav"
                    out = Path(tmp) / f"dual_{channel}.wav"
                    with wave.open(str(src), "wb") as wav:
                        wav.setparams((2, 2, rate, 0, "NONE", "not compressed"))
                        pairs = ((value, 0) if channel == 0 else (0, value) for value in tone)
                        wav.writeframes(b"".join(struct.pack("<hh", *pair) for pair in pairs))
                    doc = json.loads(script("audio.py", src, "--channel", str(channel), "--stereo",
                                            "-o", out, "--json").stdout)
                    self.assertTrue(doc["verified"])
                    stream = probe(str(out))["audio"]
                    self.assertEqual((stream["channels"], int(stream["sample_rate"])), (2, rate))
                    raw = subprocess.check_output(["ffmpeg", "-v", "error", "-i", str(out),
                                                   "-c:a", "pcm_s16le", "-f", "s16le", "-"])
                    self.assertEqual(len(raw), 4 * len(tone))
                    for sample, (left, right) in zip(tone, struct.iter_unpack("<hh", raw)):
                        self.assertEqual(left, right)
                        self.assertAlmostEqual(left, sample / math.sqrt(2), delta=1)

    def test_waveform_style_default(self):
        out = OUT / "waveform1.mp4"
        script("waveform.py", self.src, "--width", "640", "--height", "360", "-o", out)
        m = probe(str(out))
        self.assertEqual((m["video"]["width"], m["video"]["height"]), (640, 360))
        self.assertIsNotNone(m["audio"])
        self.assertClose(m["duration"], 12.0, 0.3)

    def test_waveform_stills_mark_the_requested_clock_and_verify_each_png(self):
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            root = Path(tmp)
            source = root / "step.wav"
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i",
               r"aevalsrc=0.4*sin(2*PI*230*t)*if(lt(t\,2)\,0.2\,0.85):s=48000:d=4", source)
            output = root / "points.png"
            flags = ("--at", "0", "--at", "2", "--at", "4", "--window", "2", "--width", "480",
                     "--height", "160", "-o", output, "--json")
            dry = json.loads(script("waveform.py", source, *flags, "--dry-run").stdout)
            self.assertFalse(dry["verified"])
            self.assertNotIn("waveforms", dry)
            self.assertFalse(any(root.glob("*.png")))
            doc = json.loads(script("waveform.py", source, *flags).stdout)
            self.assertTrue(doc["verified"], doc["verification"])
            self.assertEqual(doc["waveforms"], dry["planned_waveforms"])
            self.assertEqual([Path(p).name for p in doc["outputs"]],
                             ["points_01.png", "points_02.png", "points_03.png"])
            self.assertEqual([(r["start"], r["end"]) for r in doc["waveforms"]], [(0, 1), (1, 3), (3, 4)])
            self.assertEqual(sum(s["step"] == "waveform_image" and s["ok"] for s in doc["verification"]), 3)
            middle = doc["waveforms"][1]
            x = middle["marker_x"]
            self.assertEqual(x, 240)
            red, green, blue = frame_rgb(middle["output"], 0, x, 55)
            self.assertTrue(red > 240 and 145 < green < 190 and 45 < blue < 90)
            self.assertLess(frame_rgb(middle["output"], 0, 180, 87)[1], 20)
            self.assertGreater(frame_rgb(middle["output"], 0, 300, 87)[1], 200)
            for last in ("5", "2"):
                stem = root / f"check_{last}.png"
                protected = root / "check_2_02.png"
                if last == "2":
                    protected.write_bytes(b"keep me")
                proc = sh(sys.executable, SCRIPTS / "waveform.py", source, "--at", "1", "--at", last,
                          "-o", stem, "--json", expect_fail=True)
                error = json.loads(proc.stdout)["error"]
                if last == "2":
                    self.assertEqual(error["reason"], "output_exists")
                    self.assertEqual(protected.read_bytes(), b"keep me")
                else:
                    self.assertIn("outside the input", error["message"])
                self.assertFalse((root / f"check_{last}_01.png").exists())

    def test_waveform_still_marker_aligns_with_nondisible_sample_bins(self):
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            root = Path(tmp)
            source = root / "step.wav"
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i",
               r"aevalsrc=0.8*between(t\,2\,2.005):s=44100:d=4", source)
            output = root / "marker.png"
            result = json.loads(script("waveform.py", source, "--at", "2", "--window", "2",
                                       "--height", "160", "-o", output, "--json").stdout)
            marker = result["waveforms"][0]["marker_x"]
            self.assertEqual(marker, 980)
            self.assertGreater(frame_rgb(output, 0, marker + 3, 87)[1], 200)
            self.assertLess(frame_rgb(output, 0, marker - 3, 87)[1], 20)

    def test_waveform_still_refuses_a_video_only_flag_by_name(self):
        """--at draws PNGs: --fps, --silence-threshold, --quality and the other video-output flags
        were accepted and ignored; each is refused by name, and --color, which the PNG draws, is not."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            source = Path(tmp) / "tone.wav"
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=f=440:d=3", source)
            for flags, name in ((("--fps", "60"), "--fps"), (("--silence-threshold", "-30"), "--silence-threshold"),
                                (("--quality", "10"), "--quality"), (("--fast",), "--fast"),
                                (("--platform", "tiktok"), "--platform"), (("--style", "spectrum"), "--style")):
                proc = script("waveform.py", source, "--at", "1", *flags, "-o", Path(tmp) / "w.png", "--json",
                              expect_fail=True)
                self.assertIn(f"{name} only applies to the video output", json.loads(proc.stdout)["error"]["message"])
                self.assertFalse((Path(tmp) / "w.png").exists())
            both = json.loads(script("waveform.py", source, "--at", "1", "--platform", "tiktok", "--title", "Hi", "-o", Path(tmp) / "w.png",
                                     "--json", expect_fail=True).stdout)["error"]["message"]
            self.assertIn("--title, --platform only apply to the video output", both)
            done = json.loads(script("waveform.py", source, "--at", "1", "--color", "red", "-o", Path(tmp) / "w.png",
                                     "--json").stdout)
            self.assertEqual(done["status"], "completed", done)

    def test_waveform_spectrum_style(self):
        out = OUT / "waveform2.mp4"
        script("waveform.py", self.src, "--style", "spectrum", "--width", "640", "--height", "360", "-o", out)
        m = probe(str(out))
        self.assertEqual((m["video"]["width"], m["video"]["height"]), (640, 360))

    def test_waveform_audio_only_input(self):
        out = OUT / "waveform3.mp4"
        script("waveform.py", self.mic, "--width", "480", "--height", "270", "-o", out)
        m = probe(str(out))
        self.assertEqual((m["video"]["width"], m["video"]["height"]), (480, 270))

    def test_waveform_no_audio_refused(self):
        silent = OUT / "waveform_silent_src.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=25",
           "-t", "1", "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", silent)
        script("waveform.py", silent, expect_fail=True)

    def test_waveform_odd_dimensions_refused(self):
        script("waveform.py", self.src, "--width", "641", "--height", "360", expect_fail=True)

    def test_waveform_audio_stream_selects_the_requested_track_not_always_the_first(self):
        """--audio-stream must steer which track is actually visualized, not just which track
        ends up in the output's audio -- the filter_complex used to reference [0:a] unconditionally
        regardless of --audio-stream, so every multi-track input rendered track 0's waveform no
        matter which track was requested."""
        multitrack = OUT / "wave_multitrack.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error",
           "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=2",
           "-f", "lavfi", "-i", "sine=frequency=800:duration=2",
           "-map", "0:a", "-map", "1:a", "-c:a", "aac", multitrack)
        track0 = OUT / "wave_track0.mp4"
        track1 = OUT / "wave_track1.mp4"
        script("waveform.py", multitrack, "--audio-stream", "0", "--width", "320", "--height", "180", "-o", track0)
        script("waveform.py", multitrack, "--audio-stream", "1", "--width", "320", "--height", "180", "-o", track1)
        # track 0 is silent (a flat line); track 1 is a loud sine (a visibly varying waveform) --
        # their rendered frames must differ.
        frame0 = OUT / "wave_track0.raw"
        frame1 = OUT / "wave_track1.raw"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-ss", "1", "-i", track0, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", frame0)
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-ss", "1", "-i", track1, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", frame1)
        self.assertNotEqual(frame0.read_bytes(), frame1.read_bytes(), "--audio-stream 0 and 1 rendered identical frames")

    # ---------------------------------------------------------------- loudness
    def test_a_sound_only_output_keeps_a_late_sounds_lead_as_silence(self):
        """#539: audio.py and loudness.py given an audio extension wrote the sound from its own first
        sample: a sound that starts 0.5 s after its picture came out 0.5 s early in a .wav or .flac
        (which have no start time), and in an .m4a only as an edit a decoder does not pad. The lead
        is now written as silence, as cut.py --accurate pads it, so the file is as long as the
        source's sound placed on its clock and the sound starts where it did; beside a copied
        picture nothing is padded (the container holds the start)."""
        d = OUT / "late_lead"
        d.mkdir(parents=True, exist_ok=True)
        src = d / "late.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=3",
           "-f", "lavfi", "-i", "sine=f=440:d=2.5", "-filter_complex", "[1:a]asetpts=PTS+0.5/TB[a]", "-map", "0:v", "-map", "[a]",
           "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", src)
        meta = probe(str(src))
        late = meta["audio"]["start_time"] - meta["video"]["start_time"]
        self.assertGreater(late, 0.4, "fixture: the sound starts after the picture")
        end = late + meta["audio"]["duration"]

        def onset(path):
            proc = subprocess.run(["ffmpeg", "-hide_banner", "-nostats", "-i", str(path), "-af",
                                   "silencedetect=noise=-50dB:d=0.05", "-f", "null", "-"], capture_output=True, text=True)
            found = [float(x) for x in re.findall(r"silence_end: ([0-9.]+)", proc.stderr)]
            return found[0] if found else 0.0
        for tool, args in (("audio.py", ["--gain", "1"]), ("audio.py", ["--fade-out", "0.2"]), ("loudness.py", [])):
            for ext in (".wav", ".flac", ".m4a"):
                with self.subTest(tool=tool, args=args, ext=ext):
                    out = d / f"{tool[:-3]}{''.join(args)}{ext}"
                    doc = json.loads(script(tool, src, *args, "-o", out, "--overwrite", "--json").stdout)
                    self.assertTrue(doc["verified"], doc.get("verification"))
                    self.assertAlmostEqual(onset(out), late, delta=0.03, msg="the sound starts where it did in the source")
                    written = probe(str(out))
                    self.assertAlmostEqual(written["audio"].get("start_time") or 0.0, 0.0, delta=0.001)
                    self.assertAlmostEqual(written["duration"], end, delta=0.05)
                    # the padded sound reaches the encoder in ordinary frames: FFmpeg 9 handed the
                    # FLAC encoder the lead and the sound as one frame, which it refused (#554's CI)
                    self.assertTrue(any("first_pts=0,asetnsamples=n=4096:p=0" in str(c) for c in doc["commands"]), doc["commands"])
        # beside its picture the sound keeps its place in the container, unpadded
        for tool, args in (("audio.py", ["--gain", "1"]), ("loudness.py", [])):
            with self.subTest(tool=tool, kept_video=True):
                out = d / f"{tool[:-3]}_video.mp4"
                script(tool, src, *args, "-o", out, "--overwrite")
                written = probe(str(out))
                self.assertAlmostEqual(written["audio"]["start_time"] - written["video"]["start_time"], late, delta=0.03)
        # --audio-stream N: the lead is the selected track's, not the first one's (#554 review)
        two = d / "two_tracks.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=3",
           "-f", "lavfi", "-i", "sine=f=440:d=3", "-f", "lavfi", "-i", "sine=f=880:d=2.5",
           "-filter_complex", "[2:a]asetpts=PTS+0.5/TB[b]", "-map", "0:v", "-map", "1:a", "-map", "[b]",
           "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", two)
        starts = [float(x) for x in sh("ffprobe", "-v", "error", "-select_streams", "a", "-show_entries", "stream=start_time",
                                       "-of", "csv=p=0", two).stdout.replace(",", " ").split()]
        self.assertLess(starts[0], 0.03, "fixture: the first track starts with the picture")
        self.assertGreater(starts[1], 0.4, "fixture: the second track starts late")
        for n, want in ((0, 0.0), (1, starts[1])):
            with self.subTest(audio_stream=n):
                out = d / f"track{n}.wav"
                script("audio.py", two, "--gain", "1", "--audio-stream", str(n), "-o", out, "--overwrite")
                self.assertAlmostEqual(onset(out), want, delta=0.03)
                self.assertAlmostEqual(probe(str(out))["duration"], 3.0, delta=0.06)
        # a sound that starts with its picture is not touched
        plan = json.loads(script("audio.py", self.src, "--gain", "1", "-o", d / "plain.wav", "--dry-run", "--overwrite", "--json").stdout)
        self.assertNotIn("first_pts", str(plan["commands"][-1]))

    def test_loudness_keeps_each_sound_where_its_picture_is(self):
        """loudnorm's output frames jumped about 0.1 s in time after a stretch of digital silence
        (FFmpeg 6.1) while its samples ran on: beside a copied picture every beep after the first
        played 89 ms late, and atrim cut as much off the end. Since 4.0.0 export.py normalises
        platform presets by default (#579), so every reels/youtube export with silent gaps did it."""
        from _fixtures import av_offsets_ms, make_flash_beep
        src = make_flash_beep(OUT / "loud_flash_beep.mp4")
        out = OUT / "loud_flash_beep_norm.mp4"
        script("loudness.py", src, "-I", "-14", "--tp", "-1", "-o", out, "--overwrite")
        offsets = av_offsets_ms(out)
        self.assertEqual(len(offsets), 4, offsets)
        self.assertLessEqual(max(abs(o) for o in offsets), 18, f"flash minus beep {offsets} ms")
        times = [float(t.strip(",")) for t in subprocess.check_output(
            ["ffprobe", "-v", "error", "-select_streams", "a", "-show_entries", "packet=pts_time", "-of", "csv=p=0", str(out)],
            text=True).split()]
        self.assertLess(max(b - a for a, b in zip(times, times[1:])), 0.03, "a jump in the sound's timestamps")
        # a gap in the source's sound stays where it is, in both modes and on every build: it is
        # filled with silence before loudnorm. The dynamic-mode restamp closed it, and so did
        # swresample's own threshold for a gap under 100 ms, so every later beep played early by
        # the gap's length (0.8 s and 85 ms here). What is checked is the thing a viewer sees,
        # flash against beep, not how a build stamps its packets (review of #636). The first two
        # beeps are 6 dB down so the range is 1.7 LU, not 0.1: loudnorm runs dynamic for a range
        # of 0 whatever the target, and four equal beeps measured that close to it (#659: on
        # FFmpeg 9.1 the -30 run came out dynamic too)
        for name, cut in (("gap80", "between(t,0.70,0.78)"), ("gap800", "between(t,1.60,2.40)")):
            short = OUT / f"loud_flash_beep_{name}.mp4"
            sh("ffmpeg", "-y", "-v", "error", "-i", src, "-af", f"aselect='not({cut})',volume='if(lt(t,2),0.5,1)':eval=frame",
               "-c:v", "copy", "-c:a", "aac", short)
            self.assertLessEqual(max(abs(o) for o in av_offsets_ms(short)), 18, f"fixture {name}: the gapped source is in sync")
            lra = float(json.loads(script("loudness.py", short, "--measure-only").stdout)["input_lra"])
            self.assertGreaterEqual(lra, 1.0, f"fixture {name}: a range clear of 0, where loudnorm is dynamic at any target")
            modes, measured = set(), {}
            for target in ("-14", "-30"):
                with self.subTest(gap=name, target=target):
                    fixed = OUT / f"loud_flash_beep_{name}_{target[1:]}.mp4"
                    doc = json.loads(script("loudness.py", short, "-I", target, "--tp", "-1", "-o", fixed, "--overwrite", "--json").stdout)
                    modes.add(doc["result"]["loudnorm_mode"])
                    measured[target] = {k: doc["result"].get(k) for k in ("loudnorm_mode", "input_lra", "tp_ceiling_used", "encodes")}
                    offsets = av_offsets_ms(fixed)
                    self.assertEqual(len(offsets), 4, offsets)
                    self.assertLessEqual(max(abs(o) for o in offsets), 25, f"flash minus beep {offsets} ms")
            self.assertEqual(modes, {"dynamic", "linear"}, f"the two targets are there to run both loudnorm modes: {measured}")

    def test_loudness_two_pass(self):
        out = OUT / "loud.mp4"
        script("loudness.py", self.src, "-I", "-16", "--tp", "-1.5", "-o", out)
        stats = json.loads(script("loudness.py", out, "--measure-only", "-I", "-16", "--tp", "-1.5").stdout)
        self.assertClose(float(stats["input_i"]), -16.0, 1.0, "integrated loudness")
        self.assertLessEqual(float(stats["input_tp"]), -1.0, "true peak ceiling")
        self.assertEqual(probe(str(out))["video"]["codec"], "h264", "video stream copied")
        # #275: every other mp4-writing path (x264, colour, export.py) adds -movflags
        # +faststart; this stream-copy branch (video copied, only audio re-encoded -- the path
        # render.py --template's export.py --normalize step runs) silently dropped it, so a
        # template delivery came out with moov at the end despite export.py having just written
        # it faststart.
        self.assertTrue(_is_faststart(out), "#275: loudness.py's stream-copy branch must write +faststart")

    def test_audio_music_bed_never_shortens_the_video(self):
        """#164: a looped music bed under --duck came out 11.925 s from a 12.00 s source, and
        -shortest then cut the stream-copied *video* to match: four frames gone from a tool whose
        contract says the picture is never touched. The audio is now padded/trimmed to the source
        duration and a video-keeping output never uses -shortest. Every music mode, plus --replace
        with a shorter track, must keep the source's duration and frame count exactly."""
        src_dur = probe(str(self.src))["duration"]
        src_frames = self._frame_count(self.src)
        for tag, flags in (("loop_duck", ["--music", str(self.mic), "--duck", "--music-loop"]),
                           ("loop", ["--music", str(self.mic), "--music-loop"]),
                           ("plain", ["--music", str(self.mic)]),
                           ("replace_short", ["--replace", str(OUT / "c_mic_short.wav")])):
            if tag == "replace_short":
                sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-i", str(self.mic), "-t", "3", str(OUT / "c_mic_short.wav"))
            out = OUT / f"music_len_{tag}.mp4"
            script("audio.py", self.src, *flags, "-o", out)
            m = probe(str(out))
            self.assertAlmostEqual(m["duration"], src_dur, msg=tag, delta=0.02)
            self.assertEqual(self._frame_count(out), src_frames, f"{tag}: the picture lost or gained frames")
            self.assertAlmostEqual(m["audio"].get("duration") or m["duration"], src_dur, msg=tag, delta=0.05)

    def test_audio_keep_video_branch_writes_faststart_mp4(self):
        """Same shape as #275/#277 (loudness.py): --replace's keep_video branch stream-copies the
        video with -c:v copy while only the audio is touched, and must add -movflags +faststart
        on an mp4 output the same way every other mp4-writing path does."""
        out = OUT / "audio_keepvideo_faststart.mp4"
        script("audio.py", self.src, "--replace", self.mic, "-o", out)
        self.assertEqual(probe(str(out))["video"]["codec"], "h264", "video stream copied")
        self.assertTrue(_is_faststart(out), "audio.py's keep_video branch must write +faststart")

    def test_the_picture_stays_stream_0_and_a_multichannel_a_roll_keeps_its_channels(self):
        """#470: audio.py --voice wrote the sound as stream 0 and the picture as stream 1 (a player
        or an NLE that takes the first stream as the picture took the sound); and broll.py
        --audio b|mix folded a 5.1 A-roll to stereo with verified: true and nothing said."""
        out = OUT / "audio_order.mp4"
        script("audio.py", self.src, "--voice", "light", "-o", out, "--overwrite")
        kinds = sh("ffprobe", "-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0", out).stdout.split()
        self.assertEqual(kinds[:2], ["video", "audio"])
        a51 = OUT / "broll_a51.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=3", "-f", "lavfi",
           "-i", "sine=d=3", "-filter_complex", "[1:a]pan=5.1|FL=c0|FR=c0|FC=c0|LFE=c0|BL=c0|BR=c0[a]", "-map", "0:v", "-map", "[a]",
           "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", a51)
        for mode, src, want in (("b", a51, 6), ("mix", a51, 6), ("mix", self.src, 2)):
            out = OUT / f"broll_layout_{mode}.mp4"
            script("broll.py", src, "--insert", self.src, "--at", "1", "--duration", "1", "--audio", mode, "-o", out, "--overwrite")
            self.assertEqual(probe(str(out))["audio"]["channels"], want, (mode, str(src)))

    def test_audio_downmix_voice_and_ducking(self):
        out = OUT / "downmix.mp4"
        script("audio.py", self.surround, "--downmix", "--voice", "-o", out)
        a = probe(str(out))["audio"]
        self.assertEqual(a["channels"], 2)
        out2 = OUT / "ducked.mp4"
        proc = script("audio.py", self.src, "--music", self.long_ref, "--duck", "--music-fade-out", "2", "-o", out2)
        self.assertIn("sidechaingate", proc.stderr)
        self.assertEqual(proc.stderr.count("afade=t=out"), 1, "only the bed fades, not the whole mix")
        proc_mix = script("audio.py", self.src, "--fade-out", "1", "--dry-run")
        self.assertEqual(proc_mix.stderr.count("afade=t=out"), 1)
        self.assertClose(probe(str(out2))["duration"], 12.0, 0.2)
        out3 = OUT / "replaced.mp4"
        script("audio.py", self.src, "--replace", self.mic, "--stereo", "-o", out3)
        m3 = probe(str(out3))
        self.assertEqual(m3["audio"]["channels"], 2)
        self.assertClose(m3["duration"], 12.0, 0.2)

    def test_audio_voice_levels_are_three_different_chains(self):
        """1.13: --voice takes a strength. A bare --voice must stay byte-identical to the chain
        it produced before the flag took a value (every existing call and MCP request sends it
        bare), and each named level must actually be a different chain -- a preset that is only
        a different word in the help is worse than no preset."""
        out = OUT / "voice_level.mp4"
        bare, _ = self._audio_filters(self.src, "--voice", "-o", out)
        n = round(probe(str(self.src))["duration"] * 48000)
        end = probe(str(self.src))["duration"] + 0.5 / 48000
        self.assertEqual(bare, "[0:a:0]highpass=f=80,deesser=i=0.4,afftdn=nf=-25:tn=1,"
                               "acompressor=threshold=-18dB:ratio=3:attack=5:release=80:makeup=2[main];"
                               f"[main]aformat=sample_rates=48000,apad=whole_len={n},atrim=end_sample={n},atrim=end={end:.6f}[out]",
                         "a bare --voice is the 1.12 chain, unchanged (conformed to the picture in samples since #478, "
                         "and ended with it on the timestamp for sound that starts late)")
        chains = {}
        for level in ("light", "medium", "strong"):
            chains[level], data = self._audio_filters(self.src, "--voice", level, "-o", out)
            self.assertEqual(data["audio"]["voice"], level)
        self.assertEqual(chains["medium"], bare, "bare --voice == --voice medium")
        self.assertEqual(len(set(chains.values())), 3, "each level is a different filter chain")
        self.assertNotIn("deesser", chains["light"])
        self.assertNotIn("afftdn", chains["light"], "light leaves the noise floor alone")
        self.assertIn("acompressor=threshold=-18dB:ratio=2", chains["light"])
        self.assertIn("deesser=i=0.6", chains["strong"])
        self.assertIn("alimiter=limit=0.891251:level=disabled", chains["strong"], "strong ends in a soft limiter")
        self.assertTrue(chains["strong"].count("acompressor") == 2, "strong compresses twice")
        # and each one really encodes
        for level in ("light", "strong"):
            real = OUT / f"voice_{level}.m4a"
            script("audio.py", self.mic, "--voice", level, "-o", real)
            self.assertGreater(probe(str(real))["duration"], 1.0)

    def test_audio_duck_parameters_reach_the_sidechain_filter(self):
        """1.13: the ducking knobs are sayable. The default threshold is the 0.05 linear the bed
        has used since 1.4 (the flag speaks dBFS), and every flag must land in the filter string
        and in --json's audio block. Since A134 the duck is a sidechain gate whose passed part is
        taken back off the bed by 1 - 10^(-amount/20): the depth is --duck-amount in dB."""
        out = OUT / "duck_params.mp4"
        default, data = self._audio_filters(self.src, "--music", self.long_ref, "--duck", "-o", out)
        self.assertIn("[mwet][key]sidechaingate=threshold=0.05:ratio=9000:range=0:knee=1:attack=20:release=400[mspeech];"
                      "[mspeech]volume=-0.748811[mcut]", default, "the default duck: 0.05 linear, 12 dB deep")
        self.assertEqual(data["audio"]["duck"]["threshold_linear"], 0.05)
        tuned, data = self._audio_filters(self.src, "--music", self.long_ref, "--duck", "--duck-amount", "18",
                                          "--duck-threshold", "-30", "--duck-attack", "5", "--duck-release", "250", "-o", out)
        self.assertIn("sidechaingate=threshold=0.0316228:ratio=9000:range=0:knee=1:attack=5:release=250[mspeech];"
                      "[mspeech]volume=-0.874107[mcut]", tuned)
        self.assertEqual(data["audio"]["duck"], {"amount_db": 18.0, "threshold_db": -30.0, "threshold_linear": 0.0316228,
                                                 "ratio": 9000.0, "attack_ms": 5.0, "release_ms": 250.0})
        # no --duck: the block says so rather than describing settings nothing used
        _, data = self._audio_filters(self.src, "--music", self.long_ref, "-o", out)
        self.assertIsNone(data["audio"]["duck"])
        # out of range is refused before ffmpeg sees it
        doc = json.loads(script("audio.py", self.src, "--music", self.long_ref, "--duck", "--duck-release", "99999",
                                "-o", out, "--json", expect_fail=True).stdout)
        self.assertEqual(doc["error"]["kind"], "input")
        self.assertIn("--duck-release", doc["error"]["message"])

    def test_a_duck_under_a_key_longer_than_its_bed_lasts_to_the_beds_end_on_every_run(self):
        """#671: since FFmpeg 7 the CLI reads each input on its own thread, and sidechaingate
        forwards the EOF of its first input (the bed) without draining the key, so a bed shorter
        than the speech lost the gate's tail: the duck lifted at a random point (3.5 to 5.0 s for a
        5 s bed) and the output differed from run to run. The gated copy is padded, so it never ends
        before the key, and the mix after it ends with the dry bed."""
        import hashlib
        key, bed, out = OUT / "duck671_key.wav", OUT / "duck671_bed.wav", OUT / "duck671.wav"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", r"aevalsrc=0.1*sin(2*PI*1000*t)*between(t\,3\,13)"
           r"|0.1*sin(2*PI*1000*t)*between(t\,3\,13):s=44100:d=16", "-c:a", "pcm_s16le", key)
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=f=440:d=5:sample_rate=44100", "-af", "volume=0.2",
           "-ac", "1", "-c:a", "pcm_s16le", bed)
        flags = ("--music", bed, "--music-volume", "0", "--duck", "--duck-amount", "18", "--duck-threshold", "-40",
                 "--overwrite", "-o", out)
        graph, _ = self._audio_filters(key, *flags)
        self.assertIn("apad[mwet]", graph, "the gated copy of the bed is padded, so it cannot end before the key")
        self.assertIn("amix=inputs=2:duration=first:normalize=0[ducked]", graph, "and the mix ends with the dry bed")

        def bed_db(start, length):  # the bed's own 440 Hz, not the 1 kHz key
            proc = sh("ffmpeg", "-hide_banner", "-nostdin", "-ss", str(start), "-t", str(length), "-i", str(out), "-af",
                      "bandpass=f=440:width_type=h:w=30,astats=measure_overall=RMS_level:measure_perchannel=none", "-f", "null", "-")
            return float(re.search(r"RMS level dB: (-?[0-9.]+)", proc.stderr).group(1))

        hashes = set()
        for run in range(6):
            script("audio.py", key, *flags)
            hashes.add(hashlib.md5(out.read_bytes()).hexdigest())
            with self.subTest(run=run):
                # still ducked 18 dB down in the last second of the bed, as it was at its start
                self.assertLess(bed_db(4.0, 0.9) - bed_db(1.0, 1.0), -12.0)
        self.assertEqual(len(hashes), 1, "the same command writes the same file every run")

    def test_audio_stereo_widen_needs_a_real_stereo_source(self):
        """1.13: widening scales the side signal (L-R). Duplicating a mono track to two channels
        leaves L == R, so the side signal is exactly zero and scaling it changes nothing -- the
        file comes out bit-identical and still mono. Mono is refused outright, --stereo included,
        rather than pointed at a workaround that cannot work."""
        mono = OUT / "widen_mono.wav"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-i", str(self.mic), "-ac", "1", str(mono))
        out = OUT / "widened.wav"
        for extra in ([], ["--stereo"]):
            doc = json.loads(script("audio.py", mono, "--stereo-widen", "0.5", *extra, "-o", out,
                                    "--json", expect_fail=True).stdout)
            self.assertEqual(doc["error"]["kind"], "input", extra)
            self.assertIn("real stereo source", doc["error"]["message"], extra)
        # a real stereo source -- different content per channel -- is widened, and the widening
        # is audible in the only place it can be: the side signal
        stereo = OUT / "widen_stereo.wav"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
           "aevalsrc='0.15*sin(2*PI*300*t)|0.1*sin(2*PI*900*t)':s=48000:c=stereo", "-t", "4", str(stereo))
        before = self._side_peak_db(stereo)
        graph, data = self._audio_filters(stereo, "--stereo-widen", "1", "-o", out)
        self.assertIn("extrastereo=m=3", graph)
        self.assertEqual(data["audio"]["stereo_widen"], 1.0)
        script("audio.py", stereo, "--stereo-widen", "1", "-o", out)
        after = self._side_peak_db(out)
        self.assertEqual(probe(str(out))["audio"]["channels"], 2)
        self.assertGreater(after, -60.0, "L-R must not be silent after widening: that is the whole effect")
        self.assertGreater(after, before + 3.0, "the side signal is louder than it was")
        doc = json.loads(script("audio.py", stereo, "--stereo-widen", "4", "-o", out, "--json", expect_fail=True).stdout)
        self.assertEqual(doc["error"]["kind"], "input")

    def test_audio_stereo_widen_refuses_more_than_two_channels_without_downmix(self):
        """1.13: extrastereo is a stereo-only filter, so libavfilter would auto-insert a downmix
        and throw four channels of a 5.1 master away with no flag and no warning. Losing channels
        is the caller's decision (--downmix), and with it the widening runs on the fold-down."""
        out = OUT / "widen_surround.m4a"
        doc = json.loads(script("audio.py", self.surround, "--stereo-widen", "0.5", "-o", out,
                                "--json", expect_fail=True).stdout)
        self.assertEqual(doc["error"]["kind"], "input")
        self.assertIn("--downmix", doc["error"]["message"])
        self.assertIn("6 channels", doc["error"]["message"])
        graph, _ = self._audio_filters(self.surround, "--stereo-widen", "0.5", "--downmix", "-o", out)
        self.assertLess(graph.index("pan=stereo"), graph.index("extrastereo="), "widen runs after the downmix")
        data = json.loads(script("audio.py", self.surround, "--stereo-widen", "0.5", "--downmix",
                                 "-o", out, "--json").stdout)
        self.assertEqual(data["probe"]["audio"]["channels"], 2)
        self.assertEqual(data["probe"]["audio"]["channel_layout"], "stereo")

    def test_audio_duck_parameters_need_their_switch_and_a_bed(self):
        """1.13: --duck-release 250 that silently delivers the default 400 ms is invisible to the
        caller, and --duck with no --music has nothing to duck. Both are refusals naming the
        missing flag, the same rule the typed dynamics parameters already follow."""
        out = OUT / "duck_guard.mp4"
        for flag, value in (("--duck-threshold", "-40"), ("--duck-attack", "5"), ("--duck-release", "250"), ("--duck-amount", "18")):
            doc = json.loads(script("audio.py", self.src, "--music", self.long_ref, flag, value, "-o", out,
                                    "--json", expect_fail=True).stdout)
            self.assertEqual(doc["error"]["kind"], "input", flag)
            self.assertIn(flag, doc["error"]["message"])
            self.assertIn("--duck", doc["error"]["message"])
        doc = json.loads(script("audio.py", self.src, "--duck", "--duck-release", "250", "-o", out,
                                "--json", expect_fail=True).stdout)
        self.assertEqual(doc["error"]["kind"], "input")
        self.assertIn("--music", doc["error"]["message"])
        # the combination that means something still runs
        graph, _ = self._audio_filters(self.src, "--music", self.long_ref, "--duck", "--duck-release", "250", "-o", out)
        self.assertIn("release=250", graph)

    def test_audio_effects_bed_is_mixed_and_never_ducked(self):
        """1.13: --effects is a third bed at its own level. It is mixed after the ducked music,
        outside the sidechain, because effects are cut to the picture."""
        out = OUT / "effects.mp4"
        graph, data = self._audio_filters(self.src, "--music", self.long_ref, "--duck",
                                          "--effects", self.mic, "--effects-volume", "-20", "-o", out)
        self.assertIn("volume=-20dB", graph)
        self.assertIn("[effects]", graph)
        self.assertGreater(graph.index("[effects]"), graph.index("sidechaingate"),
                           "the effects bed is mixed after the duck, so the sidechain never sees it")
        self.assertTrue(data["audio"]["effects"])
        script("audio.py", self.src, "--effects", self.mic, "--effects-volume", "-20", "-o", out)
        self.assertClose(probe(str(out))["duration"], 12.0, 0.2)

    def test_broadcast_jp_delivery_checked_independently(self):
        def checks(path):
            # The WAV has no broadcast picture. Inspect the two audio verdicts independently.
            result = script("check.py", path, "--platform", "broadcast", "--lufs", "-24",
                            "--tp", "-1", "--json", expect_fail=True)
            return {row["check"]: row for row in json.loads(result.stdout)["checks"]}

        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            src = Path(tmp) / "tone.wav"
            sh("ffmpeg", "-v", "error", "-f", "lavfi", "-i", "sine=f=440:r=48000:d=4", src)
            writer = json.loads(script("loudness.py", src, "--versions", "broadcast-jp", "--json").stdout)
            self.assertTrue(writer["verified"])
            version = writer["versions"][0]
            master = version["output"]
            rows = checks(master)
            for name, measurement in (("loudness", "input_i"), ("true peak", "input_tp")):
                self.assertEqual(rows[name]["status"], "PASS")
                self.assertAlmostEqual(float(rows[name]["value"].split()[0]),
                                       float(version["result"][measurement]), delta=0.11)
            for name, filters, expected in (
                ("too_loud", "volume=4dB", ("FAIL", "PASS")),
                ("peak", r"aeval=if(eq(n\,48000)\,0.99\,val(0))", ("PASS", "FAIL")),
                ("short", "atrim=duration=0.1", ("WARN", "PASS")),
            ):
                with self.subTest(case=name):
                    changed = Path(tmp) / f"{name}.wav"
                    sh("ffmpeg", "-v", "error", "-i", master, "-af", filters, changed)
                    measured = checks(changed)
                    self.assertEqual((measured["loudness"]["status"], measured["true peak"]["status"]), expected)
                    if name == "short":
                        self.assertIn("could not measure", measured["loudness"]["value"])

    def test_loudness_versions_writes_one_measured_file_per_target(self):
        """#421: one master, several deliveries; each is normalised from the master and measured
        after, and `verified` covers every version."""
        src = OUT / "versions_src.mp4"
        shutil.copy(self.src, src)
        doc = json.loads(script("loudness.py", src, "--versions=streaming,broadcast-jp,-16/-1.5", "--json", "--overwrite").stdout)
        self.assertTrue(doc["verified"])
        self.assertIsNone(doc["output"])
        self.assertEqual([v["target"] for v in doc["versions"]], ["streaming", "broadcast-jp", "m16lufsm1_5tp"])
        for v, lufs in zip(doc["versions"], (-14.0, -24.0, -16.0)):
            self.assertTrue(Path(v["output"]).exists())
            self.assertAlmostEqual(float(v["result"]["input_i"]), lufs, delta=1.0)
        self.assertEqual({s["version"] for s in doc["verification"] if s["step"] == "loudness"},
                         {"streaming", "broadcast-jp", "m16lufsm1_5tp"})
        # "" and "," (#430 review): an explicitly empty list was read as "not given" and wrote one default file
        for bad in ("bogus", "-16", "-3/-1", "streaming,streaming", "", ","):
            proc = script("loudness.py", src, f"--versions={bad}", "--json", expect_fail=True)
            self.assertEqual(json.loads(proc.stdout)["error"]["kind"], "input", bad)
        # each version measures the master once against its own target, and nothing else does (#430
        # review: a pass against the default -I/--tp ran first and was never used)
        doc = json.loads(script("loudness.py", src, "--versions=streaming,ebu-r128", "--dry-run", "--overwrite", "--json").stdout)
        self.assertEqual(sum("print_format=json" in c for c in doc["commands"]), 2, doc["commands"])
        # a --plan written over one of the version files would be refused as an existing output when executed
        taken = OUT / "versions_src_loudnorm_ebu-r128.mp4"
        if taken.exists():
            taken.unlink()
        proc = script("loudness.py", src, "--versions=streaming,ebu-r128", "--plan", taken, "--overwrite", "--json", expect_fail=True)
        self.assertEqual(json.loads(proc.stdout)["error"]["reason"], "output_path_taken")
        self.assertFalse(taken.exists())

    def test_loudness_json_reports_the_measurement_and_the_targets(self):
        """1.13: --json carries the input's own loudnorm measurement (including its loudness
        range) and the targets that were asked for, next to the result measured off the written
        file -- so a caller can see what it started from without a second --measure-only run.

        There is deliberately no speech gate here: loudnorm's EBU R128 integrated measurement
        already applies the -70 LUFS absolute and -10 LU relative gates, so gating on
        silencedetect spans moves the result by a fraction of check.py's own tolerance (see
        references/gotchas.md#loudness-and-ambience)."""
        out = OUT / "loud_targets.m4a"
        data = json.loads(script("loudness.py", self.mic, "-I", "-16", "--tp", "-1.5", "--lra", "9",
                                 "-o", out, "--json").stdout)
        self.assertEqual(data["targets"], {"lufs": -16.0, "tp": -1.5, "lra": 9.0})
        for key in ("input_i", "input_tp", "input_lra", "input_thresh", "target_offset"):
            self.assertIn(key, data["measured"], key)
            self.assertIn(key, data["result"], key)
        measured_only = json.loads(script("loudness.py", self.mic, "--measure-only", "--json").stdout)["measured"]
        self.assertEqual(data["measured"]["input_i"], measured_only["input_i"],
                         "the reported measurement is the same pass-1 measurement --measure-only prints")
        self.assertClose(float(data["result"]["input_i"]), -16.0, 1.0)
        self.assertNotIn("dialogue", script("loudness.py", "--help").stdout,
                         "the speech gate was withdrawn; the flag must not come back without the evidence")

    def test_audio_only_inputs_through_the_audio_scripts(self):
        """WAV / M4A / MP3 with no video stream: loudness, silence, audio (voice, convert), cut, check."""
        m4a = OUT / "gappy.m4a"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error",
           "-f", "lavfi", "-i", "aevalsrc='0.5*sin(2*PI*440*t)*gt(sin(2*PI*0.25*t)\\,0)':s=48000",
           "-t", "12", "-c:a", "aac", "-b:a", "128k", m4a)
        self.assertIsNone(probe(str(m4a)).get("video"))
        # loudness: wav -> m4a, codec follows the output extension
        norm = OUT / "lav_norm.m4a"
        script("loudness.py", self.mic, "-I", "-16", "--tp", "-1.5", "-o", norm)
        a = probe(str(norm))["audio"]
        self.assertEqual(a["codec"], "aac")
        self.assertIn("PASS", script("check.py", norm, "--platform", "podcast").stdout)
        # silence removal on an m4a
        tight = OUT / "gappy_tight.m4a"
        data = json.loads(script("silence.py", m4a, "-o", tight, "--json").stdout)
        # at the 2.22 default --margin 0.2 (5.25 s removed, 6.75 s kept at 0.15)
        self.assertClose(data["removed_seconds"], 4.9, 0.3)
        self.assertClose(probe(str(tight))["duration"], 7.1, 0.3)
        # voice clean-up keeps the container, plain -o converts
        clean = OUT / "gappy_clean.m4a"
        script("audio.py", m4a, "--voice", "-o", clean)
        self.assertEqual(probe(str(clean))["audio"]["codec"], "aac")
        mp3 = OUT / "lav.mp3"
        script("audio.py", self.mic, "-o", mp3)
        self.assertEqual(probe(str(mp3))["audio"]["codec"], "mp3")
        # trim is a stream copy on wav and mp3
        cut_wav = OUT / "lav_cut.wav"
        proc = script("cut.py", self.mic, "--start", "0:02", "--end", "0:06", "-o", cut_wav)
        self.assertIn("lossless", proc.stderr)
        self.assertClose(probe(str(cut_wav))["duration"], 4.0, 0.05)
        cut_mp3 = OUT / "lav_cut.mp3"
        script("cut.py", mp3, "--start", "2", "--end", "6", "-o", cut_mp3)
        self.assertClose(probe(str(cut_mp3))["duration"], 4.0, 0.1)
        # picture-only scripts refuse clearly instead of failing inside ffmpeg
        for argv in (("fit.py", "--duration", "5", "--method", "speed"), ("export.py", "--preset", "youtube"), ("look.py",)):
            proc = script(argv[0], self.mic, *argv[1:], "-o", OUT / "nope.out", expect_fail=True)
            self.assertIn("no video stream", proc.stderr)

    def test_loudness_silent_input_is_reported_not_crashed(self):
        silent = OUT / "silent.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo",
           "-t", "3", "-c:v", "libx264", "-preset", "veryfast", "-c:a", "aac", silent)
        data = json.loads(script("loudness.py", silent, "--measure-only").stdout)
        self.assertTrue(data["silent"])
        proc = script("loudness.py", silent, "-o", OUT / "silent_norm.mp4", expect_fail=True)
        self.assertIn("silent", proc.stderr)

    def test_audio_extraction_from_video_container(self):
        """mp4 -> wav / m4a through audio.py and cut.py: no video stream, codec from the extension, stream selection."""
        wav = OUT / "ex_audio.wav"
        data = json.loads(script("audio.py", self.src, "-o", wav, "--json").stdout)
        self.assertIsNone(data["probe"]["video"])
        self.assertEqual(data["probe"]["audio"]["codec"], "pcm_s16le")
        self.assertFalse(data["video"])
        m4a = OUT / "ex_voice.m4a"
        data = json.loads(script("audio.py", self.src, "--voice", "-o", m4a, "--json").stdout)
        self.assertIsNone(data["probe"]["video"])
        self.assertEqual(data["probe"]["audio"]["codec"], "aac")
        # a video output keeps the stream-copied picture as before
        mp4 = OUT / "ex_keep.mp4"
        data = json.loads(script("audio.py", self.src, "--denoise", "-o", mp4, "--json").stdout)
        self.assertIsNotNone(data["probe"]["video"])
        self.assertTrue(data["video"])
        # two audio streams: --audio-stream 1 picks the 880 Hz / 44.1 kHz track, an index past the end fails as input
        two = OUT / "two_streams.mkv"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30",
           "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-f", "lavfi", "-i", "sine=frequency=880:sample_rate=44100",
           "-t", "4", "-map", "0:v", "-map", "1:a", "-map", "2:a", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", two)
        self.assertEqual(len(probe(str(two))["audio_streams"]), 2)
        self.assertEqual(probe(str(two))["audio_streams"][1]["sample_rate"], 44100)
        s1 = OUT / "two_s1.wav"
        data = json.loads(script("audio.py", two, "--audio-stream", "1", "-o", s1, "--json").stdout)
        self.assertEqual(data["audio_stream"], 1)
        self.assertEqual(self._samples(s1)[1], 44100)
        proc = script("audio.py", two, "--audio-stream", "2", "-o", OUT / "nope.wav", "--json", expect_fail=True)
        self.assertEqual(json.loads(proc.stdout)["error"]["kind"], "input")
        self.assertIn("2 audio stream", proc.stderr)
        # cut.py with an audio extension extracts too, and never copies AAC packets into a WAV
        cw = OUT / "ex_cut.wav"
        data = json.loads(script("cut.py", self.src, "--start", "1", "--end", "3", "-o", cw, "--json").stdout)
        self.assertIsNone(data["probe"]["video"])
        self.assertEqual(self._samples(cw)[0], "pcm_s16le")
        self.assertEqual(data["precision"], "sample")

    def test_audio_typed_dynamics(self):
        """--gate / --compress / --limit map typed flags onto acompressor, alimiter, agate; ranges are enforced; the ceiling holds."""
        out = OUT / "dyn.wav"
        data = json.loads(script("audio.py", self.mic, "--gate", "--gate-threshold", "-50", "--compress", "--comp-threshold", "-20",
                                 "--comp-ratio", "4", "--comp-attack", "5", "--comp-release", "80", "--comp-makeup", "6",
                                 "--limit", "--limit-ceiling", "-3", "-o", out, "--json").stdout)
        self.assertEqual(data["dynamics"], ["agate", "acompressor", "alimiter"])
        cmd = data["commands"][0]
        self.assertIn("agate=threshold=0.00316228", cmd)
        self.assertIn("acompressor=threshold=0.1:ratio=4:attack=5:release=80:makeup=1.99526", cmd)
        self.assertIn("alimiter=limit=0.707946:level=disabled", cmd)
        peak, rms = self._peak_rms(out)
        self.assertLessEqual(peak, -3.0 + 0.1, "limiter ceiling")
        # the compressor alone on a full-scale sine: threshold -20 dB, ratio 4 settle far below 0 dB and above the threshold
        sine = OUT / "dyn_sine.wav"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "3", "-af", "volume=18.06dB", "-c:a", "pcm_s16le", sine)
        comp = OUT / "dyn_comp.wav"
        script("audio.py", sine, "--compress", "--comp-threshold", "-20", "--comp-ratio", "4", "--comp-attack", "5", "--comp-release", "80", "-o", comp)
        peak_c, _ = self._peak_rms(comp)
        self.assertGreater(self._peak_rms(sine)[0], -0.5)
        self.assertLess(peak_c, -3.0, "compressor reduced a 0 dBFS tone (measured -7.5 dB: ffmpeg detects RMS, knee 2.83 dB)")
        self.assertGreater(peak_c, -20.0, "compression, not a gate")
        # every flag is range-checked before ffmpeg runs
        for flags, text in ((("--compress", "--comp-ratio", "50"), "1..20"),
                            (("--limit", "--limit-ceiling", "1"), "-24..0"),
                            (("--gate", "--gate-attack", "0"), "0.01..9000"),
                            (("--compress", "--comp-makeup", "40"), "0..36")):
            proc = script("audio.py", self.mic, *flags, "-o", OUT / "dyn_bad.wav", "--json", expect_fail=True)
            doc = json.loads(proc.stdout)
            self.assertEqual(doc["error"]["kind"], "input")
            self.assertIn(text, doc["error"]["message"])
            self.assertNotIn("$ ", proc.stderr, "refused before ffmpeg ran")
        # a parameter without its switch is an error, not silently ignored
        proc = script("audio.py", self.mic, "--comp-ratio", "4", "-o", OUT / "dyn_bad.wav", expect_fail=True)
        self.assertIn("add --compress", proc.stderr)
        # the limiter alone on a video input keeps the picture
        mp4 = OUT / "dyn_video.mp4"
        data = json.loads(script("audio.py", self.src, "--limit", "--limit-ceiling", "-1", "-o", mp4, "--json").stdout)
        self.assertIsNotNone(data["probe"]["video"])
        self.assertLessEqual(self._peak_rms(mp4)[0], -1.0 + 0.3)


    @staticmethod
    def _pcm(path):
        """The first audio track's first channel as signed 16-bit samples at its own rate."""
        # riff_wave_args: FFmpeg 9.0.2 on macOS probes a pure 1 kHz or 500 Hz tone at -20 dBFS RMS as MPEG-TS (its samples
        # repeat 0x47 every 192 bytes, a run of ~1000 sync bytes), so a WAV is read as a WAV, as the tools themselves read it
        raw = subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", *riff_wave_args(str(path)), "-i", str(path), "-map", "0:a:0",
                              "-af", "pan=mono|c0=c0", "-f", "s16le", "-acodec", "pcm_s16le", "-"],
                             stdout=subprocess.PIPE, check=True).stdout
        import array
        pcm = array.array("h")
        pcm.frombytes(raw[:len(raw) // 2 * 2])
        if sys.byteorder == "big":
            pcm.byteswap()
        return pcm

    @staticmethod
    def _timeline_pcm(path):
        """The first channel from output time zero, including a late stream's leading silence."""
        raw = subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-i", str(path), "-map", "0:a:0",
                              "-af", "aresample=async=1:first_pts=0,pan=mono|c0=c0", "-f", "s16le",
                              "-acodec", "pcm_s16le", "-"], stdout=subprocess.PIPE, check=True).stdout
        import array
        pcm = array.array("h")
        pcm.frombytes(raw[:len(raw) // 2 * 2])
        if sys.byteorder == "big":
            pcm.byteswap()
        return pcm

    @staticmethod
    def _onset(pcm, level=1000):
        return next(i for i, s in enumerate(pcm) if abs(s) > level)

    def test_audio_bed_starts_are_sample_accurate_at_the_mix_rate(self):
        """#816: adelay's S unit counts at the stream entering it. A 44.1 kHz bed under a
        48 kHz main (and the reverse) is resampled first, so the impulse lands on the rounded
        sample of the mixed track, for both bed kinds."""
        for flag, main_rate, bed_rate, start in (("--music", 48000, 44100, 0.12345),
                                                  ("--effects", 44100, 48000, 0.23456)):
            with self.subTest(flag=flag, main_rate=main_rate, bed_rate=bed_rate):
                main = OUT / f"start_main_{main_rate}.wav"
                bed = OUT / f"start_bed_{bed_rate}.wav"
                out = OUT / f"start_{flag[2:]}.wav"
                sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"anullsrc=r={main_rate}:cl=mono:d=1", main)
                sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i",
                   f"aevalsrc=if(eq(n\\,0)\\,0.8\\,0):s={bed_rate}:d=0.1", "-c:a", "pcm_s16le", bed)
                start_flag = flag + "-start"
                doc = json.loads(script("audio.py", main, flag, bed, start_flag, str(start),
                                        *(('--music-volume', '0') if flag == '--music' else ('--effects-volume', '0')),
                                        "-o", out, "--json").stdout)
                expected = round(start * main_rate)
                self.assertEqual(self._onset(self._pcm(out)), expected)
                self.assertEqual(int(probe(str(out))["audio"]["sample_rate"]), main_rate,
                                 "amix runs at the first (main) input's rate")
                self.assertEqual(doc["audio"][start_flag[2:].replace("-", "_")], start)
                command = doc["commands"][-1]
                self.assertLess(command.index("asetpts=PTS-STARTPTS"), command.index("volume="))
                self.assertIn(f"aresample={main_rate}:{KEEP_TOP_BAND},adelay={expected}S:all=1,asetpts=N/SR/TB", command)

    def test_audio_music_start_precedes_loop_duck_and_a_clipped_fade(self):
        """#816: the loop begins at the offset, duck sees the delayed bed, and a fade longer
        than the audible tail starts at the bed start rather than in the preceding silence."""
        main, bed = OUT / "start_silence.wav", OUT / "start_loop.wav"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=1", main)
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=f=700:r=48000:d=0.1", "-c:a", "pcm_s16le", bed)
        looped = OUT / "start_looped.wav"
        script("audio.py", main, "--music", bed, "--music-volume", "0", "--music-start", "0.25",
               "--music-loop", "-o", looped)
        pcm = self._pcm(looped)
        self.assertEqual(self._onset(pcm, 100), 12001)
        self.assertGreater(max(abs(v) for v in pcm[30000:35000]), 1000, "the short bed is still looping after its offset")
        faded = OUT / "start_faded.wav"
        script("audio.py", main, "--music", bed, "--music-volume", "0", "--music-start", "0.75",
               "--music-loop", "--music-fade-out", "1", "-o", faded)
        fpcm = self._pcm(faded)
        self.assertEqual(self._onset(fpcm, 100), 36001)
        self.assertGreater(max(abs(v) for v in fpcm[36500:37500]), 5 * max(abs(v) for v in fpcm[47500:47900]))
        graph, _ = self._audio_filters(main, "--music", bed, "--music-start", "0.25", "--duck", "-o", OUT / "start_duck.wav")
        self.assertLess(graph.index("adelay=12000S:all=1,asetpts=N/SR/TB"), graph.index("[music]asplit"), "duck receives the delayed bed")
        clocked = OUT / "start_clocked.ts"
        sh("ffmpeg", "-y", "-v", "error", "-itsoffset", "0.5", "-f", "lavfi", "-i",
           "sine=f=900:r=48000:d=0.2", "-c:a", "aac", "-f", "mpegts", clocked)
        clocked_out = OUT / "start_clocked.wav"
        doc = json.loads(script("audio.py", main, "--effects", clocked, "--effects-volume", "0",
                                "--effects-start", "0.25", "-o", clocked_out, "--json").stdout)
        self.assertIn("-copyts", doc["commands"][-1])
        self.assertRegex(doc["commands"][-1], r"asetpts=PTS-[0-9.]+/TB,asetpts=PTS-STARTPTS,volume=0dB,aresample=48000:" + re.escape(KEEP_TOP_BAND) + r",adelay=12000S:all=1,asetpts=N/SR/TB")
        self.assertAlmostEqual(self._onset(self._pcm(clocked_out), 100), 12000, delta=1200,
                               msg="the explicit start is applied after the MPEG-TS clock is reset")

    def test_audio_music_start_keeps_a_submillisecond_fade_before_the_bed_end(self):
        """#823 review: formatting must not round a short remaining fade to the bed's end."""
        main, bed = OUT / "start_tiny_fade_main.wav", OUT / "start_tiny_fade_bed.wav"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=1", main)
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=f=1000:r=48000:d=0.1",
           "-c:a", "pcm_s16le", bed)
        flags = ("--music", bed, "--music-volume", "0", "--music-start", "0.9996",
                 "--music-loop", "--music-fade-out", "1", "-o", OUT / "start_tiny_fade_out.wav")
        doc = json.loads(script("audio.py", main, *flags, "--dry-run", "--json").stdout)
        self.assertIn("afade=t=out:st=0.999600:d=0.000400", doc["commands"][-1])
        script("audio.py", main, *flags)
        tail = self._pcm(OUT / "start_tiny_fade_out.wav")[-10:]
        self.assertLess(sum(abs(v) for v in tail[-5:]), sum(abs(v) for v in tail[:5]) / 2)

    def test_audio_music_start_fades_a_late_stream_at_its_reset_end(self):
        """#816: after a start resets a late stream's PTS, its fade ends after the audio's
        own duration, not after the file-clock lead that the reset removed."""
        main, late = OUT / "start_fade_main.wav", OUT / "start_fade_late.mp4"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=6", main)
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:r=25:d=5",
           "-itsoffset", "2", "-f", "lavfi", "-i", "sine=f=700:r=48000:d=3", "-map", "0:v", "-map", "1:a",
           "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", late)
        out = OUT / "start_fade_late_out.wav"
        script("audio.py", main, "--music", late, "--music-volume", "0", "--music-fade-out", "1",
               "--music-start", "1", "-o", out)
        pcm = self._pcm(out)
        def rms_db(start, end):
            samples = pcm[round(start * 48000):round(end * 48000)]
            return 20 * math.log10(max(1e-12, math.sqrt(sum(v * v for v in samples) / len(samples)) / 32768))
        level = rms_db(1.5, 2.5)
        self.assertGreater(rms_db(2.6, 2.9), level - 1, "the fade does not begin early")
        self.assertLess(rms_db(3.9, 4.0), level - 20, "the reset bed fades by its audible end")

    def test_audio_bed_start_uses_the_copied_pictures_timeline(self):
        """#816 review: amix starts on a late main sound's PTS. Subtracting that lead makes
        a non-zero bed start an output-timeline time; a requested time inside the lead is refused."""
        late, bed, out = OUT / "start_main_late.mp4", OUT / "start_timeline_bed.wav", OUT / "start_timeline.mp4"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:r=25:d=5",
           "-itsoffset", "2", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=3", "-map", "0:v", "-map", "1:a",
           "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", late)
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=f=1000:r=48000:d=1", bed)
        script("audio.py", late, "--music", bed, "--music-volume", "0", "--music-start", "2.5", "-o", out)
        self.assertAlmostEqual(self._onset(self._timeline_pcm(out), 100) / 48000, 2.5, delta=0.04)
        proc = script("audio.py", late, "--music", bed, "--music-start", "1", "-o", out,
                      "--json", expect_fail=True)
        self.assertIn("before the main sound begins at", json.loads(proc.stdout)["error"]["message"])

    def test_audio_bed_start_uses_an_unthresholded_copied_picture_lead(self):
        """#816 review: even a lead below the padding threshold shifts a placed bed on a copied picture."""
        late, bed = OUT / "start_tiny_lead.nut", OUT / "start_tiny_lead_bed.wav"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:r=25:d=2",
           "-itsoffset", "0.00025", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=2",
           "-map", "0:v", "-map", "1:a", "-c:v", "ffv1", "-c:a", "pcm_s16le", late)
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=1", bed)
        doc = json.loads(script("audio.py", late, "--music", bed, "--music-start", "1",
                                "-o", OUT / "start_tiny_lead_out.nut", "--dry-run", "--json").stdout)
        self.assertIn("adelay=47988S:all=1,asetpts=N/SR/TB", doc["commands"][-1])

    def test_audio_bed_start_refuses_a_late_mpegts_replacement_with_its_own_picture(self):
        """#816 review: FFmpeg rebases the only mapped stream from an MPEG-TS replacement."""
        replacement, refused, allowed = (OUT / "start_replace.ts", OUT / "start_replace_refused.mp4",
                                         OUT / "start_replace_allowed.mp4")
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:r=25:d=4",
           "-itsoffset", "1", "-f", "lavfi", "-i", "sine=f=440:r=48000:d=3", "-map", "0:v", "-map", "1:a",
           "-c:v", "mpeg2video", "-c:a", "mp2", replacement)
        proc = script("audio.py", self.src, "--replace", replacement, "--music", self.mic,
                      "--music-start", "2", "-o", refused, "--json", expect_fail=True)
        error = json.loads(proc.stdout)["error"]
        self.assertEqual(error["kind"], "input")
        self.assertIn("extract the replacement sound to a WAV or FLAC", error["message"])
        doc = json.loads(script("audio.py", self.src, "--replace", replacement, "--music", self.mic,
                                "-o", allowed, "--json").stdout)
        self.assertTrue(doc["verified"])

    def test_audio_stream_lead_probe_does_not_replace_the_source_carry_inventory(self):
        """#816 review: reading a selected track's lead must not make it the carry source."""
        two = OUT / "start_carry_two.mkv"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=5.1:d=1",
           "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=1", "-map", "0:a", "-map", "1:a",
           "-c:a", "pcm_s16le", two)
        doc = json.loads(script("audio.py", two, "--audio-stream", "1", "-o", OUT / "start_carry.m4a",
                                "--json").stdout)
        self.assertEqual(doc["source_carry"], {"kept": [], "dropped": ["audio_channels"]})

    def test_audio_bed_start_does_not_change_replace_source_carry(self):
        """#816 review: timing-only inspection of --replace is not another audio input."""
        source, replacement, bed = (OUT / "start_carry_source.mp4", OUT / "start_carry_replace.wav",
                                    OUT / "start_carry_bed.wav")
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:r=25:d=2",
           "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=2", "-map", "0:v", "-map", "1:a",
           "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-metadata:s:a:0", "language=fra", source)
        for path in (replacement, bed):
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=1", path)

        def carry(name, *start):
            doc = json.loads(script("audio.py", source, "--replace", replacement, "--music", bed, *start,
                                    "-o", OUT / name, "--json").stdout)
            return doc["source_carry"]

        without = carry("start_carry_without.mp4")
        self.assertEqual(carry("start_carry_with.mp4", "--music-start", "0.5"), without)
        self.assertEqual(without["dropped"], ["audio_language"])

    def test_audio_bed_start_does_not_change_selected_stream_source_carry(self):
        """#823 review: timing inspection of --audio-stream is not another audio input."""
        source, bed = OUT / "start_carry_selected.mkv", OUT / "start_carry_selected_bed.wav"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:r=25:d=1",
           "-f", "lavfi", "-i", "anullsrc=r=48000:cl=5.1:d=1", "-f", "lavfi", "-i",
           "anullsrc=r=48000:cl=mono:d=1", "-map", "0:v", "-map", "1:a", "-map", "2:a",
           "-c:v", "ffv1", "-c:a", "pcm_s16le", source)
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=1", bed)

        def carry(name, *start):
            doc = json.loads(script("audio.py", source, "--audio-stream", "1", "--music", bed, *start,
                                    "-o", OUT / name, "--json").stdout)
            return doc["source_carry"]

        without = carry("start_carry_selected_without.mkv")
        self.assertEqual(carry("start_carry_selected_with.mkv", "--music-start", "0.5"), without)
        self.assertEqual(without, {"kept": [], "dropped": ["audio_channels"]})

    def test_audio_music_fade_uses_a_late_main_sounds_filter_clock(self):
        """#816 review: the delayed bed's fade is timed on its rebased filter clock, whether
        its own end, the output end, the main sound's end or a loop determines the audible end."""
        late = OUT / "start_fade_main_late.mp4"
        short, long = OUT / "start_fade_short.wav", OUT / "start_fade_long.wav"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:r=25:d=6",
           "-itsoffset", "2", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=4", "-map", "0:v", "-map", "1:a",
           "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", late)
        for path, duration in ((short, 2), (long, 10)):
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"sine=f=1000:r=48000:d={duration}",
               "-c:a", "pcm_s16le", path)

        def planned(*extra):
            return json.loads(script("audio.py", late, "--music", short, "--music-fade-out", "1", *extra,
                                     "-o", OUT / "start_fade_plan.mp4", "--dry-run", "--json").stdout)["commands"][-1]

        unchanged = planned()
        self.assertEqual(planned("--music-start", "0"), unchanged, "an explicit zero keeps the old graph")
        music_chain = re.search(r"(\[1:a:0\].*?\[music\])", unchanged).group(1)
        effects_only = planned("--effects", short, "--effects-start", "2.5")
        self.assertIn(music_chain, effects_only, "an effects start does not re-clock music with no music start")

        def level(pcm, start, end):
            return self._rms_dbfs(pcm[round(start * 48000):round(end * 48000)])

        cases = (("short", short, (), (2.8, 3.2), (3.3, 3.45), (4.25, 4.45)),
                 ("long", long, (), (3.0, 4.5), (4.7, 4.9), (5.75, 5.95)),
                 ("looped", short, ("--music-loop",), (3.0, 4.5), (4.7, 4.9), (5.75, 5.95)))
        for name, bed, extra, steady_window, pre_fade_window, faded_window in cases:
            with self.subTest(name=name):
                out = OUT / f"start_fade_{name}.mp4"
                script("audio.py", late, "--music", bed, "--music-volume", "0", "--music-start", "2.5",
                       "--music-fade-out", "1", *extra, "-o", out)
                pcm = self._timeline_pcm(out)
                steady = level(pcm, *steady_window)
                self.assertGreater(level(pcm, *pre_fade_window), steady - 1, "the fade does not begin early")
                self.assertLess(level(pcm, *faded_window), steady - 10, "the bed fades before its audible end")

        ends_early = OUT / "start_fade_main_ends_early.mp4"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:r=25:d=6",
           "-itsoffset", "2", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=2", "-map", "0:v", "-map", "1:a",
           "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", ends_early)
        early_out = OUT / "start_fade_main_ends_early_out.mp4"
        script("audio.py", ends_early, "--music", long, "--music-volume", "0", "--music-start", "2.5",
               "--music-fade-out", "1", "-o", early_out)
        early_pcm = self._timeline_pcm(early_out)
        steady = level(early_pcm, 2.6, 2.9)
        self.assertGreater(level(early_pcm, 2.9, 3.0), steady - 1, "the fade does not begin early")
        self.assertLess(level(early_pcm, 3.8, 3.95), steady - 10,
                        "the bed fades before amix ends with the main sound")

        capped = OUT / "start_fade_capped.mp4"
        script("audio.py", late, "--music", short, "--music-volume", "0", "--music-start", "2.5",
               "--music-loop", "--music-fade-out", "10", "-o", capped)
        pcm = self._timeline_pcm(capped)
        early = level(pcm, 2.6, 2.8)
        self.assertLess(level(pcm, 4.0, 4.2), early - 2.5,
                        "a fade capped to the remaining bed begins at the bed's audible start")
        self.assertLess(level(pcm, 5.75, 5.95), early - 15, "the capped fade is silent by the output end")

    def test_audio_bed_start_refusals_cover_presence_range_track_and_output_end(self):
        out, bed = OUT / "start_refused.wav", self.mic
        help_text = " ".join(script("audio.py", "--help").stdout.split())
        for flag, bed_name in (("--music-start", "music"), ("--effects-start", "effects")):
            self.assertIn(f"{flag} SECONDS", help_text)
            self.assertIn(f"start the {bed_name} at SECONDS on the output timeline, 0..100000 seconds", help_text)
            bed_flag = flag.removesuffix("-start")
            with self.subTest(flag=flag, why="default is accepted"):
                doc = json.loads(script("audio.py", self.src, bed_flag, bed, "-o", out,
                                        "--dry-run", "--json").stdout)
                self.assertEqual(doc["status"], "completed")
            with self.subTest(flag=flag, why="default is not given"):
                doc = json.loads(script("audio.py", self.src, flag, "0", "-o", out,
                                        "--dry-run", "--json").stdout)
                self.assertEqual(doc["status"], "completed")
            with self.subTest(flag=flag, why="no bed"):
                proc = script("audio.py", self.src, flag, "1", "-o", out, "--json", expect_fail=True)
                self.assertIn(f"{flag} was given", json.loads(proc.stdout)["error"]["message"])
            for value in ("-0.1", "nan", "inf", "100000.1"):
                with self.subTest(flag=flag, value=value):
                    proc = script("audio.py", self.src, bed_flag, bed, flag, value, "-o", out, "--json", expect_fail=True)
                    self.assertIn(flag, json.loads(proc.stdout)["error"]["message"])
            with self.subTest(flag=flag, why="track"):
                bed_flag = flag.removesuffix("-start")
                proc = script("audio.py", self.src, "--track", bed, bed_flag, bed, flag, "1", "-o", OUT / "start_tracks.mkv",
                              "--json", expect_fail=True)
                doc = json.loads(proc.stdout)
                self.assertEqual(doc["error"]["reason"], "track_rebuilds_sound")
                self.assertIn(flag, doc["error"]["details"]["flags"])
        for flag, volume in (("--music-start", "--music-volume"), ("--effects-start", "--effects-volume")):
            with self.subTest(flag=flag, why="track without bed matches volume"):
                start = script("audio.py", self.src, "--track", bed, flag, "1", "-o", OUT / "start_tracks.mkv",
                               "--json", expect_fail=True)
                level = script("audio.py", self.src, "--track", bed, volume, "0", "-o", OUT / "start_tracks.mkv",
                               "--json", expect_fail=True)
                start_error, level_error = json.loads(start.stdout)["error"], json.loads(level.stdout)["error"]
                self.assertEqual(start_error["kind"], level_error["kind"])
                self.assertEqual(start_error["message"].replace(flag, volume), level_error["message"])
        short = OUT / "start_short_main.wav"
        picture = OUT / "start_long_picture.mp4"
        multi = OUT / "start_short_selected.mkv"
        one = OUT / "start_one_second.wav"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=3", short)
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:r=25:d=10", picture)
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=10",
           "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=3", "-map", "0:a", "-map", "1:a", "-c:a", "pcm_s16le", multi)
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=1", one)
        cases = (("plain", self.src, ("--music", bed, "--music-start", "12")),
                 ("tempo", bed, ("--music", bed, "--music-start", "5", "--tempo", "2")),
                 ("short replace", picture, ("--replace", short, "--effects", bed, "--effects-start", "5")),
                 ("short selected stream", multi, ("--audio-stream", "1", "--music", bed, "--music-start", "5")),
                 ("short length", bed, ("--music", bed, "--music-start", "0.5", "--length-samples", "24000")),
                 ("long length", bed, ("--music", bed, "--music-start", "100", "--length-samples", "960000")),
                 ("rounded sample", one, ("--music", bed, "--music-start", "0.999995")))
        for name, source, flags in cases:
            with self.subTest(bound=name):
                proc = script("audio.py", source, *flags, "-o", out, "--json", expect_fail=True)
                self.assertIn("must be before the bed is cut", json.loads(proc.stdout)["error"]["message"])
        pending = OUT / "start_pending.wav"
        for flag in ("--music-start", "--effects-start"):
            bed_flag = flag.removesuffix("-start")
            with self.subTest(flag=flag, why="inclusive upper bound"):
                doc = json.loads(script("audio.py", pending, bed_flag, bed, flag, "100000", "-o", out,
                                        "--dry-run", "--json").stdout)
                self.assertEqual(doc["status"], "completed")
        doc = json.loads(script("audio.py", pending, "--music", bed, "--music-start", "2", "-o", out,
                                "--dry-run", "--json").stdout)
        self.assertTrue(doc["dry_run"], "an unknown dry-run duration has no duration-bound refusal")
        command = doc["commands"][-1]
        self.assertLess(command.index("asetpts=PTS-STARTPTS"), command.index("volume="))
        self.assertIn("volume=-14dB,adelay=2000:all=1,asetpts=N/SR/TB", command)

    def test_audio_bed_start_is_before_the_picture_length_that_trims_the_bed(self):
        """#816 review: a long replacement and output do not extend a bed past its picture trim."""
        picture, replacement, bed = (OUT / "start_trim_picture.mp4", OUT / "start_trim_replacement.wav",
                                     OUT / "start_trim_bed.wav")
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:r=25:d=10",
           "-c:v", "libx264", "-preset", "ultrafast", picture)
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=30", replacement)
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=1", bed)
        proc = script("audio.py", picture, "--replace", replacement, "--length-samples", "960000",
                      "--sample-rate", "48000", "--music", bed, "--music-start", "15",
                      "--music-loop", "--music-fade-out", "1", "-o", OUT / "start_trim.wav",
                      "--dry-run", "--json", expect_fail=True)
        doc = json.loads(proc.stdout)
        error = doc["error"]
        self.assertEqual(error["kind"], "input")
        self.assertIn("must be before the bed is cut", error["message"])
        self.assertEqual((doc["start"], doc["main_track_end"]), (15.0, 10.0))

    def test_audio_limiter_does_not_delay_the_sound(self):
        """#476: alimiter without latency=1 delays its output by the look-ahead (--limit-attack,
        5 ms: 240 samples at 48 kHz). With latency compensation the limited sound starts on the
        input's own sample, at every attack, and --voice strong's limiter adds no delay over the
        medium chain it extends."""
        src = OUT / "limit_onset.wav"
        # 0.5 s of silence, then a tone 0.9 of full scale (over every ceiling below)
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
           "aevalsrc=if(gte(n\\,24000)\\,0.9*sin(2*PI*1000*(n-24000)/48000)\\,0):s=48000:d=1.5", "-c:a", "pcm_s16le", src)
        ref = self._pcm(src)
        self.assertEqual(self._onset(ref), 24001, "the fixture's tone starts at sample 24000 (sin 0 = 0)")
        for extra in ((), ("--limit-attack", "20"), ("--limit-ceiling", "-6")):
            with self.subTest(extra=extra):
                out = OUT / "limit_onset_out.wav"
                doc = json.loads(script("audio.py", src, "--limit", *extra, "-o", out, "--json").stdout)
                got = self._pcm(out)
                self.assertEqual(len(got), len(ref), "the length is kept")
                self.assertLessEqual(abs(self._onset(got) - self._onset(ref)), 3, "the limited sound starts where the input's does")
                self.assertIn("latency=1", doc["commands"][0])
        onsets = {}
        for level in ("medium", "strong"):
            out = OUT / f"limit_onset_{level}.wav"
            script("audio.py", src, "--voice", level, "-o", out)
            onsets[level] = self._onset(self._pcm(out), level=300)
        self.assertLessEqual(abs(onsets["strong"] - onsets["medium"]), 3, onsets)

    # ---------------------------------------------------------------- --limit-mode true-peak (#806)
    @staticmethod
    def _true_peak(path):
        """ebur128's true peak (dBTP, 4x oversampled) of the first audio track."""
        proc = sh("ffmpeg", "-nostdin", "-i", path, "-map", "0:a:0", "-af", "ebur128=peak=true", "-f", "null", "-")
        return float(re.findall(r"True peak:\s*Peak:\s*(-?[0-9.]+) dBFS", proc.stderr)[-1])

    @staticmethod
    def _rms_dbfs(samples):
        return 20 * math.log10(max(math.sqrt(sum(s * s for s in samples) / len(samples)), 1e-9) / 32768)

    def _make(self, name, expr, seconds):
        path = OUT / name
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", f"aevalsrc='{expr}':s=48000:d={seconds}",
           "-c:a", "pcm_s16le", path)
        return path

    def _tp_run(self, src, ceiling, name, *extra):
        out = OUT / name
        doc = json.loads(script("audio.py", src, "--limit", "--limit-mode", "true-peak", "--limit-ceiling", str(ceiling),
                                *extra, "-o", out, "--json").stdout)
        return out, doc

    def test_true_peak_limiter_holds_the_ceiling_between_the_samples(self):
        """#806 (1): a 12 kHz sine at 48 kHz, 45 degrees, amplitude 1.4 has samples of +-0.99 and a true
        peak 2.9 dB over full scale. --limit holds the samples (measured +2.6 dBTP out at -1); --limit-mode
        true-peak holds the true peak, and the result says so in a limiter block and a true_peak step."""
        src = self._make("tp_sine12k.wav", "1.4*sin(2*PI*12000*n/48000+PI/4)", 2)
        self.assertGreater(self._true_peak(src), 2.0, "the fixture's true peak is far over the ceiling")
        self.assertLess(max(abs(s) for s in self._pcm(src)) / 32768, 1.0, "...while no sample is: a sample limiter has nothing to see")
        sample = OUT / "tp_sine12k_sample.wav"
        script("audio.py", src, "--limit", "--limit-ceiling", "-1", "-o", sample)
        self.assertGreater(self._true_peak(sample), -0.9, "the sample limiter leaves the true peak over the ceiling (today's behaviour)")
        out, doc = self._tp_run(src, -1, "tp_sine12k_out.wav")
        measured = self._true_peak(out)
        self.assertLessEqual(measured, -0.9, f"measured {measured} dBTP")
        self.assertEqual(doc["limiter"], {"mode": "true-peak", "ceiling_dbtp": -1.0, "oversample": 4})
        step = next(s for s in doc["verification"] if s["step"] == "true_peak")
        self.assertTrue(step["ok"], step)
        self.assertAlmostEqual(step["measured"], measured, delta=0.05)
        self.assertEqual(step["expected"], -1.0)
        self.assertTrue(doc["verified"])
        self.assertIn("aresample=192000:filter_size=128:cutoff=0.995,alimiter=", doc["commands"][0])

    def test_true_peak_limiter_runs_its_second_pass_without_a_ceiling(self):
        """Without --limit-ceiling the limiter states no limit= (alimiter's own 1, 0 dB), and the second
        pass, which lowers that limit, read it with a pattern that did not match: a TypeError traceback,
        nothing on stdout, and the first pass's file left on disk. Full-scale white noise overshoots
        0 dBTP after the first pass; the second starts from 1 and holds the 0 dBTP ceiling."""
        src, out = OUT / "tp_noise.wav", OUT / "tp_noise_out.wav"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "anoisesrc=a=1:c=white:seed=7:d=2",
           "-ac", "2", "-c:a", "pcm_s16le", src)
        proc = script("audio.py", src, "--limit", "--limit-mode", "true-peak", "-o", out, "--json")
        self.assertNotIn("Traceback", proc.stderr)
        self.assertIn("pass 2", proc.stderr, "fixture: the first pass overshoots the ceiling")
        doc = json.loads(proc.stdout)
        step = next(s for s in doc["verification"] if s["step"] == "true_peak")
        self.assertEqual((doc["status"], step["expected"], step["ok"]), ("completed", 0.0, True), step)
        self.assertTrue(any("alimiter=limit=" in c for c in doc["commands"]), "the second pass states the limit it lowered")
        self.assertLessEqual(self._true_peak(out), 0.1)

    def test_true_peak_limiter_on_dynamic_material_keeps_its_loudness(self):
        """#806 (2): a quiet bed with sparse 12 kHz bursts (crest factor over 15 dB, the limiter acting on
        under 1 % of the samples) limited to -1 dBTP: true peak at the ceiling, integrated loudness within 0.5 LU.
        Synthetic: a drone and a gated tone for the bed, a 2 ms 12 kHz burst every 2 s, released in 5 ms (no speech recording ships here)."""
        src = self._make("tp_dynamic.wav", "(1-lt(mod(t,2),0.002))*(0.15*sin(2*PI*220*t)+0.1*sin(2*PI*330*t)+0.08*sin(2*PI*1500*t)*lt(mod(t,0.37),0.2))"
                         "+1.3*sin(2*PI*12000*t+PI/4)*lt(mod(t,2),0.002)", 8)
        pcm = self._pcm(src)
        crest = 20 * math.log10(max(abs(s) for s in pcm) / math.sqrt(sum(s * s for s in pcm) / len(pcm)))
        self.assertGreater(crest, 15, f"the fixture's crest factor is {crest:.1f} dB")
        self.assertGreater(self._true_peak(src), -0.5, "its true peak is over the ceiling")
        out, doc = self._tp_run(src, -1, "tp_dynamic_out.wav", "--limit-release", "5")
        got = self._pcm(out)
        changed = sum(1 for a, b in zip(pcm, got) if abs(a - b) > 64) / len(pcm)
        self.assertLess(changed, 0.01, f"the limiter acted on {changed:.2%} of the samples")
        self.assertLessEqual(self._true_peak(out), -0.9)
        self.assertLess(abs(integrated_lufs(out) - integrated_lufs(src)), 0.5)
        self.assertTrue(doc["verified"])

    def test_true_peak_limiter_adds_no_delay_and_keeps_the_length(self):
        """#806 (3): a click at sample 4800 comes out at sample 4800 (+-1) and the output has as many
        samples as the input; the oversampled limiter's look-ahead and the two resamplers are compensated."""
        src = self._make("tp_click.wav", "if(eq(n,4800),0.99,0)", 1)
        ref = self._pcm(src)
        self.assertEqual(max(range(len(ref)), key=lambda i: abs(ref[i])), 4800, "the fixture's click")
        for extra in ((), ("--limit-attack", "20")):
            with self.subTest(extra=extra):
                out, _ = self._tp_run(src, -6, "tp_click_out.wav", *extra)
                got = self._pcm(out)
                self.assertEqual(len(got), len(ref))
                self.assertLess(abs(got[4800]) / 32768, 0.99 - 0.1, "the click was limited")
                self.assertLessEqual(abs(max(range(len(got)), key=lambda i: abs(got[i])) - 4800), 1)

    def test_true_peak_limiter_leaves_a_signal_under_the_ceiling_alone(self):
        """#806 (4): material whose true peak is 9 dB under the ceiling comes back within the 48 -> 192 -> 48 kHz
        resampler's own error: the residual of a null test (output minus input) is at most -90 dBFS RMS."""
        src = self._make("tp_quiet.wav", "0.08*sin(2*PI*440*t)+0.05*sin(2*PI*3100*t)+0.03*sin(2*PI*9000*t)+0.02*sin(2*PI*15000*t)", 2)
        self.assertLess(self._true_peak(src), -10, "the fixture is well under the -1 dBTP ceiling")
        out, doc = self._tp_run(src, -1, "tp_quiet_out.wav")
        ref, got = self._pcm(src), self._pcm(out)
        self.assertEqual(len(ref), len(got))
        residual = self._rms_dbfs([a - b for a, b in zip(ref, got)])
        self.assertLessEqual(residual, -90, f"null-test residual {residual:.1f} dBFS RMS")
        self.assertTrue(doc["verified"])

    def test_limit_mode_sample_is_the_limiter_it_always_was(self):
        """#806 (5): no --limit-mode, and --limit-mode sample, write the same bytes from the same graph, and the
        graph has no resampler around the limiter."""
        src = self._make("tp_sample_src.wav", "1.4*sin(2*PI*12000*n/48000+PI/4)", 1)
        runs = []
        for n, extra in enumerate(((), ("--limit-mode", "sample"))):
            out = OUT / f"tp_sample_{n}.wav"
            doc = json.loads(script("audio.py", src, "--limit", "--limit-ceiling", "-1", *extra, "-o", out, "--json").stdout)
            runs.append((out.read_bytes(), doc))
        self.assertEqual(runs[0][0], runs[1][0])
        for _, doc in runs:
            self.assertIn("[0:a:0]alimiter=limit=0.891251:level=disabled:latency=1[main]", doc["commands"][0])
            self.assertNotIn("limiter", doc, "the limiter block is the true-peak mode's")
            self.assertNotIn("true_peak", [s["step"] for s in doc.get("verification", [])])

    def test_true_peak_limiter_dry_run_and_refusals(self):
        """#806 (6): --dry-run shows the plan (the oversampled graph and the limiter block) and measures nothing;
        --limit-mode needs --limit; --track refuses it."""
        out = OUT / "tp_dry.wav"
        proc = script("audio.py", self.mic, "--limit", "--limit-mode", "true-peak", "--limit-ceiling", "-1", "-o", out, "--dry-run", "--json")
        doc = json.loads(proc.stdout)
        self.assertEqual(doc["limiter"]["mode"], "true-peak")
        self.assertEqual(len(doc["commands"]), 1, "no measuring command in the plan")
        self.assertNotIn("ebur128", doc["commands"][0])
        self.assertIn("aresample=", doc["commands"][0])
        self.assertNotIn("true_peak", [s["step"] for s in doc.get("verification", [])])
        proc = script("audio.py", self.mic, "--limit-mode", "true-peak", "-o", OUT / "tp_bad.wav", expect_fail=True)
        self.assertIn("add --limit", proc.stderr)
        proc = script("audio.py", self.mic, "--limit", "--limit-mode", "bogus", "-o", OUT / "tp_bad.wav", expect_fail=True)
        self.assertIn("--limit-mode", proc.stderr)
        # --limit-mode needs --limit, which --track already refuses: the mode cannot reach a track
        proc = script("audio.py", self.mic, "--track", self.mic, "--limit", "--limit-mode", "true-peak", "-o", OUT / "tp_bad.mkv",
                      "--dry-run", "--json", expect_fail=True)
        self.assertEqual(json.loads(proc.stdout)["error"]["reason"], "track_rebuilds_sound")

    # ---------------------------------------------------------------- --gain-envelope (#808)
    GAIN_ENV = {"interpolation": "linear_db", "points": [{"t": 0.0, "gain_db": 0}, {"t": 12.0, "gain_db": 0}, {"t": 12.2, "gain_db": -6},
                                                         {"t": 15.5, "gain_db": -6}, {"t": 15.7, "gain_db": 0}]}

    @staticmethod
    def _gain_src(tmp, name, expr, seconds):
        """A mono 48 kHz 16-bit WAV of `expr` (an aevalsrc-style expression of t) written here, not by ffmpeg: a source
        the test makes itself cannot differ between the FFmpeg builds the suite runs on (an ffmpeg-made one came back
        empty on one macOS shard). The size is checked, so a short write names itself."""
        import wave
        path = Path(tmp) / name
        frames = round(seconds * 48000)
        code = compile(expr.replace("PI", "pi"), "<expr>", "eval")
        scope = {"__builtins__": {}}
        names = {"sin": math.sin, "pi": math.pi}
        pcm = bytearray()
        for i in range(frames):
            v = round(eval(code, scope, {**names, "t": i / 48000}) * 32768)  # noqa: S307 - the tests' own expressions
            pcm += max(-32768, min(32767, v)).to_bytes(2, "little", signed=True)
        with wave.open(str(path), "wb") as w:
            w.setnchannels(1)
            w.setsampwidth(2)
            w.setframerate(48000)
            w.writeframes(bytes(pcm))
        assert path.stat().st_size == 44 + 2 * frames, f"{path} is {path.stat().st_size} bytes, not {44 + 2 * frames}"
        return path

    def _window_db(self, pcm, start, seconds):
        return self._rms_dbfs(pcm[round(start * 48000):round((start + seconds) * 48000)])

    def _gain_run(self, tmp, src, name, *flags, **kw):
        out = Path(tmp) / name
        proc = script("audio.py", src, *flags, "-o", out, "--json", **kw)
        return out, json.loads(proc.stdout)

    def test_gain_envelope_holds_the_levels_and_lands_the_ramp(self):
        """#808 (1, 2): a steady -20 dBFS RMS sine through the envelope of the issue reads -20 +- 0.1 dB in 5-11 s and
        17-20 s and -26 +- 0.1 in 13-15 s, and the middle of the 200 ms ramp at 12.1 s is -23 +- 0.5 in a 10 ms window."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            src = self._gain_src(tmp, "tone.wav", "0.141421356*sin(2*PI*1000*t)", 22)
            ref = self._pcm(src)
            for a, b in ((5, 11), (13, 15), (17, 20), (12.095, 12.105)):
                self.assertAlmostEqual(self._window_db(ref, a, b - a), -20, delta=0.02, msg="the fixture is steady at -20 dBFS RMS")
            env = Path(tmp) / "env.json"
            env.write_text(json.dumps(self.GAIN_ENV))
            out, doc = self._gain_run(tmp, src, "rode.wav", "--gain-envelope", env)
            got = self._pcm(out)
            for (a, b), want in (((5, 11), -20), ((13, 15), -26), ((17, 20), -20)):
                self.assertAlmostEqual(self._window_db(got, a, b - a), want, delta=0.1, msg=f"{a}-{b} s")
            self.assertAlmostEqual(self._window_db(got, 12.095, 0.01), -23, delta=0.5)
            self.assertIn("aeval=", doc["commands"][0])
            self.assertNotIn("volume=", doc["commands"][0], "per sample, not the per-frame volume filter")
            self.assertEqual(doc["gain_envelope"], {"points": 5, "interpolation": "linear_db", "target": "main", "first_t": 0.0,
                                                    "last_t": 15.7, "measured": True})
            step = next(s for s in doc["verification"] if s["step"] == "gain_envelope")
            self.assertTrue(step["ok"], step)
            self.assertGreaterEqual(len(step["windows"]), 4)
            self.assertTrue(doc["verified"])
            # --gain-point says the same envelope: the same bytes
            points = [x for p in self.GAIN_ENV["points"] for x in ("--gain-point", f"{p['t']}={p['gain_db']}")]
            again, _ = self._gain_run(tmp, src, "rode_points.wav", *points)
            self.assertEqual(again.read_bytes(), out.read_bytes())

    def test_gain_envelope_step_changes_on_the_sample_of_each_point(self):
        """#808 (3): with step interpolation the gain changes at the sample a point's time falls on, to within one
        sample. The fixture is a sine riding a DC offset, so no sample is near zero and each one's gain can be read."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            src = self._gain_src(tmp, "offset.wav", "0.5+0.3*sin(2*PI*1000*t)", 20)
            ref = self._pcm(src)
            self.assertGreater(min(abs(s) for s in ref), 6000, "every sample of the fixture can be read")
            times = (12.0, 15.5, 17.0003)  # the last is between two samples
            points = ["--gain-point", "0=0"] + [x for t, db in zip(times, (-6, 0, -12)) for x in ("--gain-point", f"{t}={db}")]  # before the first point its value holds
            out, doc = self._gain_run(tmp, src, "step.wav", *points, "--gain-interpolation", "step")
            got = self._pcm(out)
            self.assertEqual(len(got), len(ref))
            ratio = [g / r for g, r in zip(got, ref)]
            want_gain = lambda n: 1.0 if n < 12.0 * 48000 else 0.5 if n < 15.5 * 48000 else 1.0 if n < 17.0003 * 48000 else 0.25
            changes = [n for n in range(1, len(ratio)) if abs(ratio[n] - ratio[n - 1]) > 0.1]
            self.assertEqual(len(changes), 3, "three jumps and nothing between them")
            for n, t in zip(changes, times):
                self.assertLessEqual(abs(n - math.ceil(t * 48000)), 1, f"the jump at {t} s is at sample {n}")
            for n in (0, 100, 12 * 48000 - 5, 12 * 48000 + 5, 15 * 48000, 16 * 48000, 19 * 48000):
                self.assertAlmostEqual(ratio[n], want_gain(n), delta=0.01, msg=f"sample {n}")
            self.assertEqual(doc["gain_envelope"]["interpolation"], "step")

    def test_gain_envelope_interpolations_differ_where_the_midpoint_says(self):
        """#808: from 0 dB at 2 s to -20 dB at 4 s, the middle (3 s) is -10 dB on linear_db and 20*log10(0.55) = -5.19 dB
        on linear_amplitude (a straight line between 1 and 0.1), each +-0.3 in a 10 ms window; the file's `interpolation` is the one used."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            src = self._gain_src(tmp, "tone.wav", "0.141421356*sin(2*PI*1000*t)", 6)
            self.assertAlmostEqual(self._window_db(self._pcm(src), 2.995, 0.01), -20, delta=0.02, msg="the fixture")
            for interp, want in (("linear_db", -30.0), ("linear_amplitude", -20 + 20 * math.log10(0.55))):
                with self.subTest(interp):
                    env = Path(tmp) / f"{interp}.json"
                    env.write_text(json.dumps({"interpolation": interp, "points": [{"t": 2, "gain_db": 0}, {"t": 4, "gain_db": -20}]}))
                    out, doc = self._gain_run(tmp, src, f"{interp}.wav", "--gain-envelope", env)
                    got = self._pcm(out)
                    self.assertAlmostEqual(self._window_db(got, 2.995, 0.01), want, delta=0.3)
                    self.assertAlmostEqual(self._window_db(got, 1, 0.5), -20, delta=0.05, msg="held before the first point")
                    self.assertAlmostEqual(self._window_db(got, 5, 0.5), -40, delta=0.05, msg="held after the last point")
                    self.assertEqual(doc["gain_envelope"]["interpolation"], interp)
                    self.assertTrue(doc["verified"])

    def test_gain_envelope_keeps_the_length_the_picture_and_the_sync(self):
        """#808 (4): the same number of samples out as in on a WAV; beside a picture the video packets are the
        source's (stream copy) and the sound starts and ends where it did."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            src = self._gain_src(tmp, "tone.wav", "0.141421356*sin(2*PI*1000*t)", 5)
            ref = self._pcm(src)
            out, _ = self._gain_run(tmp, src, "env.wav", "--gain-point", "1=0", "--gain-point", "2=-12")
            self.assertEqual(len(self._pcm(out)), len(ref))
            clip = Path(tmp) / "clip.mp4"
            sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=10:d=5", *riff_wave_args(str(src)), "-i", src,
               "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-shortest", clip)
            rode, doc = self._gain_run(tmp, clip, "rode.mp4", "--gain-point", "1=0", "--gain-point", "2=-12")

            def packets(path, kind):
                lines = sh("ffprobe", "-v", "error", "-select_streams", kind, "-show_entries", "packet=pts_time,size",
                           "-of", "csv=p=0", path).stdout.split()
                return lines

            self.assertEqual(packets(rode, "v:0"), packets(clip, "v:0"), "the picture is copied")
            a, b = probe(str(clip))["audio"], probe(str(rode))["audio"]
            self.assertAlmostEqual(float(b["start_time"] or 0), float(a["start_time"] or 0), delta=0.001)
            self.assertAlmostEqual(float(b["duration"]), float(a["duration"]), delta=0.025)
            self.assertTrue(doc["video"] and doc["verified"])

    def test_an_envelope_of_zero_db_is_a_null_test(self):
        """#808 (5): every point at 0 dB, on music-like material (three tones and noise-free): the output minus the
        input is at most -90 dBFS RMS."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            src = self._gain_src(tmp, "mix.wav", "0.2*sin(2*PI*440*t)+0.15*sin(2*PI*3100*t)+0.1*sin(2*PI*9000*t)", 4)
            ref = self._pcm(src)
            self.assertGreater(self._rms_dbfs(ref), -20, "the fixture has a signal to null")
            out, _ = self._gain_run(tmp, src, "zero.wav", "--gain-point", "0=0", "--gain-point", "2=0", "--gain-point", "3.5=0")
            got = self._pcm(out)
            self.assertEqual(len(got), len(ref))
            self.assertLessEqual(self._rms_dbfs([a - b for a, b in zip(ref, got)]), -90)

    def test_gain_envelope_rides_a_bed_before_it_is_mixed(self):
        """#808: --gain-envelope-target music lowers the bed 6 dB from 2 s on while the (silent) main track stays as it
        is; target main leaves the bed alone; a target with no such bed is refused."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            main = self._gain_src(tmp, "main.wav", "0", 6)
            bed = self._gain_src(tmp, "bed.wav", "0.141421356*sin(2*PI*440*t)", 6)
            self.assertAlmostEqual(self._window_db(self._pcm(bed), 3, 1), -20, delta=0.02, msg="the fixture")
            points = ("--gain-point", "1.9=0", "--gain-point", "2=-6", "--music", bed, "--music-volume", "0")
            out, doc = self._gain_run(tmp, main, "music.wav", *points, "--gain-envelope-target", "music")
            got = self._pcm(out)
            self.assertAlmostEqual(self._window_db(got, 0.5, 1), -20, delta=0.1)
            self.assertAlmostEqual(self._window_db(got, 3, 2), -26, delta=0.1)
            self.assertEqual((doc["gain_envelope"]["target"], doc["gain_envelope"]["measured"]), ("music", False))
            self.assertNotIn("gain_envelope", [s["step"] for s in doc["verification"]], "a mixed bed is not measured against the source")
            out, _ = self._gain_run(tmp, main, "main_target.wav", *points)
            self.assertAlmostEqual(self._window_db(self._pcm(out), 3, 2), -20, delta=0.1, msg="the main track's envelope leaves the bed alone")
            proc = script("audio.py", main, "--gain-point", "1=0", "--gain-envelope-target", "effects", "-o", Path(tmp) / "x.wav",
                          "--dry-run", "--json", expect_fail=True)
            self.assertEqual(json.loads(proc.stdout)["error"]["reason"], "gain_envelope_conflict")

    def test_a_started_bed_gain_envelope_keeps_the_beds_own_clock(self):
        """#816 with #808: a bed starts at output t=2, but its step envelope stays at -40 dB for
        the bed's first second. If the envelope ran after adelay, output t=2 would make it loud at once."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            main = self._gain_src(tmp, "main.wav", "0", 5)
            bed = self._gain_src(tmp, "bed.wav", "0.141421356*sin(2*PI*500*t)", 3)
            out, doc = self._gain_run(tmp, main, "started.wav", "--music", bed, "--music-volume", "0",
                                      "--music-start", "2", "--gain-point", "0=-40", "--gain-point", "1=0",
                                      "--gain-interpolation", "step", "--gain-envelope-target", "music")
            got = self._pcm(out)
            self.assertAlmostEqual(self._window_db(got, 2.2, 0.5), -60, delta=0.2,
                                   msg="the first second after the bed starts uses its t<1 gain")
            self.assertAlmostEqual(self._window_db(got, 3.2, 0.5), -20, delta=0.1,
                                   msg="the bed reaches 0 dB one second after its own start")
            command = doc["commands"][0]
            self.assertLess(command.index("aeval="), command.index("adelay="))
            self.assertEqual((doc["gain_envelope"]["target"], doc["gain_envelope"]["measured"]), ("music", False))
            self.assertNotIn("gain_envelope", [s["step"] for s in doc["verification"]])

            proc = script("audio.py", main, "--music", bed, "--music-start", "2", "--gain-point", "3.1=0",
                          "--gain-envelope-target", "music", "-o", Path(tmp) / "past.wav", "--json", expect_fail=True)
            error = json.loads(proc.stdout)["error"]
            self.assertEqual(error["reason"], "gain_envelope_past_end")
            self.assertEqual(error["details"]["duration"], 3.0, "the start does not extend the bed's own clock")

    def test_bed_gain_envelope_bounds_are_the_heard_reach(self):
        """#823 review: an unplaced bed keeps #808's output bound; a placed bed is bounded by
        its heard reach, except that looping removes the one-pass bound."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            main = self._gain_src(tmp, "main.wav", "0", 10)
            short = self._gain_src(tmp, "short.wav", "0", 3)
            long = self._gain_src(tmp, "long.wav", "0", 20)

            _, looped = self._gain_run(tmp, main, "looped.wav", "--music", short, "--music-loop",
                                       "--music-start", "2", "--gain-point", "7=0",
                                       "--gain-envelope-target", "music")
            self.assertEqual(looped["status"], "completed", "a loop reaches past one pass of its file")

            cut = script("audio.py", main, "--music", long, "--music-start", "2", "--gain-point", "8.1=0",
                         "--gain-envelope-target", "music", "-o", Path(tmp) / "cut.wav", "--json", expect_fail=True)
            cut_error = json.loads(cut.stdout)["error"]
            self.assertEqual(cut_error["reason"], "gain_envelope_past_end")
            self.assertEqual(cut_error["details"]["duration"], 8.0)

            _, unplaced = self._gain_run(tmp, main, "unplaced.wav", "--music", short, "--gain-point", "5=0",
                                         "--gain-envelope-target", "music")
            self.assertEqual(unplaced["status"], "completed", "#808 bounds an unplaced bed by the output")
            past = script("audio.py", main, "--music", short, "--gain-point", "10.1=0",
                          "--gain-envelope-target", "music", "-o", Path(tmp) / "past.wav", "--json", expect_fail=True)
            past_error = json.loads(past.stdout)["error"]
            self.assertEqual(past_error["reason"], "gain_envelope_past_end")
            self.assertEqual(past_error["details"]["duration"], 10.0)

    def test_a_started_bed_gain_envelope_uses_a_late_mains_output_bound(self):
        """#823 review: beside a copied picture, the main sound's lead does not extend
        the bed-time reach from its output-timeline start to the output-timeline cut."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            main, bed = Path(tmp) / "late.mp4", Path(tmp) / "bed.wav"
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:r=25:d=5",
               "-itsoffset", "2", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=3",
               "-map", "0:v", "-map", "1:a", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", main)
            self._gain_src(tmp, "bed.wav", "0", 10)
            # where the fixture's late main sound ends: an AAC encoder may add a few hundred samples
            # (the sound ended at 5.008 s on one Windows build), so the bound is asserted against it
            fields = json.loads(sh("ffprobe", "-v", "error", "-select_streams", "a:0", "-show_entries",
                                   "stream=start_time,duration:format=start_time,duration", "-of", "json", main).stdout)
            sound_end = min(float(fields["streams"][0]["start_time"]) + float(fields["streams"][0]["duration"])
                            - float(fields["format"]["start_time"]), float(fields["format"]["duration"]))
            self.assertAlmostEqual(sound_end, 5.0, delta=0.05, msg="the fixture's main sound ends near 5 s")

            _, accepted = self._gain_run(tmp, main, "accepted.mp4", "--music", bed, "--music-start", "2.5",
                                         "--gain-point", "2.49=0", "--gain-envelope-target", "music")
            self.assertEqual(accepted["status"], "completed")
            refused = script("audio.py", main, "--music", bed, "--music-start", "2.5",
                             "--gain-point", "2.52=0", "--gain-envelope-target", "music",
                             "-o", Path(tmp) / "refused.mp4", "--json", expect_fail=True)
            error = json.loads(refused.stdout)["error"]
            self.assertEqual(error["reason"], "gain_envelope_past_end")
            self.assertAlmostEqual(error["details"]["duration"], sound_end - 2.5, delta=0.002)

    def test_a_started_late_bed_rebases_before_its_gain_envelope(self):
        """#823 review: beside a copied picture, a late bed's file PTS is removed before aeval,
        so a step at bed t=1 stays quiet for the first second after the requested start."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            main, bed, out = Path(tmp) / "main.mp4", Path(tmp) / "late.mkv", Path(tmp) / "out.mp4"
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:r=25:d=5",
               "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=5", "-map", "0:v", "-map", "1:a",
               "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", main)
            sh("ffmpeg", "-y", "-v", "error", "-itsoffset", "2", "-f", "lavfi", "-i",
               "sine=f=500:r=48000:d=3,volume=4", "-c:a", "pcm_s16le", bed)
            self.assertGreater(float(probe(str(bed))["audio"]["start_time"]), 1.9, "the fixture starts late")
            doc = json.loads(script("audio.py", main, "--music", bed, "--music-volume", "0", "--music-start", "1",
                                    "--gain-point", "0=-40", "--gain-point", "1=0", "--gain-interpolation", "step",
                                    "--gain-envelope-target", "music", "-o", out, "--json").stdout)
            got = self._timeline_pcm(out)
            self.assertAlmostEqual(self._window_db(got, 1.2, 0.5), -49, delta=1.0)
            self.assertAlmostEqual(self._window_db(got, 2.2, 0.5), -9, delta=1.0)
            command = doc["commands"][0]
            self.assertLess(command.index("asetpts=PTS-STARTPTS"), command.index("aeval="))

    def test_selected_channel_is_not_measured_against_the_whole_track(self):
        from audio import GAIN_TOLERANCE_DB, window_rms

        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            src = Path(tmp) / "stereo.wav"
            sh("ffmpeg", "-v", "error", "-f", "lavfi", "-i",
               "aevalsrc=0.4*sin(2*PI*440*t)|0.04*sin(2*PI*440*t):s=48000:d=1", src)
            mix_db = window_rms(str(src), 0.4, 0.2, 0)
            self.assertIsNotNone(mix_db)
            for channel in (0, 1):
                with self.subTest(channel=channel):
                    _, result = self._gain_run(tmp, src, f"ch{channel}.wav", "--channel", str(channel), "--gain-point", "0=0")
                    channel_db = window_rms(str(Path(tmp) / f"ch{channel}.wav"), 0.4, 0.2, 0)
                    self.assertIsNotNone(channel_db)
                    self.assertGreater(abs(channel_db - mix_db), GAIN_TOLERANCE_DB)
                    self.assertFalse(result["gain_envelope"]["measured"])
                    self.assertNotIn("gain_envelope", [step["step"] for step in result["verification"]])
                    self.assertTrue(result["verified"], result["verification"])

    def test_an_envelope_beside_an_eq_or_a_pan_is_not_held_to_the_written_level(self):
        """#808 with #804 and #809: the envelope's check compares the written level with the envelope's gain, which an EQ or a
        pan changes too (a pan of 0 is -3 dB on a mono source), so beside either the level is not held to the envelope."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            src = self._gain_src(tmp, "tone.wav", "0.141421356*sin(2*PI*1000*t)", 4)
            self.assertAlmostEqual(self._window_db(self._pcm(src), 0.5, 1), -20, delta=0.02, msg="the fixture")
            _, alone = self._gain_run(tmp, src, "alone.wav", "--gain-point", "0=0", "--gain-point", "2=-6")
            self.assertTrue(alone["gain_envelope"]["measured"], "the envelope alone is measured")
            self.assertIn("gain_envelope", [v.get("step") for v in alone["verification"]])
            for extra in (("--pan", "0"), ("--eq", "peak:1000:+3")):
                with self.subTest(extra=extra):
                    _, doc = self._gain_run(tmp, src, "beside.wav", "--gain-point", "0=0", "--gain-point", "2=-6", *extra)
                    self.assertFalse(doc["gain_envelope"]["measured"])
                    self.assertNotIn("gain_envelope", [v.get("step") for v in doc.get("verification", [])])

    def test_gain_envelope_refusals_come_before_ffmpeg_runs(self):
        """#808 (6): a time that does not increase, a gain out of range, a point after the end of the media, both ways of
        giving the envelope, --tempo, a broken file and --track are refused (kind input, a reason), with no output and no command."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            src = self._gain_src(tmp, "tone.wav", "0.1*sin(2*PI*1000*t)", 3)
            doc_file = Path(tmp) / "env.json"

            def refused(reason, *flags, doc=None, ext="wav"):
                out = Path(tmp) / f"{reason}.{ext}"
                if doc is not None:
                    doc_file.write_text(doc if isinstance(doc, str) else json.dumps(doc))
                proc = script("audio.py", src, *flags, "-o", out, "--json", expect_fail=True)
                err = json.loads(proc.stdout)["error"]
                self.assertEqual((err["kind"], err["reason"]), ("input", reason), proc.stdout)
                self.assertFalse(out.exists())
                self.assertFalse(json.loads(proc.stdout).get("commands"), "refused before any command was planned")

            refused("gain_envelope_order", "--gain-point", "2=0", "--gain-point", "1=-3")
            refused("gain_envelope_order", "--gain-point", "1=0", "--gain-point", "1=-3")  # equal times are a jump of step only
            refused("gain_envelope_order", "--gain-point=-1=0")
            refused("gain_envelope_range", "--gain-point", "1=-97")
            refused("gain_envelope_range", "--gain-point", "1=24.5")
            refused("gain_envelope_past_end", "--gain-point", "1=0", "--gain-point", "3.5=-3")
            refused("gain_envelope_conflict", "--gain-envelope", doc_file, "--gain-point", "1=0", doc={"points": []})
            refused("gain_envelope_conflict", "--gain-envelope", doc_file, "--gain-interpolation", "step", doc={"points": [{"t": 1, "gain_db": 0}]})
            refused("gain_envelope_conflict", "--gain-point", "1=0", "--tempo", "1.1")
            refused("gain_envelope_invalid", "--gain-point", "one=0")
            refused("gain_envelope_invalid", "--gain-envelope", doc_file, doc="{not json")
            refused("gain_envelope_invalid", "--gain-envelope", doc_file, doc={"points": []})
            refused("gain_envelope_invalid", "--gain-envelope", doc_file, doc={"points": [{"t": "1", "gain_db": 0}]})
            refused("gain_envelope_invalid", "--gain-envelope", doc_file, doc={"interpolation": "cubic", "points": [{"t": 1, "gain_db": 0}]})
            refused("gain_envelope_invalid", "--gain-envelope", Path(tmp) / "missing.json")
            refused("track_rebuilds_sound", "--gain-point", "1=0", "--track", src, ext="mkv")
            # a jump is what step is for: equal times are accepted there
            out = Path(tmp) / "jump.wav"
            script("audio.py", src, "--gain-point", "1=0", "--gain-point", "1=-6", "--gain-interpolation", "step", "-o", out, "--json")
            self.assertAlmostEqual(self._window_db(self._pcm(out), 2, 0.5), self._window_db(self._pcm(src), 2, 0.5) - 6, delta=0.05)

    def test_gain_envelope_dry_run_plans_and_measures_nothing(self):
        """#808: --dry-run shows the graph and the envelope's facts, runs no ffmpeg and has no gain_envelope step."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            doc = json.loads(script("audio.py", self.mic, "--gain-point", "0.1=0", "--gain-point", "0.2=-6", "-o", Path(tmp) / "plan.wav",
                                    "--dry-run", "--json").stdout)
            self.assertEqual(doc["gain_envelope"]["measured"], False)
            self.assertEqual(len(doc["commands"]), 1)
            self.assertIn("aeval=", doc["commands"][0])
            self.assertNotIn("gain_envelope", [s["step"] for s in doc.get("verification", [])])

    def test_a_long_envelope_is_one_balanced_expression_and_still_lands(self):
        """#808: 6000 points (an automatic mixer's output: -6 dB and 0 dB alternating every 100 ms for 30 s) are a graph far
        past one command-line argument, handed to ffmpeg in a file; the level in windows from the first to the last
        stretch still follows the envelope."""
        with tempfile.TemporaryDirectory(dir=OUT) as tmp:
            src = self._gain_src(tmp, "tone.wav", "0.141421356*sin(2*PI*1000*t)", 30)
            points = [{"t": round(i * 0.005, 3), "gain_db": 0 if (i // 20) % 2 == 0 else -6} for i in range(6000)]
            env = Path(tmp) / "long.json"
            env.write_text(json.dumps({"interpolation": "step", "points": points}))
            out, doc = self._gain_run(tmp, src, "long.wav", "--gain-envelope", env)
            self.assertGreater(len(doc["commands"][0]), 100_000, "the fixture is a graph that needs a file")
            got = self._pcm(out)
            for start, want in ((0.02, -20), (0.12, -26), (14.52, -26), (29.72, -26), (29.82, -20)):
                self.assertAlmostEqual(self._window_db(got, start, 0.05), want, delta=0.1, msg=f"at {start} s")
            self.assertTrue(doc["verified"])

    def test_audio_pad_and_trim_are_exact_to_the_sample(self):
        """#478: the sound was conformed with `atrim=0:{dur:.3f}`, to the millisecond, so a length
        that is not a whole millisecond came out up to 24 samples (48 kHz) off. A replacement that
        is shorter (padded), longer (trimmed), and a music bed now give the input's sample count,
        at 48 kHz and at 44.1 kHz."""
        for rate, samples in ((48000, 59244), (44100, 54433)):
            src = OUT / f"exact_src_{rate}.wav"
            sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
               f"sine=f=440:sample_rate={rate}", "-af", f"atrim=end_sample={samples}", "-c:a", "pcm_s16le", src)
            self.assertEqual(self._samples(src)[2], samples, "fixture")
            self.assertNotEqual(round(round(samples / rate, 3) * rate), samples, "not a whole millisecond: the old rounding missed it")
            beds = {}
            for name, secs in (("short", 0.7), ("long", 2.0)):
                beds[name] = OUT / f"exact_bed_{name}_{rate}.wav"
                sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
                   f"sine=f=660:sample_rate={rate}:d={secs}", "-c:a", "pcm_s16le", beds[name])
            for flags in (("--replace", beds["short"]), ("--replace", beds["long"]), ("--music", beds["long"])):
                with self.subTest(rate=rate, flags=flags[0], bed=Path(flags[1]).stem):
                    out = OUT / f"exact_out_{rate}.wav"
                    script("audio.py", src, *flags, "-o", out)
                    self.assertEqual(self._samples(out)[1], rate)
                    self.assertEqual(self._samples(out)[2], samples)
                    self.assertEqual(len(self._pcm(out)), samples)

    def test_audio_that_starts_after_the_picture_still_ends_with_it(self):
        """Review of #492: the sample count that replaced the millisecond trim (#478) does not move
        timestamps, so sound that starts 0.3 s into the picture was padded to the picture's length
        in samples and ran 0.3 s past it. It ends with the picture, as it did before."""
        base = OUT / "late_base.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=d=2:s=160x120:r=25",
           "-f", "lavfi", "-i", "sine=d=2", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", base)
        late = OUT / "late_src.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-i", base, "-itsoffset", "0.3", "-i", base,
           "-map", "0:v", "-map", "1:a", "-c", "copy", "-t", "2", late)
        self.assertGreater(float(probe(str(late))["audio"].get("start_time") or 0), 0.2, "fixture: the sound starts late")
        out = OUT / "late_out.mp4"
        script("audio.py", late, "--voice", "light", "-o", out)
        ends = json.loads(subprocess.run(
            ["ffprobe", "-v", "error", "-select_streams", "a:0", "-show_entries", "stream=start_time,duration", "-of", "json",
             str(out)], capture_output=True, text=True, check=True).stdout)["streams"][0]
        self.assertLess(float(ends["start_time"]) + float(ends["duration"]), 2.0 + 0.05)

    @staticmethod
    def _frequency(pcm, rate, lo, hi):
        """The frequency of a pure tone over samples lo..hi, from its zero crossings."""
        part = pcm[lo:hi]
        crossings = sum(1 for a, b in zip(part, part[1:]) if (a < 0) != (b < 0))
        return crossings / 2 / ((hi - lo) / rate)

    def test_audio_tempo_under_a_music_bed_ends_on_the_sample(self):
        """#470/#696: atempo followed by conform_to_length (apad=whole_len, atrim=end_sample,
        atrim=end) is the chain that never ended on FFmpeg 8.0.1 in fit.py's -af form (#514).
        audio.py runs it inside -filter_complex after amix, which returned on 8.0.1 when measured
        (rayw-lab, 2026-11-22); this pins it in CI, whose ubuntu-latest job is FFmpeg 8.0.1."""
        tone, bed = OUT / "tempo_bed_tone.wav", OUT / "tempo_bed_music.wav"
        for path, f in ((tone, 440), (bed, 660)):
            sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", f"sine=f={f}:sample_rate=48000:d=3", path)
        for factor, samples in ((1.25, 115200), (0.5, 288000), (2.0, 72000)):
            with self.subTest(tempo=factor):
                out = OUT / "tempo_bed_out.wav"
                doc = json.loads(script("audio.py", tone, "--tempo", str(factor), "--music", bed, "-o", out, "--json").stdout)
                self.assertIn("atempo=", doc["commands"][-1])
                self.assertIn(f"apad=whole_len={samples},atrim=end_sample={samples},atrim=end=", doc["commands"][-1])
                self.assertTrue(doc["verified"], doc["verification"])
                self.assertEqual(len(self._pcm(out)), samples)

    def test_audio_tempo_keeps_the_pitch_and_length_samples_is_exact(self):
        """#486: --tempo changes the tempo with atempo, chained in 0.5..2.0 stages outside that
        range, and --length-samples pads or trims to an exact sample count. The output has the
        asked-for length to the sample, and a 440 Hz tone measures 440 Hz after it."""
        src = OUT / "tempo_440.wav"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "sine=f=440:sample_rate=48000:d=2",
           "-c:a", "pcm_s16le", src)
        ref = self._pcm(src)
        self.assertAlmostEqual(self._frequency(ref, 48000, 4800, 86400), 440, delta=2)
        for factor, steps in ((1.5, [1.5]), (0.3, [0.5, 0.6]), (3.0, [2.0, 1.5]), (0.8, [0.8])):
            with self.subTest(tempo=factor):
                n = round(96000 / factor) + 17  # a little past what atempo gives: the tail is padded
                out = OUT / "tempo_out.wav"
                doc = json.loads(script("audio.py", src, "--tempo", str(factor), "--length-samples", str(n),
                                        "-o", out, "--json").stdout)
                self.assertTrue(doc["verified"], doc["verification"])
                self.assertEqual(doc["timing"]["atempo"], steps)
                self.assertAlmostEqual(math.prod(doc["timing"]["atempo"]), factor, places=9)
                step = next(s for s in doc["verification"] if s["step"] == "length_samples")
                self.assertEqual((step["measured"], step["expected"], step["tolerance_samples"]), (n, n, 0))
                got = self._pcm(out)
                self.assertEqual(len(got), n)
                self.assertEqual(self._samples(out)[2], n)
                self.assertAlmostEqual(self._frequency(got, 48000, n // 10, n * 8 // 10), 440, delta=4.4,
                                       msg="the pitch is unchanged (within 1 %)")
        # trimmed as well as padded, without --tempo
        out = OUT / "tempo_trim.wav"
        doc = json.loads(script("audio.py", src, "--length-samples", "48001", "-o", out, "--json").stdout)
        self.assertTrue(doc["verified"], doc["verification"])
        self.assertEqual(len(self._pcm(out)), 48001)
        # An Opus file of a 44.1 kHz track is written at 48 kHz, so N samples at 44.1 kHz is not
        # the file's count: refused with the way out, and exact once the rate is one Opus has
        src441 = OUT / "tempo_441.wav"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "sine=f=440:sample_rate=44100:d=2",
           "-c:a", "pcm_s16le", src441)
        (OUT / "len.opus").unlink(missing_ok=True)
        proc = script("audio.py", src441, "--length-samples", "44100", "-o", OUT / "len.opus", "--json", expect_fail=True)
        err = json.loads(proc.stdout)["error"]
        self.assertEqual(err["kind"], "input")
        self.assertIn("--sample-rate 48000", json.dumps(err))
        self.assertFalse((OUT / "len.opus").exists())
        # a rate Opus codes at is not the rate it decodes at: 16 kHz in is 48 kHz out
        proc = script("audio.py", src441, "--sample-rate", "16000", "--length-samples", "16000", "-o", OUT / "len.opus",
                      "--json", expect_fail=True)
        self.assertEqual(json.loads(proc.stdout)["error"]["kind"], "input")
        self.assertFalse((OUT / "len.opus").exists())
        doc = json.loads(script("audio.py", src441, "--sample-rate", "48000", "--length-samples", "48000",
                                "-o", OUT / "len.opus", "--json").stdout)
        self.assertTrue(doc["verified"], doc["verification"])
        # without --length-samples nothing is refused
        script("audio.py", src441, "-o", OUT / "plain.opus")
        # a fade-out ends where the output ends: timed on the 2 s source it sat past the 1 s trim
        # and was never heard (review of #492)
        out = OUT / "tempo_trim_fade.wav"
        script("audio.py", src, "--length-samples", "48000", "--fade-out", "0.5", "-o", out)
        faded = self._pcm(out)
        self.assertEqual(len(faded), 48000)
        peak = lambda lo, hi: max(abs(v) for v in faded[lo:hi])  # noqa: E731
        self.assertLess(peak(47000, 48000), 0.1 * peak(12000, 24000), "the last 20 ms are faded down")
        self.assertGreater(peak(23000, 24000), 0.9 * peak(12000, 13000), "and the fade starts at 0.5 s, not before")
        # refusals: the input's own sound beside a copied picture, an exact length beside one, a range
        for argv, needle in ((("--tempo", "1.2", "-o", OUT / "tempo_x.mp4"), "stream-copied"),
                             (("--length-samples", "1000", "-o", OUT / "tempo_x.mp4"), "audio output"),
                             (("--tempo", "20", "-o", OUT / "tempo_x.wav"), "0.1..10"),
                             (("--length-samples", "0", "-o", OUT / "tempo_x.wav"), "positive")):
            with self.subTest(argv=argv[:2]):
                proc = script("audio.py", self.src, *argv, "--json", expect_fail=True)
                err = json.loads(proc.stdout)["error"]
                self.assertEqual(err["kind"], "input")
                self.assertIn(needle, err["message"])

    def test_audio_sample_rate_and_channel_are_checked_on_the_output(self):
        """#487: --sample-rate resamples, --channel N keeps one channel by index; both are read
        back from the output with probe as verification steps, and the kept channel is the one
        asked for (each channel of the fixture is its own tone)."""
        tones = (200, 300, 500, 700)
        src = OUT / "quad_tones.wav"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error",
           *[a for f in tones for a in ("-f", "lavfi", "-i", f"sine=f={f}:sample_rate=48000:d=1")],
           "-filter_complex", "[0][1][2][3]amerge=inputs=4", "-c:a", "pcm_s16le", src)
        self.assertEqual(probe(str(src))["audio"]["channels"], 4, "fixture")
        for index, rate in ((0, 44100), (2, 16000), (3, None)):
            with self.subTest(channel=index, rate=rate):
                out = OUT / "quad_pick.wav"
                doc = json.loads(script("audio.py", src, "--channel", str(index),
                                        *(("--sample-rate", str(rate)) if rate else ()), "-o", out, "--json").stdout)
                self.assertTrue(doc["verified"], doc["verification"])
                steps = {s["step"]: s for s in doc["verification"]}
                self.assertEqual((steps["channels"]["expected"], steps["channels"]["measured"]), (1, 1))
                a = probe(str(out))["audio"]
                self.assertEqual(a["channels"], 1)
                self.assertEqual(int(a["sample_rate"]), rate or 48000)
                if rate:
                    self.assertEqual((steps["sample_rate"]["expected"], steps["sample_rate"]["measured"]), (rate, rate))
                else:
                    self.assertNotIn("sample_rate", steps)
                got = self._pcm(out)
                self.assertAlmostEqual(self._frequency(got, rate or 48000, len(got) // 10, len(got) * 9 // 10),
                                       tones[index], delta=tones[index] * 0.01)
        # --stereo duplicates the kept channel; a rate alone resamples a kept picture's sound too
        doc = json.loads(script("audio.py", src, "--channel", "1", "--stereo", "-o", OUT / "quad_pick_st.wav", "--json").stdout)
        self.assertTrue(doc["verified"], doc["verification"])
        self.assertEqual(probe(str(OUT / "quad_pick_st.wav"))["audio"]["channels"], 2)
        mp4 = OUT / "rate_video.mp4"
        doc = json.loads(script("audio.py", self.src, "--sample-rate", "44100", "-o", mp4, "--json").stdout)
        self.assertTrue(doc["verified"], doc["verification"])
        self.assertEqual(int(probe(str(mp4))["audio"]["sample_rate"]), 44100)
        self.assertIsNotNone(probe(str(mp4))["video"])
        for argv, needle in ((("--channel", "4"), "0..3"), (("--channel", "0", "--downmix"), "contradict"),
                             (("--sample-rate", "10"), "1000..768000")):
            with self.subTest(argv=argv):
                proc = script("audio.py", src, *argv, "-o", OUT / "quad_x.wav", "--json", expect_fail=True)
                err = json.loads(proc.stdout)["error"]
                self.assertEqual(err["kind"], "input")
                self.assertIn(needle, err["message"])

    def test_audio_denoise_strength_range_matches_what_afftdn_accepts(self):
        """--denoise-strength is afftdn's nf, which ffmpeg accepts only in -80..-20: both ends of the
        accepted 20..60 produce a file, and 12 (once accepted, then exit 222 inside ffmpeg) is refused first."""
        for strength in ("20", "60"):
            out = OUT / f"denoise_{strength}.wav"
            data = json.loads(script("audio.py", self.mic, "--denoise", "--denoise-strength", strength, "-o", out, "--json").stdout)
            self.assertIn(f"afftdn=nf=-{strength}:tn=1", data["commands"][0])
            self.assertTrue(out.exists() and out.stat().st_size > 0, strength)
        for strength in ("12", "19.99", "61"):
            proc = script("audio.py", self.mic, "--denoise", "--denoise-strength", strength, "-o", OUT / "denoise_bad.wav",
                          "--json", expect_fail=True)
            doc = json.loads(proc.stdout)
            self.assertEqual(doc["error"]["kind"], "input", strength)
            self.assertIn("20..60", doc["error"]["message"])
            self.assertNotIn("$ ", proc.stderr, "refused before ffmpeg ran")

    # ------------------------------------------- the track measured is the track written
    def test_loudness_measures_the_track_it_normalises(self):
        """A110: pass 1 had no -map, so FFmpeg measured the track with the most channels (a:1,
        about -22 LUFS) while pass 2 normalised a:0 (-32 LUFS) with that gain: a -16 target came
        out more than 10 LU short and the run reported the other track's input loudness. Both passes now read a:0."""
        src = make_multistream(OUT / "multi_loud.mkv")
        for ext in (".mkv", ".wav"):
            with self.subTest(output=ext):
                out = OUT / f"multi_loud_norm{ext}"
                d = json.loads(script("loudness.py", src, "-I", "-16", "-o", out, "--json").stdout)
                self.assertClose(float(d["measured"]["input_i"]), MULTI_PROBED["lufs"], 1.0)
                self.assertEqual(written_track(out), "a:0")
                self.assertClose(integrated_lufs(out), -16.0, 1.0)

    def test_audio_mono_folds_the_track_audio_stream_picks(self):
        """A128: --mono read the channel count of a:0, not of the --audio-stream track: a stereo
        track 1 beside a mono track 0 came out stereo, and a mono track 1 beside a stereo track 0
        went through the stereo pan and lost 6 dB."""
        for mono_first in (True, False):
            with self.subTest(mono_first=mono_first):
                src = make_multistream(OUT / f"multi_mono_{int(mono_first)}.mkv", mono_first=mono_first)
                out = OUT / f"multi_mono_{int(mono_first)}_out.mkv"
                script("audio.py", src, "--audio-stream", "1", "--mono", "-o", out)
                self.assertEqual(probe(str(out))["audio"]["channels"], 1)
                self.assertEqual(written_track(out), "a:1")
                if not mono_first:  # a mono track stays at its own level
                    self.assertClose(integrated_lufs(out), integrated_lufs(src, "a:1"), 0.5)

    def test_shared_measurements_read_the_track_probe_describes(self):
        """The measuring helpers silence, sync, scenes, multicam, join and cut call took FFmpeg's
        default track (the one with the most channels) while those tools write a:0."""
        import _common
        src = make_multistream(OUT / "multi_measure.mkv")
        first, second = (_common.measured_level_dbfs(str(src), seconds=None, audio_stream=n) for n in (0, 1))
        self.assertGreater(second["peak_dbfs"] - first["peak_dbfs"], 5.0, "the fixture's tracks differ in level")
        self.assertEqual(_common.measured_level_dbfs(str(src), seconds=None), first)
        # a:0 is the sine source's 1/8 amplitude at volume 0.3
        samples = _common.decode_pcm_mono(str(src), 8000, seconds=1.0)
        self.assertClose(20 * math.log10(max(abs(x) for x in samples)), first["peak_dbfs"], 1.0)


class AudiogramTests(MediaFixtures):
    """1.16: waveform.py over a still plate. The command line without any of the new flags must
    stay byte-identical to 1.15, which is the whole reason this is not a new tool."""

    @staticmethod
    def _plan(*args):
        """The ffmpeg command a run would build, from its own --dry-run plan."""
        doc = json.loads(script("waveform.py", *args, "--dry-run", "--json").stdout)
        cmd = doc["commands"][0]
        return shlex.split(cmd) if isinstance(cmd, str) else list(cmd)

    def _plate(self, w=1080, h=1920):
        png = OUT / f"ag_plate_{w}x{h}.png"
        if not png.exists():
            mp4 = OUT / f"ag_plate_{w}x{h}.mp4"
            script("background.py", "--width", str(w), "--height", str(h),
                   "--gradient", "#1a2b3c:#cc3333", "--duration", "1", "-o", mp4)
            sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-i", mp4, "-frames:v", "1", png)
        return png

    # The exact command line 1.15.1 built for `waveform.py IN --width 640 --height 360 -o OUT`,
    # taken from a checkout of origin/main and pinned here. Only the ffmpeg binary, the input and
    # the output are substituted; every other argument, and their order, is the pin.
    WAVEFORM_1_15_1 = [
        "{ffmpeg}", "-hide_banner", "-loglevel", "error", "-nostdin", "-y",
        "-protocol_whitelist", "file",  # since #572, on every input; the one change to the pin
        "-i", "{input}",
        "-filter_complex",
        "color=c=black:s=640x360:r=25[bg];[0:a:0]showwaves=s=640x360:mode=line:rate=25:"
        "split_channels=0:colors=lime[vis];[bg][vis]overlay=format=auto",
        "-map", "0:a:0",
        "-c:v", "libx264", "-preset", "medium", "-crf", "18", "-pix_fmt", "yuv420p",
        "-movflags", "+faststart",
        "{bt709}",   # bt709_tag_args(): three tag pairs up to FFmpeg 7.0, one -x264-params from 7.1
        "-c:a", "aac", "-b:a", "192k",
        "-t", "12.000", "-shortest", "{output}",
    ]

    def test_waveform_without_image_is_byte_identical_to_1_15(self):
        """The whole argv, not a handful of substrings: a run with none of the audiogram flags
        must build the command line 1.15.1 built, argument for argument and in the same order.
        This is the assertion that makes "the audiogram is four flags on waveform.py, not a second
        tool" checkable instead of asserted."""
        out = OUT / "ag_identical.mp4"
        plan = self._plan(self.src, "--width", "640", "--height", "360", "-o", out)
        # 1.15.1 called bt709_tag_args() too, so the tag spelling follows the ffmpeg on this
        # machine (macOS CI runs 7.x, where the tags travel as -x264-params); the pin is the
        # argv around it.
        sys.path.insert(0, str(SCRIPTS))
        from _common import bt709_tag_args, runner
        expected = []
        for part in self.WAVEFORM_1_15_1:
            if part == "{bt709}":
                expected.extend(bt709_tag_args())
            else:
                expected.append(part.format(ffmpeg=plan[0], input=str(self.src), output=str(out)))
        # and the AAC coder the runner names from FFmpeg 9.1 on (#659), on the line every command takes
        expected = runner.pin_aac_coder(expected)
        # 2.10.3: the default lime waves have chroma, so they and the plate are made in RGB and
        # converted to the BT.709 the output is tagged with (drawn colours); 1.15.1's graph is
        # otherwise unchanged -- and byte for byte unchanged for grey waves (below)
        graph = expected.index("-filter_complex") + 1
        pinned = expected[graph]
        expected[graph] = (pinned.replace("r=25[bg]", "r=25,format=rgb24,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p[bg]")
                           .replace("colors=lime[vis]", "colors=lime,scale=out_color_matrix=bt709:out_range=tv,format=yuva420p[vis]"))
        self.assertEqual(plan, expected)
        grey = self._plan(self.src, "--width", "640", "--height", "360", "--color", "white", "-o", out)
        expected[graph] = pinned.replace("colors=lime", "colors=white")
        self.assertEqual(grey, expected)

    def test_audiogram_graph_has_one_overlay_per_layer(self):
        plate = self._plate(640, 360)
        plan = self._plan(self.src, "--image", plate, "--width", "640", "--height", "360",
                          "-o", OUT / "ag_graph.mp4")
        joined = " ".join(plan)
        self.assertEqual(joined.count("overlay="), 1, "one overlay: the plate and the visualisation")
        self.assertIn("-loop", plan)
        self.assertIn("[1:v]scale=640:360:force_original_aspect_ratio=increase,crop=640:360", joined)
        self.assertIn("format=rgba[plate]", joined)
        self.assertIn("[v]", plan)

    def test_audiogram_position_maps_to_y(self):
        plate = self._plate(640, 360)
        base = [self.src, "--image", plate, "--width", "640", "--height", "360",
                "--vis-height", "0.5"]
        for position, expect_y in (("top", "y=0"), ("centre", "y=90"),
                                   ("bottom", "y=180"), ("strip", "y=180")):
            with self.subTest(position=position):
                joined = " ".join(self._plan(*base, "--position", position,
                                             "-o", OUT / f"ag_pos_{position}.mp4"))
                self.assertIn(expect_y, joined)
                self.assertIn("showwaves=s=640x180:", joined, "the band is --vis-height of the frame")

    def test_audiogram_platform_frame_comes_from_platforms_table(self):
        sys.path.insert(0, str(SCRIPTS))
        import importlib
        frame = importlib.import_module("_platforms").PLATFORMS["reels"]["frame"]
        joined = " ".join(self._plan(self.src, "--image", self._plate(), "--platform", "reels",
                                     "-o", OUT / "ag_reels.mp4"))
        self.assertIn(f"crop={frame['w']}:{frame['h']}", joined)
        # podcast has no frame: refused, not guessed at
        script("waveform.py", self.src, "--platform", "podcast", "-o", OUT / "ag_pod.mp4",
               expect_fail=True)

    def test_audiogram_refuses_a_url_image(self):
        proc = script("waveform.py", self.src, "--image", "https://example.com/cover.png",
                      "-o", OUT / "ag_url.mp4", expect_fail=True)
        self.assertIn("no network access", proc.stderr)
        script("waveform.py", self.src, "--image", "/nonexistent/cover.png",
               "-o", OUT / "ag_missing.mp4", expect_fail=True)
        # an image and a colour plate are two answers to the same question
        script("waveform.py", self.src, "--image", self._plate(), "--background", "white",
               "-o", OUT / "ag_both.mp4", expect_fail=True)

    def test_audiogram_frame_rate_is_the_one_the_run_announced(self):
        """A looped still defaults to 25 fps and overlay takes its rate from the first input, so
        the plate silently decided the output's frame rate: `--platform tiktok` printed 30 fps and
        wrote a 25 fps file. The rate is now part of what the run verifies."""
        plate = self._plate()
        out = OUT / "ag_fps.mp4"
        res = json.loads(script("waveform.py", self.src, "--image", plate, "--platform", "tiktok",
                                "--json", "-o", out).stdout)
        rate = sh("ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
                  "stream=r_frame_rate", "-of", "csv=p=0", out).stdout.strip()
        self.assertEqual(rate, "30/1", "the plate decided the frame rate instead of --platform")
        self.assertTrue(res["audiogram"]["verified"])
        self.assertIn("-framerate", self._plan(self.src, "--image", plate, "--platform", "tiktok",
                                               "-o", OUT / "ag_fps2.mp4"))
        # the colour-plate path never had the bug and must keep its own rate
        rate2 = sh("ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
                   "stream=r_frame_rate", "-of", "csv=p=0",
                   script("waveform.py", self.src, "--platform", "tiktok", "--fast",
                          "-o", OUT / "ag_fps_color.mp4") and OUT / "ag_fps_color.mp4").stdout.strip()
        self.assertEqual(rate2, "30/1")

    def test_audiogram_verified_is_false_under_dry_run(self):
        """Nothing was rendered, so there is nothing to have verified -- and the common top-level
        `verified` says so for the same run. The two keys must not disagree."""
        doc = json.loads(script("waveform.py", self.src, "--image", self._plate(640, 360),
                                "--width", "640", "--height", "360", "--dry-run", "--json",
                                "-o", OUT / "ag_dry.mp4").stdout)
        self.assertFalse(doc["verified"])
        self.assertFalse(doc["audiogram"]["verified"])

    def test_waveform_silent_input_warns_or_fails(self):
        """A silent input renders a flat line that used to be reported as verified. The real run
        measures the input's peak (same -50 dBFS --silence-threshold and --on-silent warn|fail as
        audio.py): warn (default) renders it with `silent: true` and a note, fail refuses as kind
        input before ffmpeg runs; --dry-run measures nothing (`silent: null`)."""
        src = OUT / "wave_silent.wav"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "anullsrc=d=1", "-t", "1", src)
        doc = json.loads(script("waveform.py", src, "--width", "128", "--height", "128", "--json",
                                "-o", OUT / "wave_silent.mp4").stdout)
        self.assertIs(doc["silent"], True)
        self.assertTrue(any("silent" in n for n in doc["notes"]))
        proc = script("waveform.py", src, "--on-silent", "fail", "--width", "128", "--height", "128", "--json",
                      "-o", OUT / "wave_silent_fail.mp4", expect_fail=True)
        doc = json.loads(proc.stdout)
        self.assertEqual((doc["error"]["kind"], doc["commands"]), ("input", []))
        self.assertIn("silent", doc["error"]["message"])
        self.assertFalse((OUT / "wave_silent_fail.mp4").exists())
        doc = json.loads(script("waveform.py", src, "--dry-run", "--json", "-o", OUT / "wave_silent_dry.mp4").stdout)
        self.assertIsNone(doc["silent"])
        doc = json.loads(script("waveform.py", self.mic, "--width", "128", "--height", "128", "--json",
                                "-o", OUT / "wave_loud.mp4").stdout)
        self.assertIs(doc["silent"], False)

    def test_audiogram_refuses_a_zero_by_zero_image(self):
        """A truncated PNG that ffprobe reports as 0x0 is an input refusal naming the image."""
        full = self._plate(64, 64)
        trunc = OUT / "ag_trunc.png"
        trunc.write_bytes(full.read_bytes()[:30])
        proc = script("waveform.py", self.mic, "--image", trunc, "-o", OUT / "ag_trunc.mp4",
                      "--json", expect_fail=True)
        doc = json.loads(proc.stdout)
        self.assertEqual(doc["error"]["kind"], "input")
        self.assertIn(str(trunc), doc["error"]["message"])

    def test_audiogram_refuses_an_image_ffmpeg_cannot_decode(self):
        """Spec 2.6: a file that is not a decodable image is an input refusal naming it, before
        ffmpeg is ever started -- not a raw ffmpeg failure."""
        notpic = OUT / "ag_not_a_picture.m4a"
        if not notpic.exists():
            sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi",
               "-i", "sine=d=1", notpic)
        proc = script("waveform.py", self.src, "--image", notpic, "-o", OUT / "ag_nope.mp4",
                      "--json", expect_fail=True)
        doc = json.loads(proc.stdout)
        self.assertEqual(doc["error"]["kind"], "input")
        self.assertIn(str(notpic), doc["error"]["message"])
        self.assertFalse((OUT / "ag_nope.mp4").exists())

    def test_audiogram_renders_with_image_and_captions(self):
        plate = self._plate()
        cues = OUT / "ag_cues.txt"
        cues.write_text("0.0 1.5 Episode twelve\n1.5 3.0 The long one\n", encoding="utf-8")
        out = OUT / "audiogram.mp4"
        res = json.loads(script("waveform.py", self.src, "--image", plate, "--platform", "reels",
                                "--title", "Episode 12", "--text", cues, "--json", "-o", out).stdout)
        ag = res["audiogram"]
        self.assertEqual(ag["background"], "image")
        self.assertTrue(ag["verified"])
        self.assertEqual(ag["stages"], ["waveform", "title", "captions"])
        m, src_m = probe(str(out)), probe(str(self.src))
        self.assertEqual((m["video"]["width"], m["video"]["height"]), (1080, 1920))
        self.assertLessEqual(abs(m["duration"] - src_m["duration"]), 0.15)
        # the plate is really there: a frame of it is not flat black
        frame = OUT / "audiogram_look.png"
        script("look.py", out, "--at", "1", "-o", frame)
        self.assertTrue(frame.exists())
        # a flat plate compresses to almost nothing; a gradient with a waveform over it does not
        self.assertGreater(frame.stat().st_size, 1000, "the plate is flat: the image never reached the picture")

    def test_render_template_audiogram_runs_the_whole_chain(self):
        cues = OUT / "ag_tpl_cues.txt"
        cues.write_text("0.0 2.0 Episode twelve\n", encoding="utf-8")
        out = OUT / "audiogram_tpl.mp4"
        res = json.loads(script("render.py", self.src, "--template", "audiogram",
                                "--image", self._plate(), "--cues", cues,
                                "--json", "-o", out).stdout)
        self.assertIn("audiogram", res["stages"])
        self.assertEqual(res["stages"][1], "audiogram", "the picture is made before anything uses it")
        self.assertIn("captions", res["stages"])
        self.assertIn("check", res["stages"])
        self.assertTrue(out.exists())

    def test_audiogram_is_not_part_of_template_all(self):
        sys.path.insert(0, str(SCRIPTS))
        import importlib
        render = importlib.import_module("render")
        self.assertIn("audiogram", render.template_names())
        self.assertNotIn("audiogram", render.expand_templates("all"))


    # ------------------------------------------------ 2.2.4: the chained stages and their inputs
    def test_waveform_srt_and_title_rerun_with_overwrite(self):
        """The sub-steps used to get only --dry-run: a second run with --overwrite failed in
        caption.py/graphics.py ("refusing to overwrite") and was reported as kind ffmpeg."""
        srt = OUT / "wf_rerun.srt"
        srt.write_text("1\n00:00:00,000 --> 00:00:01,500\nHello\n", encoding="utf-8")
        for name, extra in (("wf_rerun_srt.mp4", ("--srt", srt)), ("wf_rerun_title.mp4", ("--title", "Ep 1"))):
            out = OUT / name
            for _ in range(2):
                doc = json.loads(script("waveform.py", self.mic, "--width", "320", "--height", "180",
                                        *extra, "--overwrite", "--json", "-o", out).stdout)
                self.assertEqual(doc["status"], "completed")
            stem = str(out)[:-4]
            self.assertFalse(Path(stem + "_vis.mp4").exists())
            self.assertFalse(Path(stem + "_titled.mp4").exists())

    def test_waveform_missing_srt_is_input_before_any_encode(self):
        out = OUT / "wf_nosrt.mp4"
        proc = script("waveform.py", self.mic, "--srt", OUT / "no_such_cues.srt", "--json", "-o", out,
                      expect_fail=True)
        doc = json.loads(proc.stdout)
        self.assertEqual(doc["error"]["kind"], "input")
        self.assertIn("no_such_cues.srt", doc["error"]["message"])
        self.assertEqual(doc["commands"], [], "nothing was encoded")
        self.assertFalse((OUT / "wf_nosrt_vis.mp4").exists())

    def test_waveform_srt_outside_the_render_is_refused_as_input(self):
        """2.2.6: caption.py refuses a cue file none of whose cues falls inside the video; the
        audiogram's caption stage passes that refusal on as kind input."""
        srt = OUT / "wf_late.srt"
        srt.write_text("1\n00:10:00,000 --> 00:10:02,000\nLate\n", encoding="utf-8")
        out = OUT / "wf_late.mp4"
        proc = script("waveform.py", self.mic, "--width", "320", "--height", "180", "--srt", srt,
                      "--json", "-o", out, expect_fail=True)
        doc = json.loads(proc.stdout)
        self.assertEqual(doc["error"]["kind"], "input")
        self.assertIn("no cue falls inside the video", doc["error"]["message"])

    def test_waveform_failed_caption_stage_keeps_child_kind_and_cleans_up(self):
        """A caption stage that fails re-raises caption.py's own kind (here: an existing output
        without --overwrite is an input refusal), and the _vis intermediate is removed."""
        srt = OUT / "wf_fail.srt"
        srt.write_text("1\n00:00:00,000 --> 00:00:01,000\nHi\n", encoding="utf-8")
        out = OUT / "wf_fail.mp4"
        out.write_bytes(b"x")
        proc = sh(sys.executable, SCRIPTS / "waveform.py", self.mic, "--width", "320", "--height", "180",
                  "--srt", srt, "--json", "-o", out, expect_fail=True)
        doc = json.loads(proc.stdout)
        self.assertNotEqual(doc["error"]["kind"], "ffmpeg")
        self.assertFalse((OUT / "wf_fail_vis.mp4").exists())

    def test_waveform_title_dry_run_completes(self):
        doc = json.loads(script("waveform.py", self.mic, "--title", "Ep 1", "--dry-run", "--json",
                                "-o", OUT / "wf_title_dry.mp4").stdout)
        self.assertEqual(doc["status"], "completed")
        self.assertEqual(doc["audiogram"]["stages"], ["waveform", "title"])

    def test_audio_beds_without_audio_are_refused_together(self):
        """--music / --effects files with no audio stream: one input refusal naming both, before
        ffmpeg runs -- the dry run included."""
        pics = []
        for n in ("a", "b"):
            p = OUT / f"bed_noaudio_{n}.mp4"
            if not p.exists():
                sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi",
                   "-i", "testsrc=d=1:s=160x120", "-c:v", "libx264", p)
            pics.append(p)
        for dry in ((), ("--dry-run",)):
            proc = script("audio.py", self.src, "--music", pics[0], "--effects", pics[1], "--json",
                          "-o", OUT / "bed_noaudio_out.mp4", *dry, expect_fail=True)
            doc = json.loads(proc.stdout)
            self.assertEqual(doc["error"]["kind"], "input")
            self.assertEqual([(p["flag"], p["reason"]) for p in doc["problems"]],
                             [("--music", "no audio stream"), ("--effects", "no audio stream")])
            self.assertIn(str(pics[0]), doc["error"]["message"])
            self.assertIn(str(pics[1]), doc["error"]["message"])
            self.assertEqual(doc["commands"], [])

    # ------------------------------------------------------------ silent tracks (2.2.6)
    def _silent_files(self):
        wav = OUT / "silent_bed.wav"
        if not wav.exists():
            sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi",
               "-i", "anullsrc=r=48000:cl=stereo", "-t", "3", wav)
        clip = OUT / "silent_voice_clip.mp4"
        if not clip.exists():
            sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=d=3:s=160x120",
               "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "3", "-c:v", "libx264", "-c:a", "aac", clip)
        return wav, clip

    def test_audio_silent_beds_warn_by_default_and_fail_on_request(self):
        """A silent --music / --effects / --replace file used to be mixed and reported as verified.
        Default warn: mixed, named under `silent` and in a note. --on-silent fail: named in the
        single input refusal, before ffmpeg runs. A dry run measures nothing (a writing tool's dry
        run runs no ffmpeg), so it completes and the real run is the one that refuses."""
        wav, _ = self._silent_files()
        for flag in ("--music", "--effects", "--replace"):
            doc = json.loads(script("audio.py", self.src, flag, wav, "--json",
                                    "-o", OUT / "silent_bed_out.mp4").stdout)
            self.assertEqual(doc["status"], "completed")
            self.assertEqual([(t["flag"], t["path"]) for t in doc["silent"]], [(flag, str(wav))])
            self.assertLessEqual(doc["silent"][0]["peak_db"], -50)
            self.assertTrue(any("silent" in n for n in doc["notes"]))
            proc = script("audio.py", self.src, flag, wav, "--on-silent", "fail", "--json",
                          "-o", OUT / "silent_bed_out.mp4", expect_fail=True)
            err = json.loads(proc.stdout)
            self.assertEqual(err["error"]["kind"], "input")
            self.assertEqual(len(err["problems"]), 1)
            self.assertEqual(err["problems"][0]["flag"], flag)
            self.assertRegex(err["problems"][0]["reason"], r"^silent \(peak -?[0-9.]+ dBFS\)$")
            self.assertEqual(err["commands"], [])
            doc = json.loads(script("audio.py", self.src, flag, wav, "--on-silent", "fail", "--json", "--dry-run",
                                    "-o", OUT / "silent_bed_out.mp4").stdout)
            self.assertEqual(doc["status"], "completed")
        # a real bed is never reported, and a lower threshold lets the silent one through
        doc = json.loads(script("audio.py", self.src, "--music", self.mic, "--json", "--dry-run",
                                "-o", OUT / "silent_bed_out.mp4").stdout)
        self.assertNotIn("silent", doc)
        doc = json.loads(script("audio.py", self.src, "--music", wav, "--silence-threshold", "-120",
                                "--on-silent", "fail", "--json", "-o", OUT / "silent_bed_out.mp4").stdout)
        self.assertEqual(doc["status"], "completed")

    def test_audio_duck_under_a_silent_voice_is_reported(self):
        _, clip = self._silent_files()
        doc = json.loads(script("audio.py", clip, "--music", self.mic, "--duck", "--json",
                                "-o", OUT / "silent_duck_out.mp4").stdout)
        self.assertEqual([t["flag"] for t in doc["silent"]], ["input"])
        proc = script("audio.py", clip, "--music", self.mic, "--duck", "--on-silent", "fail", "--json",
                      "-o", OUT / "silent_duck_out.mp4", expect_fail=True)
        self.assertEqual([p["flag"] for p in json.loads(proc.stdout)["problems"]], ["input"])

    def test_audio_every_tool_json_on_silent_input_parses_strictly(self):
        """A silent file measures -inf LUFS; json.dumps wrote it as -Infinity (export.py's
        `loudness.lufs`), which no strict JSON parser reads. Every --json document must parse
        with NaN/Infinity refused, and export's note must say the audio is silent."""
        _, clip = self._silent_files()

        def strict(text):
            def refuse(c):
                raise ValueError(f"non-standard JSON constant {c}")
            return json.loads(text, parse_constant=refuse)

        runs = [("probe.py", clip), ("check.py", clip, "--platform", "youtube"),
                ("loudness.py", clip, "--measure-only"), ("loudness.py", clip, "-o", OUT / "silent_ln.mp4"),
                ("export.py", clip, "--preset", "youtube", "-o", OUT / "silent_export.mp4"),
                ("audio.py", clip, "--fade-in", "0.5", "-o", OUT / "silent_audio.mp4"),
                ("silence.py", clip, "-o", OUT / "silent_cut.mp4")]
        for name, *args in runs:
            extra = ["--overwrite"] if "-o" in args else []
            proc = subprocess.run([sys.executable, str(SCRIPTS / name), *map(str, args), "--json", *extra],
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
            doc = strict(proc.stdout)  # success or refusal, either document must be strict JSON
            self.assertIsInstance(doc, dict, name)
            if name == "export.py":
                self.assertEqual(doc["loudness"]["lufs"], "-inf")
                self.assertTrue(doc["loudness"]["silent"])
                self.assertFalse(doc["loudness"]["ok"])
                self.assertFalse(doc["loudness"]["normalized"])
                self.assertIn("loudness measured without export correction: -inf LUFS", proc.stderr)
                self.assertTrue(any(n.startswith("output audio is silent") for n in doc["notes"]))
                self.assertFalse(any("run loudness.py" in n for n in doc["notes"]))


class DownmixLevelTests(unittest.TestCase):
    """3.6.1: --downmix summed 2.7x per side through pan's '=' (no renormalisation) and mixed the
    LFE in at 0.5, so a loud 5.1 clipped (flat factor 20+, thousands of clipped samples) while the
    run said verified, and the weights were not the ITU ones the docs named. The fold-down is now
    ITU-R BS.775 (centre and surrounds at 0.707, LFE dropped) scaled by pan's '<' so its gains sum
    to 1. The worst case is every channel in phase at the same level: that must come out at that
    level, not above it, on 5.1(side), 5.1(back) and 7.1."""

    @classmethod
    def setUpClass(cls):
        if not shutil.which("ffmpeg"):
            raise unittest.SkipTest("ffmpeg not on PATH")
        OUT.mkdir(parents=True, exist_ok=True)

    def _surround(self, name, layout, channels, gains=None):
        """`channels` copies of one 440 Hz sine at -6 dBFS (amplitude 0.5), in phase, scaled by `gains`."""
        gains = gains or [1.0] * channels
        path = OUT / name
        pan = "|".join(f"c{i}={g:g}*c0" for i, g in enumerate(gains))
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
           f"sine=f=440:d=1:sample_rate=48000,volume=4,pan={layout}|{pan}", "-c:a", "pcm_s16le", path)
        return path

    @staticmethod
    def _peak_db(path):
        proc = sh("ffmpeg", "-hide_banner", "-i", str(path), "-af", "astats=measure_perchannel=none:measure_overall=Peak_level",
                  "-f", "null", "-")
        return float(re.findall(r"Peak level dB: (-?[0-9.]+|-inf)", proc.stderr)[-1])

    def test_an_in_phase_full_level_surround_does_not_clip(self):
        for layout, n in (("5.1(side)", 6), ("5.1", 6), ("7.1", 8)):
            with self.subTest(layout=layout):
                src = self._surround(f"dm_{layout.replace('(', '_').replace(')', '')}.wav", layout, n)
                self.assertAlmostEqual(self._peak_db(src), -6.02, delta=0.1, msg="fixture: every channel at -6 dBFS")
                out = src.with_name(src.stem + "_st.wav")
                doc = json.loads(script("audio.py", src, "--downmix", "--json", "-o", out).stdout)
                self.assertTrue(doc["verified"], doc)
                self.assertEqual(probe(str(out))["audio"]["channels"], 2)
                # gains normalised to 1: in-phase channels at -6 dBFS fold to -6 dBFS (it was +1.7
                # on 5.1 and clipped at 0)
                self.assertAlmostEqual(self._peak_db(out), -6.02, delta=0.3, msg=layout)

    def test_the_lfe_is_dropped_and_the_centre_is_at_minus_3_db_of_the_front(self):
        # FL, FR, FC, LFE, SL, SR: only the LFE carries the tone, then only FC and FL
        lfe = self._surround("dm_lfe_only.wav", "5.1(side)", 6, [0, 0, 0, 1, 0, 0])
        out = OUT / "dm_lfe_only_st.wav"
        script("audio.py", lfe, "--downmix", "-o", out)
        self.assertLess(self._peak_db(out), -80, "BS.775 drops the LFE")
        fc = self._surround("dm_fc_only.wav", "5.1(side)", 6, [0, 0, 1, 0, 0, 0])
        fl = self._surround("dm_fl_only.wav", "5.1(side)", 6, [1, 0, 0, 0, 0, 0])
        out_c, out_l = OUT / "dm_fc_only_st.wav", OUT / "dm_fl_only_st.wav"
        script("audio.py", fc, "--downmix", "-o", out_c)
        script("audio.py", fl, "--downmix", "-o", out_l)
        self.assertAlmostEqual(self._peak_db(out_l) - self._peak_db(out_c), 3.01, delta=0.2)


class Audit459AudioTests(MediaFixtures):
    """Issue #459's audio.py and waveform.py items, each measured on the written file: a limiter
    that ran before the beds were mixed in (A129), a duck depth that was a compressor ratio
    (A134), a bed's fade timed past the bed's end (A142), a bitrate that never reached an audio
    codec (A143, and loudness.py's sibling), help that gave the filters' defaults wrongly (A135)
    and a waveform named after an audio input (A137)."""

    RATE = 48000

    @classmethod
    def setUpClass(cls):
        super().setUpClass()

        def tone(name, graph):
            path = OUT / name
            sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", graph, "-ac", "1",
               "-c:a", "pcm_s16le", path)
            return path
        # lavfi's sine is 1/8 of full scale: volume=7 puts these at -1.16 dBFS
        cls.voice = tone("a459_voice.wav", "sine=f=300:d=6:r=48000,volume=7")
        cls.bed = tone("a459_bed.wav", "sine=f=500:d=8:r=48000,volume=7")
        # speech (200 Hz) from 2 to 6 s and exact zeros around it, a bed (2 kHz) for 8 s
        cls.speech = tone("a459_speech.wav", "sine=f=200:d=8:r=48000,volume='if(between(t,2,6),4,0)':eval=frame")
        cls.bed_hi = tone("a459_bed_hi.wav", "sine=f=2000:d=8:r=48000,volume=2")
        cls.silence = tone("a459_silence.wav", "anullsrc=r=48000:cl=mono,atrim=0:6")
        cls.short_bed = tone("a459_short_bed.wav", "sine=f=500:d=3:r=48000,volume=4")

    @classmethod
    def _pcm(cls, path, af="anull"):
        # -f wav: FFmpeg 9.0.2 probes some of these tone mixes as MPEG-TS (see riff_wave_args)
        fmt = ["-f", "wav"] if str(path).lower().endswith(".wav") else []
        raw = subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", *fmt, "-i", str(path), "-map", "0:a:0",
                              "-af", af, "-ac", "1", "-ar", str(cls.RATE), "-f", "s16le", "-acodec", "pcm_s16le", "-"],
                             stdout=subprocess.PIPE, check=True).stdout
        import array
        pcm = array.array("h")
        pcm.frombytes(raw[:len(raw) // 2 * 2])
        if sys.byteorder == "big":
            pcm.byteswap()
        return pcm

    def test_a_written_wav_is_probed_as_a_wav(self):
        """FFmpeg 9.0.2 read the mix of test_a_limiter_is_the_ceiling_of_the_mix_it_delivers as
        MPEG-TS (its probe outscores WAV's when the PCM holds 0x47 at a packet's spacing), so the
        run failed its own output check with "End of file". A file that opens with a RIFF/WAVE
        header is probed with -f wav; nothing else is."""
        sys.path.insert(0, str(SCRIPTS))
        from _common.runner import guard_input_formats, riff_wave_args
        self.assertEqual(riff_wave_args(str(self.voice)), ["-f", "wav"])
        self.assertEqual(riff_wave_args(str(self.src)), [])
        self.assertEqual(riff_wave_args(str(OUT / "a459_absent.wav")), [])
        if hasattr(os, "mkfifo"):  # a pipe is not opened to read its header: that open blocks
            fifo = OUT / "a459_pipe.wav"
            if not fifo.exists():
                os.mkfifo(fifo)
            self.assertEqual(riff_wave_args(str(fifo)), [])
            fifo.unlink()
        named = OUT / "a459_named.dat"  # the header decides, not the name
        named.write_bytes(self.voice.read_bytes())
        self.assertEqual(riff_wave_args(str(named)), ["-f", "wav"])
        self.assertEqual(probe(str(named))["audio"]["codec"], "pcm_s16le")
        explicit = ["-f", "s16le", "-i", str(self.bed)]  # explicit format wins over the WAV header
        output = ["-f", "null", "-"]
        cmd = ["ffmpeg", "-i", str(named), *explicit, *output]
        self.assertEqual(guard_input_formats(cmd),
                         ["ffmpeg", "-f", "wav", "-i", str(named), *explicit, *output])
        self.assertEqual(guard_input_formats(["ffprobe", "-v", "error", "-i", str(named)]),
                         ["ffprobe", "-v", "error", "-f", "wav", "-i", str(named)])

    def test_wave_format_reaches_editing_and_measurement_inputs(self):
        import wave

        source = OUT / "a459_wave_input.wav"
        pcm = bytearray(3 * self.RATE * 2)
        # A normal PCM WAV whose sample bytes repeat at the MPEG-TS packet interval.
        for packet, offset in enumerate(range(0, len(pcm) - 4, 188)):
            pcm[offset:offset + 4] = bytes((0x47, 0, 0, 0x10 + packet % 16))
        with wave.open(str(source), "wb") as wav:
            wav.setparams((1, 2, self.RATE, 0, "NONE", "not compressed"))
            wav.writeframes(pcm)
        version = sh("ffprobe", "-version").stdout.splitlines()[0].split()[2]
        if re.fullmatch(r"n?9\.0\.2(?:[-+].*)?", version):
            auto = sh("ffprobe", "-v", "debug", source, expect_fail=True)
            self.assertIn("Format mpegts probed", auto.stderr)
        self.assertEqual(probe(str(source))["audio"]["codec"], "pcm_s16le")

        out = OUT / "a459_wave_cut.wav"
        plan = json.loads(script("cut.py", source, "--start", "0", "--end", "2", "--accurate",
                                 "-o", out, "--dry-run", "--json").stdout)
        self.assertTrue(any(["-f", "wav", "-i", str(source)] == argv[i - 2:i + 2]
                            for argv in map(shlex.split, plan["commands"])
                            for i, arg in enumerate(argv) if arg == "-i"))
        written = json.loads(script("cut.py", source, "--start", "0", "--end", "2", "--accurate",
                                    "-o", out, "--json").stdout)
        self.assertTrue(written["verified"], written["verification"])
        self.assertAlmostEqual(written["probe"]["duration"], 2.0, places=3)
        measured = json.loads(script("loudness.py", source, "--measure-only", "--json").stdout)
        self.assertIsNotNone(measured["measured"]["input_i"])
        self.assertIn("-f wav -i", measured["commands"][0])

    @staticmethod
    def _db(value):
        return 20 * math.log10(value) if value > 0 else -120.0

    def _peak_db(self, pcm):
        return self._db(max(abs(s) for s in pcm) / 32768.0)

    def _rms_db(self, pcm, start, end):
        block = pcm[int(start * self.RATE):int(end * self.RATE)]
        return self._db(math.sqrt(sum(s * s for s in block) / max(1, len(block))) / 32768.0)

    def test_a_limiter_is_the_ceiling_of_the_mix_it_delivers(self):
        """A129: --limit (and --voice strong's limiter) ran on the voice before --music/--effects
        were mixed in, so the delivered file peaked over the ceiling: -6 asked, 0 dBFS written."""
        self.assertGreater(self._peak_db(self._pcm(self.voice)), -1.5, "fixture: a voice near full scale")
        cases = ((("--music", self.bed, "--music-volume", "-3", "--limit", "--limit-ceiling", "-6"), -6.0),
                 (("--effects", self.bed, "--effects-volume", "-3", "--limit", "--limit-ceiling", "-6"), -6.0),
                 (("--music", self.bed, "--music-volume", "-3", "--duck", "--limit", "--limit-ceiling", "-6"), -6.0),
                 (("--music", self.bed, "--music-volume", "-3", "--voice", "strong"), -1.0))
        for n, (flags, ceiling) in enumerate(cases):
            with self.subTest(flags=[str(f) for f in flags if str(f).startswith("--")]):
                out = OUT / f"a459_limit_{n}.wav"
                script("audio.py", self.voice, *flags, "-o", out)
                self.assertLessEqual(self._peak_db(self._pcm(out)), ceiling + 0.1, "the written file holds the ceiling")
        # without a bed the limiter still runs on the main track, where it always ran
        _, data = self._audio_filters(self.voice, "--limit", "-o", OUT / "a459_limit_alone.wav")
        self.assertIn("[0:a:0]alimiter=", data["commands"][-1])

    def test_duck_amount_is_the_depth_in_db(self):
        """A134: --duck-amount was a compressor ratio (max(2, amount/3)): 0 and 3 ducked the same
        9.7 dB here and 60 ducked 18. The bed under the speech is now `amount` dB lower than in the
        pauses, the bed's own level measured apart from the speech (a 1 kHz high-pass)."""
        bed_only = "highpass=f=1000,highpass=f=1000,highpass=f=1000"
        for amount in (0, 3, 12, 30):
            with self.subTest(amount=amount):
                out = OUT / f"a459_duck_{amount}.wav"
                doc = json.loads(script("audio.py", self.speech, "--music", self.bed_hi, "--music-volume", "0", "--duck",
                                        "--duck-amount", str(amount), "-o", out, "--json").stdout)
                self.assertEqual(doc["audio"]["duck"]["amount_db"], amount)
                pcm = self._pcm(out, bed_only)
                depth = self._rms_db(pcm, 0.5, 1.5) - self._rms_db(pcm, 3.0, 5.0)
                self.assertAlmostEqual(depth, amount, delta=0.5 if amount < 30 else 1.0)
                # in the pauses the bed is left at its level, at the start (a key of zeros) as after the speech
                self.assertAlmostEqual(self._rms_db(pcm, 0.5, 1.5), self._rms_db(pcm, 7.2, 7.9), delta=0.3)

    def test_music_fade_out_ends_with_a_bed_shorter_than_the_output(self):
        """A142: a 3 s bed under 6 s of sound faded from 5 s, after it had stopped at full level."""
        out = OUT / "a459_short_bed_fade.wav"
        script("audio.py", self.silence, "--music", self.short_bed, "--music-volume", "0", "--music-fade-out", "1", "-o", out)
        pcm = self._pcm(out)
        full = self._rms_db(pcm, 1.0, 1.9)
        self.assertGreater(full, -12, "the bed plays at its level before the fade")
        self.assertLess(self._rms_db(pcm, 2.85, 2.97), full - 20, "faded out by the bed's own end")

    def test_a_fade_out_longer_than_its_bed_still_ends_silent(self):
        """A fade longer than the sound it fades started at 0 with its whole length: a 5 s
        --music-fade-out on a 3 s bed stopped at 40% gain, and --fade-out 8 on 6 s of sound
        ended at 25%. The fade is cut to the bed (the output), so it ends silent there."""
        out = OUT / "a459_long_bed_fade.wav"
        script("audio.py", self.silence, "--music", self.short_bed, "--music-volume", "0", "--music-fade-out", "5", "-o", out)
        pcm = self._pcm(out)
        self.assertGreater(self._rms_db(pcm, 0.1, 0.3), -12, "the bed starts at its level")
        self.assertLess(self._rms_db(pcm, 2.85, 2.97), self._rms_db(pcm, 0.1, 0.3) - 20, "faded out by the bed's own end")
        out = OUT / "a459_long_fade.wav"
        script("audio.py", self.voice, "--fade-out", "8", "-o", out)
        pcm = self._pcm(out)
        self.assertLess(self._rms_db(pcm, 5.88, 5.98), self._rms_db(pcm, 0.1, 0.3) - 20, "faded out by the output's end")

    def test_a_bed_fade_ends_where_the_bed_is_heard_to_end(self):
        """Two more ends a bed's fade was timed past. An output longer than the main track
        (--length-samples): the bed is trimmed at the main track's end, and the fade sat on the
        output's end, after the bed had stopped at full level. A bed whose sound starts late in
        its file (Matroska, picture from 0, sound from 2 to 5 s): afade reads the timestamps, 2 to
        5 s, so a fade timed on the 3 s length ran over the bed's FIRST second and silenced the
        rest (amix plays the bed from the output's start whatever its timestamps)."""
        out = OUT / "a459_fade_long_output.wav"
        script("audio.py", self.silence, "--music", self.bed, "--music-volume", "0", "--music-fade-out", "1",
               "--length-samples", str(8 * self.RATE), "-o", out)
        pcm = self._pcm(out)
        self.assertGreater(self._rms_db(pcm, 1.0, 2.0), -12, "the bed plays at its level")
        self.assertLess(self._rms_db(pcm, 5.88, 5.98), self._rms_db(pcm, 1.0, 2.0) - 20, "faded out by the end of the main track")
        late = OUT / "a459_late_bed.mkv"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=c=black:s=64x36:r=25:d=5",
           "-itsoffset", "2", "-f", "lavfi", "-i", "sine=f=500:d=3:r=48000,volume=4", "-map", "0:v", "-map", "1:a",
           "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "pcm_s16le", late)
        out = OUT / "a459_fade_late_bed.wav"
        script("audio.py", self.silence, "--music", late, "--music-volume", "0", "--music-fade-out", "1", "-o", out)
        pcm = self._pcm(out)
        level = self._rms_db(pcm, 0.5, 1.5)
        self.assertGreater(level, -12, "the bed plays from the start")
        self.assertGreater(self._rms_db(pcm, 1.6, 1.9), level - 1, "and is not faded before its last second")
        self.assertLess(self._rms_db(pcm, 2.9, 2.98), level - 20, "faded out by its own end")

    def test_a_key_just_over_the_duck_threshold_ducks_the_bed(self):
        """agate's default soft knee (2.82843) opened the duck's gate only about 2 dB over the
        threshold: speech peaking 1.5 dB over --duck-threshold left the bed at its level (0 of
        12 dB). The gate's knee is hard, so the bed is ducked by the amount."""
        bed_only = "highpass=f=1000,highpass=f=1000,highpass=f=1000"
        out = OUT / "a459_duck_near_threshold.wav"
        # the speech peaks at -6.02 dBFS (a sine of amplitude 0.5)
        script("audio.py", self.speech, "--music", self.bed_hi, "--music-volume", "0", "--duck",
               "--duck-amount", "12", "--duck-threshold", "-7.5", "-o", out)
        pcm = self._pcm(out, bed_only)
        self.assertAlmostEqual(self._rms_db(pcm, 0.5, 1.5) - self._rms_db(pcm, 3.0, 5.0), 12, delta=0.5)

    def test_bitrate_reaches_the_codec_of_an_audio_output(self):
        """A143: --bitrate was ignored for every audio extension (.m4a stayed 256k, .mp3 -q:a 0);
        loudness.py's --audio-bitrate likewise, and its retries re-encoded an .m4a at 256k."""
        def kbps(path):
            meta = probe(str(path))
            return os.path.getsize(path) * 8 / meta["duration"] / 1000
        for ext in (".m4a", ".mp3"):
            with self.subTest(ext=ext):
                out = OUT / f"a459_bitrate{ext}"
                script("audio.py", self.voice, "--bitrate", "64k", "-o", out)
                self.assertAlmostEqual(kbps(out), 64, delta=12)
        # libopus is VBR and overshoots on a pure tone (99 kbps at 64k): two rates, compared
        low, high = OUT / "a459_bitrate_32.opus", OUT / "a459_bitrate_160.opus"
        script("audio.py", self.voice, "--bitrate", "32k", "-o", low)
        script("audio.py", self.voice, "--bitrate", "160k", "-o", high)
        self.assertLess(kbps(low), kbps(high) * 0.6)
        out = OUT / "a459_loud_bitrate.m4a"
        script("loudness.py", self.voice, "--audio-bitrate", "96k", "-o", out)
        # far from the 256k it stayed at; FFmpeg 9.1's `fast` AAC coder (#659) spends 76 kbps of
        # a 96k budget on this voice, the older coder 90-100
        self.assertTrue(96 * 0.7 <= kbps(out) <= 96 + 14, kbps(out))
        out = OUT / "a459_loud_bitrate.mp3"
        doc = json.loads(script("loudness.py", self.voice, "--audio-bitrate", "96k", "-o", out, "--json").stdout)
        self.assertAlmostEqual(kbps(out), 96, delta=14)
        self.assertEqual(doc["result"]["audio_bitrate_used"], "96k", "the result names the rate the .mp3 was written at")
        for tool, flag in (("audio.py", "--bitrate"), ("loudness.py", "--audio-bitrate")):
            with self.subTest(tool=tool, ext=".wav"):
                doc = json.loads(script(tool, self.voice, flag, "64k", "-o", OUT / "a459_bitrate.wav", "--json",
                                        expect_fail=True).stdout)
                self.assertEqual(doc["error"]["kind"], "input")
                self.assertIn("lossless", doc["error"]["message"])

    def test_dynamics_help_gives_the_filters_own_defaults_in_the_flags_unit(self):
        """A135: the help said acompressor's threshold defaults to -12.4 dB (it is 0.125, -18.06 dB),
        agate's range to -6.1 dB (0.06125, -24.26 dB), and gave the knee's linear 1..8 and 2.83 as
        dB. Each default is read from ffmpeg's own filter help and converted to the flag's dB."""
        def default(filt, opt):
            text = sh("ffmpeg", "-hide_banner", "-h", f"filter={filt}").stdout
            return float(re.search(rf"^\s+{opt}\s+<double>.*\(default ([0-9.]+)\)", text, re.M).group(1))
        help_text = " ".join(sh(sys.executable, SCRIPTS / "audio.py", "--help").stdout.split())
        for flag, filt, opt in (("--comp-threshold", "acompressor", "threshold"), ("--comp-knee", "acompressor", "knee"),
                                ("--gate-threshold", "agate", "threshold"), ("--gate-range", "agate", "range"),
                                ("--gate-knee", "agate", "knee")):
            with self.subTest(flag=flag):
                said = re.search(rf"{flag} [A-Z_]+ [^\[\]]*?default (-?[0-9.]+)", help_text).group(1)
                self.assertAlmostEqual(float(said), 20 * math.log10(default(filt, opt)), delta=0.01)
        # the knee's whole range can be asked for: 18 dB is linear 7.94 (1..8 dB stopped at 2.51)
        _, data = self._audio_filters(self.voice, "--compress", "--comp-knee", "18", "-o", OUT / "a459_knee.wav")
        self.assertIn("knee=7.94328", data["commands"][-1])

    def test_waveform_of_an_audio_input_is_a_video_by_default(self):
        """A137: the default output kept the input's extension: a .wav input failed in the WAV
        muxer and a .m4a input got an H.264 video named .m4a."""
        for ext in (".wav", ".m4a"):
            with self.subTest(ext=ext):
                src = OUT / f"a459_wave_src{ext}"
                sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-i", self.voice, "-t", "2", src)
                want = OUT / "a459_wave_src_waveform.mp4"
                if want.exists():
                    want.unlink()
                doc = json.loads(script("waveform.py", src, "--width", "320", "--height", "180", "--json").stdout)
                self.assertEqual(Path(doc["output"]).name, want.name)
                meta = probe(str(want))
                self.assertIsNotNone(meta["video"])
                self.assertIsNotNone(meta["audio"])
        doc = json.loads(script("waveform.py", self.voice, "-o", OUT / "a459_wave.wav", "--json", expect_fail=True).stdout)
        self.assertEqual(doc["error"]["kind"], "input")

    def test_waveform_refuses_every_audio_only_extension(self):
        """The refusal read the extensions this skill writes sound to (AUDIO_CODECS): -o .aiff,
        .aif or .caf failed in ffmpeg's muxer instead (kind ffmpeg), and a dry run planned it."""
        for ext in (".aiff", ".aif", ".caf", ".mka"):
            for dry in ((), ("--dry-run",)):
                with self.subTest(ext=ext, dry_run=bool(dry)):
                    out = OUT / f"a459_wave_out{ext}"
                    doc = json.loads(script("waveform.py", self.voice, "-o", out, *dry, "--json", expect_fail=True).stdout)
                    self.assertEqual(doc["error"]["kind"], "input", doc)
                    self.assertIn("holds sound only", doc["error"]["message"])
                    self.assertFalse(out.exists())


class AudioOnlyOutputExtensionTests(unittest.TestCase):
    """#517: an audio extension the skill reads had no codec in AUDIO_CODECS, so it was taken for
    a video container. -o .aif, .aiff or .caf failed inside ffmpeg (kind ffmpeg, "Nothing was
    written") after a dry run had planned AAC for it, and -o .wma completed, verified, with H.264
    and AAC in an ASF file. The first three are written as 16-bit PCM (the AIFF and CAF muxers'
    own codec, as .wav is), and .wma is refused before ffmpeg runs, in every tool that writes an
    audio file, dry runs included."""

    RATE = 48000
    CONTAINER = {".aif": "aiff", ".aiff": "aiff", ".caf": "caf"}

    @classmethod
    def setUpClass(cls):
        if not shutil.which("ffmpeg"):
            if os.environ.get("CI"):
                raise AssertionError("ffmpeg not on PATH -- in CI this is a broken install step")
            raise unittest.SkipTest("ffmpeg not on PATH")
        cls.dir = OUT / "audio_only_ext"
        cls.dir.mkdir(parents=True, exist_ok=True)

        def make(name, *args):
            path = cls.dir / name
            if not path.exists():
                sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", *args, path)
            return path
        cls.clip = make("clip.mp4", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=3", "-f", "lavfi",
                        "-i", f"sine=f=440:r={cls.RATE}:d=3", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac",
                        "-shortest")
        cls.tone = make("tone.wav", "-f", "lavfi", "-i", f"sine=f=440:r={cls.RATE}:d=3,volume=4", "-ac", "2", "-c:a", "pcm_s16le")
        cls.tone2 = make("tone2.wav", "-f", "lavfi", "-i", f"sine=f=660:r={cls.RATE}:d=2,volume=4", "-ac", "2", "-c:a", "pcm_s16le")
        # a tone, 1.5 s of digital silence, a tone: silence.py has a pause to take out
        cls.gap = make("gap.wav", "-f", "lavfi", "-i", f"sine=f=300:r={cls.RATE}:d=4,volume='if(between(t,1,2.5),0,4)':eval=frame",
                       "-ac", "2", "-c:a", "pcm_s16le")
        # name -> (script, source, flags, the codec the output holds)
        cls.cases = {
            "cut, sound of a video": ("cut.py", cls.clip, ("--start", "0.5", "--end", "2.5"), "pcm_s16be"),
            "cut, copy of PCM": ("cut.py", cls.tone, ("--start", "0.5", "--end", "2.5"), "pcm_s16le"),
            "cut --accurate": ("cut.py", cls.clip, ("--start", "0.5", "--end", "2.5", "--accurate"), "pcm_s16be"),
            "audio": ("audio.py", cls.clip, ("--voice", "light"), "pcm_s16be"),
            "silence": ("silence.py", cls.gap, (), "pcm_s16be"),
            "loudness": ("loudness.py", cls.tone, (), "pcm_s16be"),
            "join": ("join.py", cls.tone, (cls.tone2, "--transition", "none"), "pcm_s16be"),
        }

    def run_case(self, name, out, *extra, expect_fail=False):
        tool, src, flags, _ = self.cases[name]
        out.unlink(missing_ok=True)
        return json.loads(script(tool, src, *flags, "-o", out, *extra, "--json", expect_fail=expect_fail).stdout)

    def stream(self, path):
        doc = json.loads(sh("ffprobe", "-v", "error", "-show_entries",
                            "format=format_name:stream=codec_type,codec_name,duration", "-of", "json", path).stdout)
        return doc["format"]["format_name"], doc["streams"]

    def test_aif_aiff_and_caf_outputs_are_written_as_that_container(self):
        for name, (_, _, _, codec) in self.cases.items():
            wav = self.dir / f"{name.replace(' ', '_').replace(',', '')}.wav"
            self.assertEqual(self.run_case(name, wav)["status"], "completed", name)
            _, (want,) = self.stream(wav)
            for ext, container in self.CONTAINER.items():
                out = wav.with_suffix(ext)
                with self.subTest(tool=name, ext=ext, dry_run=True):
                    doc = self.run_case(name, out, "--dry-run")
                    self.assertEqual(doc["status"], "completed", doc)
                    planned = [c for c in doc["commands"] if c.rstrip("'\"").endswith(str(out))]
                    self.assertTrue(planned, doc["commands"])
                    self.assertIn("-c copy" if codec == "pcm_s16le" else f"-c:a {codec}", planned[-1])
                    self.assertFalse(out.exists())
                with self.subTest(tool=name, ext=ext):
                    doc = self.run_case(name, out)
                    self.assertEqual((doc["status"], doc["verified"]), ("completed", True), doc)
                    fmt, streams = self.stream(out)
                    self.assertEqual(fmt, container)
                    self.assertEqual([(s["codec_type"], s["codec_name"]) for s in streams], [("audio", codec)])
                    # the same samples as the tool's .wav: within one sample, where a codec frame
                    # of PCM is one sample
                    self.assertAlmostEqual(float(streams[0]["duration"]), float(want["duration"]), delta=1.5 / self.RATE)
                    if name == "cut --accurate":
                        self.assertEqual(doc["precision"], "sample", "PCM is cut to the sample, as in .wav")

    def test_matroska_audio_extracts_sound_in_copy_and_accurate_modes(self):
        for name, codec, option in (("copy", "aac", ()), ("accurate", "flac", ("--accurate",))):
            with self.subTest(mode=name):
                out = self.dir / f"matroska_{name}.mka"
                out.unlink(missing_ok=True)
                args = ("cut.py", self.clip, "--start", "0.5", "--end", "2.5", *option, "-o", out, "--json")
                planned = json.loads(script(*args, "--dry-run").stdout)
                self.assertIn("-vn", planned["commands"][-1])
                self.assertIn("-c:a copy" if name == "copy" else "-c:a flac", planned["commands"][-1])
                self.assertFalse(out.exists())
                report = json.loads(script(*args).stdout)
                self.assertEqual((report["status"], report["verified"]), ("completed", True), report)
                self.assertEqual(report["reencoded"], name == "accurate", report)
                container, streams = self.stream(out)
                self.assertIn("matroska", container.split(","))
                self.assertEqual([(s["codec_type"], s["codec_name"]) for s in streams], [("audio", codec)])

    def test_a_late_sound_can_be_cut_to_flac_in_matroska(self):
        source = self.dir / "matroska_late_source.mp4"
        sh("ffmpeg", "-y", "-v", "error", "-i", self.clip, "-itsoffset", "2.3", "-i", self.tone,
           "-map", "0:v", "-map", "1:a", "-c:v", "copy", "-c:a", "aac", source)
        self.assertGreater(probe(str(source))["audio"]["start_time"], 2.2)
        out = self.dir / "matroska_late.mka"
        args = ("cut.py", source, "--start", "0", "--end", "3", "--accurate", "-o", out, "--json")
        plan = json.loads(script(*args, "--dry-run").stdout)
        self.assertIn("asetnsamples=n=4096:p=0", plan["commands"][-1])
        doc = json.loads(script(*args).stdout)
        self.assertTrue(doc["verified"], doc)
        self.assertEqual(doc["probe"]["audio"]["codec"], "flac")
        self.assertAlmostEqual(doc["probe"]["duration"], 3.0, delta=0.01)

    def test_matroska_audio_encodes_flac_across_audio_tools(self):
        for name in ("audio", "silence", "loudness", "join"):
            with self.subTest(tool=name):
                out = self.dir / f"matroska_{name}.mka"
                plan = self.run_case(name, out, "--dry-run")
                self.assertEqual(plan["status"], "completed", plan)
                self.assertIn("-c:a flac", plan["commands"][-1])
                self.assertFalse(out.exists())
                doc = self.run_case(name, out)
                self.assertEqual((doc["status"], doc["verified"]), ("completed", True), doc)
                container, streams = self.stream(out)
                self.assertIn("matroska", container.split(","))
                self.assertEqual([(s["codec_type"], s["codec_name"]) for s in streams], [("audio", "flac")])

    def test_a_wma_output_is_refused_before_ffmpeg_runs(self):
        for name in self.cases:
            for dry in ((), ("--dry-run",)):
                with self.subTest(tool=name, dry_run=bool(dry)):
                    out = self.dir / f"{name.replace(' ', '_').replace(',', '')}.wma"
                    doc = self.run_case(name, out, *dry, expect_fail=True)
                    err = doc["error"]
                    self.assertEqual((err["kind"], err.get("reason")), ("input", "output_extension_unsupported"), err)
                    self.assertEqual(err["details"]["extension"], ".wma")
                    self.assertEqual(err["details"]["written"], list(AUDIO_CODECS))
                    self.assertIn("name -o with an extension it writes: " + ", ".join(AUDIO_CODECS), doc.get("hint") or err.get("hint"))
                    self.assertFalse(out.exists())
        # a tool that writes a picture, and render.py, whose own copied-container rule named .mp4 for it
        for label, argv in (("fit", ("fit.py", self.clip, "--aspect", "1:1")),
                            ("render podcast", ("render.py", self.tone, "--template", "podcast", "--dry-run"))):
            with self.subTest(tool=label):
                out = self.dir / f"{label.replace(' ', '_')}.wma"
                err = json.loads(script(*argv, "-o", out, "--json", expect_fail=True).stdout)["error"]
                self.assertEqual((err["kind"], err.get("reason")), ("input", "output_extension_unsupported"), err)
                self.assertFalse(out.exists())


    def wma_source(self, codec):
        path = self.dir / f"src_{codec}.wma"
        if not path.exists():
            sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "sine=f=440:r=44100:d=4,volume=4",
               "-ac", "2", "-c:a", codec, path)
        return path

    def packets(self, path):
        doc = json.loads(sh("ffprobe", "-v", "error", "-count_packets", "-show_entries",
                            "format=format_name:stream=codec_type,codec_name,nb_read_packets", "-of", "json", path).stdout)
        return doc["format"]["format_name"], [(st["codec_type"], st["codec_name"], int(st["nb_read_packets"]))
                                              for st in doc["streams"]]

    def test_a_stream_copy_of_wma_sound_into_wma_is_kept(self):
        """Review of the first #517 change: a stream copy of a WMA source's sound into .wma wrote
        the WMA it was (cut without --accurate, metadata, a copy join of --segments), and refusing
        every .wma broke it. Only a run that would encode into .wma is refused, a dry run alike,
        whether the name came from -o or from the input's default; the hint names the extensions
        AUDIO_CODECS writes. A copy that cut.py's length check would re-encode is refused, not
        written as AAC in ASF, and leaves no file."""
        for codec in ("wmav1", "wmav2"):
            src = self.wma_source(codec)
            self.assertEqual(self.packets(src)[1], [("audio", codec, self.packets(src)[1][0][2])], "fixture")
            ref = self.dir / f"ref_{codec}.wma"
            sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-i", src, "-ss", "0.5", "-t", "2", "-c", "copy",
               "-avoid_negative_ts", "make_zero", ref)
            kept = {
                "cut -o": (("cut.py", src, "--start", "0.5", "--end", "2.5"), self.dir / f"cut_{codec}.wma", ref),
                "cut, default name": (("cut.py", src, "--start", "0.5", "--end", "2.5"), src.with_name(f"src_{codec}_cut.wma"), ref),
                "cut --segments": (("cut.py", src, "--segments", "0.2-1.0,2.0-3.0"), self.dir / f"seg_{codec}.wma", None),
                "metadata": (("metadata.py", src, "--title", "kept"), self.dir / f"meta_{codec}.wma", src),
            }
            for name, (argv, out, same_as) in kept.items():
                named = () if name.endswith("default name") else ("-o", out)
                for dry in (("--dry-run",), ()):
                    with self.subTest(codec=codec, case=name, dry_run=bool(dry)):
                        out.unlink(missing_ok=True)
                        doc = json.loads(script(*argv, *named, *dry, "--json").stdout)
                        self.assertEqual(doc["status"], "completed", doc)
                        self.assertEqual(doc["output"], str(out))
                        if dry:
                            self.assertFalse(out.exists())
                            continue
                        self.assertTrue(doc["verified"], doc)
                        fmt, streams = self.packets(out)
                        self.assertEqual(fmt, "asf")
                        self.assertEqual([(t, c) for t, c, _ in streams], [("audio", codec)])
                        if same_as is not None:
                            self.assertEqual(streams[0][2], self.packets(same_as)[1][0][2], "the same packets as ffmpeg's own copy")
            # every run that would encode into .wma, -o given or the default name
            refused = {
                "cut --accurate, default name": (("cut.py", src, "--start", "0.5", "--end", "2.5", "--accurate"), src.with_name(f"src_{codec}_cut.wma"), False),
                "audio, default name": (("audio.py", src, "--voice", "light"), src.with_name(f"src_{codec}_audio.wma"), False),
                "loudness, default name": (("loudness.py", src), src.with_name(f"src_{codec}_loudnorm.wma"), False),
                "silence, default name": (("silence.py", src), src.with_name(f"src_{codec}_tight.wma"), False),
                "loudness -o": (("loudness.py", src), self.dir / f"loud_{codec}.wma", True),
            }
            for name, (argv, out, named) in refused.items():
                for dry in ((), ("--dry-run",)):
                    with self.subTest(codec=codec, case=name, dry_run=bool(dry)):
                        out.unlink(missing_ok=True)
                        doc = json.loads(script(*argv, *(("-o", out) if named else ()), *dry, "--json", expect_fail=True).stdout)
                        err = doc["error"]
                        self.assertEqual((err["kind"], err.get("reason"), err["details"]["output"]),
                                         ("input", "output_extension_unsupported", str(out)), err)
                        self.assertIn("name -o with an extension it writes: " + ", ".join(AUDIO_CODECS),
                                      doc.get("hint") or err.get("hint"))
                        self.assertFalse(out.exists())
                        if argv[0] in ("loudness.py", "silence.py"):
                            self.assertEqual(doc.get("commands"), [], "refused before the measuring pass")
            # the copy's length check: a copy --tolerance or more off would be re-encoded, which a
            # .wma cannot take -- refused, the copy it wrote removed; a dry run says so in a note
            out = self.dir / f"tol_{codec}.wma"
            out.unlink(missing_ok=True)
            tight = ("cut.py", src, "--start", "0.5", "--end", "2.5", "--tolerance", "0.001", "-o", out)
            with self.subTest(codec=codec, case="tolerance re-encode"):
                err = json.loads(script(*tight, "--json", expect_fail=True).stdout)["error"]
                self.assertEqual((err["kind"], err.get("reason")), ("input", "output_extension_unsupported"), err)
                self.assertFalse(out.exists())
                doc = json.loads(script(*tight, "--dry-run", "--json").stdout)
                self.assertEqual(doc["status"], "completed")
                self.assertTrue(any("output_extension_unsupported" in n for n in doc["notes"]), doc["notes"])
                doc = json.loads(script(*tight[:-4], "--tolerance", "-1", "-o", out, "--json").stdout)
                self.assertEqual((doc["status"], self.packets(out)[1][0][1]), ("completed", codec))

    FAILED_COPY_CHILD = (
        "import subprocess, sys\n"
        "sys.path.insert(0, sys.argv[1])\n"
        "import cut\n"
        "real = cut.run\n"
        "def run(cmd, **kw):\n"
        "    if '-c:a' in cmd and cmd[list(cmd).index('-c:a') + 1] == 'copy' or ('-c' in cmd and cmd[list(cmd).index('-c') + 1] == 'copy'):\n"
        "        return subprocess.CompletedProcess(list(cmd), 1, '', 'the copy failed for no reason this skill names')\n"
        "    return real(cmd, **kw)\n"
        "cut.run = run\n"
        "sys.argv = ['cut.py', sys.argv[2], '--start', '0.5', '--end', '2.5', '-o', sys.argv[3], '--overwrite', '--json']\n"
        "sys.exit(cut.main())\n")

    def test_a_failed_wma_copy_leaves_the_file_it_was_to_replace(self):
        """Review of #550: a stream copy that fails wrote nothing under the name (run() writes an
        existing path through a temp file and replaces it only on success), so the refusal of the
        re-encode that would follow must not remove the file --overwrite named: it is the caller's
        earlier one, not a copy this run wrote."""
        src = self.wma_source("wmav2")
        out = self.dir / "earlier.wma"
        out.write_bytes(b"the caller's earlier file")
        proc = subprocess.run([sys.executable, "-c", self.FAILED_COPY_CHILD, str(SCRIPTS), str(src), str(out)],
                              capture_output=True, text=True, encoding="utf-8")
        err = json.loads(proc.stdout)["error"]
        self.assertEqual((err["kind"], err.get("reason")), ("input", "output_extension_unsupported"), err)
        self.assertEqual(out.read_bytes(), b"the caller's earlier file")

    def test_a_render_refuses_wma_only_where_it_would_write_one(self):
        """Review of #550: render.py refused every project naming a .wma. A single uncut WMA clip
        no stage touches is the source itself, delivered as it was (as before #517); a
        --stop-after preview writes nothing under the name. A stage's file is still refused."""
        src = self.wma_source("wmav2")
        video = self.dir / "render_v.mp4"
        sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=d=2:s=160x120:r=25",
           "-f", "lavfi", "-i", "sine=d=2", "-shortest", video)

        def render(name, body, *flags, fail=False):
            out = self.dir / f"render_{name}.wma"
            out.unlink(missing_ok=True)
            proj = self.dir / f"render_{name}.json"
            proj.write_text(json.dumps(dict(body, output=str(out))), encoding="utf-8")
            return json.loads(script("render.py", proj, *flags, "--json", expect_fail=fail).stdout), out

        doc, out = render("source", {"clips": [{"src": str(src)}]})
        self.assertEqual(doc["status"], "completed", doc)
        self.assertEqual([(t, c) for t, c, _ in self.packets(out)[1]], [("audio", "wmav2")])
        two = {"clips": [{"src": str(video), "in": 0, "out": 1}, {"src": str(video)}]}
        doc, out = render("preview", two, "--stop-after", "clips")
        self.assertEqual(doc["status"], "completed", doc)
        self.assertFalse(out.exists())
        for name, body in (("joined", two), ("trimmed", {"clips": [{"src": str(src), "in": 0.5, "out": 2}]}),
                           ("staged", {"clips": [{"src": str(src)}], "loudness": {"lufs": -16}})):
            for dry in ((), ("--dry-run",)):
                with self.subTest(project=name, dry_run=bool(dry)):
                    doc, out = render(name, body, *dry, fail=True)
                    err = doc["error"]
                    self.assertEqual((err["kind"], err.get("reason")), ("input", "output_extension_unsupported"), err)
                    self.assertFalse(out.exists())


class SilentOutputLoudnessTests(unittest.TestCase):
    """#403/#510: an output with no integrated loudness (silent, or shorter than one 400 ms block)
    is not measured against the target, so its loudness step is not ok and says not_measured
    (3.6.7; through 3.6 it passed with -inf in its numbers). No real input reaches it: a silent or
    too-short input is refused before the encode. So the output's measurement is replaced, in a
    child process, by each of the two readings, and the real input and encode run as they do."""

    @classmethod
    def setUpClass(cls):
        if not shutil.which("ffmpeg"):
            raise unittest.SkipTest("ffmpeg not on PATH")
        cls.dir = OUT / "silent_output_loudness"
        cls.dir.mkdir(parents=True, exist_ok=True)
        cls.src = cls.dir / "tone.wav"
        if not cls.src.exists():
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=f=440:d=3", cls.src)

    CHILD = (
        "import json, sys\n"
        "sys.path.insert(0, sys.argv[1])\n"
        "import loudness\n"
        "real, reading = loudness.measure, json.loads(sys.argv[2])\n"
        "def measure(path, *a):\n"
        "    return dict(reading) if path == sys.argv[3] else real(path, *a)\n"
        "loudness.measure = measure\n"
        "sys.argv = ['loudness.py', sys.argv[4], '-o', sys.argv[3], '--overwrite', '--json']\n"
        "sys.exit(loudness.main())\n")

    def test_an_output_with_no_integrated_loudness_is_not_measured(self):
        silent = {"input_i": "-inf", "input_tp": "-inf", "input_lra": "0.0", "input_thresh": "-inf", "target_offset": "inf",
                  "silent": True, "too_short": False}
        short = dict(silent, input_tp="-6.0", silent=False, too_short=True)
        for label, reading, why in (("silent", silent, "silent"), ("too short", short, "400 ms")):
            with self.subTest(output=label):
                out = self.dir / "out.wav"
                proc = subprocess.run([sys.executable, "-c", self.CHILD, str(SCRIPTS), json.dumps(reading), str(out), str(self.src)],
                                      capture_output=True, text=True, encoding="utf-8")
                doc = json.loads(proc.stdout)
                step = next(s for s in doc["verification"] if s["step"] == "loudness")
                self.assertFalse(step["ok"], step)
                self.assertTrue(step["reason"].startswith("not_measured:"), step)
                self.assertIn(why, step["reason"])
                self.assertNotIn("lufs", step, "no number stands for a reading that was not made")
                self.assertFalse(doc["verified"], doc)


class LoudnessChannelsTests(unittest.TestCase):
    """#935: a loudness pass "turned stereo into mono" and said verified. A stereo track keeps both
    its sides on every path that normalises; the mono result is a file whose first track is mono
    (the track the tools read, whatever the default flag says), and each path says so."""

    @classmethod
    def setUpClass(cls):
        cls._tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls._tmp.cleanup)
        work = cls.work = Path(cls._tmp.name)
        cls.stereo, cls.two = work / "stereo.mp4", work / "two.mp4"
        make = ["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=10:d=3", "-f", "lavfi", "-i",
                "aevalsrc=0.1*sin(2*PI*440*t)|0.1*sin(2*PI*1760*t):s=48000:c=stereo:d=3", "-f", "lavfi", "-i", "sine=f=300:d=3:r=48000",
                "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-map", "0:v"]
        sh(*make, "-map", "1:a", cls.stereo)
        sh(*make, "-map", "2:a", "-map", "1:a", "-disposition:a:0", "0", "-disposition:a:1", "default", cls.two)

    def paths(self, src):
        """(name, document, file written) for every path that normalises loudness."""
        project = self.work / f"{src.stem}.json"
        project.write_text(json.dumps({"output": f"{src.stem}_render.mp4", "clips": [{"src": src.name}], "loudness": {"lufs": -14}}))
        calls = {"loudness": ("loudness.py", src, "-o", self.work / f"{src.stem}_l.mp4"),
                 "loudness .wav": ("loudness.py", src, "-o", self.work / f"{src.stem}_l.wav"),
                 "loudness --versions": ("loudness.py", src, "--versions", "streaming,ebu-r128"),
                 "export --normalize": ("export.py", src, "--preset", "youtube", "--no-scale", "--normalize", "-o", self.work / f"{src.stem}_e.mp4"),
                 "render": ("render.py", project)}
        for name, call in calls.items():
            doc = json.loads(script(*call, "--overwrite", "--json").stdout)
            for out in doc.get("outputs") or [doc["output"]]:
                yield name, doc, self.work / out

    @staticmethod
    def levels(path):
        """Each channel's level at 440 Hz and at 1760 Hz, in dB."""
        import array
        channels = probe(str(path), role="inspect")["audio"]["channels"]
        raw = subprocess.run(["ffmpeg", "-v", "error", "-ss", "1", "-t", "1", "-i", str(path), "-map", "0:a:0", "-ar", "8000", "-f", "s16le", "-"],
                             capture_output=True, check=True).stdout
        pcm = array.array("h", raw)
        out = []
        for c in range(channels):
            x = pcm[c::channels]
            out.append([20 * math.log10(max(1.0, math.hypot(*(sum(v * f(2 * math.pi * hz * i / 8000) for i, v in enumerate(x))
                                                              for f in (math.sin, math.cos))) * 2 / len(x))) for hz in (440, 1760)])
        return out

    def test_every_loudness_path_keeps_a_stereo_track_stereo_935(self):
        for name, doc, out in self.paths(self.stereo):
            with self.subTest(path=name, out=out.name):
                self.assertTrue(doc["verified"])
                left, right = self.levels(out)
                self.assertGreater(left[0] - left[1], 30, "the left side holds the right one's tone")
                self.assertGreater(right[1] - right[0], 30, "the right side holds the left one's tone")
                self.assertNotIn("audio_tracks_dropped", json.dumps(doc))

    def test_every_loudness_path_says_the_first_track_was_mono_and_a_stereo_one_was_left_out_935(self):
        self.assertEqual([t["channel_layout"] for t in probe(str(self.two), role="inspect")["audio_streams"]], ["mono", "stereo"])
        for name, doc, out in self.paths(self.two):
            with self.subTest(path=name, out=out.name):
                self.assertEqual(probe(str(out), role="inspect")["audio"]["channels"], 1)
                said = [w["message"] for w in (doc.get("diagnostics") or {}).get("warnings", []) if w["code"] == "audio_tracks_dropped"]
                self.assertEqual(len(said), 1, doc.get("diagnostics"))
                self.assertIn("2 audio tracks (mono, stereo); this output kept 1 (mono)", said[0])
                self.assertTrue(any(said[0] in n for n in doc["notes"]), doc["notes"])


class BandLevelTests(unittest.TestCase):
    """#805: loudness.py --measure-only --bands/--stereo-width, each acceptance criterion measured on a
    signal made here with ffmpeg. Every test states its fixture's own property first (the sine's
    level, the noise's slope by a different filter than the one under test)."""

    @classmethod
    def setUpClass(cls):
        if not shutil.which("ffmpeg"):
            raise unittest.SkipTest("ffmpeg not on PATH")
        listing = subprocess.run(["ffmpeg", "-hide_banner", "-filters"], capture_output=True, text=True).stdout
        if not all(re.search(rf"\s{name}\s", listing) for name in ("biquad", "astats", "ametadata", "asetnsamples", "pan")):
            raise unittest.SkipTest("this ffmpeg lacks biquad, astats, ametadata, asetnsamples or pan")
        cls.dir = OUT / "band_levels"
        cls.dir.mkdir(parents=True, exist_ok=True)

    def make(self, name, lavfi, *extra):
        path = self.dir / name
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", lavfi, *extra, "-c:a", "pcm_f32le", path)
        return path

    def sine(self, name, hz, seconds=10, db=-20, channels=2):
        return self.make(name, f"aevalsrc={10 ** (db / 20)}*sin(2*PI*{hz}*t):d={seconds}:s=48000:c={'stereo' if channels == 2 else 'mono'}")

    def noise(self, name, colour, seconds=120):
        return self.make(name, f"anoisesrc=color={colour}:amplitude=0.3:seed=7:d={seconds}:r=48000", "-ac", "2")

    def measure(self, path, *args):
        return json.loads(script("loudness.py", path, "--measure-only", "--json", *args).stdout)

    def levels(self, doc):
        return {b["centre_hz"]: b["level_db"] for b in doc["bands"]["levels"]}

    def rms_through(self, path, flt):
        """The RMS in dB of `path` after one ffmpeg filter chain, by astats: a different path from the one under test."""
        proc = sh("ffmpeg", "-hide_banner", "-nostdin", "-i", path, "-af", f"{flt},astats=measure_perchannel=none", "-f", "null", "-")
        return float(re.findall(r"RMS level dB: (-?[\d.]+)", proc.stderr)[-1])

    def test_a_steady_sine_reads_its_rms_in_its_band_and_far_less_two_bands_away(self):
        sine = self.sine("sine1k.wav", 1000)
        peak = float(re.search(r"max_volume: (-?[\d.]+) dB", sh("ffmpeg", "-hide_banner", "-nostdin", "-i", sine, "-af", "volumedetect", "-f", "null", "-").stderr).group(1))
        self.assertAlmostEqual(peak, -20.0, delta=0.1, msg="the fixture is a -20 dBFS sine")
        doc = self.measure(sine, "--bands", "third_octave")
        levels = self.levels(doc)
        self.assertAlmostEqual(levels[1000], -23.0, delta=0.5)
        for centre, level in levels.items():
            if centre not in (800, 1000, 1250):  # 800 and 1250 are the neighbours; the rest are two or more bands away
                self.assertLessEqual(level, levels[1000] - 30, f"the {centre} Hz band")
        for key in ("grid", "weighting", "unit", "window", "gate", "levels", "method", "decode_passes", "notes"):
            self.assertIn(key, doc["bands"])
        self.assertEqual(doc["bands"]["decode_passes"], 1)
        self.assertEqual(doc["bands"]["weighting"], "none")
        first = doc["bands"]["levels"][0]
        self.assertEqual(set(first), {"centre_hz", "low_hz", "high_hz", "level_db"})
        self.assertAlmostEqual(first["high_hz"] / first["low_hz"], 2 ** (1 / 3), places=2, msg="the edges are the band's own, a third of an octave apart")

    # ---------------------------------------------------------------- #842: the 4x round trips keep the top band
    def true_peak(self, path):
        """ebur128's true peak (dBTP) of `path`, read with -f wav: a different instrument from the tool's own step."""
        proc = sh("ffmpeg", "-hide_banner", "-nostdin", *riff_wave_args(str(path)), "-i", path, "-af", "ebur128=peak=true", "-f", "null", "-")
        return float(re.findall(r"True peak:\s*Peak:\s*(-?[\d.]+) dBFS", proc.stderr)[-1])

    def test_a_true_peak_limiter_that_does_not_engage_keeps_the_top_third_octave(self):
        """#842: the limiter's 48k -> 192k -> 48k round trip took 0.6 dB off the 20 kHz band of pink noise
        the limiter never touched. The same noise through --gain 0 and through the true-peak limiter now
        reads the same in every third octave, within 0.1 dB."""
        noise = self.noise("pink842.wav", "pink", seconds=20)
        self.assertLess(self.true_peak(noise), -6.0, "the fixture's true peak is far under the ceiling, so the limiter does nothing")
        plain, limited = self.dir / "plain842.wav", self.dir / "limited842.wav"
        script("audio.py", noise, "--gain", "0", "-o", plain, "--overwrite")
        script("audio.py", noise, "--limit", "--limit-mode", "true-peak", "--limit-ceiling", "-0.1", "-o", limited, "--overwrite")
        before, after = (self.levels(self.measure(p, "--bands", "third_octave")) for p in (plain, limited))
        self.assertIn(20000, before)
        for centre in before:
            self.assertAlmostEqual(after[centre], before[centre], delta=0.1, msg=f"the {centre} Hz band")

    def test_loudness_keeps_the_top_third_octave_against_the_rest(self):
        """#842: loudness.py's loudnorm runs at 192 kHz, and both resamples around it used swresample's
        default filter: the 20 kHz band came out 0.6 dB lower against 12.5 kHz than it went in. The
        normalised file keeps that difference within 0.1 dB."""
        noise = self.noise("pink842l.wav", "pink", seconds=20)
        out = self.dir / "normalised842.wav"
        script("loudness.py", noise, "-I", "-23", "--tp", "-1", "-o", out, "--overwrite")
        before, after = (self.levels(self.measure(p, "--bands", "third_octave")) for p in (noise, out))
        self.assertAlmostEqual(after[20000] - after[12500], before[20000] - before[12500], delta=0.1)

    def test_a_true_peak_limiter_driven_hard_holds_its_ceiling(self):
        """#842: 25 dB of gain in front of a -1.1 dBTP ceiling came back at -0.8 dBTP and the run still said
        completed: the way back from 4x adds what the limiter removed above the old Nyquist. The limiter
        now runs again with its 4x limit lowered by what came back, and the file holds the ceiling."""
        noise = self.noise("pink842h.wav", "pink", seconds=20)
        out = self.dir / "hard842.wav"
        doc = json.loads(script("audio.py", noise, "--gain", "25", "--limit", "--limit-mode", "true-peak",
                                "--limit-ceiling", "-1.1", "-o", out, "--overwrite", "--json").stdout)
        self.assertGreater(self.true_peak(noise) + 25, 10.0, "the fixture is driven far over the ceiling")
        step = next(s for s in doc["verification"] if s["step"] == "true_peak")
        self.assertTrue(step["ok"], step)
        self.assertTrue(doc["verified"])
        self.assertLessEqual(self.true_peak(out), -1.0)

    def test_every_rate_change_a_tool_writes_keeps_the_top_band(self):
        """#842's class, over every tool: a resample in a graph that writes sound uses KEEP_TOP_BAND, since
        swresample's default filter takes 0.4 to 0.6 dB off the 20 kHz third octave on the 4x round trips and on
        the drift correction of sync.py and multicam.py (asetrate + aresample to the same rate). A rate set
        with `-ar` for a measurement (speech recognition, envelopes) does not write a deliverable and is not
        looked at; export.py's `-ar` presets encode AAC at 128k to 192k, whose own low-pass sits under 20 kHz."""
        found = []
        for path in sorted(SCRIPTS.rglob("*.py")):
            for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
                for m in re.finditer(r"aresample=\{[^}]+\}(:[^\"',]*)?", line):
                    if "KEEP_TOP_BAND" not in (m.group(1) or "") and "async" not in (m.group(1) or ""):
                        found.append(f"{path.relative_to(SCRIPTS)}:{n}: {m.group(0)}")
        self.assertEqual(found, [], "a rate change without KEEP_TOP_BAND")
        from _common.decision import KEEP_TOP_BAND
        self.assertIn("filter_size", KEEP_TOP_BAND)

    def test_a_window_that_reaches_past_the_sound_reads_as_one_that_ends_with_it(self):
        """#805: --end beyond the sound's end is the sound's end, whatever its size. The blocks were sized from the
        requested end, so --end 100000 made one block longer than the sound (every band null) and --end 1000000000
        made ffmpeg fail. Measured for real: a dry run measures nothing, so the edge-value guard cannot see this."""
        src = self.sine("past_end.wav", 1000, seconds=4)
        whole = self.measure(src, "--bands", "octave")
        self.assertAlmostEqual(whole["bands"]["window"]["end"], 4.0, delta=0.1, msg="the fixture: the window is the whole 4 s sound")
        base = self.levels(whole)
        self.assertIsNotNone(base[1000.0], "the fixture: the 1 kHz band is measured")
        for end in ("4", "4.5", "100", "100000", "1000000000"):
            with self.subTest(end=end):
                doc = self.measure(src, "--bands", "octave", "--end", end)
                self.assertEqual(doc["bands"]["window"], whole["bands"]["window"])
                self.assertEqual(self.levels(doc), base)
                self.assertEqual(doc["bands"]["notes"], [])

    def test_a_start_at_or_after_the_end_of_the_sound_is_not_measured_and_says_so(self):
        """#805: a window that starts where the sound ends holds nothing: every level is null with the reason, never a number."""
        src = self.sine("empty_window.wav", 1000, seconds=4)
        for start in ("4", "100000", "1000000000"):
            with self.subTest(start=start):
                doc = self.measure(src, "--bands", "octave", "--stereo-width", "--start", start)
                self.assertEqual({v for v in self.levels(doc).values()}, {None})
                self.assertTrue(any("starts at or after the end of the sound" in n for n in doc["bands"]["notes"]), doc["bands"]["notes"])
                self.assertIn("starts at or after the end of the sound", doc["stereo_width"]["note"])

    def test_the_octave_grid_and_bands_above_nyquist(self):
        source = self.make("sine1k_44.wav", "aevalsrc=0.1*sin(2*PI*1000*t):d=5:s=44100:c=stereo")
        doc = self.measure(self.sine("sine1k.wav", 1000), "--bands", "octave")
        self.assertEqual([b["centre_hz"] for b in doc["bands"]["levels"]], [31.5, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000])
        self.assertEqual(doc["bands"]["notes"], [])
        small = self.measure(source, "--bands", "octave")
        self.assertEqual([b["centre_hz"] for b in small["bands"]["levels"]][-1], 8000, "the 16 kHz octave reaches 22.6 kHz, above this file's Nyquist")
        self.assertTrue(any("16000 Hz band left out" in n for n in small["bands"]["notes"]), small["bands"]["notes"])
        self.assertAlmostEqual(self.levels(small)[1000], -23.0, delta=0.5)
        third = self.measure(source, "--bands", "third_octave")
        self.assertNotIn(20000, self.levels(third), "the 20 kHz band's upper edge (22.4 kHz) is above a 44.1 kHz file's Nyquist")
        self.assertTrue(any("20000 Hz band left out" in n for n in third["bands"]["notes"]), third["bands"]["notes"])

    def test_pink_noise_is_flat_and_white_noise_rises_a_decibel_per_band(self):
        pink, white = self.noise("pink.wav", "pink"), self.noise("white.wav", "white")
        # the fixtures first, by constant-bandwidth filters (not the third-octave ones under test): at an
        # equal width in Hz white noise has equal power at 1 and 4 kHz, pink noise four times as much at 1 kHz
        width = "width_type=h:w=200"
        self.assertAlmostEqual(self.rms_through(white, f"bandpass=f=1000:{width}") - self.rms_through(white, f"bandpass=f=4000:{width}"), 0.0, delta=0.5)
        self.assertAlmostEqual(self.rms_through(pink, f"bandpass=f=1000:{width}") - self.rms_through(pink, f"bandpass=f=4000:{width}"), 6.0, delta=0.7)
        for name, source, step in (("pink", pink, 0.0), ("white", white, 1.0)):
            levels = self.levels(self.measure(source, "--bands", "third_octave"))
            inside = [c for c in levels if 50 <= c <= 10000]
            self.assertEqual(len(inside), 24)
            for low, high in zip(inside, inside[1:]):
                self.assertAlmostEqual(levels[high] - levels[low], step, delta=1.0 if name == "pink" else 0.5, msg=f"{name}: {low} -> {high} Hz")

    def test_silence_between_tones_does_not_pull_the_levels_down(self):
        both = self.make("tones.wav", "aevalsrc=0.1*sin(2*PI*1000*t):d=3:s=48000:c=stereo[a];aevalsrc=0.1*sin(2*PI*2000*t):d=3:s=48000:c=stereo[b];[a][b]concat=n=2:v=0:a=1")
        gap = self.make("tones_gap.wav", "aevalsrc=0.1*sin(2*PI*1000*t):d=3:s=48000:c=stereo[a];aevalsrc=0:d=4.123:s=48000:c=stereo[s];"
                                          "aevalsrc=0.1*sin(2*PI*2000*t):d=3:s=48000:c=stereo[b];[a][s][b]concat=n=3:v=0:a=1")
        alone, gated = self.measure(both, "--bands", "third_octave"), self.measure(gap, "--bands", "third_octave")
        self.assertEqual(alone["bands"]["gate"]["blocks_used"], alone["bands"]["gate"]["blocks_total"], "nothing to gate in the tones alone")
        self.assertLess(gated["bands"]["gate"]["blocks_used"], gated["bands"]["gate"]["blocks_total"], "the silence was gated")
        for centre, level in self.levels(alone).items():
            if level > -60:
                self.assertAlmostEqual(self.levels(gated)[centre], level, delta=0.2, msg=f"{centre} Hz")
        self.assertAlmostEqual(self.levels(alone)[1000], -26.0, delta=0.7, msg="the 1 kHz tone is on for half of the file: its band is 3 dB under the tone's own level")

    def test_stereo_width_of_identical_opposite_and_independent_channels(self):
        left = self.make("noise_l.wav", "anoisesrc=color=white:amplitude=0.3:seed=1:d=10:r=48000")
        right = self.make("noise_r.wav", "anoisesrc=color=white:amplitude=0.3:seed=2:d=10:r=48000")
        same = self.make("same.wav", "anoisesrc=color=white:amplitude=0.3:seed=1:d=10:r=48000", "-ac", "2")
        opposite = self.make("opposite.wav", "anoisesrc=color=white:amplitude=0.3:seed=1:d=10:r=48000", "-af", "pan=stereo|c0=c0|c1=-1*c0")
        apart = self.dir / "apart.wav"
        sh("ffmpeg", "-y", "-v", "error", "-i", left, "-i", right, "-filter_complex", "[0:a][1:a]amerge=inputs=2", "-c:a", "pcm_f32le", apart)
        for source, correlation, check in ((same, 1.0, lambda sm: self.assertLess(sm, -60)),
                                           (opposite, -1.0, lambda sm: self.assertGreater(sm, 60)),
                                           (apart, 0.0, lambda sm: self.assertAlmostEqual(sm, 0.0, delta=0.5))):
            with self.subTest(source.name):
                width = self.measure(source, "--stereo-width")["stereo_width"]
                self.assertAlmostEqual(width["correlation"], correlation, delta=0.01 if correlation else 0.05)
                check(width["side_to_mid_db"])
                self.assertIn("gate_threshold_dbfs", width)
        self.assertNotIn("bands", self.measure(same, "--stereo-width"), "--stereo-width alone measures no band")

    def test_mono_has_no_stereo_width_and_says_why(self):
        width = self.measure(self.sine("mono.wav", 1000, 3, channels=1), "--stereo-width")["stereo_width"]
        self.assertIsNone(width["correlation"])
        self.assertIsNone(width["side_to_mid_db"])
        self.assertIn("two channels", width["note"])

    def test_the_same_file_measures_the_same_twice_and_a_window_measures_its_own_part(self):
        both = self.dir / "tones.wav"
        if not both.exists():
            self.test_silence_between_tones_does_not_pull_the_levels_down()
        first, second = (self.levels(self.measure(both, "--bands", "third_octave")) for _ in range(2))
        self.assertEqual(first, second)
        part = self.measure(both, "--bands", "third_octave", "--start", "3", "--end", "6")
        self.assertEqual(part["bands"]["window"], {"start": 3.0, "end": 6.0})
        self.assertAlmostEqual(self.levels(part)[2000], -23.0, delta=0.5)
        self.assertLess(self.levels(part)[1000], -60, "the 1 kHz tone is outside the window")

    def test_a_silent_file_is_not_measured_rather_than_a_number(self):
        silent = self.make("silent.wav", "aevalsrc=0:d=2:s=48000:c=stereo")
        doc = self.measure(silent, "--bands", "octave", "--stereo-width", "--per-channel")
        self.assertTrue(all(b["level_db"] is None for b in doc["bands"]["levels"]))
        self.assertTrue(any("not measured" in n for n in doc["bands"]["notes"]))
        self.assertIsNone(doc["stereo_width"]["correlation"])
        self.assertIn("not measured", doc["stereo_width"]["note"])
        short = self.measure(self.sine("short.wav", 1000, 0.03), "--bands", "octave")  # under one 0.05 s block
        self.assertTrue(all(b["level_db"] is None for b in short["bands"]["levels"]), short["bands"])
        self.assertIn("shorter than one block", " ".join(short["bands"]["notes"]))

    def test_per_channel_levels_and_the_flags_a_plain_run_does_not_take(self):
        sine = self.sine("sine1k.wav", 1000)
        doc = self.measure(sine, "--bands", "octave", "--per-channel")
        self.assertEqual([c["channel"] for c in doc["bands"]["per_channel"]], [1, 2])
        self.assertAlmostEqual(doc["bands"]["per_channel"][0]["levels"][5], -23.0, delta=0.5)
        self.assertIsNone(self.measure(sine, "--bands", "octave")["bands"]["per_channel"])
        for args, why in ((("--bands", "octave"), "--measure-only"), (("--measure-only", "--per-channel"), "--bands"),
                          (("--measure-only", "--start", "1"), "--bands or --stereo-width"),
                          (("--measure-only", "--stereo-width", "--start", "2", "--end", "1"), "after --start"),
                          (("--measure-only", "--stereo-width", "--start=-1"), "--start '-1' is negative")):
            proc = script("loudness.py", sine, *args, "--json", expect_fail=True)
            self.assertIn(why, json.loads(proc.stdout)["error"]["message"], args)
            self.assertNotIn("None", json.loads(proc.stdout)["error"]["message"], args)  # an --end not given was printed "None s"


class AudioTracksTests(unittest.TestCase):
    """audio.py --track: several audio streams in one file, each with a name and a language (#420)."""

    @classmethod
    def setUpClass(cls):
        if not shutil.which("ffmpeg"):
            raise unittest.SkipTest("ffmpeg not on PATH")
        cls.dir = OUT / "audio_tracks"
        cls.dir.mkdir(parents=True, exist_ok=True)

        def make(name, tone, seconds, layout, rate=48000):
            path = cls.dir / name
            sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i",
               f"sine=f={tone}:d={seconds}:sample_rate={rate},aformat=channel_layouts={layout}", "-c:a", "pcm_s16le", path)
            return path
        # a 3 s picture with a stereo sound, a mono stem of 2 s at 44.1 kHz and a 5.1 stem of 4 s
        cls.pic = cls.dir / "pic.mp4"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=160x120:r=25:d=3", "-f", "lavfi", "-i",
           "sine=f=440:d=3:sample_rate=48000,aformat=channel_layouts=stereo", "-c:v", "libx264", "-pix_fmt", "yuv420p",
           "-c:a", "aac", cls.pic)
        cls.mono = make("mono.wav", 660, 2, "mono", 44100)
        cls.six = make("six.wav", 880, 4, "5.1")
        cls.labels = ("--track-name", "Dialogue", "--track-name", "Music", "--track-name", "FX",
                      "--track-lang", "eng", "--track-lang", "jpn", "--track-lang", "fra")

    def streams(self, path):
        doc = json.loads(sh("ffprobe", "-v", "error", "-select_streams", "a", "-show_entries",
                            "stream=index,codec_name,channels,sample_rate:stream_tags=language,title,handler_name",
                            "-of", "json", path).stdout)["streams"]
        return [(s["codec_name"], s["channels"], s["sample_rate"], s["tags"].get("language"),
                 s["tags"].get("title") or s["tags"].get("handler_name")) for s in doc]

    def test_three_tracks_keep_their_channels_lengths_names_and_languages_in_mov_and_mkv(self):
        """A stereo sound, a mono stem and a 5.1 stem become three audio streams in the order given, each
        with its own layout and rate, name and language; the tracks are not padded or trimmed to each other."""
        for ext in (".mov", ".mkv"):
            with self.subTest(ext):
                out = self.dir / f"stems{ext}"
                doc = json.loads(script("audio.py", self.pic, "--track", self.mono, "--track", self.six, *self.labels,
                                        "-o", out, "--json").stdout)
                self.assertEqual(self.streams(out), [("pcm_s24le", 2, "48000", "eng", "Dialogue"),
                                                     ("pcm_s24le", 1, "44100", "jpn", "Music"),
                                                     ("pcm_s24le", 6, "48000", "fra", "FX")])
                self.assertTrue(doc["verified"], doc["verification"])
                self.assertEqual([(t["index"], t["file"], t["title"], t["language"], t["channels"]) for t in doc["tracks"]],
                                 [(0, str(self.pic), "Dialogue", "eng", 2), (1, str(self.mono), "Music", "jpn", 1),
                                  (2, str(self.six), "FX", "fra", 6)])
                self.assertEqual([round(t["duration"]) for t in doc["tracks"]], [3, 2, 4], "each track keeps its own length")
                steps = {s["step"]: s for s in doc["verification"]}
                self.assertTrue(steps["track_tags"]["ok"] and steps["streams"]["ok"], steps)
                self.assertEqual(steps["streams"]["expected_count"], {"video": 1, "audio": 3})
                self.assertEqual(probe(str(out))["video"]["codec"], "h264", "the picture is copied")
                longer = [w for w in doc["diagnostics"]["warnings"] if w["code"] == "track_longer_than_picture"]
                self.assertEqual([w["tracks"] for w in longer], [[2]], "the 4 s stem runs past the 3 s picture; the 2 s one does not")

    def test_an_mp4_holds_the_tracks_as_aac_and_a_track_may_stay_unnamed(self):
        """Also the second spellings, --track-title and --track-language."""
        out = self.dir / "stems.mp4"
        doc = json.loads(script("audio.py", self.pic, "--track", self.mono, "--track-title", "", "--track-title", "Music",
                                "--track-language", "eng", "--bitrate", "128k", "-o", out, "--json").stdout)
        got = self.streams(out)
        self.assertEqual([g[0] for g in got], ["aac", "aac"])
        self.assertEqual((got[0][3], got[1][3:]), ("eng", ("und", "Music")), got)
        self.assertEqual(doc["tracks"][0]["title"], None, "a name that was not asked for is not reported from the handler's default")
        self.assertTrue(doc["verified"], doc["verification"])

    def test_a_track_that_a_container_did_not_keep_fails_the_tags_step(self):
        """QuickTime has no code for `zxx`: the .mov reads back with no language, and the result says so."""
        out = self.dir / "zxx.mov"
        doc = json.loads(script("audio.py", self.pic, "--track", self.mono, "--track-lang", "eng", "--track-lang", "zxx",
                                "-o", out, "--json").stdout)
        step = next(s for s in doc["verification"] if s["step"] == "track_tags")
        self.assertFalse(step["ok"], step)
        self.assertEqual(doc["tracks"][1]["language"], "und", "no language tag reads as ISO 639's undetermined")
        self.assertFalse(doc["verified"])
        # `und` itself is what MOV writes as no tag: asked for, it verifies
        doc = json.loads(script("audio.py", self.pic, "--track", self.mono, "--track-lang", "eng", "--track-lang", "und",
                                "-o", out, "--overwrite", "--json").stdout)
        self.assertTrue(doc["verified"], doc["verification"])

    def test_an_audio_input_and_a_picture_with_no_sound_take_tracks_too(self):
        out = self.dir / "from_wav.mkv"
        doc = json.loads(script("audio.py", self.mono, "--track", self.six, "--track-name", "A", "--track-name", "B", "-o", out,
                                "--json").stdout)
        self.assertEqual([g[1] for g in self.streams(out)], [1, 6])
        self.assertFalse(doc["video"])
        silent = self.dir / "silent.mp4"
        sh("ffmpeg", "-y", "-v", "error", "-i", self.pic, "-an", "-c:v", "copy", silent)
        doc = json.loads(script("audio.py", silent, "--track", self.six, "--track-name", "Only", "-o", self.dir / "silent.mov",
                                "--json").stdout)
        self.assertEqual([(t["index"], t["file"], t["title"]) for t in doc["tracks"]], [(0, str(self.six), "Only")])

    def test_track_refusals_name_their_reason_and_run_under_a_dry_run(self):
        base = ("audio.py", self.pic, "--track", self.mono, "--dry-run", "--json")
        mov = self.dir / "x.mov"
        for flags, reason in ((("-o", self.dir / "x.wav"), "track_container"),
                              (("-o", self.dir / "x.mxf"), "track_container"),
                              (("-o", mov, "--voice"), "track_rebuilds_sound"),
                              (("-o", mov, "--sample-rate", "48000"), "track_rebuilds_sound"),
                              (("-o", mov, "--music", self.mono), "track_rebuilds_sound"),
                              (("-o", mov, "--track-name", "a", "--track-name", "b", "--track-name", "c"), "track_labels"),
                              (("-o", mov, "--track-lang", "eng", "--track-lang", "eng", "--track-lang", "eng"), "track_labels"),
                              (("-o", mov, "--track-lang", "en"), "track_language"),
                              (("-o", mov, "--track-lang", "ENG"), "track_language")):
            with self.subTest(flags):
                proc = script(*base, *flags, expect_fail=True)
                self.assertEqual(json.loads(proc.stdout)["error"]["reason"], reason, proc.stdout)
        self.assertIn("--bitrate", script(*base, "-o", mov, "--bitrate", "128k", expect_fail=True).stderr)
        # #807: the labels on their own are no longer refused as a switch that is off; they name the
        # input's own sound, and more values than the one track are track_labels, as with --track
        doc = json.loads(script("audio.py", self.pic, "--track-name", "a", "-o", mov, "--dry-run", "--json").stdout)
        self.assertEqual([(t["index"], t["title"]) for t in doc["tracks"]], [(0, "a")])
        proc = script("audio.py", self.pic, "--track-name", "a", "--track-name", "b", "-o", mov, "--dry-run", "--json",
                      expect_fail=True)
        self.assertEqual(json.loads(proc.stdout)["error"]["reason"], "track_labels")

    def test_a_track_file_is_checked_and_the_output_may_not_be_one(self):
        taken = self.dir / "taken.mov"
        shutil.copyfile(self.six, taken)  # the guard compares the files, not what they hold
        proc = script("audio.py", self.pic, "--track", taken, "-o", taken, "--dry-run", "--json", expect_fail=True)
        self.assertEqual(json.loads(proc.stdout)["error"]["reason"], "output_is_input")
        proc = script("audio.py", self.pic, "--track", self.dir, "-o", self.dir / "d.mov", "--dry-run", "--json", expect_fail=True)
        self.assertEqual(json.loads(proc.stdout)["error"]["kind"], "input")
        picture_only = self.dir / "picture_only.mp4"
        sh("ffmpeg", "-y", "-v", "error", "-i", self.pic, "-an", "-c:v", "copy", picture_only)
        proc = script("audio.py", self.pic, "--track", picture_only, "-o", self.dir / "d.mov", "--json", expect_fail=True)
        self.assertIn("no audio stream", proc.stdout)

    def test_a_dry_run_lists_the_tracks_and_writes_nothing(self):
        out = self.dir / "planned.mov"
        out.unlink(missing_ok=True)
        doc = json.loads(script("audio.py", self.pic, "--track", self.mono, "--track", self.six, *self.labels, "-o", out,
                                "--dry-run", "--json").stdout)
        self.assertFalse(out.exists())
        self.assertEqual([(t["index"], t["title"], t["language"], t["channels"], t["duration"]) for t in doc["tracks"]],
                         [(0, "Dialogue", "eng", None, None), (1, "Music", "jpn", None, None), (2, "FX", "fra", None, None)])
        command = doc["commands"][-1]
        for needle in ("-map 0:v:0", "-map 0:a:0", "-map 1:a:0", "-map 2:a:0", "-c:a pcm_s24le", "-metadata:s:a:2 language=fra"):
            self.assertIn(needle, command)
        self.assertNotIn("-filter_complex", command)

    def test_labels_without_track_name_the_inputs_own_sound(self):
        """#807: --track-name / --track-lang with no --track label track 0 alone, through the same write
        path as --track: the picture is copied and the one stream carries the name and the language."""
        for ext in (".mov", ".mkv", ".mp4"):
            with self.subTest(ext):
                out = self.dir / f"own{ext}"
                doc = json.loads(script("audio.py", self.pic, "--track-name", "Dialogue", "--track-lang", "eng",
                                        "-o", out, "--json").stdout)
                self.assertTrue(doc["verified"], doc["verification"])
                self.assertEqual([(t["index"], t["title"], t["language"], t["channels"]) for t in doc["tracks"]],
                                 [(0, "Dialogue", "eng", 2)])
                got = self.streams(out)
                self.assertEqual(len(got), 1)
                self.assertEqual((got[0][3], got[0][4]), ("eng", "Dialogue"), got)
                self.assertEqual(probe(str(out))["video"]["codec"], "h264", "the picture is copied")
        # a flag that rebuilds the sound is still refused beside the labels alone, and the refusal
        # names the label flags rather than a --track that was not given
        proc = script("audio.py", self.pic, "--gain", "-3", "--track-name", "Dialogue", "-o", self.dir / "own_bad.mov",
                      "--json", expect_fail=True)
        self.assertEqual(json.loads(proc.stdout)["error"]["reason"], "track_rebuilds_sound")
        self.assertIn("--track-name / --track-lang", proc.stderr)
        # a container that holds one stream is refused the same way, naming the labels
        proc = script("audio.py", self.pic, "--track-lang", "eng", "-o", self.dir / "own_bad.wav",
                      "--json", expect_fail=True)
        self.assertEqual(json.loads(proc.stdout)["error"]["reason"], "track_container")
        self.assertIn("--track-lang", proc.stderr)



class EqualizerTests(unittest.TestCase):
    """#804: audio.py --eq / --eq-file / --eq-max-gain, each acceptance criterion measured on a signal made
    here with ffmpeg and read back by tools other than the one under test (astats RMS, loudness.py --bands,
    the samples). Every test states its fixture's own property before it asserts the outcome."""

    @classmethod
    def setUpClass(cls):
        if not shutil.which("ffmpeg"):
            raise unittest.SkipTest("ffmpeg not on PATH")
        listing = subprocess.run(["ffmpeg", "-hide_banner", "-filters"], capture_output=True, text=True).stdout
        needed = ("equalizer", "lowshelf", "highshelf", "highpass", "lowpass", "aformat", "astats", "biquad", "ametadata")
        if not all(re.search(rf"\s{name}\s", listing) for name in needed):
            raise unittest.SkipTest("this ffmpeg lacks one of " + ", ".join(needed))

    def setUp(self):
        self.dir = OUT / "eq" / self._testMethodName  # each test its own directory
        shutil.rmtree(self.dir, ignore_errors=True)
        self.dir.mkdir(parents=True)
        self.addCleanup(shutil.rmtree, self.dir, ignore_errors=True)

    def make(self, name, lavfi, rate=48000):
        path = self.dir / name
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", lavfi, "-ar", str(rate), "-ac", "1", "-c:a", "pcm_s16le", path)
        return path

    def tone(self, hz, db=-20, seconds=2, rate=48000):
        """A steady sine at `db` dBFS peak, so its RMS is `db` - 3.01: asserted, not assumed."""
        path = self.dir / f"tone{hz}_{db}_{seconds}_{rate}.wav"
        if not path.exists():
            self.make(path.name, f"aevalsrc={10 ** (db / 20):.6f}*sin(2*PI*{hz}*t):d={seconds}:s={rate}", rate)
            self.assertAlmostEqual(self.rms(path), db - 3.01, delta=0.1, msg=f"the {hz} Hz fixture's own level")
        return path

    def rms(self, path):
        # riff_wave_args: FFmpeg 9.0.2 on macOS probes a pure -20 dBFS 500 Hz or 1 kHz tone as MPEG-TS (0x47 every 192 bytes), so a WAV is read as one
        proc = sh("ffmpeg", "-hide_banner", "-nostdin", *riff_wave_args(str(path)), "-i", path, "-af", "astats=measure_perchannel=none:measure_overall=RMS_level", "-f", "null", "-")
        return float(re.findall(r"RMS level dB: (-?[\d.]+)", proc.stderr)[-1])

    def pcm(self, path):
        import array
        raw = subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", *riff_wave_args(str(path)), "-i", str(path), "-map", "0:a:0", "-f", "s16le", "-acodec", "pcm_s16le", "-"],
                             stdout=subprocess.PIPE, check=True).stdout
        samples = array.array("h")
        samples.frombytes(raw[:len(raw) // 2 * 2])
        return samples

    def eq(self, src, *flags, name="out.wav"):
        out = self.dir / name
        doc = json.loads(script("audio.py", src, *flags, "-o", out, "--json").stdout)
        return out, doc

    def change_db(self, hz, *flags, **kw):
        src = self.tone(hz, **kw)
        out, _ = self.eq(src, *flags, name=f"out{hz}.wav")
        return self.rms(out) - self.rms(src)

    def refused(self, *flags, reason, src=None, extra=(), dry_run=True):
        out = self.dir / "refused.wav"
        out.unlink(missing_ok=True)
        for dry in ((), ("--dry-run",))[:1 + dry_run]:  # the dry run refuses what the real run does, before any ffmpeg
            proc = script("audio.py", src or self.tone(440), *flags, "-o", out, "--json", *dry, *extra, expect_fail=True)
            error = json.loads(proc.stdout)["error"]
            self.assertEqual((error["kind"], error["reason"]), ("input", reason), (flags, error["message"]))
            self.assertFalse(out.exists(), "nothing was written")
        return error

    def test_a_peak_band_lifts_its_own_frequency_and_leaves_far_tones_alone(self):
        """#804 (1): peak:1000:+6:q=1 on separate steady sines."""
        flags = ("--eq", "peak:1000:+6:q=1")
        self.assertAlmostEqual(self.change_db(1000, *flags), 6.0, delta=0.5)
        self.assertAlmostEqual(self.change_db(100, *flags), 0.0, delta=0.5)
        self.assertAlmostEqual(self.change_db(10000, *flags), 0.0, delta=0.5)
        out, doc = self.eq(self.tone(1000), *flags)
        self.assertEqual(doc["eq"], [{"type": "peak", "freq_hz": 1000.0, "gain_db": 6.0, "q": 1.0}])
        self.assertIn("equalizer=f=1000:t=q:w=1:g=6", doc["commands"][0])
        self.assertTrue(doc["verified"], doc["verification"])

    def test_shelves_and_pass_bands_do_what_their_names_say(self):
        """#804 (2): a low shelf cuts below its corner and not above; a high shelf lifts above; a pass band is -3 dB at its corner."""
        self.assertAlmostEqual(self.change_db(50, "--eq", "lowshelf:200:-6"), -6.0, delta=0.5)
        self.assertAlmostEqual(self.change_db(2000, "--eq", "lowshelf:200:-6"), 0.0, delta=0.5)
        self.assertAlmostEqual(self.change_db(12000, "--eq", "highshelf:4000:+6"), 6.0, delta=0.5)
        self.assertAlmostEqual(self.change_db(400, "--eq", "highshelf:4000:+6"), 0.0, delta=0.5)
        self.assertAlmostEqual(self.change_db(100, "--eq", "highpass:100"), -3.01, delta=0.5)
        self.assertLess(self.change_db(25, "--eq", "highpass:100"), -20)
        self.assertAlmostEqual(self.change_db(1000, "--eq", "highpass:100"), 0.0, delta=0.5)
        self.assertAlmostEqual(self.change_db(8000, "--eq", "lowpass:8000"), -3.01, delta=0.5)
        self.assertAlmostEqual(self.change_db(500, "--eq", "lowpass:8000"), 0.0, delta=0.5)
        one, two = (self.change_db(25, "--eq", f"highpass:100:order={n}") for n in (1, 2))
        self.assertGreater(one - two, 6, f"one pole falls 6 dB an octave, two fall 12: {one} against {two}")

    def test_bands_apply_in_the_order_given_and_the_chain_order_is_stated(self):
        """#804: the filters follow the --eq order; the stage sits after --voice and before --gain, the gate, the compressor and the limiter."""
        src = self.tone(440)
        _, doc = self.eq(src, "--eq", "highpass:40", "--eq", "peak:1000:+3", "--eq", "lowshelf:120:-2", "--voice", "light", "--gain", "-3", "--gate", "--compress", "--limit", "--dry-run")
        graph = doc["commands"][0]
        marks = ["highpass=f=80", "highpass=f=40", "equalizer=f=1000", "lowshelf=f=120", "volume=-3dB", "agate", "acompressor,alimiter"]
        self.assertEqual([graph.index(m) for m in marks], sorted(graph.index(m) for m in marks), graph)
        self.assertEqual([b["type"] for b in doc["eq"]], ["highpass", "peak", "lowshelf"])

    def test_a_curve_on_pink_noise_lands_within_a_decibel_in_every_band(self):
        """#804 (3): third-octave and octave curves; each band of the output (loudness.py --bands) is within 1 dB of
        the input's plus the gain asked, for a curve whose neighbours differ by 3 dB or less."""
        for grid in ("third_octave", "octave"):
            with self.subTest(grid=grid):
                noise = self.make(f"pink_{grid}.wav", "anoisesrc=color=pink:amplitude=0.1:seed=3:d=20:r=48000")
                before = self.bands(noise, grid)
                flat = [v for c, v in before.items() if c >= 80]
                self.assertLess(max(flat) - min(flat), 1.5, "the fixture: pink noise has the same level in every band from 80 Hz")
                centres = GRIDS[grid][0]
                asked = {c: round(5 * math.sin(i / 12 * 2 * math.pi), 2) for i, c in enumerate(centres)}
                values = list(asked.values())
                self.assertLessEqual(max(abs(a - b) for a, b in zip(values, values[1:])), 3.0, "the fixture: neighbouring bands differ by 3 dB or less")
                self.assertGreaterEqual(max(map(abs, values)), 4.9, "...and the curve is not a flat one")
                curve = self.dir / "curve.json"
                curve.write_text(json.dumps({"grid": grid, "gains_db": {f"{c:g}": g for c, g in asked.items()}}), encoding="utf-8")
                out, doc = self.eq(noise, "--eq-file", curve, "--eq-max-gain", "9", name=f"pink_out_{grid}.wav")
                after = self.bands(out, grid)
                self.assertEqual(sorted(after), sorted(before))
                for c in centres:
                    self.assertAlmostEqual(after[c] - before[c], asked[c], delta=1.0, msg=f"{c:g} Hz band, {grid}")
                self.assertLess(doc["eq_curve"]["max_fit_error_db"], 0.1)
                self.assertEqual(doc["eq_curve"]["grid"], grid)
                self.assertTrue(len([g for g in values if abs(g) >= 0.005]) <= len(doc["eq"]) <= len(centres), "a band per centre that is asked for or must cancel a neighbour")
                self.assertTrue(all(b["type"] == "peak" and "target_db" in b for b in doc["eq"]))

    def bands(self, path, grid):
        doc = json.loads(script("loudness.py", path, "--measure-only", "--json", "--bands", grid).stdout)
        return {b["centre_hz"]: b["level_db"] for b in doc["bands"]["levels"]}

    def test_zero_gain_is_a_null_test(self):
        """#804 (4): output minus input at or below -90 dBFS RMS, for zero-gain bands and for a curve of zeros."""
        noise = self.make("noise.wav", "anoisesrc=color=pink:amplitude=0.1:seed=5:d=3:r=48000")
        ref = self.pcm(noise)
        residual = lambda a, b: 20 * math.log10(max(math.sqrt(sum((x - y) ** 2 for x, y in zip(a, b)) / len(a)), 1e-9) / 32768)  # noqa: E731
        self.assertGreater(residual(ref, [0] * len(ref)), -40, "the fixture is not silent")
        control, _ = self.eq(noise, "--eq", "peak:1000:+3", name="control.wav")
        self.assertGreater(residual(ref, self.pcm(control)), -70, "a 3 dB band is twenty dB or more from a null: the test can fail")
        zeros = self.dir / "zeros.json"
        zeros.write_text(json.dumps({"grid": "third_octave", "gains_db": {"1000": 0, "63": 0.0}}), encoding="utf-8")
        for flags in (("--eq", "peak:1000:0", "--eq", "lowshelf:200:0", "--eq", "highshelf:4000:0"), ("--eq-file", zeros)):
            with self.subTest(flags=flags):
                out, doc = self.eq(noise, *flags, name="zero.wav")
                self.assertEqual(len(self.pcm(out)), len(ref))
                self.assertLessEqual(residual(ref, self.pcm(out)), -90)
        self.assertEqual(doc["eq"], [], "a curve of zeros applies no band")
        self.assertNotIn("equalizer", doc["commands"][0])

    def test_nothing_moves_in_time(self):
        """#804 (5): a click at sample 4800 comes out at 4800 (+-1) and the length in samples is unchanged."""
        src = self.make("click.wav", "aevalsrc='if(eq(n,4800),0.3,0)':s=48000:d=1")
        ref = self.pcm(src)
        self.assertEqual((len(ref), max(range(len(ref)), key=lambda i: abs(ref[i]))), (48000, 4800), "the fixture's click")
        for band in ("peak:1000:+6", "peak:60:-9:q=4", "lowshelf:200:-6", "highshelf:6000:+6", "highpass:40", "lowpass:12000", "highpass:200:order=1"):
            with self.subTest(band=band):
                out, _ = self.eq(src, "--eq", band, name="click_out.wav")
                got = self.pcm(out)
                self.assertEqual(len(got), 48000)
                self.assertLessEqual(abs(max(range(len(got)), key=lambda i: abs(got[i])) - 4800), 1)

    def test_a_boost_that_reaches_full_scale_is_reported_not_clipped_in_silence(self):
        """An EQ boost raises the level; a written peak at the rail is a clip, and the eq_peak step says so."""
        loud = self.tone(1000, db=-1)
        out, doc = self.eq(loud, "--eq", "peak:1000:+6:q=1", name="hot.wav")
        step = next(s for s in doc["verification"] if s["step"] == "eq_peak")
        self.assertFalse(step["ok"], step)
        self.assertEqual(step["reason"], "clipped")
        self.assertGreater(step["measured"], -0.01)
        self.assertFalse(doc["verified"])
        out, doc = self.eq(self.tone(1000, db=-12), "--eq", "peak:1000:+6:q=1", name="headroom.wav")
        step = next(s for s in doc["verification"] if s["step"] == "eq_peak")
        self.assertTrue(step["ok"], step)
        self.assertAlmostEqual(step["measured"], -6.0, delta=0.3)
        out, doc = self.eq(self.tone(1000, db=-1), "--eq", "peak:1000:-6", name="cut.wav")
        self.assertNotIn("eq_peak", [s["step"] for s in doc.get("verification", [])], "a cut cannot clip: no peak step")

    def test_every_refusal_comes_before_ffmpeg_with_its_reason(self):
        """#804 (6): gain, frequency or Q out of range, a frequency over 0.45 x the sample rate, a band over --eq-max-gain,
        an unknown grid centre, --eq with --eq-file, and the bands that are not bands at all."""
        cases = [(("--eq", "peak:1000:+25"), "eq_out_of_range", "gain_db"), (("--eq", "peak:1000:-24.5"), "eq_out_of_range", "gain_db"),
                 (("--eq", "peak:19:+3"), "eq_out_of_range", "freq_hz"), (("--eq", "peak:20001:+3"), "eq_out_of_range", "freq_hz"),
                 (("--eq", "peak:1000:+3:q=0.05"), "eq_out_of_range", "q"), (("--eq", "peak:1000:+3:q=21"), "eq_out_of_range", "q"),
                 (("--eq", "peak:9000:+3", "--sample-rate", "16000"), "eq_out_of_range", "freq_hz"),  # 0.45 x the 16 kHz it is written at is 7200
                 ]
        for flags, reason, field in cases:
            with self.subTest(flags=flags):
                self.assertEqual(self.refused(*flags, reason=reason)["details"]["field"], field)
        for bad in ("25", "-1"):  # the range --help states is checked by the step every typed number goes through
            proc = script("audio.py", self.tone(440), "--eq", "peak:1000:+3", "--eq-max-gain", bad, "-o", self.dir / "x.wav", "--json", expect_fail=True)
            self.assertIn(f"--eq-max-gain {bad} is outside", json.loads(proc.stdout)["error"]["message"])
        cases = [(("--eq", "peak:1000:+3", "--eq-max-gain", "2.5"), "eq_over_max_gain"), (("--eq", "lowshelf:100:-4", "--eq-max-gain", "3"), "eq_over_max_gain"),
                 (("--eq", "knee:1000:+3"), "eq_band_invalid"), (("--eq", "peak:1000"), "eq_band_invalid"), (("--eq", "highpass:100:+3"), "eq_band_invalid"),
                 (("--eq", "peak:1000:+3:order=2"), "eq_band_invalid"), (("--eq", "highpass:100:order=3"), "eq_band_invalid"), (("--eq", "highpass:100:order=1:q=1"), "eq_band_invalid"),
                 (("--eq", "peak:1000:nan"), "eq_band_invalid"), (("--eq", "peak:1000:+3:width=2"), "eq_band_invalid"), (("--eq", " ,"), "eq_band_invalid"),
                 (("--eq", "peak:1000:+3", "--eq-file", self.dir / "any.json"), "eq_flags"), (("--eq-max-gain", "3"), "eq_flags"),
                 ]
        for flags, reason in cases:
            with self.subTest(flags=flags):
                self.refused(*flags, reason=reason)
        # an empty --eq is refused by the shared step every option's empty value meets (4.40.40)
        proc = script("audio.py", self.tone(440), "--eq", "", "-o", self.dir / "refused.wav", "--json", "--dry-run", expect_fail=True)
        self.assertIn("--eq is empty", json.loads(proc.stdout)["error"]["message"])
        # a file an earlier dry-run stage will write is not there yet: only the real run refuses its absence
        self.refused("--eq-file", self.dir / "missing.json", reason="eq_file_invalid", dry_run=False)
        self.refused("--eq-file", self.dir, reason="eq_file_invalid")
        for text, reason in (("not json", "eq_file_invalid"), ('{"bands": []}', "eq_file_invalid"), ('{"grid": "third_octave", "bands": [{"type": "peak"}]}', "eq_file_invalid"),
                             ('{"grid": "fourth_octave", "gains_db": {"63": 1}}', "eq_file_invalid"), ('{"grid": "octave", "gains_db": {"1000": 1, "1250": 1}}', "eq_grid_centre"),
                             ('{"grid": "third_octave", "gains_db": {"1001": 1}}', "eq_grid_centre"), ('{"grid": "third_octave", "gains_db": {"1000": 30}}', "eq_out_of_range"),
                             ('{"bands": [{"type": "peak", "freq_hz": 1000, "gain_db": 30}]}', "eq_out_of_range"), ('{"bands": [{"type": "peak", "freq_hz": 1000}]}', "eq_band_invalid"),
                             ('{"bands": [{"type": "peak", "freq_hz": "1000", "gain_db": 3}]}', "eq_band_invalid"), ('{"bands": [{"type": ["peak"], "freq_hz": 1000, "gain_db": 3}]}', "eq_band_invalid")):
            with self.subTest(file=text):
                path = self.dir / "bad.json"
                path.write_text(text, encoding="utf-8")
                self.refused("--eq-file", path, reason=reason)
        bands = ",".join(['{"type": "peak", "freq_hz": %d, "gain_db": 1}' % (100 + 50 * i) for i in range(32)])
        many = self.dir / "many.json"
        many.write_text('{"bands": [%s]}' % bands, encoding="utf-8")
        self.assertEqual(self.refused("--eq-file", many, reason="eq_out_of_range")["details"]["field"], "bands")
        self.refused(*[x for i in range(32) for x in ("--eq", f"peak:{100 + 50 * i}:+1")], reason="eq_out_of_range")
        self.assertEqual(json.loads(script("audio.py", self.tone(440), *[x for i in range(31) for x in ("--eq", f"peak:{100 + 50 * i}:+1")],
                                           "-o", self.dir / "thirty_one.wav", "--json").stdout)["status"], "completed")

    def test_a_band_over_the_maximum_is_refused_never_clamped_and_a_curve_counts_what_it_needs(self):
        """#804 (6): --eq-max-gain refuses a band above it, either sign, and equal to it passes; a curve's gains are
        checked as asked and as applied (a lone +6 dB centre needs a much larger gain to hold its level between neighbours)."""
        out, doc = self.eq(self.tone(1000), "--eq", "peak:1000:+3", "--eq", "lowshelf:100:-3", "--eq-max-gain", "3")
        self.assertEqual([b["gain_db"] for b in doc["eq"]], [3.0, -3.0])
        spike = self.dir / "spike.json"
        spike.write_text(json.dumps({"grid": "third_octave", "gains_db": {"1000": 6}}), encoding="utf-8")
        _, doc = self.eq(self.tone(440), "--eq-file", spike, name="spike_out.wav")
        applied = max(b["gain_db"] for b in doc["eq"])
        self.assertGreater(applied, 8, "the fixture: holding +6 dB at one centre takes more than +6 dB there")
        error = self.refused("--eq-file", spike, "--eq-max-gain", "6", reason="eq_over_max_gain")
        self.assertIn("fitted", error["message"])
        self.assertGreater(abs(error["details"]["gain_db"]), 6)
        self.refused("--eq-file", spike, "--eq-max-gain", "5", reason="eq_over_max_gain")

    def test_the_file_forms_are_one_validator_and_the_sample_rate_limit_is_the_files_rate(self):
        """The parametric file form builds the filters the flags build; a 16 kHz input takes 7000 Hz and refuses 7500 (0.45 x 16000 = 7200)."""
        src = self.tone(440)
        bands = self.dir / "bands.json"
        bands.write_text(json.dumps({"bands": [{"type": "peak", "freq_hz": 1000, "gain_db": 3, "q": 1.0}, {"type": "lowshelf", "freq_hz": 120, "gain_db": -2},
                                               {"type": "highpass", "freq_hz": 40, "order": 1}]}), encoding="utf-8")
        _, from_file = self.eq(src, "--eq-file", bands, "--dry-run", name="a.wav")
        _, from_flags = self.eq(src, "--eq", "peak:1000:+3:q=1.0", "--eq", "lowshelf:120:-2", "--eq", "highpass:40:order=1", "--dry-run", name="b.wav")
        self.assertEqual(from_file["eq"], from_flags["eq"])
        self.assertEqual(re.findall(r"aformat=sample_fmts=dblp,[^\[]*", from_file["commands"][0]), re.findall(r"aformat=sample_fmts=dblp,[^\[]*", from_flags["commands"][0]))
        self.assertEqual(from_flags["eq"][2], {"type": "highpass", "freq_hz": 40.0, "gain_db": None, "q": None, "order": 1})
        low = self.tone(440, rate=16000)
        self.eq(low, "--eq", "peak:7000:+3", name="ok16.wav")
        self.refused("--eq", "peak:7500:+3", reason="eq_out_of_range", src=low)
        self.eq(self.tone(440, rate=96000), "--eq", "peak:20000:+3", name="ok96.wav")

    def test_a_dry_run_shows_the_filter_and_the_eq_list_and_writes_nothing(self):
        """#804 (7)."""
        out = self.dir / "planned.wav"
        doc = json.loads(script("audio.py", self.tone(440), "--eq", "peak:1000:+3:q=1.0", "--eq", "highpass:40", "-o", out, "--dry-run", "--json").stdout)
        self.assertFalse(out.exists())
        self.assertTrue(doc["dry_run"])
        self.assertIn("equalizer=f=1000:t=q:w=1:g=3,highpass=f=40:t=q:w=0.7071:p=2", doc["commands"][0])
        self.assertEqual(doc["eq"], [{"type": "peak", "freq_hz": 1000.0, "gain_db": 3.0, "q": 1.0},
                                     {"type": "highpass", "freq_hz": 40.0, "gain_db": None, "q": 0.7071, "order": 2}])
        self.assertNotIn("eq_peak", [s["step"] for s in doc.get("verification", [])], "a dry run measures nothing")

    def test_eq_is_refused_beside_track_and_the_file_is_not_the_output(self):
        """--track writes every track as it is; the --eq-file may not be replaced by the audio."""
        src = self.tone(440)
        out = self.dir / "stems.mov"
        proc = script("audio.py", src, "--track", src, "--eq", "peak:1000:+3", "-o", out, "--dry-run", "--json", expect_fail=True)
        error = json.loads(proc.stdout)["error"]
        self.assertEqual(error["reason"], "track_rebuilds_sound")
        self.assertIn("--eq", error["details"]["flags"])
        curve = self.dir / "curve.wav"
        shutil.copyfile(src, curve)  # not JSON, but the guard compares the files
        proc = script("audio.py", src, "--eq-file", curve, "-o", curve, "--dry-run", "--json", expect_fail=True)
        self.assertEqual(json.loads(proc.stdout)["error"]["reason"], "output_is_input")


class PanTests(unittest.TestCase):
    """#809: audio.py --pan, --pan-law, --music-pan and --effects-pan, each acceptance criterion measured on sound
    made here with ffmpeg and read back as float samples in Python (not through a filter). Every test states
    its fixture's own level first. Each test has its own OUT directory (the shared test isolation)."""

    RATE = 48000

    @classmethod
    def setUpClass(cls):
        if not shutil.which("ffmpeg"):
            raise unittest.SkipTest("ffmpeg not on PATH")

    def make(self, name, hertz, seconds=2):
        """A WAV with one sine per channel at -20 dBFS RMS (amplitude 0.1414); `hertz` lists the channels' frequencies, 0 = silent."""
        amp = 10 ** (-20 / 20) * math.sqrt(2)
        terms = "|".join(f"{amp}*sin(2*PI*{hz}*t)" if hz else "0" for hz in hertz)
        path = OUT / name
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"aevalsrc={terms}:s={self.RATE}:d={seconds}:c={'mono' if len(hertz) == 1 else 'stereo'}",
           "-c:a", "pcm_s16le", path)
        return path

    def surround(self):
        path = OUT / "six.wav"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=f=500:d=1:sample_rate=48000,aformat=channel_layouts=5.1", "-c:a", "pcm_s16le", path)
        return path

    def samples(self, path, channels=2):
        """Per-channel float samples of the first audio track: ffmpeg decodes to raw f32, the channels are split here."""
        import array
        raw = subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-i", str(path), "-map", "0:a:0", "-ac", str(channels),
                              "-f", "f32le", "-"], stdout=subprocess.PIPE, check=True).stdout
        pcm = array.array("f")
        pcm.frombytes(raw[:len(raw) // 4 * 4])
        if sys.byteorder == "big":
            pcm.byteswap()
        return [pcm[c::channels] for c in range(channels)]

    @staticmethod
    def rms(values):
        return 20 * math.log10(max(math.sqrt(sum(v * v for v in values) / len(values)), 1e-12))

    def run_pan(self, src, *flags, name="out.wav"):
        out = OUT / name
        return out, json.loads(script("audio.py", src, *flags, "-o", out, "--json").stdout)

    def refusal(self, src, *flags, output="refused.wav"):
        proc = script("audio.py", src, *flags, "-o", OUT / output, "--json", expect_fail=True)
        self.assertFalse((OUT / output).exists())
        return json.loads(proc.stdout)["error"]

    def graph_of(self, src, *flags):
        doc = json.loads(script("audio.py", src, *flags, "-o", OUT / "plan.wav", "--dry-run", "--json").stdout)
        last = doc["commands"][-1]
        return doc, last if isinstance(last, str) else " ".join(map(str, last))

    def test_a_mono_source_at_the_centre_loses_3_dB_a_side_as_stereo_does(self):
        """#809 (1): a -20 dBFS RMS mono sine at --pan 0 (law -3) is -23.01 dB in each channel, the samples --stereo wrote."""
        src = self.make("mono.wav", [440])
        self.assertAlmostEqual(self.rms(self.samples(src, 1)[0]), -20.0, delta=0.05, msg="the fixture is -20 dBFS RMS")
        out, doc = self.run_pan(src, "--pan", "0", "--pan-law", "-3")
        left, right = self.samples(out)
        self.assertAlmostEqual(self.rms(left), -23.01, delta=0.05)
        self.assertAlmostEqual(self.rms(right), -23.01, delta=0.05)
        self.assertEqual(doc["pan"]["--pan"], {"position": 0.0, "law": -3.0, "mode": "place", "gains_db": {"left": -3.01, "right": -3.01}})
        stereo = self.samples(self.run_pan(src, "--stereo", name="stereo.wav")[0])
        self.assertLessEqual(max(abs(a - b) for a, b in zip(left, stereo[0])), 2 / 32768, "the same samples --stereo wrote")
        self.assertLessEqual(max(abs(a - b) for a, b in zip(right, stereo[1])), 2 / 32768)

    def test_a_full_pan_puts_the_whole_level_on_one_side_and_nothing_on_the_other(self):
        """#809 (2): -1 gives L -20 +-0.05 dB and R at or below -90 dBFS; +1 is the mirror, in every law."""
        src = self.make("mono.wav", [440])
        self.assertAlmostEqual(self.rms(self.samples(src, 1)[0]), -20.0, delta=0.05, msg="the fixture is -20 dBFS RMS")
        for law in ("-3", "-4.5", "-6", "0"):
            for position, loud, quiet in (("-1", 0, 1), ("1", 1, 0)):
                with self.subTest(law=law, position=position):
                    out, doc = self.run_pan(src, "--pan", position, "--pan-law", law)
                    sides = self.samples(out)
                    self.assertAlmostEqual(self.rms(sides[loud]), -20.0, delta=0.05)
                    self.assertLessEqual(self.rms(sides[quiet]), -90.0)
                    self.assertIsNone(doc["pan"]["--pan"]["gains_db"][("left", "right")[quiet]])

    def test_a_mono_source_follows_each_pan_law_and_the_constant_power_law_keeps_its_power(self):
        """#809 (3): at -0.5 and 0.25 the levels are the law's gains within 0.1 dB, the laws written out here (cos/sin of (P+1)pi/4 at -3,
        linear at -6, their geometric mean at -4.5, min(1, 1 -+ P) at 0); at -3 the summed power stays the input's within 0.1 dB."""
        src = self.make("mono.wav", [440])
        self.assertAlmostEqual(self.rms(self.samples(src, 1)[0]), -20.0, delta=0.05, msg="the fixture is -20 dBFS RMS")

        def power(p):
            return math.cos((p + 1) * math.pi / 4), math.sin((p + 1) * math.pi / 4)

        def linear(p):
            return (1 - p) / 2, (1 + p) / 2
        for law, gains in (("-3", power), ("-6", linear), ("-4.5", lambda p: tuple(math.sqrt(a * b) for a, b in zip(power(p), linear(p)))),
                           ("0", lambda p: (min(1, 1 - p), min(1, 1 + p)))):
            for position in (-0.5, 0.25):
                with self.subTest(law=law, position=position):
                    out, _ = self.run_pan(src, "--pan", str(position), "--pan-law", law)
                    left, right = (self.rms(c) for c in self.samples(out))
                    want = [-20 + 20 * math.log10(g) for g in gains(position)]
                    self.assertAlmostEqual(left, want[0], delta=0.1)
                    self.assertAlmostEqual(right, want[1], delta=0.1)
                    if law == "-3":
                        self.assertAlmostEqual(10 * math.log10(10 ** (left / 10) + 10 ** (right / 10)), -20.0, delta=0.1)

    def test_a_stereo_source_is_balanced_not_summed(self):
        """#809 (4): L 440 Hz and R 660 Hz at -20 dBFS each, --pan 0.5: L falls by the law's gain over its centre gain
        (-5.33 dB at -3, -6.02 dB at -6), R is unchanged within 0.05 dB; a left-only tone leaves nothing in R (at or below -90 dBFS)."""
        both = self.make("both.wav", [440, 660])
        only = self.make("left_only.wav", [440, 0])
        left, right = (self.rms(c) for c in self.samples(both))
        self.assertAlmostEqual(left, -20.0, delta=0.05)
        self.assertAlmostEqual(right, -20.0, delta=0.05)
        self.assertLessEqual(self.rms(self.samples(only)[1]), -90.0, "the fixture's right channel is silent")
        for law, drop in (("-3", 20 * math.log10(math.cos(3 * math.pi / 8) / math.cos(math.pi / 4))), ("-6", 20 * math.log10(0.25 / 0.5))):
            with self.subTest(law=law):
                out, doc = self.run_pan(both, "--pan", "0.5", "--pan-law", law)
                left, right = (self.rms(c) for c in self.samples(out))
                self.assertAlmostEqual(left, -20.0 + drop, delta=0.05)
                self.assertAlmostEqual(right, -20.0, delta=0.05)
                self.assertEqual(doc["pan"]["--pan"]["mode"], "balance")
                self.assertAlmostEqual(doc["pan"]["--pan"]["gains_db"]["left"], drop, delta=0.01)
                self.assertEqual(doc["pan"]["--pan"]["gains_db"]["right"], 0.0)
                bled = self.samples(self.run_pan(only, "--pan", "0.5", "--pan-law", law, name="only_out.wav")[0])
                self.assertLessEqual(self.rms(bled[1]), -90.0, "no left-to-right bleed")
                self.assertAlmostEqual(self.rms(bled[0]), -20.0 + drop, delta=0.05)

    def test_the_centre_of_a_stereo_source_is_a_null_and_the_length_and_sync_are_kept(self):
        """#809 (5): --pan 0 on a stereo source differs from it by at most -90 dBFS RMS; the sample count of a mono and a stereo
        source is unchanged; beside a picture the picture is copied and the file is as long as it was."""
        both = self.make("both.wav", [440, 660])
        out, _ = self.run_pan(both, "--pan", "0")
        ref, got = self.samples(both), self.samples(out)
        self.assertEqual([len(c) for c in ref], [len(c) for c in got])
        self.assertLessEqual(self.rms([a - b for r, g in zip(ref, got) for a, b in zip(r, g)]), -90.0)
        mono = self.make("mono.wav", [440])
        self.assertEqual(len(self.samples(self.run_pan(mono, "--pan", "-0.3", name="mono_out.wav")[0])[0]), len(self.samples(mono, 1)[0]))
        clip = OUT / "clip.mp4"
        sh("ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=160x120:r=10:d=2", "-i", both, "-map", "0:v", "-map", "1:a",
           "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", clip)
        video, doc = self.run_pan(clip, "--pan", "0.4", name="clip_out.mp4")
        self.assertTrue(doc["verified"], doc.get("verification"))
        before, after = probe(str(clip)), probe(str(video))
        self.assertTrue(doc["video"])
        self.assertEqual(after["video"]["codec"], before["video"]["codec"], "the picture was copied")
        self.assertAlmostEqual(after["duration"], before["duration"], delta=0.05)
        self.assertAlmostEqual(after["audio"]["duration"], before["audio"]["duration"], delta=0.05)

    def test_a_bed_is_panned_before_it_is_mixed_and_ducked(self):
        """#809: --music-pan and --effects-pan 1 put a mono -20 dBFS bed under a silent voice on the right (L at or below -90 dBFS,
        R -20), and the graph pans the voice, then the bed, ahead of --duck's sidechain."""
        voice = self.make("voice.wav", [0, 0])
        bed = self.make("bed.wav", [440])
        self.assertAlmostEqual(self.rms(self.samples(bed, 1)[0]), -20.0, delta=0.05, msg="the fixture is -20 dBFS RMS")
        for flag, other in (("--music-pan", ("--music", bed, "--music-volume", "0")), ("--effects-pan", ("--effects", bed, "--effects-volume", "0"))):
            with self.subTest(flag=flag):
                out, doc = self.run_pan(voice, flag, "1", "--pan-law", "-6", *other)
                left, right = self.samples(out)
                self.assertLessEqual(self.rms(left), -90.0)
                self.assertAlmostEqual(self.rms(right), -20.0, delta=0.1)
                self.assertEqual(list(doc["pan"]), [flag])
        doc, graph = self.graph_of(voice, "--music", bed, "--duck", "--music-pan", "-0.5", "--pan", "0.2")
        self.assertLess(graph.index("[0:a:0]pan=stereo"), graph.index("[1:a:0]pan=stereo"))
        self.assertLess(graph.index("[1:a:0]pan=stereo"), graph.index("sidechaingate"))
        self.assertEqual(sorted(doc["pan"]), ["--music-pan", "--pan"])

    def test_the_order_is_channel_or_downmix_then_widening_then_the_pan(self):
        """#809: --channel keeps one channel and the pan places it; --downmix folds 5.1 first and the pan balances the fold-down;
        --stereo-widen is in the graph before the pan."""
        both = self.make("both.wav", [440, 660])
        out, doc = self.run_pan(both, "--channel", "1", "--pan", "-1")
        left, right = self.samples(out)
        self.assertAlmostEqual(self.rms(left), -20.0, delta=0.05, msg="channel 1 (660 Hz) placed at the left")
        self.assertLessEqual(self.rms(right), -90.0)
        self.assertEqual(doc["pan"]["--pan"]["mode"], "place")
        out, doc = self.run_pan(self.surround(), "--downmix", "--pan", "0.5")
        self.assertEqual(doc["pan"]["--pan"]["mode"], "balance")
        self.assertEqual(probe(str(out))["audio"]["channels"], 2)
        graph = self.graph_of(both, "--stereo-widen", "0.5", "--pan", "0.5")[1]
        self.assertLess(graph.index("extrastereo"), graph.index("pan=stereo"))

    def test_a_pan_that_cannot_be_placed_is_refused_before_anything_is_written(self):
        """#809 (6): |P| over 1, a law that is not -3, -4.5, -6 or 0, --pan-law with nothing to pan, a bed pan with no
        bed, --pan beside --mono / --stereo, more than two channels without --downmix, and --pan beside --track."""
        both = self.make("both.wav", [440, 660])
        for src, flags, reason in ((both, ("--pan", "1.01"), "pan_range"), (both, ("--pan", "-2"), "pan_range"),
                                   (both, ("--pan", "0.2", "--pan-law", "-2"), "pan_range"), (both, ("--pan-law", "-3"), "pan_conflict"),
                                   (both, ("--music-pan", "0.5"), "pan_conflict"), (both, ("--effects-pan", "0.5"), "pan_conflict"),
                                   (both, ("--pan", "0.5", "--mono"), "pan_conflict"), (both, ("--pan", "0.5", "--stereo"), "pan_conflict"),
                                   (self.surround(), ("--pan", "0.5"), "pan_channels")):
            with self.subTest(flags=flags):
                error = self.refusal(src, *flags)
                self.assertEqual((error["kind"], error["reason"]), ("input", reason))
        self.assertEqual(self.refusal(both, "--pan", "nan")["kind"], "input", "not a number is refused by the shared number step")
        error = self.refusal(both, "--pan", "0.5", "--track", both, output="refused.mov")
        self.assertEqual((error["kind"], error["reason"]), ("input", "track_rebuilds_sound"))


if __name__ == "__main__":
    unittest.main(verbosity=2)
