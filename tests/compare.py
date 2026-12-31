#!/usr/bin/env python3
"""Run the version that is out and this one on the same inputs and compare the results.

A case passes when both agree on whether the call succeeds, on the error's kind when it fails, and on the written file's
packets (their hashes), its measured length and its notes when it succeeds. A difference is a defect, or it is meant and
has a line in tests/meant.txt.
For the analysis tools (cropdetect, scenes, check, look, report, verify) a case compares the exit
code, the whole document (or the text printed without --json), every stderr line, and the bytes of
every file left (a report's own folder, and verify's step times, masked).
For the writing tools (deinterlace, denoise, proxy, reverse, pad, straighten, sphere, background,
speedramp, freeze, redact, stabilize, insert, crop, grid, sequence, loudness, metadata, loop, broll,
sync, multicam, waveform, color, fit, export, join, audio, silence, graphics, overlay, caption, cut) a case compares the exit code, the
whole result or failure document (the run's folder, file mtimes, the ffmpeg path, pids and temporary
names masked), what the tool says on stderr (wrote/error/hint/warning lines), the decoded output
(each of `outputs` too), the files left in the folder and the text of an .edl/.json side file the
run wrote.

    python3 .github/scripts/out.py fetch before      # the version that is out, for this system
    python3 tests/compare.py --before before --now target/release

Needs ffmpeg and ffprobe on PATH. The test clip is made here, so no media is committed.
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import changes


MUSIC = [
    # a drum on every half second and a deeper one between: 120 beats a minute, silent from 8 s to 10 s
    ("beat.wav", "-f lavfi -i \"aevalsrc='(0.6*sin(880*2*PI*t)*exp(-40*mod(t,0.5))+0.35*sin(160*2*PI*t)*exp(-30*mod(t+0.25,1)))"
                 "*(1-between(t,8,10))':d=14:s=44100\" -c:a pcm_s16le"),
    # 97 beats a minute with a wandering start, and one with a waltz's three
    ("swing.wav", "-f lavfi -i \"aevalsrc='0.5*sin(700*2*PI*t)*exp(-35*mod(t+0.13+0.01*sin(t*3),0.61856))':d=20:s=32000\" -c:a pcm_s16le"),
    ("waltz.wav", "-f lavfi -i \"aevalsrc='0.6*sin(500*2*PI*t)*exp(-25*mod(t,1.5))+0.25*sin(900*2*PI*t)*exp(-40*mod(t,0.5))':d=15:s=44100\" -c:a pcm_s16le"),
    ("hiss.wav", "-f lavfi -i anoisesrc=d=8:c=pink:a=0.3:seed=7 -c:a pcm_s16le"),
    ("beat.mp4", "-f lavfi -i testsrc2=s=160x120:r=30:d=14 -i beat.wav -c:v libx264 -preset veryfast -g 30 -pix_fmt yuv420p "
                 "-c:a aac -shortest"),
]
# probe reads only, so both versions read the same files; each is made here by ffmpeg
PROBE_FIXTURES = [
    ("h264_aac.mp4", "-f lavfi -i testsrc2=s=1280x720:r=30:d=3 -f lavfi -i sine=d=3 -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -shortest"),
    ("tagged.mkv", "-i h264_aac.mp4 -c copy -metadata title=Demo -metadata comment=c"),
    ("stream.ts", "-i h264_aac.mp4 -c copy -f mpegts"),
    ("still.png", "-f lavfi -i testsrc2=s=320x240:d=1 -frames:v 1"),
    ("tone.wav", "-f lavfi -i sine=d=2 -c:a pcm_s16le"),
    ("rotated.mp4", "-display_rotation:v:0 90 -i h264_aac.mp4 -c copy"),
    ("sar.mp4", "-f lavfi -i testsrc2=s=720x480:r=30000/1001:d=2 -vf setsar=8/9 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("chapters.mp4", "-i h264_aac.mp4 -i meta.txt -map_metadata 1 -map_chapters 1 -c copy"),
    ("subs.mp4", "-i h264_aac.mp4 -i s.srt -map 0 -map 1 -c copy -c:s mov_text -metadata:s:s:0 language=eng"),
    ("timecode.mov", "-i h264_aac.mp4 -c copy -timecode 10:00:00:00"),
    ("twoaudio.mp4", "-i h264_aac.mp4 -f lavfi -i sine=f=880:d=3 -map 0:v -map 0:a -map 1:a -c:v copy -c:a aac "
                     "-metadata:s:a:0 language=jpn -metadata:s:a:1 language=eng -shortest"),
    ("hdr10.mp4", "-f lavfi -i testsrc2=s=640x360:r=25:d=2 -c:v libx265 -preset ultrafast -pix_fmt yuv420p10le -x265-params "
                  "colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:master-display=G(13250,34500)B(7500,3000)R(34000,16000)"
                  "WP(15635,16450)L(10000000,1):max-cll=1000,400:log-level=error"),
    ("flv.flv", "-i h264_aac.mp4 -c copy"),
    ("vfr.mkv", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -vf \"setpts='if(lt(N,30),N/30,1+(N-30)/15)/TB'\" -fps_mode vfr "
                "-c:v libx264 -preset veryfast"),
    ("interlaced.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                       "-vf setfield=tff -flags +ilme+ildct"),
    # codes under 255 in a 10-bit picture: dark, and not a Log one
    ("dark10.mkv", "-f lavfi -i color=c=0x080808:s=320x240:r=10:d=1 -c:v ffv1 -pix_fmt yuv420p10le"),
]

PROBE_CASES = [[f] for f, _ in PROBE_FIXTURES] + [
    ["interlaced.mp4", "--compact"], ["dark10.mkv", "--analyze", "--json"], ["dark10.mkv", "--analyze", "--compact"],
    ["h264_aac.mp4", "--json"], ["h264_aac.mp4", "tone.wav"], ["h264_aac.mp4", "tone.wav", "still.png", "hdr10.mp4", "sar.mp4", "--compact"],
    ["stream.ts", "flv.flv", "vfr.mkv", "rotated.mp4", "--compact"],
    ["h264_aac.mp4", "--field", "video.fps"], ["h264_aac.mp4", "--field", "nope"], ["h264_aac.mp4", "--field", "format"],
    ["h264_aac.mp4", "--field", "format", "--json"], ["h264_aac.mp4", "--field", "video", "--json"], ["hdr10.mp4", "--field", "video.hdr10_static"],
    ["empty.mp4"], ["empty.mp4", "--json"], ["adir", "--json"], ["text.mp4", "--json"], ["fake.png", "--json"], ["missing.mp4", "--json"],
    ["missing.mp4", "--dry-run", "--json"], ["missing.mp4", "--dry-run", "--compact"], ["h264_aac.mp4", "--keyframe-window", "3", "--json"],
    ["h264_aac.mp4", "--feild", "x"], ["--json"],
    # 4.40.41: a list of files read across an option, an empty --field refused
    ["h264_aac.mp4", "--compact", "tone.wav"], ["h264_aac.mp4", "--field", "", "--json"], ["h264_aac.mp4", "--field", " "],
    ["h264_aac.mp4", "--keyframe-window", "nan", "--json"],
    # the points a stream copy can start at, and the picture's levels
    ["h264_aac.mp4", "--keyframes-near", "1.2"], ["h264_aac.mp4", "--keyframes-near", "0:01,2.5", "--keyframe-window", "1", "--compact"],
    ["stream.ts", "vfr.mkv", "--keyframes-near", "1", "--compact"], ["tone.wav", "--keyframes-near", "1"], ["h264_aac.mp4", "--keyframes-near", ","],
    ["h264_aac.mp4", "--keyframes-near", "1", "--keyframe-window", "0", "--json"], ["missing.mp4", "--keyframes-near", "1", "--dry-run"],
    ["h264_aac.mp4", "--keyframes-near", "x", "--json"], ["h264_aac.mp4", "--keyframes-near", "1", "--field", "keyframes"],
    ["hdr10.mp4", "--analyze"], ["tone.wav", "h264_aac.mp4", "--analyze"], ["h264_aac.mp4", "--json-brief"], ["h264_aac.mp4", "--fie", "duration"],
    ["h264_aac.mp4", "--plan", "p.json", "--overwrite"], ["missing.mp4", "--plan", "p.json", "--json", "--overwrite"], ["h264_aac.mp4", "--timeout", "-1", "--json"],
]


def compare_probe(before, program, work, twice=False):
    program = before if twice else program
    d = work / "probe"
    d.mkdir()
    (d / "meta.txt").write_text(";FFMETADATA1\ntitle=Chaptered\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=1500\ntitle=One\n"
                                "[CHAPTER]\nTIMEBASE=1/1000\nSTART=1500\nEND=3000\ntitle=Two\n", encoding="utf-8")
    (d / "s.srt").write_text("1\n00:00:00,000 --> 00:00:01,000\nhi\n", encoding="utf-8")
    for name, args in PROBE_FIXTURES:
        import shlex
        subprocess.run(["ffmpeg", "-y", "-v", "error", *shlex.split(args), name], cwd=d, check=True)
    (d / "empty.mp4").write_bytes(b"")
    (d / "adir").mkdir()
    (d / "text.mp4").write_text("not media\n")
    (d / "fake.png").write_text("no\n")
    failures = 0
    for argv in PROBE_CASES:
        got = []
        for base in ([str(before)], [str(program)]):
            proc = subprocess.run(base + argv, cwd=d, capture_output=True, text=True, encoding="utf-8", errors="replace")
            # ffmpeg's log prefixes carry the address of a context, which differs on every run
            text = [re.sub(r"@ (0x)?[0-9a-fA-F]+\]", "@ ADDR]", said) for said in (proc.stdout, proc.stderr)]
            got.append((proc.returncode, changes.alike(text[0]), changes.alike(text[1])))
        same = got[0] == got[1]
        label = "same" if same else "meant" if changes.meant("probe", " ".join(argv)) else "DIFF"
        failures += label == "DIFF"
        print(f"{label}  probe {' '.join(argv)}")
        if not same:
            import difflib
            print(f"      exit codes: before {got[0][0]}, now {got[1][0]}")
            for old, new in zip(got[0][1:], got[1][1:]):
                for line in list(difflib.unified_diff(old.splitlines(), new.splitlines(), "old", "new", lineterm=""))[2:40]:
                    print("      " + line)
    return len(PROBE_CASES), failures


# The re-encoding tools (deinterlace, denoise, proxy) write files, so each case runs in a folder of
# its own per side. Fixtures are made here by ffmpeg; "@name" in a case copies fixture `name` into
# the case's folder and passes it by that name. OUT.ext is the output, EXISTS.mp4 a file already at
# the output, LINK a symlink to the first @fixture, ABS:name that name as an absolute path,
# SUB:name the fixture in the folder sub, ADIR a folder, EMPTY.mp4 a 0-byte file,
# TEXT.mp4 a text file, LIST.m3u8 a playlist. --json and --overwrite are added unless the case
# says NOJSON / --no-overwrite (--json-brief replaces --json). NONDET marks a case whose encode the
# Python version does not reproduce byte for byte on two runs (x265; x264 fed a 10-bit picture):
# its sizes and frame hashes are not compared (`--py-twice` shows which cases need it).
WRITE_FIXTURES = [
    ("sdr.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -f lavfi -i sine=d=2 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                "-c:a aac -shortest"),
    ("noaudio.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("vfr.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -vf \"setpts='if(lt(N,30),N/30,1+(N-30)/15)/TB'\" -fps_mode vfr "
                "-c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("subs.mp4", "-i sdr.mp4 -i s.srt -map 0 -map 1 -c copy -c:s mov_text -metadata:s:s:0 language=eng"),
    ("tc.mov", "-i sdr.mp4 -c copy -timecode 10:00:00:00"),
    # words with rests between them, at the start and at the end, the sound sample by sample beside the picture
    ("talk.mkv", "-f lavfi -i testsrc2=s=320x240:r=30:d=6 -f lavfi -i \"aevalsrc='0.4*sin(2*PI*220*t)*(between(t,0.4,1.1)+between(t,1.25,1.5)"
                 "+between(t,2.4,3.0)+between(t,3.1,4.0)+between(t,4.9,5.3))+0.0002*sin(2*PI*60*t)|0.3*sin(2*PI*330*t)*(between(t,0.5,1.1)"
                 "+between(t,2.4,4.0)+between(t,4.9,5.3))':d=6:s=44100\" -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a pcm_s16le"),
    ("tc25.mov", "-f lavfi -i testsrc2=s=320x240:r=25:d=2 -c:v libx264 -preset veryfast -pix_fmt yuv420p -timecode 01:00:00:12"),
    ("hdr.mp4", "-f lavfi -i testsrc2=s=320x240:r=25:d=1 -c:v libx265 -preset ultrafast -pix_fmt yuv420p10le -x265-params "
                "colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:master-display=G(13250,34500)B(7500,3000)R(34000,16000)"
                "WP(15635,16450)L(10000000,1):max-cll=1000,400:log-level=error"),
    ("twoaudio.mp4", "-i sdr.mp4 -f lavfi -i sine=f=880:d=2 -map 0:v -map 0:a -map 1:a -c:v copy -c:a aac "
                     "-metadata:s:a:0 language=jpn -metadata:s:a:1 language=eng -shortest"),
    ("odd.mkv", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -vf scale=321:241 -c:v libx264 -preset veryfast -pix_fmt yuv444p"),
    ("odd601.mkv", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -vf scale=321:241 -c:v libx264 -preset veryfast -pix_fmt yuv444p "
                   "-colorspace smpte170m"),
    ("bt601.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                  "-colorspace smpte170m -color_primaries smpte170m -color_trc smpte170m"),
    ("rgb.mov", "-f lavfi -i testsrc2=s=160x120:r=10:d=1 -c:v qtrle -pix_fmt rgb24"),
    ("tenbit.mkv", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p10le"),
    ("sar.mp4", "-f lavfi -i testsrc2=s=352x240:r=30:d=1 -vf setsar=10/11 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("chapters.mp4", "-i sdr.mp4 -i meta.txt -map_metadata 1 -map_chapters 1 -c copy"),
    ("interlaced.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                       "-vf setfield=tff -flags +ilme+ildct"),
    ("rotated.mp4", "-display_rotation:v:0 90 -i sdr.mp4 -c copy"),
    ("attach.mkv", "-i sdr.mp4 -i s.srt -map 0 -map 1 -c copy -attach meta.txt -metadata:s:t mimetype=text/plain"),
    ("webm.webm", "-f lavfi -i testsrc2=s=160x120:r=10:d=1 -c:v libvpx-vp9 -deadline realtime -cpu-used 8"),
    ("vfraudio.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -f lavfi -i sine=d=2 -vf \"setpts='if(lt(N,30),N/30,1+(N-30)/15)/TB'\" "
                     "-fps_mode vfr -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -shortest"),
    ("late.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -f lavfi -i sine=d=1.5 -af adelay=300:all=1 -c:v libx264 "
                 "-preset veryfast -pix_fmt yuv420p -c:a aac"),
    ("longsound.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -f lavfi -i sine=d=1.6 -c:v libx264 -preset veryfast "
                      "-pix_fmt yuv420p -c:a aac"),
    ("bt601a.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -f lavfi -i sine=d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                   "-colorspace smpte170m -color_primaries smpte170m -color_trc smpte170m -c:a aac -shortest"),
    ("odda.mkv", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -f lavfi -i sine=d=1 -vf scale=321:241 -c:v libx264 -preset veryfast "
                 "-pix_fmt yuv444p -c:a aac -shortest"),
    ("fullrange.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuvj420p"),
    ("vertical.mp4", "-f lavfi -i testsrc2=s=180x320:r=30:d=1 -f lavfi -i sine=d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                     "-c:a aac -shortest"),
    ("still.png", "-f lavfi -i testsrc2=s=320x240:d=1 -frames:v 1"),
    ("still.jpg", "-f lavfi -i testsrc2=s=320x240:d=1 -frames:v 1"),
    ("oddstill.png", "-f lavfi -i testsrc2=s=321x241:d=1 -frames:v 1"),
    ("sarstill.png", "-f lavfi -i testsrc2=s=352x240:d=1 -vf setsar=10/11 -frames:v 1"),
    ("rgba.png", "-f lavfi -i testsrc2=s=160x120:d=1 -vf format=rgba -frames:v 1"),
    ("gray.png", "-f lavfi -i testsrc2=s=160x120:d=1 -vf format=gray -frames:v 1"),
    ("pct%d.png", "-f lavfi -i testsrc2=s=160x120:d=1 -frames:v 1 -update 1"),
    ("tone.wav", "-f lavfi -i sine=f=440:d=2 -c:a pcm_s16le"),
    ("tone.m4a", "-f lavfi -i sine=f=440:d=2 -c:a aac"),
    ("shorttone.wav", "-f lavfi -i sine=f=440:d=0.2 -c:a pcm_s16le"),
    ("silence.wav", "-f lavfi -i anullsrc=r=48000:cl=mono -t 2 -c:a pcm_s16le"),
    ("hot.wav", "-f lavfi -i sine=f=3000:d=2 -af volume=0dB -c:a pcm_s16le"),
    ("late.ts", "-i late.mp4 -c copy -f mpegts"),
    ("talk.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -f lavfi -i smptebars=s=320x240:r=30:d=2 -f lavfi -i sine=d=4 "
                 "-filter_complex \"[0:v][1:v]concat=n=2:v=1:a=0[v];[2:a]volume=enable='between(t,1,2.6)':volume=0[a]\" "
                 "-map [v] -map [a] -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac"),
    ("noise.wav", "-f lavfi -i anoisesrc=d=2:a=0.9:seed=1 -c:a pcm_s16le"),
    ("ラベル.mp4", "-i noaudio.mp4 -c copy"),
    # sync.py / multicam.py: one recording of noise bursts, cut at different starts
    ("evt.wav", "-f lavfi -i anoisesrc=d=8:a=0.5:seed=3 -af \"volume='if(lt(mod(t,1.3),0.4),1,0.05)':eval=frame\" "
                "-c:a pcm_s16le"),
    ("camA.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=4 -ss 0.5 -i evt.wav -t 4 -c:v libx264 -preset veryfast "
                 "-pix_fmt yuv420p -c:a aac -shortest"),
    ("camB.mp4", "-f lavfi -i testsrc2=s=320x240:r=25:d=3.5 -ss 1.0 -i evt.wav -t 3.5 -vf hue=h=90 -c:v libx264 "
                 "-preset veryfast -pix_fmt yuv420p -c:a aac -shortest"),
    ("camV.mp4", "-f lavfi -i testsrc2=s=180x320:r=30:d=3 -i evt.wav -t 3 -c:v libx264 -preset veryfast "
                 "-pix_fmt yuv420p -c:a aac -shortest"),
    ("mic.wav", "-ss 0.2 -i evt.wav -t 4 -c:a pcm_s16le"),
    ("tcA.mov", "-ss 0.5 -i evt.wav -f lavfi -i testsrc2=s=320x240:r=30:d=4 -t 4 -map 1:v -map 0:a -c:v libx264 "
                "-preset veryfast -pix_fmt yuv420p -c:a aac -shortest -timecode 01:00:00:00"),
    ("long.wav", "-f lavfi -i anoisesrc=d=24:a=0.5:seed=7 -af \"volume='if(lt(mod(t*t,2.1),0.5),1,0.05)':eval=frame\" "
                 "-c:a pcm_s16le"),
    ("longdrift.wav", "-ss 0.3 -i long.wav -af asetrate=48048,aresample=48000 -c:a pcm_s16le"),
    ("hfr.mp4", "-f lavfi -i testsrc2=s=160x120:r=120:d=1 -f lavfi -i sine=d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                "-c:a aac -shortest"),
    ("silentav.mp4", "-f lavfi -i testsrc2=s=160x120:r=30:d=1 -f lavfi -i anullsrc=r=48000:cl=mono -t 1 -c:v libx264 -preset veryfast "
                     "-pix_fmt yuv420p -c:a aac"),
    ("shortav.mp4", "-f lavfi -i testsrc2=s=160x120:r=30:d=0.3 -f lavfi -i sine=d=0.3 -c:v libx264 -preset veryfast "
                    "-pix_fmt yuv420p -c:a aac -shortest"),
    ("alpha.mov", "-f lavfi -i testsrc2=s=160x120:r=10:d=1 -f lavfi -i sine=d=1 -vf \"format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='min(255,X+N*10)'\" "
                  "-c:v qtrle -pix_fmt argb -c:a pcm_s16le -shortest"),
    ("alphavp9.webm", "-i alpha.mov -c:v libvpx-vp9 -pix_fmt yuva420p -deadline realtime -cpu-used 8 -an"),
    ("ntsc.mp4", "-f lavfi -i testsrc2=s=160x120:r=30000/1001:d=1 -f lavfi -i sine=d=1 -c:v libx264 -preset veryfast "
                 "-pix_fmt yuv420p -c:a aac -shortest"),
    ("long.mp4", "-f lavfi -i testsrc2=s=64x36:r=5:d=95 -f lavfi -i sine=d=95 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                 "-c:a aac -shortest"),
    ("stereo.wav", "-f lavfi -i sine=f=440:d=2 -f lavfi -i sine=f=660:d=2 -filter_complex amerge=inputs=2 -c:a pcm_s16le"),
    ("surround.wav", "-f lavfi -i sine=f=300:d=2 -af \"aformat=channel_layouts=5.1,volume=0.5\" -c:a pcm_s16le"),
    ("bed.m4a", "-f lavfi -i sine=f=220:d=1.2 -c:a aac"),
    # silence.py: a tone with three pauses (digital silence), with and without a picture
    ("pauses.wav", "-f lavfi -i sine=f=440:d=6 -af \"volume=enable='between(t,1,2)+between(t,3,3.8)+between(t,4.5,5.2)':volume=0\" "
                   "-c:a pcm_s16le"),
    ("pauses.mp4", "-f lavfi -i testsrc2=s=160x120:r=30:d=6 -i pauses.wav -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                   "-c:a aac -shortest"),
    ("pausestc.mov", "-i pauses.mp4 -c copy -timecode 10:00:00:00"),
    ("pauseschap.mp4", "-i pauses.mp4 -i meta.txt -map_metadata 1 -map_chapters 1 -c copy"),
    ("pauses.ts", "-i pauses.mp4 -c copy -f mpegts"),
    *MUSIC,
    # a pause every 0.4 s: more than 32 kept ranges, joined in chunks
    ("many.mp4", "-f lavfi -i testsrc2=s=160x120:r=10:d=14 -f lavfi -i sine=f=440:d=14 -af "
                 "\"volume=enable='gt(mod(t,0.4),0.2)':volume=0\" -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -shortest"),
    # a sound that outlasts its picture by 3 s, with pauses on both sides of the picture's end
    ("longpause.mp4", "-f lavfi -i testsrc2=s=160x120:r=30:d=3 -i pauses.wav -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                      "-c:a aac"),
    # quiet room tone under the threshold, not digital silence
    ("roomtone.wav", "-f lavfi -i anoisesrc=d=3:a=0.003:seed=2 -f lavfi -i sine=d=3 -filter_complex "
                     "\"[1:a]volume=enable='between(t,1,2)':volume=0[s];[0:a][s]amix=inputs=2:normalize=0\" -c:a pcm_s16le"),
    # a sound that starts 0.8 s after its picture, with a pause in it
    ("latepause.mp4", "-f lavfi -i testsrc2=s=160x120:r=30:d=4 -i pauses.wav -af adelay=800:all=1,atrim=end=4 -c:v libx264 "
                      "-preset veryfast -pix_fmt yuv420p -c:a aac"),
    ("tiny.mp4", "-f lavfi -i testsrc2=s=48x48:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("alpha.webm", "-f lavfi -i testsrc2=s=160x120:r=10:d=1 -vf \"format=yuva420p,geq=lum='lum(X,Y)':cb='cb(X,Y)':cr='cr(X,Y)':a='if(lt(X,80),255,64)'\" "
                   "-c:v libvpx-vp9 -pix_fmt yuva420p -deadline realtime -cpu-used 8 -auto-alt-ref 0"),
    ("rgba.mov", "-f lavfi -i testsrc2=s=160x120:r=10:d=1 -vf \"format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='if(lt(Y,60),255,0)'\" "
                 "-c:v qtrle -pix_fmt argb"),
    ("canvas.mov", "-f lavfi -i color=c=black@0:s=320x180:r=10:d=2,format=rgba -c:v prores_ks -profile:v 4 -pix_fmt yuva444p10le -alpha_bits 16"),
    ("canvas709.mov", "-i canvas.mov -c copy -colorspace bt709 -color_primaries bt709 -color_trc bt709"),
    ("yuva601.mov", "-i alpha.mov -vf scale=out_color_matrix=bt601,format=yuva444p10le -c:v prores_ks -profile:v 4 -alpha_bits 16 "
                    "-colorspace smpte170m -color_primaries smpte170m -color_trc smpte170m -c:a copy"),
    ("yuva709.mov", "-i alpha.mov -vf scale=out_color_matrix=bt709,format=yuva444p10le -c:v prores_ks -profile:v 4 -alpha_bits 16 "
                    "-colorspace bt709 -color_primaries bt709 -color_trc bt709 -c:a copy"),
    ("vfralpha.mov", "-i alpha.mov -vf \"select='not(eq(n,3))*not(eq(n,4))'\" -fps_mode vfr -c:v qtrle -pix_fmt argb -an"),
    # cut: 5 s with a keyframe every second, with B-frames (frames that reorder), without, an open GOP
    ("gop.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=5 -f lavfi -i sine=f=440:d=5 -c:v libx264 -preset veryfast "
                "-g 30 -keyint_min 30 -sc_threshold 0 -pix_fmt yuv420p -c:a aac -shortest"),
    ("gopnob.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=5 -f lavfi -i sine=f=440:d=5 -c:v libx264 -preset veryfast "
                   "-g 30 -keyint_min 30 -sc_threshold 0 -bf 0 -pix_fmt yuv420p -c:a aac -shortest"),
    ("gop.mkv", "-i gop.mp4 -c copy"),
    ("gop.ts", "-i gop.mp4 -c copy -f mpegts"),
    ("opengop.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=5 -c:v libx264 -preset veryfast -x264-params "
                    "keyint=30:min-keyint=30:scenecut=0:open-gop=1 -pix_fmt yuv420p"),
    ("tone5.m4a", "-f lavfi -i sine=f=440:d=5 -c:a aac"),
    # a name outside ASCII, which every JSON file the tools write keeps as typed (#933)
    ("カメラ.mp4", "-i camA.mp4 -c copy"),
    ("音.wav", "-i pauses.wav -c copy"),
]

# what every one of the three tools is asked, then each tool's own options
COMMON_WRITE_CASES = [
    ("an SDR clip", ["@sdr.mp4", "-o", "OUT.mp4"]),
    ("a clip with no audio", ["@noaudio.mp4", "-o", "OUT.mp4"]),
    ("a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4"]),
    ("a subtitle track into MP4", ["@subs.mp4", "-o", "OUT.mp4"]),
    ("a subtitle track into Matroska", ["@subs.mp4", "-o", "OUT.mkv"]),
    ("a timecode track into MOV", ["@tc.mov", "-o", "OUT.mov"]),
    ("a timecode track into Matroska", ["@tc.mov", "-o", "OUT.mkv"]),
    ("an HDR10 clip", ["@hdr.mp4", "-o", "OUT.mp4", "NONDET"]),
    ("two audio tracks", ["@twoaudio.mp4", "-o", "OUT.mp4"]),
    ("an odd-sized picture", ["@odd.mkv", "-o", "OUT.mkv"]),
    ("a BT.601 source", ["@bt601.mp4", "-o", "OUT.mp4"]),
    ("an odd-sized BT.601 source", ["@odd601.mkv", "-o", "OUT.mkv"]),
    ("an RGB source", ["@rgb.mov", "-o", "OUT.mov"]),
    ("a 10-bit SDR source", ["@tenbit.mkv", "-o", "OUT.mkv", "NONDET"]),
    ("non-square pixels", ["@sar.mp4", "-o", "OUT.mp4"]),
    ("chapters", ["@chapters.mp4", "-o", "OUT.mp4"]),
    ("a rotated clip", ["@rotated.mp4", "-o", "OUT.mp4"]),
    ("attachments into Matroska", ["@attach.mkv", "-o", "OUT.mkv"]),
    ("attachments into MP4", ["@attach.mkv", "-o", "OUT.mp4"]),
    ("a WebM source, default output name", ["@webm.webm"]),
    ("the default output name", ["@sdr.mp4"]),
    ("-o=OUT", ["@sdr.mp4", "-o=OUT.mp4"]),
    ("-oOUT", ["@sdr.mp4", "-oOUT.mov"]),
    ("--output=OUT", ["@sdr.mp4", "--output=OUT.mkv"]),
    ("a dry run", ["@sdr.mp4", "-o", "OUT.mp4", "--dry-run"]),
    ("a dry run over an existing output", ["@sdr.mp4", "-o", "EXISTS.mp4", "--dry-run"]),
    ("an existing output without --overwrite", ["@sdr.mp4", "-o", "EXISTS.mp4", "--no-overwrite"]),
    ("an existing output replaced", ["@sdr.mp4", "-o", "EXISTS.mp4"]),
    ("the output is the input", ["@sdr.mp4", "-o", "sdr.mp4"]),
    ("the output is the input through a link", ["@sdr.mp4", "-o", "LINK"]),
    ("a missing input", ["MISSING.mp4", "-o", "OUT.mp4"]),
    ("a folder as input", ["ADIR", "-o", "OUT.mp4"]),
    ("an empty input", ["EMPTY.mp4", "-o", "OUT.mp4"]),
    ("a text file as input", ["TEXT.mp4", "-o", "OUT.mp4"]),
    ("a playlist as input", ["LIST.m3u8", "-o", "OUT.mp4"]),
    ("an output with no extension", ["@sdr.mp4", "-o", "OUT"]),
    ("an output no muxer takes", ["@sdr.mp4", "-o", "OUT.xyz"]),
    ("a WebM output", ["@sdr.mp4", "-o", "OUT.webm"]),
    ("an audio-only output", ["@sdr.mp4", "-o", "OUT.m4a"]),
    ("a WMA output", ["@sdr.mp4", "-o", "OUT.wma"]),
    ("an AVI output", ["@sdr.mp4", "-o", "OUT.avi"]),
    ("a .nut output", ["@sdr.mp4", "-o", "OUT.nut"]),
    ("an output folder that does not exist", ["@sdr.mp4", "-o", "nodir/out.mp4"]),
    ("a folder as output", ["@sdr.mp4", "-o", "ADIR"]),
    ("a URL as output", ["@sdr.mp4", "-o", "http://127.0.0.1:9/out.mp4"]),
    ("a playlist as output", ["@sdr.mp4", "-o", "OUT.m3u8"]),
    ("--quality 99", ["@sdr.mp4", "-o", "OUT.mp4", "--quality", "99"]),
    ("--quality -1", ["@sdr.mp4", "-o", "OUT.mp4", "--quality", "-1"]),
    ("--quality 1e8 (not an int)", ["@sdr.mp4", "-o", "OUT.mp4", "--quality", "1e8"]),
    ("--quality 99999999", ["@sdr.mp4", "-o", "OUT.mp4", "--quality", "99999999"]),
    ("--quality 24", ["@sdr.mp4", "-o", "OUT.mp4", "--quality", "24"]),
    ("--timeout -1", ["@sdr.mp4", "-o", "OUT.mp4", "--timeout", "-1"]),
    ("--timeout nan", ["@sdr.mp4", "-o", "OUT.mp4", "--timeout", "nan"]),
    ("--timeout 1e9", ["@sdr.mp4", "-o", "OUT.mp4", "--timeout", "1e9"]),
    ("--timeout 60", ["@sdr.mp4", "-o", "OUT.mp4", "--timeout", "60"]),
    ("--codec hevc", ["@sdr.mp4", "-o", "OUT.mp4", "--codec", "hevc"]),
    ("--codec hevc on HDR at --quality 50", ["@hdr.mp4", "-o", "OUT.mp4", "--codec", "hevc", "--quality", "50", "NONDET"]),
    ("--codec h264 on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--codec", "h264"]),
    ("--codec prores", ["@sdr.mp4", "-o", "OUT.mov", "--codec", "prores"]),
    ("--codec prores into MP4", ["@sdr.mp4", "-o", "OUT.mp4", "--codec", "prores"]),
    ("--codec prores without -o", ["@sdr.mp4", "--codec", "prores"]),
    ("--codec av1", ["@sdr.mp4", "-o", "OUT.mkv", "--codec", "av1", "--quality", "60"]),
    ("--codec av1 --quality 64", ["@sdr.mp4", "-o", "OUT.mkv", "--codec", "av1", "--quality", "64"]),
    ("--codec vp9", ["@sdr.mp4", "-o", "OUT.mp4", "--codec", "vp9"]),
    ("--no-hw", ["@sdr.mp4", "-o", "OUT.mp4", "--no-hw"]),
    ("--hw --no-hw", ["@sdr.mp4", "-o", "OUT.mp4", "--hw", "--no-hw"]),
    ("--json-brief", ["@sdr.mp4", "-o", "OUT.mp4", "--json-brief"]),
    ("--json-brief, a dry run", ["@sdr.mp4", "-o", "OUT.mp4", "--json-brief", "--dry-run"]),
    ("without --json", ["@sdr.mp4", "-o", "OUT.mp4", "NOJSON"]),
    ("--fast", ["@sdr.mp4", "-o", "OUT.mp4", "--fast"]),
    ("--progress", ["@sdr.mp4", "-o", "OUT.mp4", "--progress"]),
    ("--audio-stream 1", ["@twoaudio.mp4", "-o", "OUT.mp4", "--audio-stream", "1"]),
    ("--audio-stream 5", ["@sdr.mp4", "-o", "OUT.mp4", "--audio-stream", "5"]),
    ("--audio-stream -1", ["@sdr.mp4", "-o", "OUT.mp4", "--audio-stream", "-1"]),
    ("--audio-stream 1 without audio", ["@noaudio.mp4", "-o", "OUT.mp4", "--audio-stream", "1"]),
    ("a misspelt flag", ["@sdr.mp4", "-o", "OUT.mp4", "--overwrit"]),
    ("a shared flag shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--dry"]),
    ("no input", ["-o", "OUT.mp4"]),
]

TOOL_WRITE_CASES = {
    "deinterlace": [
        ("--mode field", ["@interlaced.mp4", "-o", "OUT.mp4", "--mode", "field"]),
        ("--mode field on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--mode", "field"]),
        ("--parity tff --only-interlaced", ["@interlaced.mp4", "-o", "OUT.mp4", "--parity", "tff", "--only-interlaced"]),
        ("--parity bff", ["@interlaced.mp4", "-o", "OUT.mp4", "--parity", "bff"]),
        ("--preset ultrafast", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "ultrafast"]),
        ("--preset slow --fast", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "slow", "--fast"]),
        ("--mode=field shortened to --mo", ["@sdr.mp4", "-o", "OUT.mp4", "--mo=field"]),
        ("--mode bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--mode", "bogus"]),
        ("--mode field --codec hevc on HDR", ["@hdr.mp4", "-o", "OUT.mkv", "--mode", "field", "--codec", "hevc", "NONDET"]),
    ],
    "denoise": [
        ("--strength high", ["@sdr.mp4", "-o", "OUT.mp4", "--strength", "high"]),
        ("--strength low on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--strength", "low", "NONDET"]),
        ("each value given", ["@sdr.mp4", "-o", "OUT.mp4", "--luma-spatial", "6", "--chroma-spatial", "0",
                              "--luma-temporal", "8.25", "--chroma-temporal", "6"]),
        ("--luma-spatial -1", ["@sdr.mp4", "-o", "OUT.mp4", "--luma-spatial", "-1"]),
        ("--luma-spatial 1e7", ["@sdr.mp4", "-o", "OUT.mp4", "--luma-spatial", "1e7"]),
        ("--luma-spatial nan", ["@sdr.mp4", "-o", "OUT.mp4", "--luma-spatial", "nan"]),
        ("--luma-spatial nan without --json", ["@sdr.mp4", "-o", "OUT.mp4", "--luma-spatial", "nan", "NOJSON"]),
        ("--chroma-temporal abc", ["@sdr.mp4", "-o", "OUT.mp4", "--chroma-temporal", "abc"]),
        ("--fps 24", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "24"]),
        ("--fps 30000/1001", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "30000/1001"]),
        ("--fps 60/2", ["@vfr.mp4", "-o", "OUT.mp4", "--fps", "60/2"]),
        ("--fps 0", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "0"]),
        ("--fps -5", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "-5"]),
        ("--fps abc", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "abc"]),
        ("--fps inf", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "inf"]),
        ("--fps 1/0", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "1/0"]),
        ("--fps 50 relabels a 25 fps timecode", ["@tc25.mov", "-o", "OUT.mov", "--fps", "50"]),
        ("--fps 30000/1001 relabels a 25 fps timecode", ["@tc25.mov", "-o", "OUT.mov", "--fps", "30000/1001"]),
        ("--fps 25 on a 25 fps timecode", ["@tc25.mov", "-o", "OUT.mov", "--fps", "25"]),
        ("--fps on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--fps", "15"]),
        ("--strength strong", ["@sdr.mp4", "-o", "OUT.mp4", "--strength", "strong"]),
    ],
    "proxy": [
        ("--width 160", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "160"]),
        ("--width 161", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "161"]),
        ("--width 0", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "0"]),
        ("--width 99999", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "99999"]),
        ("--width 1", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "1"]),
        ("--height 120", ["@sdr.mp4", "-o", "OUT.mp4", "--height", "120"]),
        ("--height 1", ["@sdr.mp4", "-o", "OUT.mp4", "--height", "1"]),
        ("--height on non-square pixels", ["@sar.mp4", "-o", "OUT.mp4", "--height", "100"]),
        ("--scale 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--scale", "0.5"]),
        ("--scale 0", ["@sdr.mp4", "-o", "OUT.mp4", "--scale", "0"]),
        ("--scale 2", ["@sdr.mp4", "-o", "OUT.mp4", "--scale", "2"]),
        ("--scale -0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--scale", "-0.5"]),
        ("--scale 0.001", ["@sdr.mp4", "-o", "OUT.mp4", "--scale", "0.001"]),
        ("--scale on a rotated clip", ["@rotated.mp4", "-o", "OUT.mp4", "--scale", "0.5"]),
        ("--no-audio", ["@sdr.mp4", "-o", "OUT.mp4", "--no-audio"]),
        ("--no-audio on two audio tracks", ["@twoaudio.mp4", "-o", "OUT.mp4", "--no-audio"]),
        ("--fps 10", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "10"]),
        ("--fps 50 relabels a 25 fps timecode", ["@tc25.mov", "-o", "OUT.mov", "--fps", "50"]),
        ("--quality 40 on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--quality", "40", "NONDET"]),
        ("--width shortened to --wid", ["@sdr.mp4", "-o", "OUT.mp4", "--wid", "200"]),
    ],
    "reverse": [
        ("--no-audio", ["@sdr.mp4", "-o", "OUT.mp4", "--no-audio"]),
        ("--no-audio on chapters", ["@chapters.mp4", "-o", "OUT.mp4", "--no-audio"]),
        ("--no-audio on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--no-audio"]),
        ("a VFR clip with sound", ["@vfraudio.mp4", "-o", "OUT.mp4"]),
        ("a late sound", ["@late.mp4", "-o", "OUT.mp4"]),
        ("a sound longer than the picture", ["@longsound.mp4", "-o", "OUT.mp4"]),
        ("a 25 fps clip", ["@tc25.mov", "-o", "OUT.mp4"]),
        ("a BT.601 clip with sound", ["@bt601a.mp4", "-o", "OUT.mp4"]),
        ("an odd-sized clip with sound", ["@odda.mkv", "-o", "OUT.mkv"]),
        ("--preset ultrafast", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "ultrafast"]),
        ("--no-a shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--no-a"]),
        ("chapters, a dry run", ["@chapters.mp4", "-o", "OUT.mp4", "--dry-run"]),
    ],
    "pad": [
        ("--start 1 --end 1", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "1", "--end", "1"]),
        ("--end only", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "0", "--end", "1.5"]),
        ("--end only, subtitles into MP4", ["@subs.mp4", "-o", "OUT.mp4", "--start", "0", "--end", "1"]),
        ("--end only, chapters", ["@chapters.mp4", "-o", "OUT.mp4", "--start", "0", "--end", "1"]),
        ("--start 0.23425 (not whole frames)", ["@tc25.mov", "-o", "OUT.mov", "--start", "0.23425"]),
        ("--start 0.23425 with sound", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "0.23425", "--end", "0.0005"]),
        ("--start 0:01.5", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "0:01.5"]),
        ("--start 00:00:01:15@30", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "00:00:01:15@30"]),
        ("--start 00:00:01:15 (no rate)", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "00:00:01:15"]),
        ("--start 1:75", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "1:75"]),
        ("--start abc", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "abc"]),
        ("--start -1", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "-1"]),
        ("--start nan", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "nan"]),
        ("--start 0 --end 0", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "0", "--end", "0"]),
        ("--color red", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "red"]),
        ("--color 0x101010", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "0x101010"]),
        ("--color #FF000080", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "#FF000080"]),
        ("--color red@0.5", ["@noaudio.mp4", "-o", "OUT.mp4", "--color", "red@0.5"]),
        ("--color blue on a full-range clip", ["@fullrange.mp4", "-o", "OUT.mp4", "--color", "blue"]),
        ("--color blue on --codec prores", ["@sdr.mp4", "-o", "OUT.mov", "--color", "blue", "--codec", "prores"]),
        ("--color nosuch", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "nosuch"]),
        ("--color black,drawtext", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "black,drawtext=text=x"]),
        ("--color red@2", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "red@2"]),
        ("--color 0x12345", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "0x12345"]),
        ("a VFR clip with sound", ["@vfraudio.mp4", "-o", "OUT.mp4", "--start", "1", "--end", "0.5"]),
        ("a late sound", ["@late.mp4", "-o", "OUT.mp4"]),
        ("a BT.601 clip with sound", ["@bt601a.mp4", "-o", "OUT.mp4"]),
        ("an odd-sized clip with sound", ["@odda.mkv", "-o", "OUT.mkv", "--color", "green"]),
        ("a 48 kHz sound, --end 0.0001", ["@sdr.mp4", "-o", "OUT.mp4", "--end", "0.0001"]),
    ],
    "straighten": [
        ("--degrees -2.5", ["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "-2.5"]),
        ("--angle 10 --fit pad", ["@sdr.mp4", "-o", "OUT.mp4", "--angle", "10", "--fit", "pad"]),
        ("--fit pad --fill-color red", ["@sdr.mp4", "-o", "OUT.mp4", "--fit", "pad", "--fill-color", "red"]),
        ("--fit pad --pad-color 0x101010", ["@sdr.mp4", "-o", "OUT.mp4", "--fit", "pad", "--pad-color", "0x101010"]),
        ("--fill-color without --fit pad", ["@sdr.mp4", "-o", "OUT.mp4", "--fill-color", "red"]),
        ("--fill-color black without --fit pad", ["@sdr.mp4", "-o", "OUT.mp4", "--fill-color", "black"]),
        ("--fill-color bogus!", ["@sdr.mp4", "-o", "OUT.mp4", "--fit", "pad", "--fill-color", "bo;gus"]),
        ("--fit pad on a full-range clip", ["@fullrange.mp4", "-o", "OUT.mp4", "--fit", "pad", "--fill-color", "blue"]),
        ("--fit pad on non-square pixels", ["@sar.mp4", "-o", "OUT.mp4", "--fit", "pad", "--fill-color", "blue"]),
        ("--fit pad on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--fit", "pad", "--fill-color", "red"]),
        ("--fit pad --codec prores", ["@sdr.mp4", "-o", "OUT.mov", "--fit", "pad", "--fill-color", "red", "--codec", "prores"]),
        ("--degrees 0", ["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "0"]),
        ("--degrees 46", ["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "46"]),
        ("--degrees -45", ["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "-45"]),
        ("--degrees nan", ["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "nan"]),
        ("no --degrees", ["@sdr.mp4", "-o", "OUT.mp4", "NODEG"]),
        ("--fit bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--fit", "bogus"]),
        ("--fps 24", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "24"]),
        ("a vertical clip", ["@vertical.mp4", "-o", "OUT.mp4", "--degrees", "7"]),
        ("--deg shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--deg", "1"]),
    ],
    "sphere": [
        ("--yaw 90 --pitch 10 --roll 5", ["@sdr.mp4", "-o", "OUT.mp4", "--yaw", "90", "--pitch", "10", "--roll", "5"]),
        ("--h-fov 100 --v-fov 70", ["@sdr.mp4", "-o", "OUT.mp4", "--h-fov", "100", "--v-fov", "70"]),
        ("--fov 120 --v-fov 90", ["@sdr.mp4", "-o", "OUT.mp4", "--fov", "120", "--v-fov", "90"]),
        ("--v-fov square already", ["@sdr.mp4", "-o", "OUT.mp4", "--v-fov", "73.74"]),
        ("--h-fov 170 --width 160 --height 480", ["@sdr.mp4", "-o", "OUT.mp4", "--h-fov", "170", "--width", "160", "--height", "480"]),
        ("--h-fov 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--h-fov", "0.5"]),
        ("--yaw 181", ["@sdr.mp4", "-o", "OUT.mp4", "--yaw", "181"]),
        ("--yaw -180", ["@sdr.mp4", "-o", "OUT.mp4", "--yaw", "-180"]),
        ("--width 321", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "321"]),
        ("--width 0", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "0"]),
        ("--height -2", ["@sdr.mp4", "-o", "OUT.mp4", "--height", "-2"]),
        ("--input-projection fisheye --stereo sbs", ["@sdr.mp4", "-o", "OUT.mp4", "--input-projection", "fisheye", "--stereo", "sbs"]),
        ("--stereo tb --interp nearest", ["@sdr.mp4", "-o", "OUT.mp4", "--stereo", "tb", "--interp", "nearest"]),
        ("--interp bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--interp", "bogus"]),
        ("--fps 24", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "24"]),
        ("--yaw 12.5 shown with g", ["@sdr.mp4", "-o", "OUT.mp4", "--yaw", "12.5", "--pitch", "-0.25"]),
    ],
    "speedramp": [
        ("three segments", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-0.5:2", "--segment", "0.5-1.2:0.25", "--segment", "1.2-2:1"]),
        ("segments out of order", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "1-2:0.5", "--segment", "0-1:3"]),
        ("segments in m:s", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0:00-0:01:1.5", "--segment", "0:01-0:02:0.75"]),
        ("a factor of 0.05", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-0.2:0.05", "--segment", "0.2-2:1"]),
        ("a factor of 20", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1.8:20", "--segment", "1.8-2:1"]),
        ("a factor of 0.3 (two atempo stages)", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-0.5:0.3", "--segment", "0.5-2:1"]),
        ("a factor of 0.04", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1:0.04", "--segment", "1-2:1"]),
        ("a factor of 21", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:21"]),
        ("a factor of 0", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:0"]),
        ("a factor of nan", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:nan"]),
        ("a factor of inf", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:inf"]),
        ("a factor of 1e308", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:1e308"]),
        ("a factor that is not a number", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:fast"]),
        ("a segment with no colon", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2"]),
        ("a segment with no dash", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "2:1"]),
        ("a segment end before its start", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "1-0.5:1"]),
        ("a segment start that is not a time", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "x-2:1"]),
        ("a segment end of nan", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-nan:1"]),
        ("a segment end of 1e308", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1e308:1"]),
        ("segments not from 0", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0.5-2:1"]),
        ("segments short of the end", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1:1"]),
        ("segments past the end within 0.5 s", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1:2", "--segment", "1-2.4:1"]),
        ("segments short of the end within 0.5 s", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1:2", "--segment", "1-1.7:1"]),
        ("a gap between segments", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1:2", "--segment", "1.1-2:1"]),
        ("overlapping segments", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1:2", "--segment", "0.9-2:1"]),
        ("a segment that holds no frame", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-0.01:2", "--segment", "0.01-2:1"]),
        ("one-frame segments", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-0.0333:1", "--segment", "0.0333-0.0667:2",
                                "--segment", "0.0667-0.1:1", "--segment", "0.1-2:1"]),
        ("a bound in milliseconds", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1.902:0.5", "--segment", "1.902-2:1"]),
        ("--speed alone", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2"]),
        ("--speed .5 --start 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", ".5", "--start", "0.5"]),
        ("--speed 3. --end 1", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "3.", "--end", "1"]),
        ("--speed 1", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "1", "--start", "0.5", "--end", "1"]),
        ("--speed 1.0 over the whole clip", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "1.0"]),
        ("--speed 0", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "0"]),
        ("--speed -1", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "-1"]),
        ("--speed nan", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "nan"]),
        ("--speed 1e3", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "1e3"]),
        ("--speed 100", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "100"]),
        ("--speed 99999999999999999999", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "99999999999999999999"]),
        ("--speed with times as m:s", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2.5", "--start", "0:00.5", "--end", "0:01.5"]),
        ("--speed --start -1", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--start", "-1"]),
        ("--speed --end 99", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--end", "99"]),
        ("--speed --end before --start", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--start", "1", "--end", "0.5"]),
        ("--speed --start nan", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--start", "nan"]),
        ("--speed --end of a few microseconds", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--start", "0", "--end", "0.00001"]),
        ("--speed --start empty", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--start="]),
        ("--speed and --segment", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--segment", "0-2:1"]),
        ("neither --speed nor --segment", ["@sdr.mp4", "-o", "OUT.mp4"]),
        ("--start with --segment", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:1", "--start", "1"]),
        ("a VFR clip with sound", ["@vfraudio.mp4", "-o", "OUT.mp4", "--segment", "0-0.7:2", "--segment", "0.7-1.5:0.5", "--segment", "1.5-2:1"]),
        ("a late sound", ["@late.mp4", "-o", "OUT.mp4", "--segment", "0-1:0.5", "--segment", "1-2:2"]),
        ("a sound longer than the picture", ["@longsound.mp4", "-o", "OUT.mp4", "--segment", "0-0.5:2", "--segment", "0.5-1:1"]),
        ("chapters across segments", ["@chapters.mp4", "-o", "OUT.mp4", "--segment", "0-0.5:2", "--segment", "0.5-1.5:0.5", "--segment", "1.5-2:1"]),
        ("a 25 fps clip", ["@tc25.mov", "-o", "OUT.mov", "--segment", "0-1:1.5", "--segment", "1-2:1"]),
        ("a still", ["@still.png", "-o", "OUT.mp4", "--speed", "2"]),
        ("--speed 1, a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--speed", "1", "--dry-run"]),
        ("--segment, a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--segment", "0-1:2", "--dry-run"]),
        ("--seg shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--seg", "0-2:2"]),
        ("--speed=2 --start=0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--speed=2", "--start=0.5"]),
    ],
    "freeze": [
        ("--at 1 --hold 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1", "--hold", "0.5"]),
        ("--at 1 --duration 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1", "--duration", "0.5"]),
        ("--at 0", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "0", "--hold", "1"]),
        ("--at 0.01 (before the second frame)", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "0.01", "--hold", "0.5"]),
        ("--at 1.902", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1.902", "--hold", "0.5"]),
        ("--at 1.99 (past the last frame)", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1.99", "--hold", "0.5"]),
        ("--at 2 (the end)", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "2", "--hold", "0.5"]),
        ("--at 0:01", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "0:01", "--hold", "0.5"]),
        ("--at 00:00:01:15 (the source's fps)", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "00:00:01:15", "--hold", "0.5"]),
        ("--at 00:00:01:15@25", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "00:00:01:15@25", "--hold", "0.5"]),
        ("--at a source timecode", ["@tc.mov", "-o", "OUT.mov", "--at", "10:00:01:00", "--hold", "0.5"]),
        ("--at past a source timecode's end", ["@tc.mov", "-o", "OUT.mov", "--at", "10:00:09:00", "--hold", "0.5"]),
        ("--at a 25 fps timecode, JSON", ["@tc25.mov", "-o", "OUT.mov", "--at", "01:00:00:20", "--hold", "0.5"]),
        ("--at 3 (outside)", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "3", "--hold", "0.5"]),
        ("--at -1", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "-1", "--hold", "0.5"]),
        ("--at nan", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "nan", "--hold", "0.5"]),
        ("--at 1e308", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1e308", "--hold", "0.5"]),
        ("--at abc", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "abc", "--hold", "0.5"]),
        ("--hold 0", ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "0"]),
        ("--duration 0", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "0"]),
        ("--hold -1", ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "-1"]),
        ("--hold nan", ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "nan"]),
        ("--hold inf", ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "inf"]),
        ("--hold 1e7", ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "1e7"]),
        ("--hold abc", ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "abc"]),
        ("--hold 0.04 (one frame)", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1", "--hold", "0.04"]),
        ("--hold 0.001", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1", "--hold", "0.001"]),
        ("no --hold", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1", "NOHOLD"]),
        ("--mode extend", ["@sdr.mp4", "-o", "OUT.mp4", "--mode", "extend", "--hold", "1"]),
        ("--mode extend --at 1", ["@sdr.mp4", "-o", "OUT.mp4", "--mode", "extend", "--at", "1", "--hold", "1"]),
        ("--mode extend --at 1.995", ["@sdr.mp4", "-o", "OUT.mp4", "--mode", "extend", "--at", "1.995", "--hold", "1"]),
        ("--mode bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--mode", "bogus", "--hold", "1"]),
        ("--at 0 on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--at", "0", "--hold", "1"]),
        ("--at 1.2 on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--at", "1.2", "--hold", "0.5"]),
        ("--at 0.06 on a VFR clip with sound", ["@vfraudio.mp4", "-o", "OUT.mp4", "--at", "0.06", "--hold", "0.5"]),
        ("--at 0.5 on a late sound", ["@late.mp4", "-o", "OUT.mp4", "--at", "0.5", "--hold", "0.5"]),
        ("--at 0 on a late sound", ["@late.mp4", "-o", "OUT.mp4", "--at", "0", "--hold", "0.5"]),
        ("--at 0.5 on a sound longer than the picture", ["@longsound.mp4", "-o", "OUT.mp4", "--at", "0.5", "--hold", "0.5"]),
        ("--at 1 with chapters", ["@chapters.mp4", "-o", "OUT.mp4", "--at", "1", "--hold", "0.5"]),
        ("--at 0 with chapters", ["@chapters.mp4", "-o", "OUT.mp4", "--at", "0", "--hold", "0.5"]),
        ("--at 1 with subtitles", ["@subs.mp4", "-o", "OUT.mkv", "--at", "1", "--hold", "0.5"]),
        ("--at 0.5 with no audio", ["@noaudio.mp4", "-o", "OUT.mp4", "--at", "0.5", "--hold", "0.5"]),
        ("--at 0.5 on a BT.601 clip with sound", ["@bt601a.mp4", "-o", "OUT.mp4", "--at", "0.5", "--hold", "0.5"]),
        ("--at 0.5 on an odd-sized clip", ["@odda.mkv", "-o", "OUT.mkv", "--at", "0.5", "--hold", "0.5"]),
        ("--at 0.5 on an RGB clip", ["@rgb.mov", "-o", "OUT.mov", "--at", "0.5", "--hold", "0.5"]),
        ("--at 0.5 --codec prores", ["@sdr.mp4", "-o", "OUT.mov", "--at", "0.5", "--hold", "0.5", "--codec", "prores"]),
        ("--at 0.5 on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--at", "0.5", "--hold", "0.5", "NONDET"]),
        ("a still", ["@still.png", "-o", "OUT.mp4", "--hold", "1"]),
        ("a still, --at 1", ["@still.png", "-o", "OUT.mp4", "--at", "1", "--hold", "1"]),
        ("--ho shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1", "--ho", "0.5"]),
    ],
    "redact": [
        ("--x --y --width --height", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "10", "--y", "10", "--width", "40", "--height", "40"]),
        ("--rect at an odd position", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "11:13:40:40"]),
        ("--rect with commas", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10,10,40,40"]),
        ("--rect with x", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10x10x40x40"]),
        ("--rect and --x", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--x", "1"]),
        ("--rect of three numbers", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40"]),
        ("--rect negative", ["@sdr.mp4", "-o", "OUT.mp4", "--rect=-1:0:40:40"]),
        ("--rect of 40 digits", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "0:0:" + "9" * 40 + ":2"]),
        ("no rectangle", ["@sdr.mp4", "-o", "OUT.mp4", "NORECT"]),
        ("--x only", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "1"]),
        ("--x -1", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "-1", "--y", "0", "--width", "40", "--height", "40"]),
        ("--width 0", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "0", "--y", "0", "--width", "0", "--height", "40"]),
        ("--width 41", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "0", "--y", "0", "--width", "41", "--height", "40"]),
        ("--width 1e7", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "0", "--y", "0", "--width", "1e7", "--height", "40"]),
        ("--width 9999998", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "0", "--y", "0", "--width", "9999998", "--height", "40"]),
        ("a rectangle past the frame", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "300:200:40:40"]),
        ("the whole frame", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "0:0:320:240"]),
        ("a 4 px region", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:4:4"]),
        ("a 30 px region", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:30:30"]),
        ("--blur-strength 1", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--blur-strength", "1"]),
        ("--blur-strength 0", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--blur-strength", "0"]),
        ("--blur-strength -1", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--blur-strength", "-1"]),
        ("--blur-strength 1000000", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--blur-strength", "1000000"]),
        ("--blur-strength nan", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--blur-strength", "nan"]),
        ("--mode pixelate", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "11:11:60:40", "--mode", "pixelate"]),
        ("--mode pixelate --block-size 8", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "pixelate", "--block-size", "8"]),
        ("--block-size 1", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "pixelate", "--block-size", "1"]),
        ("--block-size 0", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "pixelate", "--block-size", "0"]),
        ("--block-size 99999", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "pixelate", "--block-size", "99999"]),
        ("--block-size with --mode blur", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--block-size", "8"]),
        ("--blur-strength with --mode pixelate", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "pixelate", "--blur-strength", "5"]),
        ("--blur-strength 20 with --mode delogo", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "delogo", "--blur-strength", "20"]),
        ("--mode delogo", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "delogo"]),
        ("--mode delogo on the edge", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "0:10:60:40", "--mode", "delogo"]),
        ("--mode delogo to the right edge", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "260:10:60:40", "--mode", "delogo"]),
        ("--mode delogo on a 10-bit clip", ["@tenbit.mkv", "-o", "OUT.mkv", "--rect", "10:10:60:40", "--mode", "delogo"]),
        ("--mode delogo on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "delogo"]),
        ("--mode delogo on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "delogo"]),
        ("--mode delogo on non-square pixels", ["@sar.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "delogo"]),
        ("--mode delogo --fps 24", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "delogo", "--fps", "24"]),
        ("--mode bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "bogus"]),
        ("--fps 24", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--fps", "24"]),
        ("--fps 0", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--fps", "0"]),
        ("--fps 30000/1001 on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--fps", "30000/1001"]),
        ("an odd rectangle on a 10-bit clip", ["@tenbit.mkv", "-o", "OUT.mkv", "--rect", "11:11:40:40", "NONDET"]),
        ("an odd rectangle on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--rect", "11:11:40:40", "NONDET"]),
        ("an odd rectangle, --codec prores", ["@tenbit.mkv", "-o", "OUT.mov", "--rect", "11:11:40:40", "--codec", "prores"]),
        ("a rotated clip, the displayed frame", ["@rotated.mp4", "-o", "OUT.mp4", "--rect", "100:250:40:40"]),
        ("a rotated clip, past the displayed frame", ["@rotated.mp4", "-o", "OUT.mp4", "--rect", "250:100:40:40"]),
        ("an RGB clip", ["@rgb.mov", "-o", "OUT.mov", "--rect", "11:11:40:40"]),
        ("a 4:4:4 clip, a 30 px region", ["@odd.mkv", "-o", "OUT.mkv", "--rect", "10:10:30:30"]),
        ("a still", ["@still.png", "-o", "OUT.png", "--rect", "10:10:40:40"]),
        ("--blur shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--blur", "5"]),
    ],
    "crop": [
        ("--x --y --width --height", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "10", "--y", "20", "--width", "100", "--height", "80"]),
        ("an odd corner", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "11", "--y", "13", "--width", "100", "--height", "80"]),
        ("--rect W:H:X:Y", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "120:80:10:10"]),
        ("--rect W:H (centred)", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "120:80"]),
        ("--rect W:H:X", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "120:80:10"]),
        ("--rect with commas", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "120,80"]),
        ("--rect and --x", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "120:80", "--x", "1"]),
        ("--rect negative", ["@sdr.mp4", "-o", "OUT.mp4", "--rect=-120:80"]),
        ("--rect of 40 digits", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "9" * 40 + "8:2:0:0"]),
        ("--rect 0:0", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "0:0"]),
        ("--rect with leading zeros", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "0120:080:010:00"]),
        ("--center", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "100", "--height", "80", "--center"]),
        ("--center with --x", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "100", "--height", "80", "--x", "0", "--y", "0", "--center"]),
        ("--x without --y", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "100", "--height", "80", "--x", "0"]),
        ("no box", ["@sdr.mp4", "-o", "OUT.mp4", "NORECT"]),
        ("--width only", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "100"]),
        ("--x -1", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "-1", "--y", "0", "--width", "100", "--height", "80"]),
        ("--width 0", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "0", "--height", "80"]),
        ("--width -2", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "-2", "--height", "80"]),
        ("--width 101", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "101", "--height", "80"]),
        ("--width 1e7", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "1e7", "--height", "80"]),
        ("--width 999998", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "999998", "--height", "80"]),
        ("--width 99999999", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "99999999", "--height", "80"]),
        ("--width nan", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "nan", "--height", "80"]),
        ("past the frame", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "300", "--y", "0", "--width", "100", "--height", "80"]),
        ("the whole frame", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "320:240:0:0"]),
        ("wider than the frame, centred", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "400:80"]),
        ("a rotated clip, the displayed frame", ["@rotated.mp4", "-o", "OUT.mp4", "--rect", "200:300:0:0"]),
        ("a rotated clip, past the displayed frame", ["@rotated.mp4", "-o", "OUT.mp4", "--rect", "300:200:0:0"]),
        ("non-square pixels", ["@sar.mp4", "-o", "OUT.mp4", "--rect", "300:200"]),
        ("an odd-sized clip", ["@odd.mkv", "-o", "OUT.mkv", "--rect", "200:200:1:1"]),
        ("a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--rect", "200:200"]),
        ("--fps 24", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "200:200", "--fps", "24"]),
        ("--fps 0", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "200:200", "--fps", "0"]),
        ("--preset ultrafast", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "200:200", "--preset", "ultrafast"]),
        ("a still", ["@still.png", "-o", "OUT.png", "--rect", "100:100"]),
        ("a still into MP4", ["@still.png", "-o", "OUT.mp4", "--rect", "100:100"]),
        ("--wid shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--wid", "100", "--hei", "80"]),
        ("--c ambiguous", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "100", "--height", "80", "--c"]),
    ],
    "stabilize": [
        ("--shakiness 8 --smoothing 20 --zoom 5", ["@sdr.mp4", "-o", "OUT.mp4", "--shakiness", "8", "--smoothing", "20", "--zoom", "5"]),
        ("--tripod --crop black", ["@sdr.mp4", "-o", "OUT.mp4", "--tripod", "--crop", "black"]),
        ("--strength 3", ["@sdr.mp4", "-o", "OUT.mp4", "--strength", "3"]),
        ("--strength 0", ["@sdr.mp4", "-o", "OUT.mp4", "--strength", "0"]),
        ("--shakiness 0", ["@sdr.mp4", "-o", "OUT.mp4", "--shakiness", "0"]),
        ("--shakiness 11", ["@sdr.mp4", "-o", "OUT.mp4", "--shakiness", "11"]),
        ("--shakiness -1", ["@sdr.mp4", "-o", "OUT.mp4", "--shakiness", "-1"]),
        ("--shakiness 1.5", ["@sdr.mp4", "-o", "OUT.mp4", "--shakiness", "1.5"]),
        ("--smoothing 0", ["@sdr.mp4", "-o", "OUT.mp4", "--smoothing", "0"]),
        ("--smoothing 1000", ["@sdr.mp4", "-o", "OUT.mp4", "--smoothing", "1000"]),
        ("--smoothing 1001", ["@sdr.mp4", "-o", "OUT.mp4", "--smoothing", "1001"]),
        ("--smoothing -1", ["@sdr.mp4", "-o", "OUT.mp4", "--smoothing", "-1"]),
        ("--smoothing 99999999", ["@sdr.mp4", "-o", "OUT.mp4", "--smoothing", "99999999"]),
        ("--zoom 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "0.5"]),
        ("--zoom 100", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "100"]),
        ("--zoom 101", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "101"]),
        ("--zoom -1", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "-1"]),
        ("--zoom nan", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "nan"]),
        ("--zoom 1e-7", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "1e-7"]),
        ("--crop bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--crop", "bogus"]),
        ("--tripod on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--tripod"]),
        ("an RGB clip --codec prores", ["@rgb.mov", "-o", "OUT.mov", "--codec", "prores"]),
        ("a rotated clip", ["@rotated.mp4", "-o", "OUT.mp4", "--zoom", "3"]),
        ("an odd-sized clip with sound", ["@odda.mkv", "-o", "OUT.mkv"]),
        ("a still", ["@still.png", "-o", "OUT.mp4"]),
        ("a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--dry-run"]),
        ("--stren shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--stren", "4"]),
    ],
}

# what each of these tools needs on top of a common case (pad pads nothing by default, straighten
# requires --degrees, sphere's default 1920x1080 view is cut down to keep the encodes small)
TOOL_EXTRA = {
    "pad": ["--start", "0.5"],
    "straighten": ["--degrees", "3"],
    "sphere": ["--width", "320", "--height", "180"],
    "speedramp": ["--speed", "2", "--start", "0.2", "--end", "0.6"],
    "freeze": ["--hold", "0.5"],
    "redact": ["--rect", "20:20:40:40"],
    "crop": ["--width", "100", "--height", "80"],
    "metadata": ["--title", "T"],
    "loop": ["--times", "2"],
    "broll": ["--insert", "@noaudio.mp4", "--at", "0.5", "--duration", "0.4"],
    "waveform": ["--width", "320", "--height", "240"],
    "color": ["--correct", "--exposure", "0.2"],
    "fit": ["--aspect", "1:1"],
    "export": ["--preset", "x"],
    "graphics": ["--template", "title", "--title", "Hi"],
    "overlay": ["--text", "Hi"],
    "caption": ["WRITE:cues.txt=0-0.8 Hello there\n0.8-1.6 Second line", "--text", "cues.txt"],
    "cut": ["--start", "0.5", "--end", "1.5"],
}

# background makes its clip from ffmpeg's own sources: no input, its own cases
BACKGROUND_CASES = [
    ("a black clip", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240"]),
    ("--color 0x101010", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--color", "0x101010"]),
    ("--color red", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--color", "red"]),
    ("--color red into MOV, prores", ["-o", "OUT.mov", "--duration", "0.5", "--width", "160", "--height", "120", "--color", "red", "--codec", "prores"]),
    ("--gradient", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--gradient", "0xff6a00:0x0057ff"]),
    ("--gradient --angle 45", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "180", "--gradient", "0xff6a00:0x0057ff", "--angle", "45"]),
    ("--gradient --angle 135", ["-o", "OUT.mp4", "--duration", "1", "--width", "180", "--height", "320", "--gradient", "red:blue", "--angle", "135"]),
    ("--gradient --angle -90", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--gradient", "black:white", "--angle", "-90"]),
    ("--gradient one colour", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--gradient", "red"]),
    ("--gradient three colours", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--gradient", "red:green:blue"]),
    ("--gradient a bad colour", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--gradient", "red:nosuch"]),
    ("--color and --gradient", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--color", "red", "--gradient", "red:blue"]),
    ("--angle without --gradient", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--angle", "45"]),
    ("--fps 30000/1001", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--fps", "30000/1001"]),
    ("--fps 25 --duration 00:00:01:05", ["-o", "OUT.mp4", "--duration", "00:00:01:05", "--width", "320", "--height", "240", "--fps", "25"]),
    ("--duration 0:01.5", ["-o", "OUT.mp4", "--duration", "0:01.5", "--width", "160", "--height", "120"]),
    ("--duration 0", ["-o", "OUT.mp4", "--duration", "0", "--width", "320", "--height", "240"]),
    ("--duration abc", ["-o", "OUT.mp4", "--duration", "abc", "--width", "320", "--height", "240"]),
    ("--width 321", ["-o", "OUT.mp4", "--duration", "1", "--width", "321", "--height", "240"]),
    ("--height 0", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "0"]),
    ("--fps 0", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--fps", "0"]),
    ("--alpha-codec without --transparent", ["-o", "OUT.mov", "--duration", "1", "--width", "320", "--height", "240", "--alpha-codec", "png"]),
    ("--alpha-mode bogus", ["-o", "OUT.mov", "--duration", "1", "--width", "320", "--height", "240", "--alpha-mode", "bogus"]),
    ("no -o", ["--duration", "1", "--width", "320", "--height", "240"]),
    ("no --duration", ["-o", "OUT.mp4", "--width", "320", "--height", "240"]),
    ("an input given", ["sdr.mp4", "-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240"]),
    ("--codec hevc", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--codec", "hevc", "NONDET"]),
    ("a dry run", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--dry-run"]),
    ("an existing output without --overwrite", ["-o", "EXISTS.mp4", "--duration", "1", "--width", "320", "--height", "240", "--no-overwrite"]),
    ("an existing output replaced", ["-o", "EXISTS.mp4", "--duration", "1", "--width", "320", "--height", "240"]),
    ("an output no muxer takes", ["-o", "OUT.xyz", "--duration", "1", "--width", "320", "--height", "240"]),
    ("an audio-only output", ["-o", "OUT.m4a", "--duration", "1", "--width", "320", "--height", "240"]),
    ("--json-brief", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--json-brief"]),
    ("without --json", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "NOJSON"]),
    ("--fast --quality 30", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--fast", "--quality", "30"]),
    ("--grad shortened", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--grad", "red:blue"]),
    ("a misspelt flag", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--colour", "red"]),
]

# insert makes a clip of a still: its own cases, on the still fixtures
INSERT_CASES = [
    ("a PNG", ["@still.png", "-o", "OUT.mp4", "--duration", "1"]),
    ("a JPEG", ["@still.jpg", "-o", "OUT.mp4", "--duration", "1"]),
    ("an odd-sized PNG", ["@oddstill.png", "-o", "OUT.mp4", "--duration", "0.5"]),
    ("a PNG of non-square pixels", ["@sarstill.png", "-o", "OUT.mp4", "--duration", "0.5"]),
    ("an RGBA PNG", ["@rgba.png", "-o", "OUT.mp4", "--duration", "0.5"]),
    ("a grey PNG", ["@gray.png", "-o", "OUT.mp4", "--duration", "0.5"]),
    ("a % in the name", ["@pct%d.png", "-o", "OUT.mp4", "--duration", "0.5"]),
    ("the default output name", ["@still.png", "--duration", "0.5"]),
    ("--width 320 --height 180", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--width", "320", "--height", "180"]),
    ("--width 199", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--width", "199"]),
    ("--height 101", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--height", "101"]),
    ("--height on non-square pixels", ["@sarstill.png", "-o", "OUT.mp4", "--duration", "0.5", "--height", "120"]),
    ("--width 0", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--width", "0"]),
    ("--width -2", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--width", "-2"]),
    ("--width 1e7", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--width", "1e7"]),
    ("--width 99999999", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--width", "99999999"]),
    ("--fps 24", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "24"]),
    ("--fps 30000/1001", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "30000/1001"]),
    ("--fps 0", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "0"]),
    ("--fps -1", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "-1"]),
    ("--fps nan", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "nan"]),
    ("--fps abc", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "abc"]),
    ("--fps 1e7", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "1e7"]),
    ("--duration 0", ["@still.png", "-o", "OUT.mp4", "--duration", "0"]),
    ("--duration -1", ["@still.png", "-o", "OUT.mp4", "--duration", "-1"]),
    ("--duration nan", ["@still.png", "-o", "OUT.mp4", "--duration", "nan"]),
    ("--duration abc", ["@still.png", "-o", "OUT.mp4", "--duration", "abc"]),
    ("--duration 0:00.5", ["@still.png", "-o", "OUT.mp4", "--duration", "0:00.5"]),
    ("--duration 00:00:00:12 at --fps 24", ["@still.png", "-o", "OUT.mp4", "--duration", "00:00:00:12", "--fps", "24"]),
    ("--duration 00:00:00:12@25", ["@still.png", "-o", "OUT.mp4", "--duration", "00:00:00:12@25"]),
    ("--duration 0.0001", ["@still.png", "-o", "OUT.mp4", "--duration", "0.0001"]),
    ("no --duration", ["@still.png", "-o", "OUT.mp4"]),
    ("--zoom in", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "in", "--width", "160", "--height", "120"]),
    ("--zoom out --zoom-amount 1.5", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "out", "--zoom-amount", "1.5",
                                      "--width", "160", "--height", "120"]),
    ("--zoom in --pan left", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "in", "--pan", "left", "--width", "160", "--height", "120"]),
    ("--zoom in --pan right", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "in", "--pan", "right", "--width", "160", "--height", "120"]),
    ("--zoom out --pan up", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "out", "--pan", "up", "--width", "160", "--height", "120"]),
    ("--zoom out --pan down --fps 30000/1001", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "out", "--pan", "down",
                                                "--width", "160", "--height", "120", "--fps", "30000/1001"]),
    ("--zoom in on non-square pixels", ["@sarstill.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "in", "--width", "160"]),
    ("--pan without --zoom", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--pan", "left"]),
    ("--zoom-amount 1", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "in", "--zoom-amount", "1"]),
    ("--zoom-amount 0", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom-amount", "0"]),
    ("--zoom-amount -2", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom-amount", "-2"]),
    ("--zoom-amount nan", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom-amount", "nan"]),
    ("--zoom-amount 1e7", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom-amount", "1e7"]),
    ("--zoom-amount without --zoom", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom-amount", "2"]),
    ("--zoom bogus", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "bogus"]),
    ("a video", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1"]),
    ("a silent video", ["@noaudio.mp4", "-o", "OUT.mp4", "--duration", "1"]),
    ("a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--duration", "1"]),
    ("a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--duration", "1", "--dry-run"]),
    ("a folder as input", ["ADIR", "-o", "OUT.mp4", "--duration", "1"]),
    ("an empty input", ["EMPTY.mp4", "-o", "OUT.mp4", "--duration", "1"]),
    ("a text file as input", ["TEXT.mp4", "-o", "OUT.mp4", "--duration", "1"]),
    ("a dry run", ["@still.png", "-o", "OUT.mp4", "--duration", "1", "--dry-run"]),
    ("an existing output without --overwrite", ["@still.png", "-o", "EXISTS.mp4", "--duration", "1", "--no-overwrite"]),
    ("an existing output replaced", ["@still.png", "-o", "EXISTS.mp4", "--duration", "0.5"]),
    ("the output is the input", ["@still.png", "-o", "still.png", "--duration", "0.5"]),
    ("a PNG output", ["@still.png", "-o", "OUT.png", "--duration", "0.5"]),
    ("an output no muxer takes", ["@still.png", "-o", "OUT.xyz", "--duration", "0.5"]),
    ("an audio-only output", ["@still.png", "-o", "OUT.m4a", "--duration", "0.5"]),
    ("--codec prores", ["@still.png", "-o", "OUT.mov", "--duration", "0.5", "--codec", "prores"]),
    ("--codec hevc", ["@still.jpg", "-o", "OUT.mp4", "--duration", "0.5", "--codec", "hevc"]),
    ("--codec vp9", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--codec", "vp9"]),
    ("--quality 99", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--quality", "99"]),
    ("--fast --quality 30", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fast", "--quality", "30"]),
    ("--json-brief", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--json-brief"]),
    ("without --json", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "NOJSON"]),
    ("--timeout nan", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--timeout", "nan"]),
    ("--zoo shortened", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoo", "in"]),
    ("a misspelt flag", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--widht", "100"]),
    ("no input", ["-o", "OUT.mp4", "--duration", "0.5"]),
]

# graphics draws a template over the clip: what every writing tool is asked (with a title card),
# then each template, its options and their edge values
_G = ["@sdr.mp4", "-o", "OUT.mp4"]
_BRAND = 'WRITE:brand.json={"colors": {"primary": "C03028", "background": "203040"}, "safe_margin": 12, "font": "DejaVu Sans"}'
_LONG = "The quick brown fox jumps over the lazy dog and keeps running to the end of the frame"
GRAPHICS_CASES = [
    ("lower-third", _G + ["--template", "lower-third", "--name", "Ada Lovelace", "--title", "Analyst"]),
    ("lower-third, name only", _G + ["--template", "lower-third", "--name", "Ada"]),
    ("lower-third, a long name wrapped", _G + ["--template", "lower-third", "--name", _LONG, "--title", "Analyst of the year"]),
    ("lower-third --start --end", _G + ["--template", "lower-third", "--name", "Ada", "--start", "0.5", "--end", "1.5"]),
    ("lower-third in a short window", _G + ["--template", "lower-third", "--name", "Ada", "--start", "0.5", "--end", "0.8"]),
    ("lower-third without --name", _G + ["--template", "lower-third", "--title", "Analyst"]),
    ("lower-third --scale 2", _G + ["--template", "lower-third", "--name", "Ada", "--scale", "2"]),
    ("lower-third --margin 0", _G + ["--template", "lower-third", "--name", "Ada", "--margin", "0"]),
    ("lower-third on BT.601", ["@bt601.mp4", "-o", "OUT.mp4", "--template", "lower-third", "--name", "Ada"]),
    ("lower-third on a 10-bit clip", ["@tenbit.mkv", "-o", "OUT.mkv", "--template", "lower-third", "--name", "Ada", "NONDET"]),
    ("lower-third on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--template", "lower-third", "--name", "Ada", "NONDET"]),
    ("title", _G + ["--template", "title", "--title", "Episode 12"]),
    ("title and subtitle", _G + ["--template", "title", "--title", "Episode 12", "--subtitle", "The math of video"]),
    ("title, both wrapped and too tall", _G + ["--template", "title", "--title", _LONG, "--subtitle", _LONG, "--scale", "3"]),
    ("title --wrap measured", _G + ["--template", "title", "--title", _LONG, "--wrap", "measured"]),
    ("title, a word sliced", _G + ["--template", "title", "--title", "Supercalifragilisticexpialidocious-and-more-words-joined"]),
    ("title --lang en", _G + ["--template", "title", "--title", "Over the top of the hill and far away from here", "--lang", "en"]),
    ("title --lang pt_BR", _G + ["--template", "title", "--title", "Hi", "--lang", "pt_BR"]),
    ("title --lang bad", _G + ["--template", "title", "--title", "Hi", "--lang", "english"]),
    ("title --primary --text-color", _G + ["--template", "title", "--title", "Hi", "--subtitle", "there", "--primary", "#00ff00",
                                            "--text-color", "0xff0000"]),
    ("title --primary yellow", _G + ["--template", "title", "--title", "Hi", "--primary", "yellow"]),
    # NONDET: fontconfig answers a family that is not installed with whatever face it has (Noto Sans
    # CJK, a .ttc, on the machine the ports were compared on), and drawtext drew that face's glyphs a
    # little differently from one run of the reference to the next (three sizes in three runs)
    ("title --font a family that is not installed", _G + ["--template", "title", "--title", "Hi", "--font", "Nonexistent Family",
                                                         "NONDET"]),
    ("title --font-file", _G + ["--template", "title", "--title", "Hi", "COPY:font.ttf", "--font-file", "font.ttf"]),
    ("title --font-file missing", _G + ["--template", "title", "--title", "Hi", "--font-file", "nofont.ttf"]),
    ("title --font-file not a font", _G + ["--template", "title", "--title", "Hi", "WRITE:fake.ttf=hello", "--font-file", "fake.ttf"]),
    ("title --brand", _G + ["--template", "title", "--title", "Hi", _BRAND, "--brand", "brand.json"]),
    ("title --brand missing", _G + ["--template", "title", "--title", "Hi", "--brand", "nobrand.json"]),
    ("title --brand with an unknown key", _G + ["--template", "title", "--title", "Hi", 'WRITE:b.json={"colours": {}}', "--brand", "b.json"]),
    ("title --brand not an object", _G + ["--template", "title", "--title", "Hi", "WRITE:b.json=[1]", "--brand", "b.json"]),
    ("title --brand colors not an object", _G + ["--template", "title", "--title", "Hi", 'WRITE:b.json={"colors": 3}', "--brand", "b.json"]),
    ("title --brand with a bad colour", _G + ["--template", "title", "--title", "Hi", 'WRITE:b.json={"colors": {"primary": "red"}}',
                                               "--brand", "b.json"]),
    ("title --brand with caption style and loudness", _G + ["--template", "title", "--title", "Hi",
        'WRITE:b.json={"styles": {"caption": {"colour": "#112233", "font": "DejaVu Serif"}}, "loudness": {}, "lang": "en"}',
        "--brand", "b.json"]),
    ("title --brand with a font file", _G + ["--template", "title", "--title", "Hi", "COPY:font.ttf",
                                              'WRITE:b.json={"font_file": "font.ttf"}', "--brand", "b.json"]),
    ("title --brand with a safe_margin string", _G + ["--template", "title", "--title", "Hi", 'WRITE:b.json={"safe_margin": "abc"}',
                                                       "--brand", "b.json"]),
    ("title --emoji-assets missing", _G + ["--template", "title", "--title", "Hi", "--emoji-assets", "nodir"]),
    ("title --emoji-assets ADIR", _G + ["--template", "title", "--title", "Hi", "--emoji-assets", "ADIR"]),
    ("title --emoji-scale 0", _G + ["--template", "title", "--title", "Hi", "--emoji-scale", "0"]),
    ("title --emoji-max -1", _G + ["--template", "title", "--title", "Hi", "--emoji-max", "-1"]),
    ("title --text-render drawtext", _G + ["--template", "title", "--title", "Hi", "--text-render", "drawtext"]),
    ("title --text-render ass", _G + ["--template", "title", "--title", "Hi", "--text-render", "ass"]),
    ("title and subtitle --text-render ass", _G + ["--template", "title", "--title", "Hi", "--subtitle", "there", "--text-render", "ass"]),
    ("title, wrapped, --text-render ass", _G + ["--template", "title", "--title", _LONG, "--subtitle", _LONG, "--text-render", "ass"]),
    ("title, braces and backslashes, --text-render ass", _G + ["--template", "title", "--title", "a {b} \\N c \\", "--text-render", "ass"]),
    ("title --text-render ass --write-ass", _G + ["--template", "title", "--title", "Hi", "--text-render", "ass", "--write-ass", "OUT.ass"]),
    ("title --text-render ass --write-ass onto the output", _G + ["--template", "title", "--title", "Hi", "--text-render", "ass", "--write-ass", "OUT.mp4"]),
    ("title --text-render ass --write-ass onto the input", _G + ["--template", "title", "--title", "Hi", "--text-render", "ass", "--write-ass", "sdr.mp4"]),
    ("title --text-render ass, a dry run", _G + ["--template", "title", "--title", "Hi", "--text-render", "ass", "--dry-run"]),
    ("title --text-render ass --emoji-max -1", _G + ["--template", "title", "--title", "Hi", "--text-render", "ass", "--emoji-max", "-1"]),
    ("title --text-render ass --font-file", _G + ["--template", "title", "--title", "Hi", "COPY:font.ttf", "--font-file", "font.ttf", "--text-render", "ass"]),
    ("title --text-render ass --brand", _G + ["--template", "title", "--title", "Hi", _BRAND, "--brand", "brand.json", "--text-render", "ass"]),
    ("lower-third --text-render ass", _G + ["--template", "lower-third", "--name", "Ada Lovelace", "--title", "Analyst", "--text-render", "ass"]),
    ("lower-third --text-render ass in a short window", _G + ["--template", "lower-third", "--name", "Ada", "--start", "0.2", "--end", "0.6", "--text-render", "ass"]),
    ("chapter --text-render ass", _G + ["--template", "chapter", "--title", "Part 2 - Setup", "--text-render", "ass"]),
    ("bug top-left --text-render ass", _G + ["--template", "bug", "--title", "LIVE", "--position", "top-left", "--text-render", "ass"]),
    ("sticker bottom-left --text-render ass", _G + ["--template", "sticker", "--text", "NEW", "--position", "bottom-left", "--text-render", "ass"]),
    ("sticker --text-render ass", _G + ["--template", "sticker", "--text", "NEW", "--text-render", "ass"]),
    ("hook --text-render ass", ["@vertical.mp4", "-o", "OUT.mp4", "--template", "hook", "--title", _LONG, "--text-render", "ass"]),
    ("meme --text-render ass", _G + ["--template", "meme", "--top", "when the render", "--bottom", "finally finishes", "--text-render", "ass"]),
    ("countdown --text-render ass", _G + ["--template", "countdown", "--from", "2", "--text-render", "ass"]),
    ("progress --text-render ass", _G + ["--template", "progress", "--text-render", "ass"]),
    ("title --alpha-codec without --keep-alpha", _G + ["--template", "title", "--title", "Hi", "--alpha-codec", "vp9"]),
    ("title, whitespace only", _G + ["--template", "title", "--title", "   "]),
    ("title with --name", _G + ["--template", "title", "--title", "Hi", "--name", "Ada"]),
    ("title with --duration", _G + ["--template", "title", "--title", "Hi", "--duration", "2"]),
    ("title with --position", _G + ["--template", "title", "--title", "Hi", "--position", "top-left"]),
    ("title, quotes and percent", _G + ["--template", "title", "--title", "it's 100% done: [a,b];c"]),
    ("chapter", _G + ["--template", "chapter", "--title", "Part 2 - Setup"]),
    ("chapter top-right", _G + ["--template", "chapter", "--title", "Part 2", "--position", "top-right"]),
    ("chapter --platform tiktok", ["@vertical.mp4", "-o", "OUT.mp4", "--template", "chapter", "--title", "Part 2", "--platform", "tiktok"]),
    ("chapter --platform podcast", _G + ["--template", "chapter", "--title", "Part 2", "--platform", "podcast"]),
    ("chapter --platform ig", _G + ["--template", "chapter", "--title", "Part 2", "--platform", "ig", "--margin", "4"]),
    ("chapter, a long title", _G + ["--template", "chapter", "--title", _LONG]),
    ("bug", _G + ["--template", "bug", "--title", "my_handle"]),
    ("bug bottom-left on BT.601", ["@bt601.mp4", "-o", "OUT.mp4", "--template", "bug", "--title", "LIVE", "--position", "bottom-left"]),
    ("progress", _G + ["--template", "progress"]),
    ("progress --start --end", _G + ["--template", "progress", "--start", "0.5", "--end", "1.5"]),
    ("progress on BT.601", ["@bt601.mp4", "-o", "OUT.mp4", "--template", "progress"]),
    ("progress on a 10-bit clip", ["@tenbit.mkv", "-o", "OUT.mkv", "--template", "progress", "NONDET"]),
    ("progress on an odd-sized clip", ["@odd.mkv", "-o", "OUT.mkv", "--template", "progress", "--primary", "00FF00"]),
    ("progress with --font-file missing", _G + ["--template", "progress", "--font-file", "nofont.ttf"]),
    ("countdown", _G + ["--template", "countdown", "--from", "3"]),
    ("countdown --from 0", _G + ["--template", "countdown", "--from", "0"]),
    ("countdown --from -1", _G + ["--template", "countdown", "--from", "-1"]),
    ("countdown --from 601", _G + ["--template", "countdown", "--from", "601"]),
    ("countdown --from 1e3", _G + ["--template", "countdown", "--from", "1e3"]),
    ("countdown --from 59 in a window", _G + ["--template", "countdown", "--from", "59", "--start", "0.2", "--end", "1.8"]),
    ("sticker", _G + ["--template", "sticker", "--text", "NEW"]),
    ("sticker bottom-left", _G + ["--template", "sticker", "--text", "NEW", "--position", "bottom-left"]),
    ("sticker --platform tiktok", ["@vertical.mp4", "-o", "OUT.mp4", "--template", "sticker", "--text", "NEW", "--platform", "tiktok"]),
    ("sticker without --text", _G + ["--template", "sticker", "--title", "NEW"]),
    ("hook", _G + ["--template", "hook", "--title", "How I cut this in one command", "--duration", "1"]),
    ("hook, a long title", ["@vertical.mp4", "-o", "OUT.mp4", "--template", "hook", "--title", _LONG]),
    ("hook --duration 0", _G + ["--template", "hook", "--title", "Hi", "--duration", "0"]),
    ("hook --duration -1", _G + ["--template", "hook", "--title", "Hi", "--duration", "-1"]),
    ("hook --duration nan", _G + ["--template", "hook", "--title", "Hi", "--duration", "nan"]),
    ("hook --duration 1e308", _G + ["--template", "hook", "--title", "Hi", "--duration", "1e308"]),
    ("hook --duration 1e6", _G + ["--template", "hook", "--title", "Hi", "--duration", "1e6"]),
    ("hook on BT.601", ["@bt601.mp4", "-o", "OUT.mp4", "--template", "hook", "--title", "Hi"]),
    ("meme", _G + ["--template", "meme", "--top", "when the render", "--bottom", "finally finishes"]),
    ("meme, bottom only", _G + ["--template", "meme", "--bottom", "finally"]),
    ("meme without lines", _G + ["--template", "meme"]),
    ("--start 0:00.5", _G + ["--template", "title", "--title", "Hi", "--start", "0:00.5"]),
    ("--start nan", _G + ["--template", "title", "--title", "Hi", "--start", "nan"]),
    ("--start -1", _G + ["--template", "title", "--title", "Hi", "--start", "-1"]),
    ("--start past the end", _G + ["--template", "title", "--title", "Hi", "--start", "5"]),
    ("--end before --start", _G + ["--template", "title", "--title", "Hi", "--start", "1", "--end", "0.5"]),
    ("--end 1e308", _G + ["--template", "title", "--title", "Hi", "--end", "1e308"]),
    ("countdown --end 1e300", _G + ["--template", "countdown", "--end", "1e300"]),
    ("--scale 0", _G + ["--template", "title", "--title", "Hi", "--scale", "0"]),
    ("--scale -1", _G + ["--template", "title", "--title", "Hi", "--scale", "-1"]),
    ("--scale nan", _G + ["--template", "title", "--title", "Hi", "--scale", "nan"]),
    ("--scale 1e9", _G + ["--template", "title", "--title", "Hi", "--scale", "1e9"]),
    ("--scale 0.1", _G + ["--template", "bug", "--title", "Hi", "--scale", "0.1"]),
    ("--margin -1", _G + ["--template", "bug", "--title", "Hi", "--margin", "-1"]),
    ("--margin 99999", _G + ["--template", "bug", "--title", "Hi", "--margin", "99999"]),
    ("a frame under 64 px", ["@tiny.mp4", "-o", "OUT.mp4", "--template", "title", "--title", "Hi"]),
    ("a still", ["@still.png", "-o", "OUT.png", "--template", "title", "--title", "Hi"]),
    ("an RGBA still", ["@rgba.png", "-o", "OUT.png", "--template", "bug", "--title", "Hi"]),
    ("an RGBA still, --drop-alpha", ["@rgba.png", "-o", "OUT.png", "--template", "bug", "--title", "Hi", "--drop-alpha"]),
    ("an RGBA still into MP4", ["@rgba.png", "-o", "OUT.mp4", "--template", "bug", "--title", "Hi"]),
    ("a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--template", "title", "--title", "Hi", "--dry-run"]),
    ("no --template", _G + ["--title", "Hi"]),
    ("--template bogus", _G + ["--template", "bogus"]),
    ("--templ shortened", _G + ["--templ", "title", "--title", "Hi"]),
]

# overlay composites an image, a line of text or a second video: what every writing tool is
# asked (with a line of text), then each layer kind, its options and their edge values
_O = ["@sdr.mp4", "-o", "OUT.mp4"]
_OBRAND = 'WRITE:brand.json={"logo": "still.png", "logo_position": "bottom-left", "logo_scale": 64, "logo_opacity": 0.5, "safe_margin": 10}'
OVERLAY_CASES = [
    ("--text", _O + ["--text", "Episode 12"]),
    ("--text --position bottom --font-size 30 --start --end --fade", _O + ["--text", "Episode 12", "--position", "bottom", "--font-size",
                                                                           "30", "--start", "0.5", "--end", "1.5", "--fade", "0.3"]),
    ("--text at every named position", _O + ["--text", "Hi", "--position", "center"]),
    ("--text --position left", _O + ["--text", "Hi", "--position", "left"]),
    ("--text --position 10,20", _O + ["--text", "Hi", "--position", "10,20"]),
    ("--text --position -10,-20", _O + ["--text", "Hi", "--position", "-10,-20"]),
    ("--text --position bogus", _O + ["--text", "Hi", "--position", "bogus"]),
    ("--text --position 1,2,3", _O + ["--text", "Hi", "--position", "1,2,3"]),
    ("--text --position 300,0, no room", _O + ["--text", "A long line here", "--position", "300,0"]),
    ("--text wrapped", _O + ["--text", "The quick brown fox jumps over the lazy dog and runs off", "--font-size", "30"]),
    ("--text wrapped and too tall", _O + ["--text", "The quick brown fox jumps over the lazy dog and runs off " * 4, "--font-size", "60"]),
    ("--text --box --opacity 0.5", _O + ["--text", "Hi", "--box", "--opacity", "0.5"]),
    ("--text --box-color red@0.3 --font-color yellow", _O + ["--text", "Hi", "--box", "--box-color", "red@0.3", "--font-color", "yellow"]),
    ("--text --border 0", _O + ["--text", "Hi", "--border", "0"]),
    ("--text --border -1", _O + ["--text", "Hi", "--border", "-1"]),
    ("--text --border-color 0x00ff00", _O + ["--text", "Hi", "--border-color", "0x00ff00"]),
    ("--text --font-color bad", _O + ["--text", "Hi", "--font-color", "no;color"]),
    ("--text --font-size 0", _O + ["--text", "Hi", "--font-size", "0"]),
    ("--text --font-size 2001", _O + ["--text", "Hi", "--font-size", "2001"]),
    ("--text --font-size 1", _O + ["--text", "Hi", "--font-size", "1"]),
    ("--text --fade 0.5 without --start", _O + ["--text", "Hi", "--fade", "0.5"]),
    ("--text --fade longer than the window", _O + ["--text", "Hi", "--start", "0.5", "--end", "0.7", "--fade", "1"]),
    ("--text --fade -1", _O + ["--text", "Hi", "--fade", "-1"]),
    ("--text --fade nan", _O + ["--text", "Hi", "--fade", "nan"]),
    ("--text --end only", _O + ["--text", "Hi", "--end", "1"]),
    ("--text, quotes and percent", _O + ["--text", "it's 100% done: [a,b];c\\d"]),
    ("--text blank", _O + ["--text", "   "]),
    ("--text with --scale", _O + ["--text", "Hi", "--scale", "100"]),
    # NONDET: the face fontconfig substitutes, as graphics' case of the same family (its drawn glyphs
    # varied between runs of the reference)
    ("--text --font not installed", _O + ["--text", "Hi", "--font", "Nonexistent Family", "NONDET"]),
    ("--text --font-file", _O + ["--text", "Hi", "COPY:font.ttf", "--font-file", "font.ttf"]),
    ("--text --font-file not a font", _O + ["--text", "Hi", "WRITE:fake.ttf=hello", "--font-file", "fake.ttf"]),
    ("--text --emoji none", _O + ["--text", "Hi", "--emoji", "none"]),
    ("--text on BT.601", ["@bt601.mp4", "-o", "OUT.mp4", "--text", "Hi", "--font-color", "red"]),
    ("--text on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--text", "Hi", "--font-color", "red", "NONDET"]),
    ("--text --platform tiktok", ["@vertical.mp4", "-o", "OUT.mp4", "--text", "Hi", "--platform", "tiktok", "--position", "top-left"]),
    ("--text --platform tiktok --margin 4", ["@vertical.mp4", "-o", "OUT.mp4", "--text", "Hi", "--platform", "tiktok", "--margin", "4"]),
    ("--text --platform podcast", _O + ["--text", "Hi", "--platform", "podcast"]),
    ("--text --brand", _O + ["--text", "Hi", _OBRAND, "COPY:still.png", "--brand", "brand.json"]),
    ("--font without --text", _O + ["--image", "@still.png", "--font-size", "30"]),
    ("--image", _O + ["--image", "@rgba.png"]),
    ("--image --scale --opacity --fade --start --end", _O + ["--image", "@rgba.png", "--scale", "61", "--opacity", "0.7", "--fade", "0.4",
                                                             "--start", "0.3", "--end", "1.5"]),
    ("--image --scale-percent 33.3", _O + ["--image", "@still.png", "--scale-percent", "33.3"]),
    ("--image --scale-percent -5", _O + ["--image", "@still.png", "--scale-percent", "-5"]),
    ("--image --scale-percent 0", _O + ["--image", "@still.png", "--scale-percent", "0"]),
    ("--image --scale-percent 1e7", _O + ["--image", "@still.png", "--scale-percent", "1e7"]),
    ("--image --scale 0", _O + ["--image", "@still.png", "--scale", "0"]),
    ("--image --scale -1", _O + ["--image", "@still.png", "--scale", "-1"]),
    ("--image --scale 99999999", _O + ["--image", "@still.png", "--scale", "99999999"]),
    ("--image --position 11,13", _O + ["--image", "@rgba.png", "--position", "11,13"]),
    ("--image --position -11,-13", _O + ["--image", "@rgba.png", "--position", "-11,-13"]),
    ("--image --position center, odd", _O + ["--image", "@oddstill.png", "--position", "center"]),
    ("--image --position bottom-right --margin 0", _O + ["--image", "@gray.png", "--position", "bottom-right", "--margin", "0"]),
    ("--image --margin -5", _O + ["--image", "@gray.png", "--margin", "-5"]),
    ("--image of non-square pixels", _O + ["--image", "@sarstill.png"]),
    ("--image on non-square pixels", ["@sar.mp4", "-o", "OUT.mp4", "--image", "@still.png", "--scale", "100"]),
    ("--image on a rotated clip", ["@rotated.mp4", "-o", "OUT.mp4", "--image", "@still.png", "--scale", "100"]),
    ("--image on a 10-bit clip", ["@tenbit.mkv", "-o", "OUT.mkv", "--image", "@still.png", "--scale", "100", "NONDET"]),
    ("--image on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--image", "@still.png", "--scale", "100", "NONDET"]),
    ("--image on BT.601", ["@bt601.mp4", "-o", "OUT.mp4", "--image", "@still.png", "--scale", "100"]),
    ("--image on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--image", "@still.png", "--scale", "100"]),
    ("--image on a still", ["@still.png", "-o", "OUT.png", "--image", "@rgba.png"]),
    ("--image on full range", ["@fullrange.mp4", "-o", "OUT.mp4", "--image", "@still.png", "--scale", "100"]),
    ("--image a % name", _O + ["--image", "@pct%d.png"]),
    ("--image a video", _O + ["--image", "@noaudio.mp4"]),
    ("--image missing", _O + ["--image", "nothere.png"]),
    ("--image --chromakey", _O + ["--image", "@still.png", "--chromakey", "green"]),
    ("--image --chromakey-blend", _O + ["--image", "@still.png", "--chromakey-blend", "0.3"]),
    ("--image --place", _O + ["--image", "@still.png", "--place", "0-1@0"]),
    ("--image and --text", _O + ["--image", "@still.png", "--text", "Hi"]),
    ("--logo", _O + [_OBRAND, "COPY:still.png", "--brand", "brand.json", "--logo"]),
    ("--logo --position top-left --opacity 0.3", _O + [_OBRAND, "COPY:still.png", "--brand", "brand.json", "--logo", "--position",
                                                       "top-left", "--opacity", "0.3"]),
    ("--logo without a brand logo", _O + ['WRITE:b.json={"safe_margin": 3}', "--brand", "b.json", "--logo"]),
    ("--logo without --brand", _O + ["--logo"]),
    ("--video", _O + ["--video", "@vertical.mp4", "--scale", "80"]),
    ("--video --position bottom-left --opacity 0.5", _O + ["--video", "@noaudio.mp4", "--scale", "100", "--position", "bottom-left",
                                                           "--opacity", "0.5"]),
    ("--video --start --end", _O + ["--video", "@noaudio.mp4", "--scale", "100", "--start", "0.5", "--end", "1.5"]),
    ("--video --scale-percent 25", _O + ["--video", "@noaudio.mp4", "--scale-percent", "25"]),
    ("--video --position 11,13", _O + ["--video", "@noaudio.mp4", "--scale", "100", "--position", "11,13"]),
    ("--video --chromakey", _O + ["--video", "@noaudio.mp4", "--scale", "100", "--chromakey", "0x00ff00", "--chromakey-similarity", "0.3"]),
    ("--video --chromakey-similarity 0", _O + ["--video", "@noaudio.mp4", "--chromakey", "green", "--chromakey-similarity", "0"]),
    ("--video --chromakey-similarity 2", _O + ["--video", "@noaudio.mp4", "--chromakey", "green", "--chromakey-similarity", "2"]),
    ("--video --chromakey bad", _O + ["--video", "@noaudio.mp4", "--chromakey", "x;y"]),
    ("--video --fade", _O + ["--video", "@noaudio.mp4", "--fade", "0.5"]),
    ("--video --place", _O + ["--video", "@noaudio.mp4", "--scale", "100", "--position", "0,0", "--margin", "0", "--place", "0-0.5@0.2",
                              "--place", "1-1.5@1"]),
    ("--video --place overlapping", _O + ["--video", "@noaudio.mp4", "--place", "0-1@0.2", "--place", "0-1@0.5"]),
    ("--video --place backwards", _O + ["--video", "@noaudio.mp4", "--place", "1-0.5@0"]),
    ("--video --place past the layer", _O + ["--video", "@noaudio.mp4", "--place", "0-5@0"]),
    ("--video --place starting past the layer", _O + ["--video", "@noaudio.mp4", "--place", "3-4@0"]),
    ("--video --place after the main", _O + ["--video", "@noaudio.mp4", "--place", "0-0.5@3"]),
    ("--video --place bad", _O + ["--video", "@noaudio.mp4", "--place", "a to b"]),
    ("--video --place with spaces and fps", _O + ["--video", "@noaudio.mp4", "--scale", "100", "--place", " 00:00:00:03@30-0.5@0.5 "]),
    ("--video --place with --start", _O + ["--video", "@noaudio.mp4", "--place", "0-0.5@0", "--start", "0.5"]),
    ("--video with sound", _O + ["--video", "@sdr.mp4", "--scale", "100"]),
    ("--video an RGB layer", _O + ["--video", "@rgb.mov", "--scale", "100"]),
    ("--video an RGBA layer", _O + ["--video", "@rgba.mov"]),
    ("--video a VP9 layer with alpha", _O + ["--video", "@alpha.webm"]),
    ("--video a BT.601 layer", _O + ["--video", "@bt601.mp4", "--scale", "100"]),
    ("--video over BT.601", ["@bt601.mp4", "-o", "OUT.mp4", "--video", "@noaudio.mp4", "--scale", "100"]),
    ("--video over a 10-bit clip", ["@tenbit.mkv", "-o", "OUT.mkv", "--video", "@tenbit.mkv", "--scale", "100", "--position", "11,11",
                                    "NONDET"]),
    ("--video over HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--video", "@noaudio.mp4", "--scale", "100", "NONDET"]),
    ("--video of non-square pixels", _O + ["--video", "@sar.mp4", "--scale", "100"]),
    ("--video a still", _O + ["--video", "@still.png"]),
    ("--video missing", _O + ["--video", "nothere.mp4"]),
    ("--video a sound file", _O + ["--video", "@tone.wav"]),
    ("--place without --video", _O + ["--text", "Hi", "--place", "0-1@0"]),
    ("--chromakey without --video", _O + ["--text", "Hi", "--chromakey", "green"]),
    ("nothing to draw", _O),
    ("--start past the end", _O + ["--text", "Hi", "--start", "9"]),
    ("--end before --start", _O + ["--text", "Hi", "--start", "1", "--end", "0.5"]),
    ("--start nan", _O + ["--text", "Hi", "--start", "nan"]),
    ("--end 1e308", _O + ["--text", "Hi", "--end", "1e308"]),
    ("--end 1e308 on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--text", "Hi", "--end", "1e308"]),
    ("--opacity 1.5", _O + ["--text", "Hi", "--opacity", "1.5"]),
    ("--opacity 0", _O + ["--image", "@still.png", "--opacity", "0"]),
    ("--alpha-mode without --keep-alpha", _O + ["--text", "Hi", "--alpha-mode", "straight"]),
    ("an RGBA main", ["@rgba.png", "-o", "OUT.png", "--text", "Hi"]),
    ("an RGBA main, --drop-alpha", ["@rgba.png", "-o", "OUT.png", "--text", "Hi", "--drop-alpha"]),
    ("an RGBA main into MP4", ["@rgba.png", "-o", "OUT.mp4", "--image", "@still.png", "--scale", "40"]),
    ("a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--image", "@still.png", "--dry-run"]),
    ("a dry run of a missing input, --platform", ["MISSING.mp4", "-o", "OUT.mp4", "--text", "Hi", "--platform", "tiktok", "--dry-run"]),
    ("--ima shortened", _O + ["--ima", "@still.png"]),
]

# caption burns or muxes subtitles: what every writing tool is asked (with a two-cue --text file),
# then each subtitle source (SRT, WebVTT, ASS, a cue file), the layout, the style, the generated
# ASS (--animate, --karaoke) and --mode mux, with their options' edge values
_K = ["@sdr.mp4", "-o", "OUT.mp4"]
_SRT = ("WRITE:a.srt=1\n00:00:00,000 --> 00:00:00,900\nHello <i>world</i>, a line long enough that it has to be wrapped on a small frame\n\n"
        "2\n00:00:01,000 --> 00:00:01,700\n<b>Second</b> {curly} cue\n")
_PLAIN = "WRITE:p.srt=1\n00:00:00,000 --> 00:00:00,900\nHello world\n\n2\n00:00:01,000 --> 00:00:01,700\nSecond cue\n"
_VTT = ("WRITE:b.vtt=WEBVTT\n\n00:00.000 --> 00:00.900 align:start\nhel<00:00:00.500><c> lo</c> there\n\nNOTE skip\n\n"
        "00:01.000 --> 00:01.800\n<v Bob>Second</v>\n")
_ASS_HEAD = ("[Script Info]\nScriptType: v4.00+\nPlayResX: 320\nPlayResY: 240\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, "
             "PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, "
             "Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,DejaVu Sans,20,"
             "&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,0,2,10,10,10,1\n\n[Events]\n"
             "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n")
_ASS = ("WRITE:c.ass=" + _ASS_HEAD + "Dialogue: 0,0:00:00.00,0:00:00.90,Default,,0,0,0,,{\\an8}Hello ASS\n"
        "Dialogue: 0,0:00:01.00,bad,Default,,0,0,0,,Broken\nDialogue: 0,0:00:01.20,0:00:01.90,Default,,0,0,0,,Second\\Nline\n")
_WORDS = 'WRITE:p.json={"segments": [{"words": [{"word": "Hello", "start": 0.1, "end": 0.4}, {"word": "world", "start": "0.5", "end": 0.8}]}]}'
_CB = 'WRITE:brand.json={"colors": {"primary": "C03028", "text": "EEEEEE"}, "caption": {"size": 30, "box": true, "karaoke": true}, "font_file": "font.ttf"}'
CAPTION_CASES = [
    ("--srt", _K + [_SRT, "--srt", "a.srt"]),
    ("--srt without a change", _K + [_PLAIN, "--srt", "p.srt", "--min-duration", "0"]),
    ("--srt a WebVTT file", _K + [_VTT, "--srt", "b.vtt"]),
    ("--srt a timing without hours", _K + ["WRITE:h.srt=1\n00:00,000 --> 00:01,000\nHi\n", "--srt", "h.srt"]),
    ("--srt a timing in full-width digits", _K + ["WRITE:h.srt=1\n\uff10:00:00,000 --> 00:00:01,000\nHi\n", "--srt", "h.srt"]),
    ("--srt cues without blank lines", _K + ["WRITE:h.srt=1\n00:00:00,000 --> 00:00:00,500\nOne\n2\n00:00:00,500 --> 00:00:01,000\nTwo\n",
                                            "--srt", "h.srt"]),
    ("--srt an unreadable timing", _K + ["WRITE:h.srt=1\n00:00:00,000 --> soon\nHi\n", "--srt", "h.srt"]),
    ("--srt with no cues", _K + ["WRITE:h.srt=just text\n", "--srt", "h.srt"]),
    ("--srt only blank cues", _K + ["WRITE:h.srt=1\n00:00:00,000 --> 00:00:01,000\n<i></i>\n", "--srt", "h.srt"]),
    ("--srt every cue after the end", _K + ["WRITE:h.srt=1\n00:00:05,000 --> 00:00:06,000\nLate\n", "--srt", "h.srt"]),
    ("--srt some cues after the end", _K + ["WRITE:h.srt=1\n00:00:00,000 --> 00:00:01,000\nIn\n\n2\n00:00:05,000 --> 00:00:06,000\nLate\n",
                                           "--srt", "h.srt"]),
    ("--srt missing", _K + ["--srt", "nothere.srt"]),
    ("--srt a folder", _K + ["--srt", "ADIR"]),
    ("--srt FILE:LANG on a burn", _K + [_PLAIN, "--srt", "p.srt:en"]),
    ("--srt a bad language suffix", _K + [_PLAIN, "--srt", "p.srt:english"]),
    ("--srt twice on a burn", _K + [_PLAIN, _SRT, "--srt", "p.srt", "--srt", "a.srt"]),
    ("--ass", _K + [_ASS, "--ass", "c.ass"]),
    ("--ass --offset", _K + [_ASS, "--ass", "c.ass", "--offset", "0.3"]),
    ("--ass --offset, a dry run", _K + [_ASS, "--ass", "c.ass", "--offset", "-0.2", "--dry-run"]),
    ("--ass --animate", _K + [_ASS, "--ass", "c.ass", "--animate", "pop"]),
    ("--ass --karaoke", _K + [_ASS, "--ass", "c.ass", "--karaoke"]),
    ("--ass --fit-size-scope cue", _K + [_ASS, "--ass", "c.ass", "--fit-size-scope", "cue"]),
    ("--ass without dialogue", _K + ["WRITE:c.ass=" + _ASS_HEAD, "--ass", "c.ass"]),
    ("--ass missing", _K + ["--ass", "nothere.ass"]),
    ("--ass with --fonts-dir", _K + [_ASS, "--ass", "c.ass", "COPY:font.ttf", "--fonts-dir", "."]),
    ("--text", _K + ["WRITE:t.txt=0:00-0:01 Hello there\n00:00:01.000 --> 00:00:01.800 Two | lines\n\nAuto timed", "--text", "t.txt"]),
    ("--text --auto-seconds --gap", _K + ["WRITE:t.txt=One\nTwo\nThree", "--text", "t.txt", "--auto-seconds", "0.5", "--gap", "0.1"]),
    ("--text --auto-seconds 0", _K + ["WRITE:t.txt=One", "--text", "t.txt", "--auto-seconds", "0"]),
    ("--text --auto-seconds -1", _K + ["WRITE:t.txt=One", "--text", "t.txt", "--auto-seconds", "-1"]),
    ("--text --auto-seconds nan", _K + ["WRITE:t.txt=One", "--text", "t.txt", "--auto-seconds", "nan"]),
    ("--text --auto-seconds 1e9", _K + ["WRITE:t.txt=One", "--text", "t.txt", "--auto-seconds", "1e9"]),
    ("--text --gap -1", _K + ["WRITE:t.txt=One\nTwo", "--text", "t.txt", "--gap", "-1"]),
    ("--text --gap 1e7", _K + ["WRITE:t.txt=One\nTwo", "--text", "t.txt", "--gap", "1e7"]),
    ("--text SMPTE times at the input's rate", _K + ["WRITE:t.txt=00:00:00:15 --> 00:00:01:00 SMPTE cue", "--text", "t.txt"]),
    ("--text SMPTE times --fps 25", _K + ["WRITE:t.txt=00:00:00:15 --> 00:00:01:00 SMPTE cue", "--text", "t.txt", "--fps", "25"]),
    ("--text SMPTE times --fps 0", _K + ["WRITE:t.txt=00:00:00:15 --> 00:00:01:00 SMPTE cue", "--text", "t.txt", "--fps", "0"]),
    ("--text SMPTE times --fps -1", _K + ["WRITE:t.txt=00:00:00:15 --> 00:00:01:00 SMPTE cue", "--text", "t.txt", "--fps", "-1"]),
    ("--text SMPTE times --fps nan", _K + ["WRITE:t.txt=00:00:00:15 --> 00:00:01:00 SMPTE cue", "--text", "t.txt", "--fps", "nan"]),
    ("--text drop-frame at 30 fps", _K + ["WRITE:t.txt=00:00:00;02 --> 00:00:01;00 Drop", "--text", "t.txt"]),
    ("--text drop-frame @29.97", _K + ["WRITE:t.txt=00:00:00;02@29.97 --> 00:00:01;00@29.97 Drop", "--text", "t.txt"]),
    ("--text drop-frame malformed", _K + ["WRITE:t.txt=00:00:00;0x --> 00:00:01;00 Drop", "--text", "t.txt"]),
    ("--text a minute of 60", _K + ["WRITE:t.txt=0:60-1:10 Hey", "--text", "t.txt"]),
    ("--text a broken time", _K + ["WRITE:t.txt=00:00:00.15.999-1 Hey", "--text", "t.txt"]),
    ("--text an end before its start", _K + ["WRITE:t.txt=1-0.5 Back", "--text", "t.txt"]),
    ("--text 'to' as a word and as a separator", _K + ["WRITE:t.txt=3 to 5 apples\n0:01 to 0:01.5 Hi", "--text", "t.txt"]),
    ("--text a WebVTT file", _K + ["WRITE:t.txt=WEBVTT\n\n00:01.000 --> 00:02.000\nhi", "--text", "t.txt"]),
    ("--text an SRT file", _K + ["WRITE:t.txt=1\n00:00:00,000 --> 00:00:01,000\nhi", "--text", "t.txt"]),
    ("--text a short timing line", _K + ["WRITE:t.txt=00:01.000 --> 00:02.000\nhi", "--text", "t.txt"]),
    ("--text an ASS file", _K + ["WRITE:t.txt=[Script Info]\nx", "--text", "t.txt"]),
    ("--text a JSON document", _K + ['WRITE:t.txt=[{"a": 1}]', "--text", "t.txt"]),
    ("--text empty", _K + ["WRITE:t.txt=\n\n", "--text", "t.txt"]),
    ("--text with braces", _K + ["WRITE:t.txt=0-1 Use {curly} braces \\\\N here", "--text", "t.txt"]),
    ("--text --write-srt", _K + ["WRITE:t.txt=0-1 Hi", "--text", "t.txt", "--write-srt", "mine.srt"]),
    ("--text --write-srt over an input", _K + ["WRITE:t.txt=0-1 Hi", "--text", "t.txt", "--write-srt", "t.txt"]),
    ("--text --write-srt and --write-ass one file", _K + ["WRITE:t.txt=0-1 Hi", "--text", "t.txt", "--write-srt", "s.x",
                                                          "--write-ass", "s.x", "--animate", "fade"]),
    ("--text with no input", ["WRITE:t.txt=0-1 Hi\n1-2 There", "--text", "t.txt", "NOJSON"]),
    ("--text with no input --platform tiktok", ["WRITE:t.txt=0-1 Hi there, a long caption for a narrow frame", "--text", "t.txt",
                                                 "--platform", "tiktok"]),
    ("--text with no input, a dry run", ["WRITE:t.txt=0-1 Hi", "--text", "t.txt", "--dry-run"]),
    ("--srt with no input", [_PLAIN, "--srt", "p.srt"]),
    ("no subtitle source", _K),
    ("--offset 0.5", _K + [_PLAIN, "--srt", "p.srt", "--offset", "0.5"]),
    ("--offset -0:00:01", _K + [_PLAIN, "--srt", "p.srt", "--offset", "-0:00:01"]),
    ("--offset=-0.5", _K + [_PLAIN, "--srt", "p.srt", "--offset=-0.5"]),
    ("--offset -", _K + [_PLAIN, "--srt", "p.srt", "--offset=-"]),
    ("--offset bogus", _K + [_PLAIN, "--srt", "p.srt", "--offset", "soon"]),
    ("--offset nan", _K + [_PLAIN, "--srt", "p.srt", "--offset", "nan"]),
    ("--offset 99", _K + [_PLAIN, "--srt", "p.srt", "--offset", "99"]),
    ("--offset -99 with --text", _K + ["WRITE:t.txt=0-1 Hi", "--text", "t.txt", "--offset", "-99"]),
    ("--offset 1e308", _K + [_PLAIN, "--srt", "p.srt", "--offset", "1e308"]),
    ("--max-lines 1", _K + [_SRT, "--srt", "a.srt", "--max-lines", "1", "--size", "30"]),
    ("--max-lines 0", _K + [_SRT, "--srt", "a.srt", "--max-lines", "0"]),
    ("--max-lines -1", _K + [_SRT, "--srt", "a.srt", "--max-lines", "-1"]),
    ("--max-lines 99999999", _K + [_SRT, "--srt", "a.srt", "--max-lines", "99999999"]),
    ("--min-duration 0", _K + [_PLAIN, "--srt", "p.srt", "--min-duration", "0"]),
    ("--min-duration 1e5", _K + [_PLAIN, "--srt", "p.srt", "--min-duration", "1e5"]),
    ("--min-duration -1", _K + [_PLAIN, "--srt", "p.srt", "--min-duration", "-1"]),
    ("--min-duration nan", _K + [_PLAIN, "--srt", "p.srt", "--min-duration", "nan"]),
    ("--wrap measured", _K + [_SRT, "--srt", "a.srt", "--wrap", "measured"]),
    ("--size 40", _K + [_SRT, "--srt", "a.srt", "--size", "40"]),
    ("--size 1", _K + [_SRT, "--srt", "a.srt", "--size", "1"]),
    ("--size 0", _K + [_SRT, "--srt", "a.srt", "--size", "0"]),
    ("--size -1", _K + [_SRT, "--srt", "a.srt", "--size", "-1"]),
    ("--size 2001", _K + [_SRT, "--srt", "a.srt", "--size", "2001"]),
    ("--font-size 2000", _K + [_PLAIN, "--srt", "p.srt", "--font-size", "2000"]),
    ("--fit-size on --size 60", _K + [_SRT, "--srt", "a.srt", "--fit-size", "on", "--size", "60"]),
    ("--fit-size off", _K + [_SRT, "--srt", "a.srt", "--fit-size", "off"]),
    ("--fit-size on --min-size 20", _K + [_SRT, "--srt", "a.srt", "--fit-size", "on", "--size", "60", "--min-size", "20"]),
    ("--min-size 0", _K + [_SRT, "--srt", "a.srt", "--min-size", "0"]),
    ("--min-size above --size", _K + [_SRT, "--srt", "a.srt", "--min-size", "30"]),
    ("--fit-size-scope cue on the SRT burn", _K + [_SRT, "--srt", "a.srt", "--fit-size-scope", "cue"]),
    ("--fit-size-scope cue --animate fade", _K + [_SRT, "--srt", "a.srt", "--fit-size-scope", "cue", "--fit-size", "on", "--size", "60",
                                                  "--animate", "fade"]),
    ("--color --outline-color --outline --shadow", _K + [_PLAIN, "--srt", "p.srt", "--color", "#ff0000", "--outline-color", "0x00ff00",
                                                         "--outline", "3", "--shadow", "1.5"]),
    ("--color red", _K + [_PLAIN, "--srt", "p.srt", "--color", "red"]),
    ("--outline 0", _K + [_PLAIN, "--srt", "p.srt", "--outline", "0"]),
    ("--outline -1", _K + [_PLAIN, "--srt", "p.srt", "--outline", "-1"]),
    ("--outline nan", _K + [_PLAIN, "--srt", "p.srt", "--outline", "nan"]),
    ("--shadow 1e7", _K + [_PLAIN, "--srt", "p.srt", "--shadow", "1e7"]),
    ("--bold --box", _K + [_PLAIN, "--srt", "p.srt", "--bold", "--box"]),
    ("--position top", _K + [_PLAIN, "--srt", "p.srt", "--position", "top"]),
    ("--position center", _K + [_PLAIN, "--srt", "p.srt", "--position", "center"]),
    ("--position top-right", _K + [_PLAIN, "--srt", "p.srt", "--position", "top-right"]),
    ("--position bottom-left", _K + [_PLAIN, "--srt", "p.srt", "--position", "bottom-left"]),
    ("--position bogus", _K + [_PLAIN, "--srt", "p.srt", "--position", "middle"]),
    ("--margin 0", _K + [_PLAIN, "--srt", "p.srt", "--margin", "0"]),
    ("--margin -1", _K + [_PLAIN, "--srt", "p.srt", "--margin", "-1"]),
    ("--margin 99999", _K + [_PLAIN, "--srt", "p.srt", "--margin", "99999"]),
    ("--platform tiktok", ["@vertical.mp4", "-o", "OUT.mp4", _SRT, "--srt", "a.srt", "--platform", "tiktok"]),
    ("--platform tiktok --animate pop --position top", ["@vertical.mp4", "-o", "OUT.mp4", _SRT, "--srt", "a.srt", "--platform", "tiktok",
                                                        "--animate", "pop", "--position", "top"]),
    ("--platform youtube-shorts --margin 10", ["@vertical.mp4", "-o", "OUT.mp4", _PLAIN, "--srt", "p.srt", "--platform", "youtube-shorts",
                                               "--margin", "10"]),
    ("--platform podcast", _K + [_PLAIN, "--srt", "p.srt", "--platform", "podcast"]),
    ("--font a family that is not installed", _K + [_PLAIN, "--srt", "p.srt", "--font", "Nonexistent Family", "NONDET"]),
    ("--font with commas and colons", _K + [_PLAIN, "--srt", "p.srt", "--font", "DejaVu, Sans:x"]),
    ("--fonts-dir with the face", _K + [_PLAIN, "--srt", "p.srt", "COPY:font.ttf", "--fonts-dir", ".", "--bold"]),
    ("--fonts-dir without the face", _K + [_PLAIN, "--srt", "p.srt", "COPY:font.ttf", "--fonts-dir", ".", "--font", "Other"]),
    ("--fonts-dir in another style", _K + [_PLAIN, "--srt", "p.srt", "COPY:font.ttf", "--fonts-dir", "."]),
    ("--brand", _K + [_PLAIN, "--srt", "p.srt", "COPY:font.ttf", _CB, "--brand", "brand.json"]),
    ("--brand with --mode mux", ["@sdr.mp4", "-o", "OUT.mkv", _PLAIN, "--srt", "p.srt", "COPY:font.ttf", _CB, "--brand", "brand.json",
                                 "--mode", "mux"]),
    ("--brand with a font file that is not a font", _K + [_PLAIN, "--srt", "p.srt", "WRITE:font.ttf=hi", _CB, "--brand", "brand.json"]),
    ("--brand missing", _K + [_PLAIN, "--srt", "p.srt", "--brand", "nobrand.json"]),
    ("--brand caption style", _K + [_PLAIN, "--srt", "p.srt",
                                    'WRITE:b.json={"styles": {"caption": {"colour": "#112233", "position": "top", "animate": "slide", "bold": true}}, "lang": "en"}',
                                    "--brand", "b.json"]),
    ("--language en", _K + [_SRT, "--srt", "a.srt", "--language", "en"]),
    ("--lang pt_BR", _K + [_PLAIN, "--srt", "p.srt", "--lang", "pt_BR"]),
    ("--lang bogus", _K + [_PLAIN, "--srt", "p.srt", "--lang", "english"]),
    ("--emoji none --emoji-assets missing", _K + [_PLAIN, "--srt", "p.srt", "--emoji", "none", "--emoji-assets", "nodir"]),
    ("--emoji-scale 0", _K + [_PLAIN, "--srt", "p.srt", "--emoji-scale", "0"]),
    ("--emoji-max -1", _K + [_PLAIN, "--srt", "p.srt", "--emoji-max", "-1"]),
    ("--animate fade", _K + [_SRT, "--srt", "a.srt", "--animate", "fade"]),
    ("--animate pop", _K + [_SRT, "--srt", "a.srt", "--animate", "pop"]),
    ("--animate slide --position top-left", _K + [_SRT, "--srt", "a.srt", "--animate", "slide", "--position", "top-left"]),
    ("--animate none", _K + [_PLAIN, "--srt", "p.srt", "--animate", "none"]),
    ("--animate --write-ass", _K + [_PLAIN, "--srt", "p.srt", "--animate", "fade", "--write-ass", "mine.ass"]),
    ("--write-ass without --animate", _K + [_PLAIN, "--srt", "p.srt", "--write-ass", "mine.ass"]),
    ("--karaoke", _K + [_SRT, "--srt", "a.srt", "--karaoke"]),
    ("--karaoke --karaoke-timing even", _K + [_SRT, "--srt", "a.srt", "--karaoke", "--karaoke-timing", "even"]),
    ("--karaoke with word timings", _K + [_PLAIN, _WORDS, "--srt", "p.srt", "--karaoke"]),
    ("--karaoke with word timings --offset", _K + [_PLAIN, _WORDS, "--srt", "p.srt", "--karaoke", "--offset", "0.2"]),
    ("--karaoke on a clip with no sound", ["@noaudio.mp4", "-o", "OUT.mp4", _SRT, "--srt", "a.srt", "--karaoke"]),
    ("--karaoke --karaoke-style word", _K + [_SRT, "--srt", "a.srt", "--karaoke", "--karaoke-style", "word", "--animate", "pop"]),
    ("--karaoke --karaoke-style word with word timings", _K + [_PLAIN, _WORDS, "--srt", "p.srt", "--karaoke", "--karaoke-style", "word",
                                                               "--animate", "slide", "--upcoming-color", "808080", "--karaoke-scale", "130"]),
    ("--karaoke --highlight-color", _K + [_PLAIN, "--srt", "p.srt", "--karaoke", "--highlight-color", "00FF00"]),
    ("--karaoke-scale 0", _K + [_PLAIN, "--srt", "p.srt", "--karaoke", "--karaoke-style", "word", "--karaoke-scale", "0"]),
    ("--karaoke-scale -5", _K + [_PLAIN, "--srt", "p.srt", "--karaoke", "--karaoke-style", "word", "--karaoke-scale", "-5"]),
    ("--karaoke-scale nan", _K + [_PLAIN, "--srt", "p.srt", "--karaoke", "--karaoke-style", "word", "--karaoke-scale", "nan"]),
    ("--karaoke-scale without word style", _K + [_PLAIN, "--srt", "p.srt", "--karaoke", "--karaoke-scale", "120"]),
    ("--highlight-color without --karaoke", _K + [_PLAIN, "--srt", "p.srt", "--highlight-color", "00FF00"]),
    ("--engine without --transcribe", _K + [_PLAIN, "--srt", "p.srt", "--engine", "auto"]),
    ("--default-track on a burn", _K + [_PLAIN, "--srt", "p.srt", "--default-track", "en"]),
    ("--mode mux into .mkv", ["@sdr.mp4", "-o", "OUT.mkv", _PLAIN, "--srt", "p.srt", "--mode", "mux"]),
    ("--mode mux into .mp4 --language", _K + [_PLAIN, "--srt", "p.srt", "--mode", "mux", "--language", "ja", "--track-title", "Nihongo"]),
    ("--mode mux, two tracks --default-track", ["@sdr.mp4", "-o", "OUT.mkv", _PLAIN, _VTT, "--srt", "p.srt:en", "--srt", "b.vtt:pt-BR",
                                                "--mode", "mux", "--default-track", "pt-BR", "--track-title", "English"]),
    ("--mode mux, two tracks into .mp4", _K + [_PLAIN, _VTT, "--srt", "p.srt:en", "--srt", "b.vtt:xx", "--mode", "mux"]),
    ("--mode mux --offset, two tracks", ["@sdr.mp4", "-o", "OUT.mkv", _PLAIN, _VTT, "--srt", "p.srt:en", "--srt", "b.vtt:fr", "--mode", "mux",
                                         "--offset", "0.3"]),
    ("--mode mux --offset past every cue", ["@sdr.mp4", "-o", "OUT.mkv", _PLAIN, "--srt", "p.srt", "--mode", "mux", "--offset", "-9"]),
    ("--mode mux, a duplicate language", ["@sdr.mp4", "-o", "OUT.mkv", _PLAIN, _VTT, "--srt", "p.srt:en", "--srt", "b.vtt:en", "--mode", "mux"]),
    ("--mode mux, a missing second track", ["@sdr.mp4", "-o", "OUT.mkv", _PLAIN, "--srt", "p.srt:en", "--srt", "no.srt:fr", "--mode", "mux"]),
    ("--mode mux --default-track not tagged", ["@sdr.mp4", "-o", "OUT.mkv", _PLAIN, "--srt", "p.srt:en", "--mode", "mux", "--default-track", "fr"]),
    ("--mode mux, too many titles", ["@sdr.mp4", "-o", "OUT.mkv", _PLAIN, "--srt", "p.srt", "--mode", "mux", "--track-title", "A",
                                     "--track-title", "B"]),
    ("--mode mux into .webm", ["@sdr.mp4", "-o", "OUT.webm", _PLAIN, "--srt", "p.srt", "--mode", "mux"]),
    ("--mode mux into .mov", ["@sdr.mp4", "-o", "OUT.mov", _PLAIN, "--srt", "p.srt", "--mode", "mux"]),
    ("--mode mux into .avi", ["@sdr.mp4", "-o", "OUT.avi", _PLAIN, "--srt", "p.srt", "--mode", "mux"]),
    ("--mode mux over a subtitle track", ["@subs.mp4", "-o", "OUT.mkv", _PLAIN, "--srt", "p.srt:fr", "--mode", "mux", "--default-track", "fr"]),
    ("--mode mux --text", ["@sdr.mp4", "-o", "OUT.mkv", "WRITE:t.txt=0-1 Hi\n1-1.5 There", "--text", "t.txt", "--mode", "mux"]),
    ("--mode mux --ass", ["@sdr.mp4", "-o", "OUT.mkv", _ASS, "--ass", "c.ass", "--mode", "mux"]),
    ("--mode mux --animate", ["@sdr.mp4", "-o", "OUT.mkv", _PLAIN, "--srt", "p.srt", "--mode", "mux", "--animate", "fade"]),
    ("--mode mux --max-lines", ["@sdr.mp4", "-o", "OUT.mkv", _PLAIN, "--srt", "p.srt", "--mode", "mux", "--max-lines", "3"]),
    ("--mode mux --wrap measured", ["@sdr.mp4", "-o", "OUT.mkv", _PLAIN, "--srt", "p.srt", "--mode", "mux", "--wrap", "measured"]),
    ("--mode mux --lang bogus", ["@sdr.mp4", "-o", "OUT.mkv", "WRITE:t.txt=0-1 Hi", "--text", "t.txt", "--mode", "mux", "--lang", "en_US"]),
    ("--mode mux, a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mkv", _PLAIN, "--srt", "p.srt", "--mode", "mux", "--dry-run"]),
    ("a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", _SRT, "--srt", "a.srt", "--dry-run"]),
    ("a dry run of a missing input --platform", ["MISSING.mp4", "-o", "OUT.mp4", _SRT, "--srt", "a.srt", "--platform", "reels", "--dry-run"]),
    ("a dry run of a missing input --animate", ["MISSING.mp4", "-o", "OUT.mp4", _SRT, "--srt", "a.srt", "--animate", "pop", "--dry-run"]),
    ("a dry run, an existing sidecar", _K + [_PLAIN, "WRITE:out.ass=old", "--srt", "p.srt", "--animate", "pop", "--dry-run", "--no-overwrite"]),
    ("an existing sidecar without --overwrite", _K + ["WRITE:t.txt=0-1 Hi", "WRITE:out.srt=old", "--text", "t.txt", "--no-overwrite"]),
    ("--audio-stream 1 --karaoke", ["@twoaudio.mp4", "-o", "OUT.mp4", _PLAIN, "--srt", "p.srt", "--audio-stream", "1", "--karaoke"]),
    ("a rotated clip --animate", ["@rotated.mp4", "-o", "OUT.mp4", _SRT, "--srt", "a.srt", "--animate", "slide"]),
    ("non-square pixels --animate", ["@sar.mp4", "-o", "OUT.mp4", _SRT, "--srt", "a.srt", "--animate", "fade"]),
    ("a VFR clip --karaoke", ["@vfr.mp4", "-o", "OUT.mp4", _SRT, "--srt", "a.srt", "--karaoke", "--karaoke-timing", "even"]),
    ("a BT.601 clip --karaoke", ["@bt601.mp4", "-o", "OUT.mp4", _SRT, "--srt", "a.srt", "--karaoke", "--karaoke-timing", "even"]),
    ("--off shortened", _K + [_PLAIN, "--srt", "p.srt", "--off", "0.2"]),
    ("--fit ambiguous", _K + [_PLAIN, "--srt", "p.srt", "--fit", "on"]),
    ("--la ambiguous", _K + [_PLAIN, "--srt", "p.srt", "--la", "en"]),
]

# grid takes several inputs: its own cases (small cells keep the encodes short)
_C = ["--cell-width", "160", "--cell-height", "90"]
GRID_CASES = [
    ("two clips", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("two clips, default cells", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"]),
    ("2x2", ["@sdr.mp4", "@noaudio.mp4", "@vertical.mp4", "@bt601.mp4", "--cols", "2", "--rows", "2", "-o", "OUT.mp4"] + _C),
    ("1x3", ["@sdr.mp4", "@noaudio.mp4", "@vertical.mp4", "--cols", "1", "--rows", "3", "-o", "OUT.mp4"] + _C),
    ("--pad", ["@sdr.mp4", "@vertical.mp4", "--cols", "2", "--rows", "1", "--pad", "-o", "OUT.mp4"] + _C),
    ("--audio-from 0", ["@sdr.mp4", "@vertical.mp4", "--cols", "2", "--rows", "1", "--audio-from", "0", "-o", "OUT.mp4"] + _C),
    ("--audio 1 --pad", ["@sdr.mp4", "@vertical.mp4", "--cols", "2", "--rows", "1", "--audio", "1", "--pad", "-o", "OUT.mp4"] + _C),
    ("--audio-from a sound longer than its picture", ["@longsound.mp4", "@sdr.mp4", "--cols", "2", "--rows", "1", "--audio-from", "0", "-o", "OUT.mp4"] + _C),
    ("--audio-from 2", ["@sdr.mp4", "@vertical.mp4", "--cols", "2", "--rows", "1", "--audio-from", "2", "-o", "OUT.mp4"] + _C),
    ("--audio-from -1", ["@sdr.mp4", "@vertical.mp4", "--cols", "2", "--rows", "1", "--audio-from", "-1", "-o", "OUT.mp4"] + _C),
    ("--audio-from a clip with no audio", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--audio-from", "1", "-o", "OUT.mp4"] + _C),
    ("--label none", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--label", "none", "-o", "OUT.mp4"] + _C),
    ("--label none, a non-ASCII name", ["@sdr.mp4", "@ラベル.mp4", "--cols", "2", "--rows", "1", "--label", "none", "-o", "OUT.mp4"] + _C),
    ("--label bogus", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--label", "bogus", "-o", "OUT.mp4"] + _C),
    ("a long label shortened", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--font-size", "40", "-o", "OUT.mp4"] + _C),
    ("--font-size 1000", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--font-size", "1000", "-o", "OUT.mp4"] + _C),
    ("--font-size 0", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--font-size", "0", "-o", "OUT.mp4"] + _C),
    ("--font-size -3", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--font-size", "-3", "-o", "OUT.mp4"] + _C),
    ("--font-color red", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--font-color", "red", "-o", "OUT.mp4"] + _C),
    ("--font-color bogus", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--font-color", "no;pe", "-o", "OUT.mp4"] + _C),
    ("--font a family not installed", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--font", "No Such Font Family", "-o", "OUT.mp4"] + _C),
    ("--font Sans", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--font", "Sans", "-o", "OUT.mp4"] + _C),
    ("--background red --gap 4", ["@sdr.mp4", "@vertical.mp4", "--cols", "2", "--rows", "1", "--background", "red", "--gap", "4", "-o", "OUT.mp4"] + _C),
    ("--pad-color 0x202020 --gap 2", ["@sdr.mp4", "@vertical.mp4", "@noaudio.mp4", "@sdr.mp4", "--cols", "2", "--rows", "2", "--pad-color", "0x202020", "--gap", "2", "-o", "OUT.mp4"] + _C),
    ("--background nosuch", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--background", "nosuch", "-o", "OUT.mp4"] + _C),
    ("--gap 3", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--gap", "3", "-o", "OUT.mp4"] + _C),
    ("--gap -2", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--gap", "-2", "-o", "OUT.mp4"] + _C),
    ("--gap 1e7", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--gap", "1e7", "-o", "OUT.mp4"] + _C),
    ("--cell-width 161", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--cell-width", "161", "--cell-height", "90", "-o", "OUT.mp4"]),
    ("--cell-width 0", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--cell-width", "0", "--cell-height", "90", "-o", "OUT.mp4"]),
    ("--cell-height -2", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--cell-width", "160", "--cell-height", "-2", "-o", "OUT.mp4"]),
    ("--cell-width 99999999", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--cell-width", "99999999", "--cell-height", "90", "-o", "OUT.mp4"]),
    ("--cell-width nan", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--cell-width", "nan", "-o", "OUT.mp4"]),
    ("--cols 0", ["@sdr.mp4", "@noaudio.mp4", "--cols", "0", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("--cols -2 --rows -1", ["@sdr.mp4", "@noaudio.mp4", "--cols", "-2", "--rows", "-1", "-o", "OUT.mp4"] + _C),
    ("--cols 1 --rows 1", ["@sdr.mp4", "--cols", "1", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("too few inputs", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "2", "-o", "OUT.mp4"] + _C),
    ("too many inputs", ["@sdr.mp4", "@noaudio.mp4", "@sdr.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("--cols 99999999999", ["@sdr.mp4", "@noaudio.mp4", "--cols", "99999999999", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("no --cols", ["@sdr.mp4", "@noaudio.mp4", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("an input after an option", ["@sdr.mp4", "--cols", "2", "@noaudio.mp4", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("inputs after the options", ["--cols", "2", "--rows", "1", "@sdr.mp4", "@noaudio.mp4", "-o", "OUT.mp4"] + _C),
    ("--fps 24", ["@sdr.mp4", "@vfr.mp4", "--cols", "2", "--rows", "1", "--fps", "24", "-o", "OUT.mp4"] + _C),
    ("--fps 30000/1001", ["@sdr.mp4", "@tc25.mov", "--cols", "2", "--rows", "1", "--fps", "30000/1001", "-o", "OUT.mp4"] + _C),
    ("--fps 0", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--fps", "0", "-o", "OUT.mp4"] + _C),
    ("--fps -1", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--fps", "-1", "-o", "OUT.mp4"] + _C),
    ("--fps nan", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--fps", "nan", "-o", "OUT.mp4"] + _C),
    ("--fps 1e7", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--fps", "1e7", "-o", "OUT.mp4"] + _C),
    ("a still and a clip", ["@still.png", "@sdr.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("a still first, default name", ["@still.png", "@sdr.mp4", "--cols", "2", "--rows", "1"] + _C),
    ("only stills", ["@still.png", "@still.jpg", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("an HDR clip", ["@hdr.mp4", "@sdr.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("non-square pixels", ["@sar.mp4", "@sdr.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("a full-range clip, red background", ["@fullrange.mp4", "@sdr.mp4", "--cols", "2", "--rows", "1", "--background", "red", "-o", "OUT.mp4"] + _C),
    ("an RGB clip", ["@rgb.mov", "@sdr.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("an odd-sized clip", ["@odd.mkv", "@sdr.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mkv"] + _C),
    ("a rotated clip", ["@rotated.mp4", "@sdr.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("the default output name", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1"] + _C),
    ("--codec hevc", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--codec", "hevc", "-o", "OUT.mp4", "NONDET"] + _C),
    ("--codec prores", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--codec", "prores", "-o", "OUT.mov"] + _C),
    ("--quality 30 --preset ultrafast", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--quality", "30", "--preset", "ultrafast", "-o", "OUT.mp4"] + _C),
    ("--fast", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--fast", "-o", "OUT.mp4"] + _C),
    ("a missing input", ["@sdr.mp4", "MISSING.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("a dry run of a missing input", ["@sdr.mp4", "MISSING.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4", "--dry-run"] + _C),
    ("a folder as input", ["@sdr.mp4", "ADIR", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("a text file as input", ["@sdr.mp4", "TEXT.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"] + _C),
    ("a dry run", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4", "--dry-run"] + _C),
    ("a dry run --audio-from", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4", "--audio-from", "0", "--dry-run"] + _C),
    ("an existing output without --overwrite", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "EXISTS.mp4", "--no-overwrite"] + _C),
    ("the output is an input", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "sdr.mp4"] + _C),
    ("--json-brief", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4", "--json-brief"] + _C),
    ("without --json", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4", "NOJSON"] + _C),
    ("--cel ambiguous", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--cel", "100", "-o", "OUT.mp4"]),
    ("--co ambiguous", ["@sdr.mp4", "@noaudio.mp4", "--co", "2", "--rows", "1", "-o", "OUT.mp4"]),
    ("a misspelt flag", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "--colums", "2", "-o", "OUT.mp4"]),
    ("no input", ["--cols", "2", "--rows", "1", "-o", "OUT.mp4"]),
]

# sequence takes a folder of frames, no input: its own cases ("@frames" copies the fixture folder)
_SQ = ["--dir", "@frames", "--pattern", "f_%04d.png"]
SEQUENCE_CASES = [
    ("a printf pattern", _SQ + ["-o", "OUT.mp4"]),
    ("--fps 24", _SQ + ["-o", "OUT.mp4", "--fps", "24"]),
    ("--fps 30000/1001", _SQ + ["-o", "OUT.mp4", "--fps", "30000/1001"]),
    ("--fps 29.97", _SQ + ["-o", "OUT.mp4", "--fps", "29.97"]),
    ("--fps 12.5", _SQ + ["-o", "OUT.mp4", "--fps", "12.5"]),
    ("--fps 0", _SQ + ["-o", "OUT.mp4", "--fps", "0"]),
    ("--fps -1", _SQ + ["-o", "OUT.mp4", "--fps=-1"]),
    ("--fps nan", _SQ + ["-o", "OUT.mp4", "--fps", "nan"]),
    ("--fps 1e7", _SQ + ["-o", "OUT.mp4", "--fps", "1e7"]),
    ("--fps 0.0001", _SQ + ["-o", "OUT.mp4", "--fps", "0.0001"]),
    ("--fps abc", _SQ + ["-o", "OUT.mp4", "--fps", "abc"]),
    ("--fps 1/0", _SQ + ["-o", "OUT.mp4", "--fps", "1/0"]),
    ("--start-number 3", _SQ + ["-o", "OUT.mp4", "--start-number", "3"]),
    ("--start-number 0 explicitly", _SQ + ["-o", "OUT.mp4", "--start-number", "0"]),
    ("--start-number past the last frame", _SQ + ["-o", "OUT.mp4", "--start-number", "20"]),
    ("--start-number -1", _SQ + ["-o", "OUT.mp4", "--start-number=-1"]),
    ("--start-number 99999999", _SQ + ["-o", "OUT.mp4", "--start-number", "99999999"]),
    ("--start-number 1.5", _SQ + ["-o", "OUT.mp4", "--start-number", "1.5"]),
    ("a gap in the numbering", ["--dir", "@gapframes", "--pattern", "f_%04d.png", "-o", "OUT.mp4"]),
    ("a gap, from after it", ["--dir", "@gapframes", "--pattern", "f_%04d.png", "--start-number", "6", "-o", "OUT.mp4"]),
    ("a glob", ["--dir", "@frames", "--pattern", "*.png", "-o", "OUT.mp4"]),
    ("a glob with ?", ["--dir", "@frames", "--pattern", "f_000?.png", "-o", "OUT.mp4"]),
    ("a glob with a set", ["--dir", "@frames", "--pattern", "f_000[2-5].png", "-o", "OUT.mp4"]),
    ("a glob in natural order", ["--dir", "@natural", "--pattern", "*.png", "-o", "OUT.mp4"]),
    ("a glob that takes a folder", ["--dir", "@natural", "--pattern", "*", "-o", "OUT.mp4"]),
    ("a glob that matches nothing", ["--dir", "@frames", "--pattern", "*.jpg", "-o", "OUT.mp4"]),
    ("a glob through a folder", ["COPY:frames", "--dir", ".", "--pattern", "frames/*.png", "-o", "OUT.mp4"]),
    ("a printf pattern through a folder", ["COPY:frames", "--dir", ".", "--pattern", "frames/f_%04d.png", "-o", "OUT.mp4"]),
    ("--dir with a trailing slash", ["COPY:frames", "--dir", "frames/", "--pattern", "f_%04d.png", "-o", "OUT.mp4"]),
    ("a literal name", ["--dir", "@frames", "--pattern", "f_0003.png", "-o", "OUT.mp4"]),
    ("a pattern with %d", ["--dir", "@frames", "--pattern", "f_%d.png", "-o", "OUT.mp4"]),
    ("a pattern with %%", ["--dir", "@frames", "--pattern", "f_%%04d.png", "-o", "OUT.mp4"]),
    ("a pattern with two conversions", ["--dir", "@frames", "--pattern", "f_%04d_%d.png", "-o", "OUT.mp4"]),
    ("a pattern with %q", ["--dir", "@frames", "--pattern", "f_%q.png", "-o", "OUT.mp4"]),
    ("a pattern ending in %", ["--dir", "@frames", "--pattern", "f_%", "-o", "OUT.mp4"]),
    ("an empty glob", ["--dir", "@frames", "--pattern", "", "-o", "OUT.mp4"]),
    ("a frame that does not decode", ["--dir", "@badframes", "--pattern", "f_%04d.png", "-o", "OUT.mp4"]),
    ("a frame that does not decode, a dry run", ["--dir", "@badframes", "--pattern", "f_%04d.png", "-o", "OUT.mp4", "--dry-run"]),
    ("--width 80", _SQ + ["-o", "OUT.mp4", "--width", "80"]),
    ("--height 61", _SQ + ["-o", "OUT.mp4", "--height", "61"]),
    ("--width 81 --height 61", _SQ + ["-o", "OUT.mp4", "--width", "81", "--height", "61"]),
    ("--width 0", _SQ + ["-o", "OUT.mp4", "--width", "0"]),
    ("--height -2", _SQ + ["-o", "OUT.mp4", "--height=-2"]),
    ("--width 99999999", _SQ + ["-o", "OUT.mp4", "--width", "99999999"]),
    ("odd-sized frames", ["--dir", "@oddframes", "--pattern", "f_%04d.png", "-o", "OUT.mp4"]),
    ("non-square-pixel frames", ["--dir", "@sarframes", "--pattern", "f_%04d.png", "-o", "OUT.mp4"]),
    ("JPEG frames", ["--dir", "@jpgframes", "--pattern", "f_%04d.jpg", "-o", "OUT.mp4"]),
    ("a dry run", _SQ + ["-o", "OUT.mp4", "--dry-run"]),
    ("--json-brief", _SQ + ["-o", "OUT.mp4", "--json-brief"]),
    ("without --json", _SQ + ["-o", "OUT.mp4", "NOJSON"]),
    ("the default output name", _SQ),
    ("--codec hevc", _SQ + ["-o", "OUT.mp4", "--codec", "hevc", "NONDET"]),
    ("--codec prores", _SQ + ["-o", "OUT.mov", "--codec", "prores"]),
    ("--quality 99", _SQ + ["-o", "OUT.mp4", "--quality", "99"]),
    ("--quality 30 --preset ultrafast", _SQ + ["-o", "OUT.mp4", "--quality", "30", "--preset", "ultrafast"]),
    ("--fast", _SQ + ["-o", "OUT.mp4", "--fast"]),
    ("an existing output without --overwrite", _SQ + ["-o", "EXISTS.mp4", "--no-overwrite"]),
    ("the output is a frame", _SQ + ["-o", "frames/f_0003.png"]),
    ("an output with no extension", _SQ + ["-o", "OUT"]),
    ("a missing --dir", ["--dir", "nodir", "--pattern", "f_%04d.png", "-o", "OUT.mp4"]),
    ("a file as --dir", ["--dir", "@still.png", "--pattern", "f_%04d.png", "-o", "OUT.mp4"]),
    ("no --pattern", ["--dir", "@frames", "-o", "OUT.mp4"]),
    ("no --dir", ["--pattern", "f_%04d.png", "-o", "OUT.mp4"]),
    ("--pat shortened", ["--dir", "@frames", "--pat", "f_%04d.png", "-o", "OUT.mp4"]),
    ("a misspelt flag", _SQ + ["-o", "OUT.mp4", "--fsp", "24"]),
    ("--timeout -1", _SQ + ["-o", "OUT.mp4", "--timeout", "-1"]),
]

LOUDNESS_CASES = [
    ("a WAV", ["@tone.wav", "-o", "OUT.wav"]),
    ("a WAV into FLAC", ["@tone.wav", "-o", "OUT.flac"]),
    ("a WAV into M4A", ["@tone.wav", "-o", "OUT.m4a"]),
    ("a WAV into MP3", ["@tone.wav", "-o", "OUT.mp3"]),
    ("a WAV into Opus", ["@tone.wav", "-o", "OUT.opus"]),
    ("an M4A, default output name", ["@tone.m4a"]),
    ("a WAV, default output name", ["@tone.wav"]),
    ("-I -16 --tp -1.5", ["@tone.wav", "-o", "OUT.wav", "-I", "-16", "--tp", "-1.5"]),
    ("--target -23", ["@sdr.mp4", "-o", "OUT.mp4", "--target", "-23"]),
    ("--lufs=-24 --true-peak=-2 --lra 7", ["@tone.wav", "-o", "OUT.wav", "--lufs=-24", "--true-peak=-2", "--lra", "7"]),
    ("dynamic mode (-I -5 --tp -9)", ["@tone.wav", "-o", "OUT.wav", "-I", "-5", "--tp", "-9"]),
    ("dynamic mode into M4A", ["@tone.wav", "-o", "OUT.m4a", "-I", "-5", "--tp", "-9"]),
    ("loud noise into M4A", ["@noise.wav", "-o", "OUT.m4a"]),
    ("loud noise at -6 LUFS", ["@noise.wav", "-o", "OUT.m4a", "-I", "-6", "--tp", "-0.5"]),
    ("loud noise, --audio-bitrate 96k", ["@noise.wav", "-o", "OUT.mp4", "-I", "-6", "--tp", "-0.5", "--audio-bitrate", "96k"]),
    ("-I 0", ["@tone.wav", "-o", "OUT.wav", "-I", "0"]),
    ("-I -100", ["@tone.wav", "-o", "OUT.wav", "-I", "-100"]),
    ("-I nan", ["@tone.wav", "-o", "OUT.wav", "-I", "nan"]),
    ("-I inf", ["@tone.wav", "-o", "OUT.wav", "-I", "inf"]),
    ("-I abc", ["@tone.wav", "-o", "OUT.wav", "-I", "abc"]),
    ("--tp 1", ["@tone.wav", "-o", "OUT.wav", "--tp", "1"]),
    ("--tp -1e9", ["@tone.wav", "-o", "OUT.wav", "--tp", "-1e9"]),
    ("--lra 0", ["@tone.wav", "-o", "OUT.wav", "--lra", "0"]),
    ("--lra -1", ["@tone.wav", "-o", "OUT.wav", "--lra=-1"]),
    ("--lra 60", ["@tone.wav", "-o", "OUT.wav", "--lra", "60"]),
    ("--lra 1e9", ["@tone.wav", "-o", "OUT.wav", "--lra", "1e9"]),
    ("--measure-only", ["@sdr.mp4", "--measure-only"]),
    ("--measure-only, text", ["@sdr.mp4", "--measure-only", "NOJSON"]),
    ("--measure-only --json-brief", ["@tone.wav", "--measure-only", "--json-brief"]),
    ("--measure-only of a short sound", ["@shorttone.wav", "--measure-only"]),
    ("--measure-only of a short sound, text", ["@shorttone.wav", "--measure-only", "NOJSON"]),
    ("--measure-only of silence", ["@silence.wav", "--measure-only"]),
    ("--measure-only of silence, text", ["@silence.wav", "--measure-only", "NOJSON"]),
    ("--measure-only, a dry run", ["@tone.wav", "--measure-only", "--dry-run"]),
    ("--measure-only of a missing input, a dry run", ["MISSING.mp4", "--measure-only", "--dry-run"]),
    ("a short sound", ["@shorttone.wav", "-o", "OUT.wav"]),
    ("silence", ["@silence.wav", "-o", "OUT.wav"]),
    ("no audio", ["@noaudio.mp4", "-o", "OUT.mp4"]),
    ("a late sound into WAV", ["@late.mp4", "-o", "OUT.wav"]),
    ("a late sound into M4A", ["@late.mp4", "-o", "OUT.m4a"]),
    ("a late sound in MPEG-TS into WAV", ["@late.ts", "-o", "OUT.wav"]),
    ("a late sound in MPEG-TS beside its picture", ["@late.ts", "-o", "OUT.mkv"]),
    ("--sample-rate 44100", ["@tone.wav", "-o", "OUT.wav", "--sample-rate", "44100"]),
    ("--sample-rate 0", ["@tone.wav", "-o", "OUT.wav", "--sample-rate", "0"]),
    ("--sample-rate -1", ["@tone.wav", "-o", "OUT.wav", "--sample-rate=-1"]),
    ("--sample-rate 99999999", ["@tone.wav", "-o", "OUT.wav", "--sample-rate", "99999999"]),
    ("--audio-bitrate 128k", ["@sdr.mp4", "-o", "OUT.mp4", "--audio-bitrate", "128k"]),
    ("--audio-bitrate into WAV", ["@tone.wav", "-o", "OUT.wav", "--audio-bitrate", "128k"]),
    ("--audio-bitrate into M4A", ["@tone.wav", "-o", "OUT.m4a", "--audio-bitrate", "160k"]),
    ("--audio-bitrate into MP3", ["@tone.wav", "-o", "OUT.mp3", "--audio-bitrate", "160k"]),
    ("--audio-bitrate with --measure-only", ["@tone.wav", "--measure-only", "--audio-bitrate", "128k"]),
    ("--versions streaming,ebu-r128", ["@tone.wav", "--versions", "streaming,ebu-r128"]),
    ("--versions -16/-1.5", ["@sdr.mp4", "--versions", "-16/-1.5"]),
    ("--versions, text", ["@tone.wav", "--versions", "broadcast-jp", "NOJSON"]),
    ("--versions, a dry run", ["@tone.wav", "--versions", "streaming, -16/-1.5", "--dry-run"]),
    ("--versions with --measure-only", ["@tone.wav", "--versions", "streaming", "--measure-only"]),
    ("--versions bogus", ["@tone.wav", "--versions", "bogus"]),
    ("--versions empty", ["@tone.wav", "--versions", " , "]),
    ("--versions twice", ["@tone.wav", "--versions", "streaming,streaming"]),
    ("--versions out of range", ["@tone.wav", "--versions", "-100/-1"]),
    ("--versions nan", ["@tone.wav", "--versions", "nan/-1"]),
    ("--versions with -o", ["@tone.wav", "--versions", "streaming", "-o", "OUT.wav"]),
    ("--versions of a short sound", ["@shorttone.wav", "--versions", "streaming"]),
    ("--versions of silence", ["@silence.wav", "--versions", "streaming"]),
    ("--bands without --measure-only", ["@tone.wav", "--bands", "octave"]),
    ("--per-channel without --bands", ["@tone.wav", "--measure-only", "--per-channel"]),
    ("--start without --bands", ["@tone.wav", "--measure-only", "--start", "1"]),
    ("--end before --start", ["@tone.wav", "--measure-only", "--stereo-width", "--start", "1", "--end", "0.5"]),
    ("--start -1", ["@tone.wav", "--measure-only", "--stereo-width", "--start=-1"]),
    ("--bands bogus", ["@tone.wav", "--measure-only", "--bands", "bogus"]),
    ("--bands octave", ["@stereo.wav", "--measure-only", "--bands", "octave"]),
    ("--bands third_octave --per-channel", ["@stereo.wav", "--measure-only", "--bands", "third_octave", "--per-channel"]),
    ("--bands of a hiss", ["@hiss.wav", "--measure-only", "--bands", "octave"]),
    ("--bands of a video, text", ["@sdr.mp4", "--measure-only", "--bands", "octave", "NOJSON"]),
    ("--bands of music with a rest", ["@beat.wav", "--measure-only", "--bands", "octave", "--stereo-width"]),
    ("--bands with a window", ["@beat.wav", "--measure-only", "--bands", "octave", "--start", "2", "--end", "0:05.5"]),
    ("--bands past the end", ["@tone.wav", "--measure-only", "--bands", "octave", "--start", "9"]),
    ("--bands, the end past the sound", ["@tone.wav", "--measure-only", "--bands", "octave", "--start", "1", "--end", "90"]),
    ("--bands of a window shorter than a block", ["@tone.wav", "--measure-only", "--bands", "octave", "--start", "1", "--end", "1.02"]),
    ("--bands of silence", ["@silence.wav", "--measure-only", "--bands", "octave", "--stereo-width"]),
    ("--bands of a short sound", ["@shorttone.wav", "--measure-only", "--bands", "octave"]),
    ("--bands of a missing input, a dry run", ["MISSING.mp4", "--measure-only", "--bands", "octave", "--dry-run"]),
    ("--stereo-width", ["@stereo.wav", "--measure-only", "--stereo-width"]),
    ("--stereo-width of one channel", ["@tone.wav", "--measure-only", "--stereo-width"]),
    ("--stereo-width of six channels", ["@surround.wav", "--measure-only", "--stereo-width"]),
    ("--stereo-width --per-channel", ["@stereo.wav", "--measure-only", "--stereo-width", "--per-channel"]),
    ("a WMA output", ["@tone.wav", "-o", "OUT.wma"]),
    ("a WMA output, --measure-only", ["@tone.wav", "-o", "OUT.wma", "--measure-only"]),
    ("--codec (not an option here)", ["@tone.wav", "-o", "OUT.wav", "--codec", "h264"]),
]

_CH = "WRITE:ch.txt=0:00 Intro\n0:01 - Main part\n# a comment\n\n1.5 | Last=;#\\ one\n"
METADATA_CASES = [
    ("a title discarded by MPEG-TS", ["@sdr.mp4", "-o", "OUT.ts", "--title", "Test"]),
    ("--chapters", ["@sdr.mp4", "-o", "OUT.mp4", _CH, "--chapters", "ch.txt"]),
    ("--chapters into Matroska", ["@sdr.mp4", "-o", "OUT.mkv", _CH, "--chapters", "ch.txt"]),
    ("--chapters into MOV", ["@sdr.mp4", "-o", "OUT.mov", _CH, "--chapters", "ch.txt"]),
    ("--chapters over chapters", ["@chapters.mp4", "-o", "OUT.mp4", _CH, "--chapters", "ch.txt"]),
    ("--chapters and tags", ["@sdr.mp4", "-o", "OUT.mp4", _CH, "--chapters", "ch.txt", "--title", "Ep 1", "--artist", "Studio",
                              "--album", "A", "--comment", "c", "--date", "2026", "--genre", "Talk"]),
    ("--chapter twice", ["@sdr.mp4", "-o", "OUT.mp4", "--chapter", "0=Intro", "--chapter", "0:01=Main"]),
    ("--chapter with a bad time", ["@sdr.mp4", "-o", "OUT.mp4", "--chapter", "x=Intro"]),
    ("--chapter beside --chapters", ["@sdr.mp4", "-o", "OUT.mp4", _CH, "--chapters", "ch.txt", "--chapter", "0=Other"]),
    ("--chapter with no title", ["@sdr.mp4", "-o", "OUT.mp4", "--chapter", "0", "--chapter", "1="]),
    ("--chapters and --clear-chapters", ["@sdr.mp4", "-o", "OUT.mp4", _CH, "--chapters", "ch.txt", "--clear-chapters"]),
    ("--clear-chapters", ["@chapters.mp4", "-o", "OUT.mp4", "--clear-chapters"]),
    ("--clear-chapters into Matroska", ["@chapters.mp4", "-o", "OUT.mkv", "--clear-chapters"]),
    ("--clear-chapters into WAV", ["@tone.wav", "-o", "OUT.wav", "--clear-chapters"]),
    ("--chapters into WAV", ["@tone.wav", "-o", "OUT.wav", _CH, "--chapters", "ch.txt"]),
    ("--chapters on a sound", ["@tone.m4a", "-o", "OUT.m4a", "WRITE:c.txt=0 A\n1 B\n", "--chapters", "c.txt"]),
    ("--title on a WAV", ["@tone.wav", "-o", "OUT.wav", "--title", "Tone"]),
    ("--title on a FLAC", ["@tone.wav", "-o", "OUT.flac", "--title", "Tone"]),
    ("a picture into .m4a", ["@sdr.mp4", "-o", "OUT.m4a", "--title", "x"]),
    ("a missing chapters file", ["@sdr.mp4", "-o", "OUT.mp4", "--chapters", "nofile.txt"]),
    ("a folder as the chapters file", ["@sdr.mp4", "-o", "OUT.mp4", "--chapters", "ADIR"]),
    ("chapters out of order", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:c.txt=1 B\n0.5 A\n", "--chapters", "c.txt"]),
    ("a chapter at the end", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:c.txt=0 A\n2 B\n", "--chapters", "c.txt"]),
    ("a chapter past the end", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:c.txt=0 A\n99 B\n", "--chapters", "c.txt"]),
    ("a chapter at -1", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:c.txt=-1 A\n1 B\n", "--chapters", "c.txt"]),
    ("a chapter at nan", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:c.txt=nan A\n", "--chapters", "c.txt"]),
    ("a chapter at 1e308", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:c.txt=0 A\n1e308 B\n", "--chapters", "c.txt"]),
    ("a WebVTT file", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:c.vtt=WEBVTT\n\n00:00.000 --> 00:01.000\nhi\n", "--chapters", "c.vtt"]),
    ("an SRT file", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:c.srt=1\n00:00:00,000 --> 00:00:01,000\nhi\n", "--chapters", "c.srt"]),
    ("an empty chapters file", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:c.txt=# nothing\n", "--chapters", "c.txt"]),
    ("a SMPTE chapter without a rate", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:c.txt=00:00:00:00 A\n00:00:01:00 B\n", "--chapters", "c.txt"]),
    ("a SMPTE chapter at @25", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:c.txt=00:00:00:00@25 A\n00:00:01:05@25 B\n", "--chapters", "c.txt"]),
    ("a chapter title of other scripts", ["@sdr.mp4", "-o", "OUT.mkv", "WRITE:c.txt=0 はじめに\n1 \u2014 Ende\n", "--chapters", "c.txt"]),
    ("the output is the input", ["@sdr.mp4", "-o", "sdr.mp4", "--title", "x"]),
    ("the output is the chapters file", ["@sdr.mp4", "-o", "ch.txt", _CH, "--chapters", "ch.txt"]),
    ("nothing to write", ["@sdr.mp4", "-o", "OUT.mp4"]),
    ("--title ''", ["@sdr.mp4", "-o", "OUT.mp4", "--title", ""]),
    ("--chapters-out without --auto-chapters", ["@sdr.mp4", "-o", "OUT.mp4", "--title", "x", "--chapters-out", "c.txt"]),
    ("--min-chapter without --auto-chapters", ["@sdr.mp4", "-o", "OUT.mp4", "--title", "x", "--min-chapter", "5"]),
    ("--min-chapter 0", ["@sdr.mp4", "-o", "OUT.mp4", "--title", "x", "--min-chapter", "0"]),
    ("--min-chapter -1", ["@sdr.mp4", "-o", "OUT.mp4", "--title", "x", "--min-chapter=-1"]),
    ("--min-chapter 1e9", ["@sdr.mp4", "-o", "OUT.mp4", "--title", "x", "--min-chapter", "1e9"]),
    ("--max-chapters -1", ["@sdr.mp4", "-o", "OUT.mp4", "--title", "x", "--max-chapters=-1"]),
    ("--from scenes without --auto-chapters", ["@sdr.mp4", "-o", "OUT.mp4", "--title", "x", "--from", "scenes"]),
    ("--from both, the default", ["@sdr.mp4", "-o", "OUT.mp4", "--title", "x", "--from", "both"]),
    ("--silence-threshold -50", ["@sdr.mp4", "-o", "OUT.mp4", "--title", "x", "--silence-threshold", "-50"]),
    ("--silence-min -1", ["@sdr.mp4", "-o", "OUT.mp4", "--title", "x", "--silence-min=-1"]),
    ("--min-silence 0", ["@sdr.mp4", "-o", "OUT.mp4", "--title", "x", "--min-silence", "0"]),
    ("--scene-threshold nan", ["@sdr.mp4", "-o", "OUT.mp4", "--title", "x", "--scene-threshold", "nan"]),
    ("a timecode track into MP4", ["@tc.mov", "-o", "OUT.mp4", "--title", "x"]),
    ("a timecode track into M4V", ["@tc.mov", "-o", "OUT.m4v", "--title", "x"]),
    ("a timecode track with chapters", ["@tc.mov", "-o", "OUT.mp4", "WRITE:c.txt=0 A\n1 B\n", "--chapters", "c.txt"]),
    ("a mov_text track into Matroska", ["@subs.mp4", "-o", "OUT.mkv", "--title", "x"]),
    ("a mov_text track into WebM", ["@subs.mp4", "-o", "OUT.webm", "--title", "x"]),
    ("attachments into MP4", ["@attach.mkv", "-o", "OUT.mp4", "--title", "x"]),
    ("attachments into Matroska", ["@attach.mkv", "-o", "OUT.mkv", "--title", "x"]),
    ("a still with chapters", ["@still.png", "-o", "OUT.mp4", "WRITE:c.txt=0 A\n", "--chapters", "c.txt"]),
    ("a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--title", "x", "--dry-run"]),
    ("a dry run with chapters", ["@sdr.mp4", "-o", "OUT.mp4", _CH, "--chapters", "ch.txt", "--dry-run"]),
    ("--auto-chapters", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters"]),
    ("--auto-chapters --min-chapter 1", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--min-chapter", "1"]),
    ("--auto-chapters --from silence", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--min-chapter", "1", "--from", "silence",
                                        "--silence-min", "0.5"]),
    ("--auto-chapters --from scenes", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--min-chapter", "1", "--from", "scenes",
                                       "--scene-threshold", "5"]),
    ("--auto-chapters --max-chapters 1", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--min-chapter", "1", "--max-chapters", "1"]),
    ("--auto-chapters --max-chapters 2", ["@talk.mp4", "-o", "OUT.mkv", "--auto-chapters", "--min-chapter", "0.5", "--max-chapters", "2"]),
    ("--auto-chapters --silence-threshold -50 --min-silence 0", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--min-chapter", "1",
                                                                 "--silence-threshold", "-50", "--min-silence", "0"]),
    ("--auto-chapters --chapters-out --description-out", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--min-chapter", "1",
                                                          "--chapters-out", "c.txt", "--description-out", "d.txt"]),
    ("--auto-chapters --chapters-out, a dry run", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--min-chapter", "1",
                                                   "--chapters-out", "c.txt", "--description-out", "d.txt", "--dry-run"]),
    ("--chapters-out and --description-out the same", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--chapters-out", "c.txt",
                                                       "--description-out", "c.txt"]),
    ("--chapters-out over the input", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--chapters-out", "talk.mp4"]),
    ("--chapters-out over the output", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--chapters-out", "OUT.mp4"]),
    ("--auto-chapters and --chapters", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", _CH, "--chapters", "ch.txt"]),
    ("--auto-chapters and --clear-chapters", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--clear-chapters"]),
    ("--auto-chapters with no audio", ["@noaudio.mp4", "-o", "OUT.mp4", "--auto-chapters", "--min-chapter", "0.5"]),
    ("--auto-chapters --from silence with no audio", ["@noaudio.mp4", "-o", "OUT.mp4", "--auto-chapters", "--from", "silence"]),
    ("--auto-chapters on a sound", ["@tone.m4a", "-o", "OUT.m4a", "--auto-chapters", "--min-chapter", "0.5"]),
    ("--auto-chapters --from scenes on a sound", ["@tone.m4a", "-o", "OUT.m4a", "--auto-chapters", "--from", "scenes"]),
    ("--auto-chapters into WAV", ["@tone.wav", "-o", "OUT.wav", "--auto-chapters"]),
    ("--auto-chapters on a still", ["@still.png", "-o", "OUT.mp4", "--auto-chapters"]),
    ("--auto-chapters --min-chapter 0", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--min-chapter", "0"]),
    ("--auto-chapters --min-chapter 1e9", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--min-chapter", "1e9"]),
    ("--auto-chapters --max-chapters 99999999", ["@talk.mp4", "-o", "OUT.mp4", "--auto-chapters", "--max-chapters", "99999999"]),
    ("--auto-chapters, default output", ["@talk.mp4", "--auto-chapters", "--min-chapter", "1"]),
    ("--auto-chapters, a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--auto-chapters", "--dry-run"]),
    ("--tit shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--tit", "x"]),
    ("--c ambiguous", ["@sdr.mp4", "-o", "OUT.mp4", "--c", "x"]),
]

LOOP_CASES = [
    ("--times 3", ["@sdr.mp4", "-o", "OUT.mp4", "--times", "3"]),
    ("--count 2", ["@sdr.mp4", "-o", "OUT.mp4", "--count", "2"]),
    ("--times 1", ["@sdr.mp4", "-o", "OUT.mp4", "--times", "1"]),
    ("--times 0", ["@sdr.mp4", "-o", "OUT.mp4", "--times", "0"]),
    ("--times -1", ["@sdr.mp4", "-o", "OUT.mp4", "--times=-1"]),
    ("--times 1e9 (not an int)", ["@sdr.mp4", "-o", "OUT.mp4", "--times", "1e9"]),
    ("--times 99999999", ["@sdr.mp4", "-o", "OUT.mp4", "--times", "99999999"]),
    ("--duration 5", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "5"]),
    ("--duration 4.51", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "4.51"]),
    ("--duration 0:05", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "0:05"]),
    ("--duration 00:00:03:15 (the source's fps)", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "00:00:03:15"]),
    ("--duration 1 (shorter than the clip)", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1"]),
    ("--duration 2 (the clip's length)", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "2"]),
    ("--duration 0", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "0"]),
    ("--duration -1", ["@sdr.mp4", "-o", "OUT.mp4", "--duration=-1"]),
    ("--duration nan", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "nan"]),
    ("--duration inf", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "inf"]),
    ("--duration abc", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "abc"]),
    ("--times and --duration", ["@sdr.mp4", "-o", "OUT.mp4", "--times", "2", "--duration", "5"]),
    ("neither --times nor --duration", ["@sdr.mp4", "-o", "OUT.mp4"]),
    ("--boomerang --times 2", ["@sdr.mp4", "-o", "OUT.mp4", "--boomerang", "--times", "2"]),
    ("--boomerang --times 1", ["@noaudio.mp4", "-o", "OUT.mp4", "--boomerang", "--times", "1"]),
    ("--boomerang --times 0", ["@noaudio.mp4", "-o", "OUT.mp4", "--boomerang", "--times", "0"]),
    ("--boomerang --duration 3", ["@sdr.mp4", "-o", "OUT.mp4", "--boomerang", "--duration", "3"]),
    ("--boomerang on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--boomerang", "--times", "1"]),
    ("--boomerang without --json", ["@sdr.mp4", "-o", "OUT.mp4", "--boomerang", "--times", "1", "NOJSON"]),
    ("--boomerang, a dry run", ["@sdr.mp4", "-o", "OUT.mp4", "--boomerang", "--times", "2", "--dry-run"]),
    ("--crossfade 0.5 --times 2", ["@sdr.mp4", "-o", "OUT.mp4", "--crossfade", "0.5", "--times", "2"]),
    ("--crossfade 0.5 --times 1", ["@sdr.mp4", "-o", "OUT.mp4", "--crossfade", "0.5", "--times", "1"]),
    ("--crossfade 0.5 --times 0", ["@sdr.mp4", "-o", "OUT.mp4", "--crossfade", "0.5", "--times", "0"]),
    ("--crossfade 0.4 --duration 5", ["@sdr.mp4", "-o", "OUT.mp4", "--crossfade", "0.4", "--duration", "5"]),
    ("--crossfade 0.01", ["@sdr.mp4", "-o", "OUT.mp4", "--crossfade", "0.01", "--times", "2"]),
    ("--crossfade 1 (half the clip)", ["@sdr.mp4", "-o", "OUT.mp4", "--crossfade", "1", "--times", "2"]),
    ("--crossfade 1.5", ["@sdr.mp4", "-o", "OUT.mp4", "--crossfade", "1.5", "--times", "2"]),
    ("--crossfade 0", ["@sdr.mp4", "-o", "OUT.mp4", "--crossfade", "0", "--times", "2"]),
    ("--crossfade -1", ["@sdr.mp4", "-o", "OUT.mp4", "--crossfade=-1", "--times", "2"]),
    ("--crossfade nan", ["@sdr.mp4", "-o", "OUT.mp4", "--crossfade", "nan", "--times", "2"]),
    ("--crossfade 1e308", ["@sdr.mp4", "-o", "OUT.mp4", "--crossfade", "1e308", "--times", "2"]),
    ("--crossfade with --boomerang", ["@sdr.mp4", "-o", "OUT.mp4", "--crossfade", "0.5", "--boomerang", "--times", "2"]),
    ("--crossfade on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--crossfade", "0.3", "--times", "2"]),
    ("--crossfade on a VFR clip with sound", ["@vfraudio.mp4", "-o", "OUT.mp4", "--crossfade", "0.3", "--times", "2"]),
    ("--crossfade with no audio", ["@noaudio.mp4", "-o", "OUT.mp4", "--crossfade", "0.5", "--times", "2"]),
    ("--crossfade on a late sound", ["@late.mp4", "-o", "OUT.mp4", "--crossfade", "0.5", "--times", "2"]),
    ("--crossfade, a dry run", ["@sdr.mp4", "-o", "OUT.mp4", "--crossfade", "0.5", "--times", "2", "--dry-run"]),
    ("a sound longer than its picture", ["@longsound.mp4", "-o", "OUT.mp4", "--times", "2"]),
    ("a late sound", ["@late.mp4", "-o", "OUT.mp4", "--times", "3"]),
    ("a late sound in MPEG-TS", ["@late.ts", "-o", "OUT.mp4", "--times", "2"]),
    ("a VFR clip with sound", ["@vfraudio.mp4", "-o", "OUT.mp4", "--times", "2"]),
    ("a VFR clip, --duration", ["@vfr.mp4", "-o", "OUT.mp4", "--duration", "3.3"]),
    ("--duration on 44.1 kHz sound", ["@tc25.mov", "-o", "OUT.mov", "--duration", "2.5"]),
    ("a still", ["@still.png", "-o", "OUT.mp4", "--times", "2"]),
    ("a sound only", ["@tone.wav", "-o", "OUT.mp4", "--times", "2"]),
    ("--json-brief --duration", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "3", "--json-brief"]),
    ("--tim shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--tim", "2"]),
]

_P = ["@pauses.mp4", "-o", "OUT.mp4"]
_PL = ["@pauses.mp4", "--list"]
SILENCE_CASES = [
    ("three pauses", _P),
    ("three pauses into Matroska", ["@pauses.mp4", "-o", "OUT.mkv"]),
    ("three pauses into MOV", ["@pauses.mp4", "-o", "OUT.mov"]),
    ("a picture's sound only", ["@pauses.mp4", "-o", "OUT.m4a"]),
    ("a picture's sound into WAV", ["@pauses.mp4", "-o", "OUT.wav"]),
    ("a sound file", ["@pauses.wav", "-o", "OUT.wav"]),
    ("a sound file into FLAC", ["@pauses.wav", "-o", "OUT.flac"]),
    ("a sound file into MP4", ["@pauses.wav", "-o", "OUT.mp4"]),
    ("a sound file, default output name", ["@pauses.wav"]),
    ("talk.mp4", ["@talk.mp4", "-o", "OUT.mp4"]),
    ("a start timecode", ["@pausestc.mov", "-o", "OUT.mov"]),
    ("chapters", ["@pauseschap.mp4", "-o", "OUT.mp4"]),
    ("MPEG-TS", ["@pauses.ts", "-o", "OUT.mp4"]),
    ("a late sound", ["@latepause.mp4", "-o", "OUT.mp4"]),
    ("a late sound, --list", ["@latepause.mp4", "--list"]),
    ("a late sound into M4A", ["@latepause.mp4", "-o", "OUT.m4a"]),
    ("a late sound, --min-silence 0.2", ["@late.mp4", "-o", "OUT.mp4", "--min-silence", "0.2"]),
    ("a late sound in MPEG-TS", ["@late.ts", "-o", "OUT.mp4", "--min-silence", "0.2"]),
    ("a VFR clip with sound", ["@vfraudio.mp4", "-o", "OUT.mp4"]),
    ("a sound longer than its picture", ["@longpause.mp4", "-o", "OUT.mp4"]),
    ("a sound longer than its picture, --audition", ["@longpause.mp4", "--list", "--audition", "ADIR"]),
    ("MPEG-TS into M4A", ["@pauses.ts", "-o", "OUT.m4a"]),
    ("a late sound in MPEG-TS into M4A", ["@late.ts", "-o", "OUT.m4a", "--min-silence", "0.2"]),
    ("more than 32 ranges", ["@many.mp4", "-o", "OUT.mp4", "--min-silence", "0.1", "--margin", "0.02", "--min-keep", "0.05"]),
    ("more than 32 ranges into MOV", ["@many.mp4", "-o", "OUT.mov", "--min-silence", "0.1", "--margin", "0.02", "--min-keep", "0.05"]),
    ("more than 32 ranges, sound only", ["@many.mp4", "-o", "OUT.m4a", "--min-silence", "0.1", "--margin", "0.02",
                                         "--min-keep", "0.05"]),
    ("more than 32 ranges, a dry run", ["@many.mp4", "-o", "OUT.mp4", "--min-silence", "0.1", "--margin", "0.02",
                                        "--min-keep", "0.05", "--dry-run"]),
    ("more than 32 ranges, --max-cuts 10", ["@many.mp4", "-o", "OUT.mp4", "--min-silence", "0.1", "--margin", "0.02",
                                            "--min-keep", "0.05", "--max-cuts", "10"]),
    ("all silent", ["@silence.wav", "-o", "OUT.wav"]),
    ("all silent, --list", ["@silence.wav", "--list"]),
    ("no pause: a hint", ["@tone.wav", "-o", "OUT.wav"]),
    ("no pause in noise: a hint", ["@noise.wav", "--list"]),
    ("no pause, --min-silence 5", ["@tone.wav", "--list", "--min-silence", "5"]),
    ("room tone under the threshold", ["@roomtone.wav", "--list"]),
    ("room tone at -60", ["@roomtone.wav", "--list", "--threshold", "-60"]),
    ("--list", _PL),
    ("--list without --json", _PL + ["NOJSON"]),
    ("--list --json-brief", _PL + ["--json-brief"]),
    ("--list, a dry run", _PL + ["--dry-run"]),
    ("--list of a sound file", ["@pauses.wav", "--list"]),
    ("--list with an audio -o", _PL + ["-o", "OUT.m4a"]),
    ("a dry run", _P + ["--dry-run"]),
    ("a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--dry-run"]),
    ("a dry run of a missing input, --list", ["MISSING.mp4", "--list", "--dry-run"]),
    ("without --json", _P + ["NOJSON"]),
    ("--json-brief", _P + ["--json-brief"]),
    ("--threshold -50", _P + ["--threshold", "-50"]),
    ("--threshold 0", _PL + ["--threshold", "0"]),
    ("--threshold -95", _PL + ["--threshold", "-95"]),
    ("--threshold nan", _PL + ["--threshold", "nan"]),
    ("--threshold -1e7", _PL + ["--threshold", "-1e7"]),
    ("--threshold 1e308", _PL + ["--threshold", "1e308"]),
    ("--threshold inf", _PL + ["--threshold", "inf"]),
    ("--threshold abc", _PL + ["--threshold", "abc"]),
    ("--min-silence 0", _PL + ["--min-silence", "0"]),
    ("--min-silence -1", _PL + ["--min-silence=-1"]),
    ("--min-silence nan", _PL + ["--min-silence", "nan"]),
    ("--min-silence 1e9", _PL + ["--min-silence", "1e9"]),
    ("--min-silence 0.9", _P + ["--min-silence", "0.9"]),
    ("--min-duration 0.75", _PL + ["--min-duration", "0.75"]),
    ("--min-duration -1", _PL + ["--min-duration=-1"]),
    ("--margin 0", _P + ["--margin", "0"]),
    ("--margin -1", _PL + ["--margin=-1"]),
    ("--margin nan", _PL + ["--margin", "nan"]),
    ("--margin inf", _PL + ["--margin", "inf"]),
    ("--margin 1e9", _PL + ["--margin", "1e9"]),
    ("--margin 0.5 (wider than the short pauses)", _PL + ["--margin", "0.5"]),
    ("--padding 0.1", _PL + ["--padding", "0.1"]),
    ("--margin-lead and --margin-tail", _P + ["--margin-lead", "0.05", "--margin-tail", "0.4"]),
    ("--margin-lead 0", _PL + ["--margin-lead", "0"]),
    ("--margin-lead -1", _PL + ["--margin-lead=-1"]),
    ("--margin-tail nan", _PL + ["--margin-tail", "nan"]),
    ("--margin-tail inf", _PL + ["--margin-tail", "inf"]),
    ("--margin-tail 1e7", _PL + ["--margin-tail", "1e7"]),
    ("--min-keep 0", _PL + ["--min-keep", "0"]),
    ("--min-keep -1", _PL + ["--min-keep=-1"]),
    ("--min-keep nan", _PL + ["--min-keep", "nan"]),
    ("--min-keep nan, a cut", _P + ["--min-keep", "nan"]),
    ("--min-keep 1.5", _P + ["--min-keep", "1.5"]),
    ("--min-keep 10: nothing kept", _P + ["--min-keep", "10"]),
    ("--min-keep 1e9", _PL + ["--min-keep", "1e9"]),
    ("--max-cuts 0", _P + ["--max-cuts", "0"]),
    ("--max-cuts -1", _P + ["--max-cuts=-1"]),
    ("--max-cuts 1", _P + ["--max-cuts", "1"]),
    ("--max-cuts 1 --list", _PL + ["--max-cuts", "1"]),
    ("--max-cuts 1e3 (not an int)", _P + ["--max-cuts", "1e3"]),
    ("--max-cuts 99999999", _P + ["--max-cuts", "99999999"]),
    ("--speech-aware", _P + ["--speech-aware"]),
    ("--speech-aware --list", _PL + ["--speech-aware", "--min-silence", "0.9"]),
    ("--speech-aware --min-silence 0.05", _PL + ["--speech-aware", "--min-silence", "0.05"]),
    ("--preset ultrafast", _P + ["--preset", "ultrafast"]),
    ("--preset bogus", _P + ["--preset", "bogus"]),
    ("--fast", _P + ["--fast"]),
    ("--quality 30", _P + ["--quality", "30"]),
    ("--codec hevc", _P + ["--codec", "hevc"]),
    ("--edl", _P + ["--edl", "OUT.txt"]),
    ("--edl of a sound file", ["@pauses.wav", "-o", "OUT.wav", "--edl", "OUT.txt"]),
    ("--edl with --list", _PL + ["--edl", "OUT.txt"]),
    ("--edl, a dry run", _P + ["--edl", "OUT.txt", "--dry-run"]),
    ("--edl the input", _P + ["--edl", "pauses.mp4"]),
    ("--edl the output", _P + ["--edl", "OUT.mp4"]),
    ("--edl existing, no --overwrite", _P + ["--edl", "EXISTS.mp4", "--no-overwrite"]),
    ("--edl in a missing folder", _P + ["--edl", "nodir/e.txt"]),
    ("--edl a folder", _P + ["--edl", "ADIR"]),
    ("--timemap JSON", _P + ["--timemap", "OUT.json"]),
    ("--timemap CSV", _P + ["--timemap", "OUT.csv"]),
    ("--timemap with --list", _PL + ["--timemap", "OUT.json"]),
    ("--timemap CSV with --list", _PL + ["--timemap", "OUT.CSV"]),
    ("--timemap, a dry run", _P + ["--timemap", "OUT.json", "--dry-run"]),
    ("--timemap .txt", _P + ["--timemap", "OUT.txt"]),
    ("--timemap the output", ["@pauses.mp4", "-o", "OUT.json", "--timemap", "OUT.json"]),
    ("--timemap the --edl", _P + ["--edl", "OUT.json", "--timemap", "OUT.json"]),
    ("--timemap the --words file", _P + ["--timemap", "w.json", "--words", "w.json", "WRITE:w.json={}"]),
    ("--timemap in a missing folder", _P + ["--timemap", "nodir/m.json"]),
    ("--timemap existing, no --overwrite", _P + ["--timemap", "WMAP.json", "WRITE:WMAP.json={}", "--no-overwrite"]),
    ("--timemap existing, --overwrite", _P + ["--timemap", "WMAP.json", "WRITE:WMAP.json={}"]),
    ("--timemap with a non-ASCII name", _P + ["--timemap", "マップ.json"]),
    ("--audition", _P + ["--audition", "ADIR"]),
    ("--audition --list", _PL + ["--audition", "ADIR"]),
    ("--audition-seconds 1", _PL + ["--audition", "ADIR", "--audition-seconds", "1"]),
    ("--audition-seconds 0", _PL + ["--audition", "ADIR", "--audition-seconds", "0"]),
    ("--audition-seconds 20", _PL + ["--audition", "ADIR", "--audition-seconds", "20"]),
    ("--audition-seconds nan", _PL + ["--audition", "ADIR", "--audition-seconds", "nan"]),
    ("--audition-seconds without --audition", _PL + ["--audition-seconds", "1"]),
    ("--audition into a missing folder", _PL + ["--audition", "nodir"]),
    ("--audition with --filler-list", _PL + ["--audition", "ADIR", "--filler-list"]),
    ("--audition with --profile", _PL + ["--audition", "ADIR", "--profile", "sns-short"]),
    ("--audition of a sound file", ["@pauses.wav", "--list", "--audition", "ADIR"]),
    ("--audition, a dry run", _P + ["--audition", "ADIR", "--dry-run"]),
    ("--audition, --max-cuts 1 with --list", _PL + ["--audition", "ADIR", "--max-cuts", "1"]),
    ("--audition, the output exists", ["@pauses.mp4", "-o", "EXISTS.mp4", "--audition", "ADIR", "--no-overwrite"]),
    ("--audition with a timecode", ["@pausestc.mov", "-o", "OUT.mov", "--audition", "ADIR"]),
    ("--filler without word timings", _P + ["--filler"]),
    ("--filler without word timings, no audio", ["@noaudio.mp4", "-o", "OUT.mp4", "--filler"]),
    ("--words without --filler", _P + ["--words", "w.json", "WRITE:w.json={}"]),
    ("--transcribe without --filler", _P + ["--transcribe"]),
    ("--engine without --transcribe", _P + ["--engine", "whisper.cpp"]),
    ("--engine bogus", _P + ["--engine", "bogus"]),
    ("--filler-lang without --filler", _P + ["--filler-lang", "ja"]),
    ("--filler-lang xx", _P + ["--filler-lang", "xx"]),
    ("--filler-pad -1", _P + ["--filler-pad=-1"]),
    ("--filler-pad 0.05 without --filler", _P + ["--filler-pad", "0.05"]),
    ("--filler-pad nan", _P + ["--filler-pad", "nan"]),
    ("--filler-list without --filler", _P + ["--filler-list"]),
    ("--filler-extra without --filler", _P + ["--filler-extra", "um"]),
    ("--sentence-min-silence without word timings", _P + ["--sentence-min-silence", "0.3"]),
    ("--sentence-margin-tail -1", _P + ["--sentence-margin-tail=-1"]),
    ("--sentence-margin-tail nan", _P + ["--sentence-margin-tail", "nan"]),
    ("--sentence flags with --speech-aware", _P + ["--sentence-min-silence", "0.3", "--speech-aware"]),
    ("--min shortened (ambiguous)", _P + ["--min", "1"]),
    ("--thr shortened", _PL + ["--thr", "-40"]),
]


def _said(*words, **more):
    """A transcript of `text start end` (a word alone carries no time), with whatever else its JSON holds."""
    out = []
    for w in words:
        text, *at = w.rsplit(" ", 2) if w.count(" ") > 1 else [w]
        out.append({"word": text, **({"start": float(at[0]), "end": float(at[1])} if at else {})})
    return "WRITE:w.json=" + json.dumps({"words": out, **more})


_W = ["--words", "w.json"]
_F = ["--filler", *_W]
_UM = _said("Um, 0.05 0.3", "hello 0.35 0.7", "there. 0.7 0.95", "So 1.9 2.1", "uh 2.15 2.4", "we 2.45 2.6", "umbrella. 2.6 2.95",
            "Hmm 3.8 4.0", "erm 4.02 4.3", "yes 4.4 4.7", "you 5.0 5.1", "know 5.12 5.3", "bye 5.4 5.6")
_JA = _said("えー 0.05 0.3", "と、 0.3 0.45", "その 0.5 0.6", "本 0.6 0.8", "です。 0.8 0.95", "なんか 2.0 2.3", "金 2.6 2.7", "えー 2.7 2.9",
            "えー 4.0 4.1", "と 4.3 4.5", "あの 5.0 5.2", language="ja")
_TOKENS = "WRITE:w.json=" + json.dumps({"result": {"language": "zh"}, "transcription": [{"tokens": [
    {"text": t, "offsets": {"from": a, "to": b}} for t, a, b in
    [("[_BEG_]", 0, 0), ("嗯", 100, 300), ("，", 300, 320), ("呃", 400, 600), ("你", 800, 900), ("好", 900, 990), (" OK", 2100, 2300), ("ay", 2300, 2500), ("嗯", 4000, 4200)]]}]})
SILENCE_CASES += [
    ("--filler", _P + _F + [_UM]),
    ("--filler --list", _PL + _F + [_UM]),
    ("--filler --filler-list", _P + _F + [_UM, "--filler-list"]),
    ("--filler, a dry run", _P + _F + [_UM, "--dry-run"]),
    ("--filler of a sound file", ["@pauses.wav", "-o", "OUT.wav", *_F, _UM]),
    ("--filler, the picture dropped", ["@pauses.mp4", "-o", "OUT.m4a", *_F, _UM]),
    ("--filler with --edl and --timemap", _P + _F + [_UM, "--edl", "OUT.txt", "--timemap", "OUT.json"]),
    ("--filler with --speech-aware", _PL + _F + [_UM, "--speech-aware"]),
    ("--filler with --margin 0", _PL + _F + [_UM, "--margin", "0"]),
    ("--filler with --min-keep 1", _P + _F + [_UM, "--min-keep", "1"]),
    ("--filler with --min-keep 9: nothing kept", _P + _F + [_UM, "--min-keep", "9"]),
    ("--filler with --max-cuts 2", _P + _F + [_UM, "--max-cuts", "2"]),
    ("--filler with --audition", _PL + _F + [_UM, "--audition", "ADIR"]),
    ("--filler-extra 'you know'", _PL + _F + [_UM, "--filler-extra", "you know, SO"]),
    ("--filler-extra like", _PL + _F + [_said("like 0.1 0.3", "it 0.4 0.6"), "--filler-extra", "like,like"]),
    ("--filler-keep", _PL + _F + [_UM, "--filler-keep", "um,uh"]),
    ("--filler-words", _PL + _F + [_UM, "WRITE:list.txt=hello\n\n there \nyes,bye\n", "--filler-words", "list.txt"]),
    ("--filler-words, missing", _PL + _F + [_UM, "--filler-words", "none.txt"]),
    ("--filler-words, empty", _PL + _F + [_UM, "WRITE:list.txt=", "--filler-words", "list.txt"]),
    ("--filler-pad 0.2", _PL + _F + [_UM, "--filler-pad", "0.2"]),
    ("--filler-pad 0", _PL + _F + [_UM, "--filler-pad", "0"]),
    ("--filler-lang de on an English one", _PL + _F + [_UM, "--filler-lang", "de"]),
    ("--filler, Japanese", _PL + _F + [_JA]),
    ("--filler, Japanese, --filler-keep", _PL + _F + [_JA, "--filler-keep", "なんか"]),
    ("--filler, Japanese by its name", _PL + _F + [_JA.replace('"ja"', '"Japanese"')]),
    ("--filler, whisper.cpp's tokens", _PL + _F + [_TOKENS]),
    ("--filler, segments", _PL + _F + ['WRITE:w.json={"language": "en-US", "segments": [{"start": 0, "words": [{"text": " Um", "start": "0.1", "end": 0.4, "probability": 0.5}, 3]}, null]}']),
    ("--filler, segments without words", _PL + _F + ['WRITE:w.json={"segments": [{"start": 0, "end": 2, "text": "um"}]}']),
    ("--filler, a bare list", _PL + _F + ['WRITE:w.json=[{"word": "uh", "start": 1.9, "end": 2.2}]']),
    ("--filler, no words", _PL + _F + ["WRITE:w.json={}"]),
    ("--filler, not JSON", _PL + _F + ["WRITE:w.json={nope"]),
    ("--filler, no such file", _PL + _F),
    ("--filler, a language without a list", _PL + _F + [_said("öh 0.1 0.3", language="sv")]),
    ("--filler, a language without a list, --filler-words", _PL + _F + [_said("öh 0.1 0.3", language="sv"), "WRITE:l.txt=öh", "--filler-words", "l.txt"]),
    ("--filler, a language in capitals", _PL + _F + [_said("ÄHM 0.1 0.3", "Äh, 0.5 0.7", language="DE_at")]),
    ("--filler, words without a time", _PL + _F + [_said("um", "hello 0.4 0.7", "uh")]),
    ("--filler, a word that ends before it starts", _PL + _F + [_said("um 0.5 0.5", "uh 0.9 0.6", "er 2.0 2.3")]),
    ("--filler, a long one", _PL + _F + [_said("uhh 0.1 0.3", "um 2.0 3.3", "ah 3.9 5.1")]),
    ("--filler, times in milliseconds", _PL + _F + [_said("um 100 300", "hello 400 700")]),
    ("--filler, out of order", _PL + _F + [_said("er 4.0 4.2", "um 0.1 0.3", "uh 2.0 2.3")]),
    ("--filler and --transcribe with --words", _PL + _F + [_UM, "--transcribe"]),
    ("--words over the output", ["@pauses.mp4", "-o", "w.json", *_F, _UM]),
    ("--sentence-min-silence", _P + _W + [_UM, "--min-silence", "0.9", "--sentence-min-silence", "0.3"]),
    ("--sentence-min-silence larger", _PL + _W + [_UM, "--min-silence", "0.3", "--sentence-min-silence", "0.8"]),
    ("--sentence-margin-tail", _P + _W + [_UM, "--sentence-margin-tail", "0.45", "--margin-tail", "0.1"]),
    ("--sentence-margin-tail 0", _PL + _W + [_UM, "--sentence-margin-tail", "0"]),
    ("--sentence flags with --filler", _P + _F + [_UM, "--sentence-min-silence", "0.3", "--sentence-margin-tail", "0.3"]),
    ("--sentence flags, no marks", _PL + _W + [_said("hello 0.1 0.9", "there 2.0 2.9"), "--sentence-min-silence", "0.3"]),
    ("--sentence flags, a closing quote", _PL + _W + [_said("\u201chello.\u201d 0.1 0.9", "there 2.0 2.9"), "--sentence-min-silence", "0.3"]),
    ("--sentence flags, no words", _PL + _W + ["WRITE:w.json={}", "--sentence-min-silence", "0.3"]),
    ("--sentence flags, no usable word", _PL + _W + [_said("hello. 0.9 0.9"), "--sentence-min-silence", "0.3"]),
    ("--sentence flags, not JSON", _PL + _W + ["WRITE:w.json=[1,", "--sentence-margin-tail", "0.3"]),
]

_CG = ["@gop.mp4", "-o", "OUT.mp4"]
CUT_CASES = [
    ("fractional SMPTE seconds", _CG + ["--start", "00:00:01.5:00@25", "--end", "2.5", "--accurate"]),
    ("a span between keyframes", _CG + ["--start", "1.5", "--end", "3.5"]),
    ("a span on keyframes", _CG + ["--start", "1", "--end", "3"]),
    ("a span from 0", _CG + ["--start", "0", "--end", "2"]),
    ("a time as m:s", _CG + ["--start", "0:01", "--end", "0:02.5"]),
    ("a time as hh:mm:ss.ms", _CG + ["--start", "00:00:01.200", "--end", "00:00:02.400"]),
    ("a time as SMPTE hh:mm:ss:ff", _CG + ["--start", "00:00:01:15", "--end", "00:00:03:00"]),
    ("a time in ms on a frame", _CG + ["--start", "1.033", "--end", "2.067"]),
    ("--duration", _CG + ["--start", "1", "--duration", "1.5"]),
    ("--duration with --end", _CG + ["--start", "1", "--end", "2", "--duration", "1"]),
    ("--duration 0", _CG + ["--start", "1", "--duration", "0"]),
    ("--duration -1", _CG + ["--start", "1", "--duration=-1"]),
    ("--duration nan", _CG + ["--start", "1", "--duration", "nan"]),
    ("--duration 1e308", _CG + ["--start", "1", "--duration", "1e308"]),
    ("only --end", _CG + ["--end", "2"]),
    ("only --start", _CG + ["--start", "4"]),
    ("an end past the input", _CG + ["--start", "1", "--end", "999"]),
    ("an end of 1e308", _CG + ["--start", "0", "--end", "1e308"]),
    ("into Matroska", ["@gop.mp4", "-o", "OUT.mkv", "--start", "1.5", "--end", "3"]),
    ("from Matroska", ["@gop.mkv", "-o", "OUT.mkv", "--start", "1.5", "--end", "3"]),
    ("from MPEG-TS", ["@gop.ts", "-o", "OUT.mp4", "--start", "1.5", "--end", "3"]),
    ("from MPEG-TS into TS", ["@gop.ts", "-o", "OUT.ts", "--start", "1", "--end", "3"]),
    ("no B-frames", ["@gopnob.mp4", "-o", "OUT.mp4", "--start", "1.5", "--end", "3"]),
    ("an open GOP", ["@opengop.mp4", "-o", "OUT.mp4", "--start", "1.5", "--end", "3"]),
    ("a negative start", _CG + ["--start", "-1", "--end", "2"]),
    ("a negative end", _CG + ["--start", "0", "--end=-2"]),
    ("an end before the start", _CG + ["--start", "3", "--end", "2"]),
    ("a zero-length span", _CG + ["--start", "1", "--end", "1"]),
    ("a span shorter than a frame", _CG + ["--start", "1", "--end", "1.01"]),
    ("a start past the input", _CG + ["--start", "50", "--end", "60"]),
    ("a start at the end", _CG + ["--start", "5"]),
    ("--start nan", _CG + ["--start", "nan", "--end", "2"]),
    ("--end inf", _CG + ["--start", "0", "--end", "inf"]),
    ("--start abc", _CG + ["--start", "abc", "--end", "2"]),
    ("--start empty", _CG + ["--start", "", "--end", "2"]),
    ("--accurate", _CG + ["--start", "1.2", "--end", "2.7", "--accurate"]),
    ("--accurate --no-keep-hevc", _CG + ["--start", "1.2", "--end", "2.7", "--accurate", "--no-keep-hevc"]),
    ("--accurate --preset ultrafast", _CG + ["--start", "1.2", "--end", "2.7", "--accurate", "--preset", "ultrafast"]),
    ("--accurate into Matroska", ["@gop.mp4", "-o", "OUT.mkv", "--start", "0.5", "--end", "1.5", "--accurate"]),
    ("--accurate from MPEG-TS", ["@gop.ts", "-o", "OUT.mp4", "--start", "1.5", "--end", "3", "--accurate"]),
    ("--tolerance 0.1", _CG + ["--start", "1.5", "--end", "3", "--tolerance", "0.1"]),
    ("--tolerance 0.1 --no-edit-list", _CG + ["--start", "1.5", "--end", "3", "--tolerance", "0.1", "--no-edit-list"]),
    ("--tolerance 0", _CG + ["--start", "1", "--end", "3", "--tolerance", "0"]),
    ("--tolerance -1", _CG + ["--start", "1.5", "--end", "3", "--tolerance", "-1", "--no-edit-list"]),
    ("--tolerance -5", _CG + ["--start", "1.5", "--end", "3", "--tolerance=-5"]),
    ("--tolerance 1e9", _CG + ["--start", "1.5", "--end", "3", "--tolerance", "1e9"]),
    ("--tolerance nan", _CG + ["--start", "1.5", "--end", "3", "--tolerance", "nan"]),
    ("--no-edit-list", _CG + ["--start", "1.5", "--end", "3", "--no-edit-list"]),
    ("--no-edit-list on a keyframe", _CG + ["--start", "2", "--end", "3", "--no-edit-list"]),
    ("--edit-list", _CG + ["--start", "1.5", "--end", "3", "--edit-list"]),
    ("--edit-list and --no-edit-list", _CG + ["--start", "1.5", "--end", "3", "--edit-list", "--no-edit-list"]),
    ("--keep-hevc and --no-keep-hevc", _CG + ["--start", "1.5", "--end", "3", "--keep-hevc", "--no-keep-hevc"]),
    ("--vfr-guard average on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--start", "0.2", "--end", "1.5", "--vfr-guard", "average"]),
    ("--vfr-guard off on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--start", "0", "--end", "1.5", "--vfr-guard", "off"]),
    ("--vfr-guard sampled on a VFR clip", ["@vfraudio.mp4", "-o", "OUT.mp4", "--start", "0.2", "--end", "1.5"]),
    ("--vfr-guard average on a constant clip", _CG + ["--start", "1", "--end", "3", "--vfr-guard", "average"]),
    ("--vfr-guard bogus", _CG + ["--start", "1", "--end", "3", "--vfr-guard", "bogus"]),
    ("a WAV span", ["@tone.wav", "-o", "OUT.wav", "--start", "0.5", "--end", "1.5"]),
    ("a WAV span --accurate", ["@tone.wav", "-o", "OUT.wav", "--start", "0.5", "--end", "1.5", "--accurate"]),
    ("a WAV into FLAC --accurate", ["@tone.wav", "-o", "OUT.flac", "--start", "0.25", "--end", "1.75", "--accurate"]),
    ("AAC into WAV", ["@tone.m4a", "-o", "OUT.wav", "--start", "0.5", "--end", "1.5"]),
    ("AAC span", ["@tone5.m4a", "-o", "OUT.m4a", "--start", "1", "--end", "3"]),
    ("sound out of a video", ["@gop.mp4", "-o", "OUT.m4a", "--start", "1.2", "--end", "2.2"]),
    ("sound out of a video into WAV", ["@gop.mp4", "-o", "OUT.wav", "--start", "1.2", "--end", "2.2"]),
    ("sound out of a video into MP3", ["@gop.mp4", "-o", "OUT.mp3", "--start", "1.2", "--end", "2.2"]),
    ("a late sound copied out", ["@late.mp4", "-o", "OUT.m4a", "--start", "0", "--end", "1"]),
    ("a late sound copied out, a dry run", ["@late.mp4", "-o", "OUT.m4a", "--start", "0", "--end", "1", "--dry-run"]),
    ("a late sound", ["@late.mp4", "-o", "OUT.mp4", "--start", "0.1", "--end", "1.2"]),
    ("a late sound --accurate", ["@late.mp4", "-o", "OUT.mp4", "--start", "0.1", "--end", "1.2", "--accurate"]),
    ("a late sound in MPEG-TS", ["@late.ts", "-o", "OUT.mp4", "--start", "0.5", "--end", "1.5"]),
    ("a late sound in MPEG-TS into M4A --accurate", ["@late.ts", "-o", "OUT.m4a", "--start", "0.5", "--end", "1.5", "--accurate"]),
    ("a sound longer than its picture", ["@longsound.mp4", "-o", "OUT.mp4", "--start", "0.5"]),
    ("a timecode, copied", ["@tc.mov", "-o", "OUT.mov", "--start", "0.5", "--end", "1.5"]),
    ("a timecode, re-encoded", ["@tc.mov", "-o", "OUT.mov", "--start", "0.5", "--end", "1.5", "--accurate"]),
    ("a 25 fps timecode, re-encoded", ["@tc25.mov", "-o", "OUT.mov", "--start", "0.48", "--end", "1.5", "--accurate"]),
    ("chapters, copied", ["@chapters.mp4", "-o", "OUT.mp4", "--start", "0.5", "--end", "1.8"]),
    ("chapters, re-encoded", ["@chapters.mp4", "-o", "OUT.mp4", "--start", "0.5", "--end", "1.8", "--accurate"]),
    ("subtitles into Matroska", ["@subs.mp4", "-o", "OUT.mkv", "--start", "0", "--end", "1.5"]),
    ("two audio tracks, re-encoded", ["@twoaudio.mp4", "-o", "OUT.mp4", "--start", "0.5", "--end", "1.5", "--accurate"]),
    ("--segments between keyframes", _CG + ["--segments", "0.5-1.5,3.2-4"]),
    ("--segments on keyframes", _CG + ["--segments", "1-2,3-4"]),
    ("--segments on keyframes, to the end", _CG + ["--segments", "1-2,3-5"]),
    ("--segments into Matroska", ["@gop.mp4", "-o", "OUT.mkv", "--segments", "1-2,3-4"]),
    ("--segments from Matroska", ["@gop.mkv", "-o", "OUT.mkv", "--segments", "1-2,3-4"]),
    ("--segments from MPEG-TS", ["@gop.ts", "-o", "OUT.mp4", "--segments", "1-2,3-4"]),
    ("--segments with no B-frames", ["@gopnob.mp4", "-o", "OUT.mp4", "--segments", "1-2,3-4"]),
    ("--segments with no B-frames between keyframes", ["@gopnob.mp4", "-o", "OUT.mp4", "--segments", "0.5-1.5,3.2-4"]),
    ("--segments on an open GOP", ["@opengop.mp4", "-o", "OUT.mp4", "--segments", "1-2,3-4"]),
    ("--segments --tolerance 0.1", _CG + ["--segments", "1.5-2,3-4", "--tolerance", "0.1"]),
    ("--segments --tolerance -1", ["@gopnob.mp4", "-o", "OUT.mp4", "--segments", "1.5-2,3-4", "--tolerance", "-1"]),
    ("--segments --accurate", _CG + ["--segments", "0.5-1.5,3.2-4", "--accurate"]),
    ("--segments --accurate --no-declick", _CG + ["--segments", "0.5-1.5,3.2-4", "--accurate", "--no-declick"]),
    ("--segments --accurate --declick-ms 50", _CG + ["--segments", "0.5-1.5,3.2-4", "--accurate", "--declick-ms", "50"]),
    ("--segments --accurate --declick-ms 0", _CG + ["--segments", "0.5-1.5,3.2-4", "--accurate", "--declick-ms", "0"]),
    ("--declick-ms and --no-declick", _CG + ["--segments", "1-2,3-4", "--declick-ms", "50", "--no-declick"]),
    ("--declick-ms -1", _CG + ["--segments", "1-2,3-4", "--declick-ms=-1"]),
    ("--declick-ms 1e9", _CG + ["--segments", "1-2,3-4", "--declick-ms", "1e9"]),
    ("--declick-ms on one span", _CG + ["--start", "1", "--end", "2", "--declick-ms", "50"]),
    ("--no-declick on one span", _CG + ["--start", "1", "--end", "2", "--no-declick"]),
    ("--segments repeated", _CG + ["--segments", "1-2,1-2"]),
    ("--segments out of order", _CG + ["--segments", "3-4,1-2"]),
    ("--segments with a timecode", ["@tc.mov", "-o", "OUT.mov", "--segments", "0-0.5,1-1.5", "--accurate"]),
    ("--segments with chapters", ["@chapters.mp4", "-o", "OUT.mp4", "--segments", "0-0.5,1.2-1.8", "--accurate"]),
    ("--segments past the picture's end (held)", ["@longsound.mp4", "-o", "OUT.mp4", "--segments", "0.5-1.4,0-0.5"]),
    ("--segments just past the picture's end", ["@longsound.mp4", "-o", "OUT.mp4", "--segments", "0.5-1.02,0-0.5", "--accurate"]),
    ("--segments of a WAV", ["@tone.wav", "-o", "OUT.wav", "--segments", "0-0.5,1-1.5"]),
    ("--segments of AAC", ["@tone5.m4a", "-o", "OUT.m4a", "--segments", "0-1,2-3"]),
    ("--segments of a WAV --accurate", ["@tone.wav", "-o", "OUT.wav", "--segments", "0-0.5,1-1.5", "--accurate"]),
    ("--segments, sound out of a video", ["@gop.mp4", "-o", "OUT.m4a", "--segments", "0.5-1,2-3"]),
    ("--segments with no audio", ["@opengop.mp4", "-o", "OUT.mp4", "--segments", "1-2,3-4", "--accurate"]),
    ("33 segments (joined in chunks)", _CG + ["--segments", "0.00-0.10,0.15-0.25,0.30-0.40,0.45-0.55,0.60-0.70,0.75-0.85,0.90-1.00,1.05-1.15,1.20-1.30,1.35-1.45,1.50-1.60,1.65-1.75,1.80-1.90,1.95-2.05,2.10-2.20,2.25-2.35,2.40-2.50,2.55-2.65,2.70-2.80,2.85-2.95,3.00-3.10,3.15-3.25,3.30-3.40,3.45-3.55,3.60-3.70,3.75-3.85,3.90-4.00,4.05-4.15,4.20-4.30,4.35-4.45,4.50-4.60,4.65-4.75,4.80-4.90", "--accurate"]),
    ("33 segments of a WAV", ["@tone.wav", "-o", "OUT.wav", "--segments", "0.00-0.04,0.06-0.10,0.12-0.16,0.18-0.22,0.24-0.28,0.30-0.34,0.36-0.40,0.42-0.46,0.48-0.52,0.54-0.58,0.60-0.64,0.66-0.70,0.72-0.76,0.78-0.82,0.84-0.88,0.90-0.94,0.96-1.00,1.02-1.06,1.08-1.12,1.14-1.18,1.20-1.24,1.26-1.30,1.32-1.36,1.38-1.42,1.44-1.48,1.50-1.54,1.56-1.60,1.62-1.66,1.68-1.72,1.74-1.78,1.80-1.84,1.86-1.90,1.92-1.96", "--accurate"]),
    ("--segments 1", _CG + ["--segments", "1"]),
    ("--segments 2-1", _CG + ["--segments", "2-1"]),
    ("--segments -1-2", _CG + ["--segments=-1-2"]),
    ("--segments ,", _CG + ["--segments", ","]),
    ("--segments abc-2", _CG + ["--segments", "abc-2"]),
    ("--segments past the end", _CG + ["--segments", "1-2,9-10"]),
    ("--segments with --start", _CG + ["--segments", "1-2,3-4", "--start", "1"]),
    ("--segments, a dry run", _CG + ["--segments", "1-2,3-4", "--dry-run"]),
    ("--segments --accurate, a dry run", _CG + ["--segments", "1-2,3-4", "--accurate", "--dry-run"]),
    ("--segments, without --json", _CG + ["--segments", "1-2,3-4", "NOJSON"]),
    ("--segments --json-brief", _CG + ["--segments", "1-2,3-4", "--json-brief"]),
    ("--remove", _CG + ["--remove", "1-2"]),
    ("--remove two ranges", _CG + ["--remove", "0-1,2-3"]),
    ("--remove overlapping", _CG + ["--remove", "1-2.5,2-3"]),
    ("--remove from before 0", _CG + ["--remove=-1-1"]),
    ("--remove the whole file", _CG + ["--remove", "0-10"]),
    ("--remove outside the file", _CG + ["--remove", "20-30"]),
    ("--remove with --start", _CG + ["--remove", "1-2", "--start", "0"]),
    ("--remove with --snap beats", _CG + ["--remove", "1-2", "--snap", "beats"]),
    ("--remove --accurate", _CG + ["--remove", "1-2", "--accurate"]),
    ("--remove of a sound past its picture", ["@longsound.mp4", "-o", "OUT.mp4", "--remove", "0.2-0.98"]),
    ("--remove leaving sound only", ["@longsound.mp4", "-o", "OUT.mp4", "--remove", "0-1"]),
    ("--remove, a dry run", _CG + ["--remove", "1-2", "--dry-run"]),
    ("--smart with --accurate", _CG + ["--start", "1", "--end", "2", "--smart", "--accurate"]),
    ("--smart", _CG + ["--start", "1.2", "--end", "3.4", "--smart"]),
    ("--smart, no frames reordered", ["@gopnob.mp4", "-o", "OUT.mp4", "--start", "0.7", "--end", "4.1", "--smart"]),
    ("--smart from keyframe to keyframe", _CG + ["--start", "1", "--end", "3", "--smart"]),
    ("--smart to the end", _CG + ["--start", "2.3", "--smart"]),
    ("--smart inside one group", _CG + ["--start", "1.2", "--end", "1.6", "--smart"]),
    ("--smart --segments", _CG + ["--segments", "0.4-1.7,2.2-4.6", "--smart"]),
    ("--smart --segments, no fade", _CG + ["--segments", "0.4-1.7,2.2-4.6", "--smart", "--no-declick"]),
    ("--smart --remove", _CG + ["--remove", "1.3-2.6", "--smart"]),
    ("--smart into .mkv", ["@gop.mkv", "-o", "OUT.mkv", "--start", "1.2", "--end", "3.4", "--smart"]),
    ("--smart into .mov", ["@gop.mp4", "-o", "OUT.mov", "--start", "1.2", "--end", "3.4", "--smart"]),
    ("--smart of a transport stream", ["@gop.ts", "-o", "OUT.mp4", "--start", "1.2", "--end", "3.4", "--smart"]),
    ("--smart, --quality 28", _CG + ["--start", "1.2", "--end", "3.4", "--smart", "--quality", "28", "--preset", "fast"]),
    ("--smart, a dry run", _CG + ["--start", "1.2", "--end", "3.4", "--smart", "--dry-run"]),
    ("--smart of a missing input, a dry run", ["MISSING.mp4", "-o", "OUT.mp4", "--start", "1.2", "--end", "3.4", "--smart", "--dry-run"]),
    ("--smart, the output exists", ["@gop.mp4", "-o", "EXISTS.mp4", "--start", "1.2", "--end", "3.4", "--smart", "--no-overwrite"]),
    ("--smart over an output", ["@gop.mp4", "-o", "EXISTS.mp4", "--start", "1.2", "--end", "3.4", "--smart"]),
    ("--smart without the picture", ["@gop.mp4", "-o", "OUT.m4a", "--start", "1.2", "--end", "3.4", "--smart"]),
    ("--smart into .ts", ["@gop.mp4", "-o", "OUT.ts", "--start", "1.2", "--end", "3.4", "--smart"]),
    ("--smart of open groups", ["@opengop.mp4", "-o", "OUT.mp4", "--start", "1.2", "--end", "3.4", "--smart"]),
    ("--smart of ten bits", ["@tenbit.mkv", "-o", "OUT.mkv", "--start", "0.2", "--end", "0.8", "--smart"]),
    ("--smart of an interlaced picture", ["@interlaced.mp4", "-o", "OUT.mp4", "--start", "0.2", "--end", "0.8", "--smart"]),
    ("--smart of a picture with a wandering rate", ["@vfr.mp4", "-o", "OUT.mp4", "--start", "0.2", "--end", "1.5", "--smart"]),
    ("--smart with --codec", _CG + ["--start", "1.2", "--end", "3.4", "--smart", "--codec", "hevc"]),
    ("--audition", _CG + ["--segments", "0.4-1.7,2.2-4.6", "--audition", "ADIR"]),
    ("--audition, three parts, --accurate", _CG + ["--segments", "0-1.1,2-2.4,3-5", "--accurate", "--audition", "ADIR", "--audition-seconds", "0.8"]),
    ("--audition of a copy", _CG + ["--segments", "0-1,2-3", "--audition", "ADIR"]),
    ("--audition with --smart", _CG + ["--segments", "0.4-1.7,2.2-4.6", "--smart", "--audition", "ADIR"]),
    ("--audition of a sound file", ["@tone.wav", "-o", "OUT.wav", "--segments", "0-0.7,1.2-1.9", "--audition", "ADIR"]),
    ("--audition, a dry run", _CG + ["--segments", "0.4-1.7,2.2-4.6", "--audition", "ADIR", "--dry-run"]),
    ("--audition of one range", _CG + ["--start", "1", "--end", "2", "--audition", "ADIR"]),
    ("--audition into a missing folder", _CG + ["--segments", "0-1,2-3", "--audition", "nodir"]),
    ("--audition-seconds alone", _CG + ["--segments", "0-1,2-3", "--audition-seconds", "1"]),
    ("full-width digits", _CG + ["--start", "１", "--end", "２.５"]),
    ("--segments in full-width digits", _CG + ["--segments", "１-２,３-４"]),
    ("--snap beats", ["@beat.mp4", "-o", "OUT.mp4", "--segments", "1.05-2.93,4.4-6.55", "--snap", "beats"]),
    ("--snap beats, one range", ["@beat.mp4", "-o", "OUT.mp4", "--start", "0.45", "--end", "3.08", "--snap", "beats", "--accurate"]),
    ("--snap beats where nothing sounds", ["@beat.mp4", "-o", "OUT.mp4", "--segments", "7.1-9.05,10.6-12.4", "--snap", "beats"]),
    ("--snap beats, a segment that would vanish", ["@beat.mp4", "-o", "OUT.mp4", "--segments", "1.02-1.1,2-3", "--snap", "beats"]),
    ("--snap-tolerance 0.3", ["@beat.mp4", "-o", "OUT.mp4", "--segments", "1.2-2.8,4.4-6.7", "--snap", "beats", "--snap-tolerance", "0.3"]),
    ("--snap beats of the whole file", ["@beat.mp4", "-o", "OUT.mp4", "--snap", "beats"]),
    ("--snap beats of a hiss", ["@hiss.wav", "-o", "OUT.wav", "--start", "1", "--end", "3", "--snap", "beats"]),
    ("--snap beats without sound", ["@noaudio.mp4", "-o", "OUT.mp4", "--start", "0.2", "--end", "0.9", "--snap", "beats"]),
    ("--min-confidence 0", ["@beat.mp4", "-o", "OUT.mp4", "--start", "1", "--end", "3", "--snap", "beats", "--min-confidence", "0"]),
    ("--snap-source a sound", ["@gop.mp4", "-o", "OUT.mp4", "--start", "1.05", "--end", "2.9", "--snap", "beats", "--snap-source", "@beat.wav"]),
    ("--snap-source a document", ["@gop.mp4", "-o", "OUT.mp4", "--start", "1.05", "--end", "2.9", "--snap", "beats", "--snap-source", "g.json",
                                  'WRITE:g.json={"beats": [1, 2, 3], "beat_grid": {"tempo_bpm": 60, "confidence": 0.9, "supported_beats": [1, 3]}}']),
    ("--snap-source without supported beats", ["@gop.mp4", "-o", "OUT.mp4", "--start", "1.05", "--end", "2.9", "--snap", "beats", "--snap-source", "g.json",
                                               'WRITE:g.json={"beats": [1, 2, 3], "beat_grid": {"tempo_bpm": 60, "confidence": 0.9}}']),
    ("--snap-source, nothing supported", ["@gop.mp4", "-o", "OUT.mp4", "--start", "1.05", "--end", "2.9", "--snap", "beats", "--snap-source", "g.json",
                                          'WRITE:g.json={"beats": [1, 2, 3], "beat_grid": {"tempo_bpm": 60, "confidence": 0.9, "supported_beats": []}}']),
    ("--snap-source without a tempo", ["@gop.mp4", "-o", "OUT.mp4", "--start", "1.05", "--end", "2.9", "--snap", "beats", "--snap-source", "g.json",
                                       'WRITE:g.json={"beats": [1, 2, 3], "beat_grid": {"confidence": 0.9}}']),
    ("--snap-source with another document", ["@gop.mp4", "-o", "OUT.mp4", "--start", "1.05", "--end", "2.9", "--snap", "beats", "--snap-source", "g.json", "WRITE:g.json={}"]),
    ("--snap-source a list", ["@gop.mp4", "-o", "OUT.mp4", "--start", "1.05", "--end", "2.9", "--snap", "beats", "--snap-source", "g.json", "WRITE:g.json=[1]"]),
    ("--snap-source no sound", ["@gop.mp4", "-o", "OUT.mp4", "--start", "1.05", "--end", "2.9", "--snap", "beats", "--snap-source", "@noaudio.mp4"]),
    ("--words alone", _CG + ["--words", "w.json"]),
    ("--word-segments", _P + _W + [_UM, "--word-segments", "0-2,8,12"]),
    ("--word-segments --accurate", _P + _W + [_UM, "--word-segments", "0-2,5-6", "--accurate"]),
    ("--word-segments with --margin", _P + _W + [_UM, "--word-segments", "0-2,3-4,5-6", "--margin", "0.2"]),
    ("--word-segments with its own margins", _P + _W + [_UM, "--word-segments", "3-6,9", "--margin", "0.1", "--margin-lead", "0", "--margin-tail", "0.3"]),
    ("--word-segments of a sound file", ["@pauses.wav", "-o", "OUT.wav", *_W, _UM, "--word-segments", "0-1,3-4"]),
    ("--word-segments, the picture dropped", ["@pauses.mp4", "-o", "OUT.m4a", *_W, _UM, "--word-segments", "0-1,3-4"]),
    ("--word-segments, a dry run", _P + _W + [_UM, "--word-segments", "0-1", "--dry-run"]),
    ("--onset-search", _P + _W + [_UM, "--word-segments", "3-4,7-8,10", "--onset-search", "0.3"]),
    ("--onset-search where nothing rises", _P + _W + [_UM, "--word-segments", "1", "--onset-search", "0.1"]),
    ("--onset-search, a window without room", _P + _W + [_UM, "--word-segments", "1", "--onset-search", "0.005"]),
    ("--onset-search 0", _P + _W + [_UM, "--word-segments", "1", "--onset-search", "0"]),
    ("--onset-search of a silent file", ["@noaudio.mp4", "-o", "OUT.mp4", *_W, _UM, "--word-segments", "1", "--onset-search", "0.1"]),
    ("--word-segments, spaces in it", _P + _W + [_UM, "--word-segments", " 0 - 1 , 3 "]),
    ("--word-segments, full-width numbers", _P + _W + [_UM, "--word-segments", "０-１"]),
    ("--word-segments past the end", _P + _W + [_UM, "--word-segments", "0-99"]),
    ("--word-segments backwards", _P + _W + [_UM, "--word-segments", "4-2"]),
    ("--word-segments out of order", _P + _W + [_UM, "--word-segments", "4-5,0-1"]),
    ("--word-segments, no numbers", _P + _W + [_UM, "--word-segments", "first"]),
    ("--word-segments, a word without a time", _P + _W + [_said("um", "hello 0.4 0.7"), "--word-segments", "0"]),
    ("--word-segments, times that go back", _P + _W + [_said("um 0.7 0.4"), "--word-segments", "0"]),
    ("--word-segments, no words", _P + _W + ["WRITE:w.json={}", "--word-segments", "0"]),
    ("--word-segments, beyond the file", _P + _W + [_said("um 8 9"), "--word-segments", "0"]),
    ("--word-segments, tokens", _P + _W + [_TOKENS, "--word-segments", "0-1,3-4"]),
    ("--word-segments with --start", _CG + ["--words", "w.json", "--word-segments", "0-1", "--start", "1"]),
    ("--margin -1", _CG + ["--words", "w.json", "--word-segments", "0-1", "--margin=-1"]),
    ("--audition-seconds alone", _CG + ["--start", "1", "--end", "2", "--audition-seconds", "1"]),
    ("--snap-tolerance without --snap beats", _CG + ["--start", "1", "--end", "2", "--snap-tolerance", "0.2"]),
    ("--snap-source is the output", _CG + ["--start", "1", "--end", "2", "--snap-source", "OUT.mp4"]),
    ("a dry run", _CG + ["--start", "1.5", "--end", "3", "--dry-run"]),
    ("a dry run --accurate", _CG + ["--start", "1.5", "--end", "3", "--accurate", "--dry-run"]),
    ("--start shortened", _CG + ["--sta", "1", "--end", "2"]),
    ("a misspelt cut flag", _CG + ["--start", "1", "--endd", "2"]),
]

_B = ["--insert", "@vertical.mp4"]
BROLL_CASES = [
    ("a cutaway", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration", "0.5"]),
    ("--end", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--end", "1.2"]),
    ("--from 0.2", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration", "0.5", "--from", "0.2"]),
    ("--from 0.041 --duration 0.034", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration", "0.034", "--from", "0.041"]),
    ("--broll --start", ["@sdr.mp4", "-o", "OUT.mp4", "--broll", "@vertical.mp4", "--start", "1", "--duration", "0.5"]),
    ("the default length", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0"]),
    ("--audio b", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration", "0.5", "--audio", "b"]),
    ("--audio mix", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration", "0.5", "--audio", "mix"]),
    ("--audio b, a B-roll with no sound", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@noaudio.mp4", "--at", "0.5", "--audio", "b"]),
    ("--audio mix, an A-roll with no sound", ["@noaudio.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration", "0.5", "--audio", "mix"]),
    ("--audio a, an A-roll with no sound", ["@noaudio.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration", "0.5"]),
    ("--audio b on a late sound", ["@late.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.2", "--duration", "0.5", "--audio", "b"]),
    ("--audio b, a late B-roll sound", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@late.mp4", "--at", "0.5", "--duration", "0.5", "--audio", "b"]),
    ("--audio bogus", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--audio", "bogus"]),
    ("two cutaways", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.2", "--insert", "@noaudio.mp4", "--at", "1.2", "--duration", "0.5"]),
    ("two cutaways out of order, per-cut --duration", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "1.2", "--insert", "@noaudio.mp4",
                                                                                         "--at", "0.2", "--duration", "0.5", "--duration", "0.3"]),
    ("two cutaways mixed", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.2", "--insert", "@sdr.mp4", "--at", "1.2", "--duration", "0.5",
                                                                   "--audio", "mix", "--from", "0.1"]),
    ("overlapping cutaways", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "1", "--insert", "@noaudio.mp4", "--at", "0.5", "--duration", "0.8"]),
    ("--at once for two --insert", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--insert", "@noaudio.mp4", "--at", "0.5"]),
    ("--duration three times for two", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.1", "--insert", "@noaudio.mp4", "--at", "1",
                                                                             "--duration", "0.2", "--duration", "0.2", "--duration", "0.2"]),
    ("--duration and --end", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration", "0.5", "--end", "1"]),
    ("--duration 0", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration", "0"]),
    ("--duration -1", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration=-1"]),
    ("--duration nan", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration", "nan"]),
    ("--duration 1e308", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration", "1e308"]),
    ("--duration 0.01 (less than a frame)", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.51", "--duration", "0.01"]),
    ("--end before --at", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "1", "--end", "0.5"]),
    ("--at past the end", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "3", "--duration", "0.5"]),
    ("--at -1", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at=-1", "--duration", "0.5"]),
    ("--at abc", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "abc", "--duration", "0.5"]),
    ("--at 00:00:00:15 (the A-roll's fps)", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "00:00:00:15", "--duration", "0.5"]),
    ("--at a source timecode past the end", ["@tc.mov", "-o", "OUT.mov"] + _B + ["--at", "10:00:01:00", "--duration", "0.5"]),
    ("a cutaway that runs past the end", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "1.5", "--duration", "1"]),
    ("a B-roll shorter than asked", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.2", "--duration", "1.5"]),
    ("a B-roll shorter than asked, a dry run", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.2", "--duration", "1.5", "--dry-run"]),
    ("--from past the B-roll", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.2", "--duration", "0.5", "--from", "5"]),
    ("--pad-color red", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration", "0.5", "--pad-color", "red"]),
    ("--pad-color 0x204060 on BT.601", ["@bt601a.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.2", "--duration", "0.5", "--pad-color", "0x204060"]),
    ("--pad-color bogus", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--pad-color", "bogus"]),
    ("a still B-roll", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@still.png", "--at", "0.5", "--duration", "0.5"]),
    ("a still B-roll, --from", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@still.jpg", "--at", "0.5", "--duration", "0.1", "--from", "0.041"]),
    ("a non-square-pixel B-roll", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@sar.mp4", "--at", "0.5", "--duration", "0.5"]),
    ("a rotated B-roll", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@rotated.mp4", "--at", "0.5", "--duration", "0.5"]),
    ("an RGB B-roll", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@rgb.mov", "--at", "0.5", "--duration", "0.5"]),
    ("a BT.601 B-roll", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@bt601.mp4", "--at", "0.5", "--duration", "0.5"]),
    ("a full-range B-roll", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@fullrange.mp4", "--at", "0.5", "--duration", "0.5"]),
    ("a VFR B-roll", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@vfr.mp4", "--at", "0.5", "--duration", "0.5"]),
    ("an HDR B-roll", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@hdr.mp4", "--at", "0.5", "--duration", "0.5"]),
    ("an SDR B-roll over HDR", ["@hdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.2", "--duration", "0.4", "NONDET"]),
    ("an RGB B-roll over HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--insert", "@rgb.mov", "--at", "0.2", "--duration", "0.4", "NONDET"]),
    ("over a 25 fps timecode clip", ["@tc25.mov", "-o", "OUT.mov"] + _B + ["--at", "0.5", "--duration", "0.5", "--audio", "mix"]),
    ("a missing B-roll", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "nob.mp4", "--at", "0.5"]),
    ("a sound as the B-roll", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@tone.wav", "--at", "0.5"]),
    ("a sound as the A-roll", ["@tone.wav", "-o", "OUT.mp4"] + _B + ["--at", "0.5"]),
    ("no --insert", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "0.5"]),
    ("no --at", ["@sdr.mp4", "-o", "OUT.mp4"] + _B),
    ("a dry run of a missing B-roll", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "nob.mp4", "--at", "0.5", "--dry-run"]),
    ("a dry run, --audio mix", ["@sdr.mp4", "-o", "OUT.mp4"] + _B + ["--at", "0.5", "--duration", "0.5", "--audio", "mix", "--dry-run"]),
    ("--ins shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--ins", "@vertical.mp4", "--at", "0.5"]),
]

_S = ["@camA.mp4", "@camB.mp4"]
SYNC_CASES = [
    ("two cameras, measured", _S),
    ("two cameras, measured, without --json", _S + ["NOJSON"]),
    ("a camera and a recorder", ["@camA.mp4", "@mic.wav"]),
    ("a camera and a recorder, without --json", ["@camA.mp4", "@mic.wav", "NOJSON"]),
    ("three sources", _S + ["@mic.wav", "@camV.mp4"]),
    ("three sources, without --json", _S + ["@mic.wav", "NOJSON"]),
    ("three sources, --fix-drift", _S + ["@mic.wav", "--fix-drift", "NOJSON"]),
    ("the same file twice", ["@camA.mp4", "@camA.mp4"]),
    ("a sine against noise", ["@sdr.mp4", "@camA.mp4"]),
    ("--fine-ms 0", _S + ["--fine-ms", "0"]),
    ("--fine-ms 0.25", _S + ["--fine-ms", "0.25"]),
    ("--fine-ms 30 (coarser than --step-ms)", _S + ["--fine-ms", "30"]),
    ("--fine-ms -1", _S + ["--fine-ms=-1"]),
    ("--fine-ms nan", _S + ["--fine-ms", "nan"]),
    ("--step-ms 7", _S + ["--step-ms", "7"]),
    ("--step-ms 0", _S + ["--step-ms", "0"]),
    ("--step-ms -1", _S + ["--step-ms=-1"]),
    ("--step-ms 1e9", _S + ["--step-ms", "1e9"]),
    ("--step-ms 500 (too few blocks)", _S + ["--step-ms", "500"]),
    ("--max-offset 0", _S + ["--max-offset", "0"]),
    ("--max-offset -1", _S + ["--max-offset=-1"]),
    ("--max-offset 0.1", _S + ["--max-offset", "0.1"]),
    ("--max-offset 1e308", _S + ["--max-offset", "1e308"]),
    ("--max-offset inf", _S + ["--max-offset", "inf"]),
    ("--analyze-seconds 0", _S + ["--analyze-seconds", "0"]),
    ("--analyze-seconds 901", _S + ["--analyze-seconds", "901"]),
    ("--analyze-seconds 0.1 (too little audio)", _S + ["--analyze-seconds", "0.1"]),
    ("--analyze-seconds 2", _S + ["--analyze-seconds", "2"]),
    ("--fix-drift on short clips", _S + ["--fix-drift"]),
    ("--fix-drift on short clips, without --json", _S + ["--fix-drift", "NOJSON"]),
    ("--fix-drift measured", ["@long.wav", "@longdrift.wav", "--fix-drift", "--analyze-seconds", "4", "--drift-window", "6"]),
    ("--fix-drift measured, without --json", ["@long.wav", "@longdrift.wav", "--fix-drift", "--analyze-seconds", "4",
                                             "--drift-window", "6", "NOJSON"]),
    ("--fix-drift --fine-ms 0", ["@long.wav", "@longdrift.wav", "--fix-drift", "--analyze-seconds", "4", "--drift-window", "6",
                                 "--fine-ms", "0"]),
    ("--fix-drift, a dry run", ["@long.wav", "@longdrift.wav", "--fix-drift", "--analyze-seconds", "4", "--drift-window", "6",
                                "--dry-run"]),
    ("--fix-drift --trim-second", ["@long.wav", "@longdrift.wav", "--fix-drift", "--analyze-seconds", "4", "--drift-window", "6",
                                   "--trim-second", "-o", "OUT.wav"]),
    ("--fix-drift --replace-audio onto a camera", ["@camA.mp4", "@longdrift.wav", "--fix-drift", "--analyze-seconds", "3",
                                                   "--drift-window", "6", "--replace-audio", "-o", "OUT.mp4"]),
    ("--drift-window 0", ["@long.wav", "@longdrift.wav", "--fix-drift", "--analyze-seconds", "4", "--drift-window", "0"]),
    ("--drift-window -1", _S + ["--fix-drift", "--drift-window=-1"]),
    ("--drift-window 1e9", _S + ["--fix-drift", "--drift-window", "1e9"]),
    ("--replace-audio, a later second", _S + ["--replace-audio", "-o", "OUT.mp4"]),
    ("--replace-audio, an earlier recorder", ["@camA.mp4", "@mic.wav", "--replace-audio", "-o", "OUT.mp4"]),
    ("--replace-audio into Matroska", ["@camA.mp4", "@mic.wav", "--replace-audio", "-o", "OUT.mkv"]),
    ("--replace-audio, the default output", ["@camA.mp4", "@mic.wav", "--replace-audio"]),
    ("--replace-audio, a late sound", ["@camA.mp4", "@late.mp4", "--replace-audio", "-o", "OUT.mp4"]),
    ("--replace-audio, a late sound in MPEG-TS", ["@camA.mp4", "@late.ts", "--replace-audio", "-o", "OUT.mp4"]),
    ("--replace-audio --fine-ms 0.25", _S + ["--replace-audio", "--fine-ms", "0.25", "-o", "OUT.mp4"]),
    ("--replace-audio, a dry run", _S + ["--replace-audio", "-o", "OUT.mp4", "--dry-run"]),
    ("--replace-audio, without --json", _S + ["--replace-audio", "-o", "OUT.mp4", "NOJSON"]),
    ("--replace-audio onto WebM (no copy)", ["@camA.mp4", "@mic.wav", "--replace-audio", "-o", "OUT.webm"]),
    ("--trim-second, a later second (padded)", _S + ["--trim-second", "-o", "OUT.mp4"]),
    ("--trim-second, an earlier second (trimmed)", ["@camB.mp4", "@camA.mp4", "--trim-second", "-o", "OUT.mp4"]),
    ("--trim-second, a recorder (copied)", ["@camA.mp4", "@mic.wav", "--trim-second", "-o", "OUT.wav"]),
    ("--trim-second, a recorder into .m4a", ["@camA.mp4", "@mic.wav", "--trim-second", "-o", "OUT.m4a"]),
    ("--trim-second, a recorder padded", ["@mic.wav", "@camA.mp4", "--trim-second", "-o", "OUT.mp4"]),
    ("--trim-second, the default output", ["@camB.mp4", "@camA.mp4", "--trim-second"]),
    ("--trim-second, a timecoded second", ["@camB.mp4", "@tcA.mov", "--trim-second", "-o", "OUT.mov"]),
    ("--trim-second, a padded timecoded second", ["@mic.wav", "@tcA.mov", "--trim-second", "-o", "OUT.mov"]),
    ("--trim-second, a late sound", ["@camA.mp4", "@late.mp4", "--trim-second", "-o", "OUT.mp4"]),
    ("--trim-second, two audio tracks", ["@sdr.mp4", "@twoaudio.mp4", "--trim-second", "-o", "OUT.mp4"]),
    ("--trim-second --codec hevc", ["@camB.mp4", "@camA.mp4", "--trim-second", "-o", "OUT.mp4", "--codec", "hevc", "NONDET"]),
    ("--trim-second --quality 30 --fast", ["@camB.mp4", "@camA.mp4", "--trim-second", "-o", "OUT.mp4", "--quality", "30", "--fast"]),
    ("--trim-second, a dry run", ["@camB.mp4", "@camA.mp4", "--trim-second", "-o", "OUT.mp4", "--dry-run"]),
    ("--trim-second, without --json", ["@camB.mp4", "@camA.mp4", "--trim-second", "-o", "OUT.mp4", "NOJSON"]),
    ("--trim-second, the output is the reference", ["@camB.mp4", "@camA.mp4", "--trim-second", "-o", "camB.mp4"]),
    ("--replace-audio, the output is the second", _S + ["--replace-audio", "-o", "camB.mp4"]),
    ("--replace-audio and --trim-second", _S + ["--replace-audio", "--trim-second", "-o", "OUT.mp4"]),
    ("--replace-audio with three sources", _S + ["@mic.wav", "--replace-audio", "-o", "OUT.mp4"]),
    ("an existing output without --overwrite", _S + ["--trim-second", "-o", "EXISTS.mp4", "--no-overwrite"]),
    ("--json-brief", _S + ["--trim-second", "-o", "OUT.mp4", "--json-brief"]),
    ("a reference with no audio", ["@noaudio.mp4", "@camA.mp4"]),
    ("a second with no audio", ["@camA.mp4", "@noaudio.mp4"]),
    ("a still as the second", ["@camA.mp4", "@still.png"]),
    ("a missing second", ["@camA.mp4", "MISSING.mp4"]),
    ("a missing reference, a dry run", ["MISSING.mp4", "@camA.mp4", "--dry-run"]),
    ("a text file as the second", ["@camA.mp4", "TEXT.mp4"]),
    ("one input only", ["@camA.mp4"]),
    ("the second after an option", ["@camA.mp4", "--fine-ms", "1", "@camB.mp4", "@mic.wav"]),
    ("a third after an option", ["@camA.mp4", "@camB.mp4", "--fine-ms", "1", "@mic.wav"]),
    ("-- before the sources", ["--", "@camA.mp4", "@camB.mp4"]),
    ("a misspelt flag", _S + ["--fix-drfit"]),
    ("--fix shortened", _S + ["--fix"]),
    ("--timeout -1", _S + ["--timeout", "-1"]),
]

_M = ["@camA.mp4", "@camB.mp4"]
MULTICAM_CASES = [
    ("--offsets-only", _M + ["--offsets-only"]),
    ("--offsets-only, without --json", _M + ["--offsets-only", "NOJSON"]),
    ("--offsets-only, four inputs", _M + ["@mic.wav", "@camV.mp4", "--offsets-only"]),
    ("--offsets-only --fix-drift on short clips", _M + ["@mic.wav", "--offsets-only", "--fix-drift"]),
    ("--offsets-only --fix-drift, without --json", _M + ["--offsets-only", "--fix-drift", "NOJSON"]),
    ("--offsets-only --max-offset 0", _M + ["--offsets-only", "--max-offset", "0"]),
    ("--offsets-only --max-offset -1", _M + ["--offsets-only", "--max-offset=-1"]),
    ("--offsets-only --analyze-seconds 0.1", _M + ["--offsets-only", "--analyze-seconds", "0.1"]),
    ("--offsets-only --analyze-seconds 0", _M + ["--offsets-only", "--analyze-seconds", "0"]),
    ("--offsets-only --analyze-seconds 901", _M + ["--offsets-only", "--analyze-seconds", "901"]),
    ("--offsets-only, a sine against noise", ["@sdr.mp4", "@camA.mp4", "--offsets-only"]),
    ("--switch", _M + ["--switch", "0-1.5:1,2-3:1", "-o", "OUT.mp4"]),
    ("--switch, a camera that has not started", _M + ["--switch", "0-0.3:1,1-3:1", "-o", "OUT.mp4"]),
    ("--switch with mm:ss", _M + ["--switch", "0:00.5-0:02:1", "-o", "OUT.mp4"]),
    ("--switch out of order", _M + ["--switch", "2-3:1,0.5-1:1", "-o", "OUT.mp4"]),
    ("--switch overlapping", _M + ["--switch", "0-2:1,1-3:0", "-o", "OUT.mp4"]),
    ("--switch past the end", _M + ["--switch", "1-99:1", "-o", "OUT.mp4"]),
    ("--switch under a millisecond", _M + ["--switch", "1-1.0004:1", "-o", "OUT.mp4"]),
    ("--switch leaving a sliver", _M + ["--switch", "0.0004-3:1", "-o", "OUT.mp4"]),
    ("--switch, end before start", _M + ["--switch", "2-1:1", "-o", "OUT.mp4"]),
    ("--switch, no camera", _M + ["--switch", "0-1", "-o", "OUT.mp4"]),
    ("--switch, a bad camera", _M + ["--switch", "0-1:x", "-o", "OUT.mp4"]),
    ("--switch, camera 5", _M + ["--switch", "0-1:5", "-o", "OUT.mp4"]),
    ("--switch, camera -1", _M + ["--switch", "0-1:-1", "-o", "OUT.mp4"]),
    ("--switch, a bad time", _M + ["--switch", "a-1:1", "-o", "OUT.mp4"]),
    ("--switch, empty entries", _M + ["--switch", " , 0-1:1 ,", "-o", "OUT.mp4"]),
    ("--switch to a recorder", _M + ["@mic.wav", "--switch", "0-1:2", "-o", "OUT.mp4"]),
    ("--switch, --audio 2", _M + ["@mic.wav", "--switch", "1-2:1", "--audio", "2", "-o", "OUT.mp4"]),
    ("--switch, --audio 1", _M + ["--switch", "1-2:1", "--audio", "1", "-o", "OUT.mp4"]),
    ("--audio 5", _M + ["--switch", "1-2:1", "--audio", "5", "-o", "OUT.mp4"]),
    ("--audio -1", _M + ["--switch", "1-2:1", "--audio=-1", "-o", "OUT.mp4"]),
    ("--switch, a vertical camera", _M + ["@camV.mp4", "--switch", "0.6-2:2", "-o", "OUT.mp4"]),
    ("--auto 1", _M + ["--auto", "1", "-o", "OUT.mp4"]),
    ("--auto 0.7, three cameras", _M + ["@camV.mp4", "--auto", "0.7", "-o", "OUT.mp4"]),
    ("--auto 0", _M + ["--auto", "0", "-o", "OUT.mp4"]),
    ("--auto -1", _M + ["--auto=-1", "-o", "OUT.mp4"]),
    ("--auto 1e9", _M + ["--auto", "1e9", "-o", "OUT.mp4"]),
    ("--auto nan", _M + ["--auto", "nan", "-o", "OUT.mp4"]),
    ("--switch energy", _M + ["--switch", "energy", "-o", "OUT.mp4"]),
    ("--switch energy --min-shot 0.25", _M + ["@camV.mp4", "--switch", "energy", "--min-shot", "0.25", "-o", "OUT.mp4"]),
    ("--switch energy --min-shot 99", _M + ["--switch", "energy", "--min-shot", "99", "-o", "OUT.mp4"]),
    ("--min-shot 0", _M + ["--switch", "energy", "--min-shot", "0", "-o", "OUT.mp4"]),
    ("--min-shot -1", _M + ["--switch", "energy", "--min-shot=-1", "-o", "OUT.mp4"]),
    ("neither --switch nor --auto", _M + ["-o", "OUT.mp4"]),
    ("--edl and --write-project", _M + ["--switch", "0.5-2:1", "-o", "OUT.mp4", "--edl", "cut.edl", "--write-project", "proj.json"]),
    ("--edl, a dry run", _M + ["--switch", "0.5-2:1", "-o", "OUT.mp4", "--edl", "cut.edl", "--dry-run"]),
    ("--write-project onto the output", _M + ["--switch", "0.5-2:1", "-o", "OUT.mp4", "--write-project", "OUT.mp4"]),
    ("--edl onto an input", _M + ["--switch", "0.5-2:1", "-o", "OUT.mp4", "--edl", "camA.mp4"]),
    ("--edl into a missing folder", _M + ["--switch", "0.5-2:1", "-o", "OUT.mp4", "--edl", "nodir/cut.edl"]),
    ("--width 160 --height 90", _M + ["--auto", "1", "-o", "OUT.mp4", "--width", "160", "--height", "90"]),
    ("--width -2", _M + ["--auto", "1", "-o", "OUT.mp4", "--width=-2"]),
    ("--fps 24", _M + ["--auto", "1", "-o", "OUT.mp4", "--fps", "24"]),
    ("--fps 29.97", _M + ["--auto", "1", "-o", "OUT.mp4", "--fps", "29.97"]),
    ("--fps 30000/1001", _M + ["--auto", "1", "-o", "OUT.mp4", "--fps", "30000/1001"]),
    ("--fps 0", _M + ["--auto", "1", "-o", "OUT.mp4", "--fps", "0"]),
    ("--preset ultrafast --quality 30", _M + ["--auto", "1", "-o", "OUT.mp4", "--preset", "ultrafast", "--quality", "30"]),
    ("--codec hevc", _M + ["--auto", "1", "-o", "OUT.mp4", "--codec", "hevc", "NONDET"]),
    ("--fix-drift on short clips, a render", _M + ["--auto", "1", "-o", "OUT.mp4", "--fix-drift"]),
    ("a BT.601 camera", ["@camA.mp4", "@bt601a.mp4", "--switch", "0-0.5:1", "-o", "OUT.mp4"]),
    ("non-square pixels", ["@camA.mp4", "@sar.mp4", "--offsets-only"]),
    ("the default output", _M + ["--auto", "1"]),
    ("a dry run", _M + ["--auto", "1", "-o", "OUT.mp4", "--dry-run"]),
    ("without --json", _M + ["--auto", "1", "-o", "OUT.mp4", "NOJSON"]),
    ("--json-brief", _M + ["--auto", "1", "-o", "OUT.mp4", "--json-brief"]),
    ("an existing output without --overwrite", _M + ["--auto", "1", "-o", "EXISTS.mp4", "--no-overwrite"]),
    ("the output is an input", _M + ["--auto", "1", "-o", "camB.mp4"]),
    ("one input", ["@camA.mp4", "--offsets-only"]),
    ("a reference with no video", ["@mic.wav", "@camA.mp4", "--auto", "1"]),
    ("an input with no audio", _M + ["@noaudio.mp4", "--auto", "1"]),
    ("a missing input", _M + ["MISSING.mp4", "--offsets-only"]),
    ("a misspelt flag", _M + ["--swtich", "0-1:1"]),
    ("--off shortened", _M + ["--off"]),
    ("-- before an option-like name", _M + ["--offsets-only", "--", "--json"]),
]

_W = ["--width", "320", "--height", "240"]
WAVEFORM_CASES = [
    ("a sound", ["@tone.wav", "-o", "OUT.mp4"] + _W),
    ("a sound, the default output", ["@tone.wav"] + _W),
    ("a sound into .m4a", ["@tone.wav", "-o", "OUT.m4a"] + _W),
    ("a sound into .aiff", ["@tone.wav", "-o", "OUT.aiff"] + _W),
    ("noise, --waveform-mode p2p", ["@noise.wav", "-o", "OUT.mp4", "--waveform-mode", "p2p"] + _W),
    ("--waveform-mode cline --split-channels", ["@twoaudio.mp4", "-o", "OUT.mp4", "--waveform-mode", "cline", "--split-channels"] + _W),
    ("--style spectrum", ["@noise.wav", "-o", "OUT.mp4", "--style", "spectrum"] + _W),
    ("--style spectrum --split-channels", ["@sdr.mp4", "-o", "OUT.mp4", "--style", "spectrum", "--split-channels"] + _W),
    ("--style spectrum --color red", ["@noise.wav", "-o", "OUT.mp4", "--style", "spectrum", "--color", "red"] + _W),
    ("--style spectrum --waveform-mode p2p", ["@noise.wav", "-o", "OUT.mp4", "--style", "spectrum", "--waveform-mode", "p2p"] + _W),
    ("--style spectrum --background navy", ["@noise.wav", "-o", "OUT.mp4", "--style", "spectrum", "--background", "navy"] + _W),
    ("--color cyan|magenta", ["@twoaudio.mp4", "-o", "OUT.mp4", "--color", "cyan|magenta", "--split-channels"] + _W),
    ("--color white --background gray", ["@tone.wav", "-o", "OUT.mp4", "--color", "white", "--background", "gray"] + _W),
    ("--color 0xff8800@0.5", ["@tone.wav", "-o", "OUT.mp4", "--color", "0xff8800@0.5"] + _W),
    ("--color bogus", ["@tone.wav", "-o", "OUT.mp4", "--color", "bogus"] + _W),
    ("--background bogus", ["@tone.wav", "-o", "OUT.mp4", "--background", "bogus"] + _W),
    ("--width 321", ["@tone.wav", "-o", "OUT.mp4", "--width", "321", "--height", "240"]),
    ("--width 0", ["@tone.wav", "-o", "OUT.mp4", "--width", "0", "--height", "240"]),
    ("--width -2", ["@tone.wav", "-o", "OUT.mp4", "--width=-2", "--height", "240"]),
    ("--width 99999", ["@tone.wav", "-o", "OUT.mp4", "--width", "99999", "--height", "240"]),
    ("--fps 30", ["@tone.wav", "-o", "OUT.mp4", "--fps", "30"] + _W),
    ("--fps 30000/1001", ["@tone.wav", "-o", "OUT.mp4", "--fps", "30000/1001"] + _W),
    ("--fps 0", ["@tone.wav", "-o", "OUT.mp4", "--fps", "0"] + _W),
    ("--fps nan", ["@tone.wav", "-o", "OUT.mp4", "--fps", "nan"] + _W),
    ("--audio-stream 1", ["@twoaudio.mp4", "-o", "OUT.mp4", "--audio-stream", "1"] + _W),
    ("--audio-stream 2", ["@twoaudio.mp4", "-o", "OUT.mp4", "--audio-stream", "2"] + _W),
    ("a silent input", ["@silence.wav", "-o", "OUT.mp4"] + _W),
    ("a silent input, --on-silent fail", ["@silence.wav", "-o", "OUT.mp4", "--on-silent", "fail"] + _W),
    ("a silent input, a dry run", ["@silence.wav", "-o", "OUT.mp4", "--on-silent", "fail", "--dry-run"] + _W),
    ("--silence-threshold 0", ["@tone.wav", "-o", "OUT.mp4", "--silence-threshold", "0"] + _W),
    ("--silence-threshold -5 (a loud input under it)", ["@tone.wav", "-o", "OUT.mp4", "--silence-threshold", "-5"] + _W),
    ("--silence-threshold -1e9", ["@tone.wav", "-o", "OUT.mp4", "--silence-threshold", "-1e9"] + _W),
    ("--image", ["@tone.wav", "-o", "OUT.mp4", "--image", "@still.png"] + _W),
    ("--image --position top --vis-height 0.5 --opacity 0.6", ["@tone.wav", "-o", "OUT.mp4", "--image", "@still.png", "--position", "top",
                                                              "--vis-height", "0.5", "--opacity", "0.6"] + _W),
    ("--image --position center", ["@tone.wav", "-o", "OUT.mp4", "--image", "@still.jpg", "--position", "center"] + _W),
    ("--image --image-fit contain", ["@tone.wav", "-o", "OUT.mp4", "--image", "@oddstill.png", "--image-fit", "contain"] + _W),
    ("--image --image-fit blur", ["@tone.wav", "-o", "OUT.mp4", "--image", "@still.png", "--image-fit", "blur", "--width", "160",
                                  "--height", "320"]),
    ("--image non-square pixels", ["@tone.wav", "-o", "OUT.mp4", "--image", "@sarstill.png"] + _W),
    ("--image with alpha", ["@tone.wav", "-o", "OUT.mp4", "--image", "@rgba.png"] + _W),
    ("--image a video", ["@tone.wav", "-o", "OUT.mp4", "--image", "@sdr.mp4"] + _W),
    ("--image missing", ["@tone.wav", "-o", "OUT.mp4", "--image", "nope.png"] + _W),
    ("--image a URL", ["@tone.wav", "-o", "OUT.mp4", "--image", "http://127.0.0.1:9/a.png"] + _W),
    ("--image a text file", ["@tone.wav", "-o", "OUT.mp4", "--image", "TEXT.mp4"] + _W),
    ("--image --background red", ["@tone.wav", "-o", "OUT.mp4", "--image", "@still.png", "--background", "red"] + _W),
    ("--image, a dry run", ["@tone.wav", "-o", "OUT.mp4", "--image", "@still.png", "--dry-run"] + _W),
    ("--opacity 2", ["@tone.wav", "-o", "OUT.mp4", "--image", "@still.png", "--opacity", "2"] + _W),
    ("--opacity -1", ["@tone.wav", "-o", "OUT.mp4", "--image", "@still.png", "--opacity=-1"] + _W),
    ("--vis-height 0", ["@tone.wav", "-o", "OUT.mp4", "--image", "@still.png", "--vis-height", "0"] + _W),
    ("--vis-height 1e9", ["@tone.wav", "-o", "OUT.mp4", "--image", "@still.png", "--vis-height", "1e9"] + _W),
    ("--position without --image", ["@tone.wav", "-o", "OUT.mp4", "--position", "top"] + _W),
    ("--opacity without --image", ["@tone.wav", "-o", "OUT.mp4", "--opacity", "0.5"] + _W),
    ("--platform reels --image", ["@tone.wav", "-o", "OUT.mp4", "--platform", "reels", "--image", "@still.png", "NONDET"]),
    ("--platform ig, a dry run", ["@tone.wav", "-o", "OUT.mp4", "--platform", "ig", "--dry-run"]),
    ("--platform x", ["@shorttone.wav", "-o", "OUT.mp4", "--platform", "x"]),
    ("--platform podcast", ["@tone.wav", "-o", "OUT.mp4", "--platform", "podcast"]),
    ("--platform youtube", ["@shorttone.wav", "-o", "OUT.mp4", "--platform", "YouTube"]),
    ("--at", ["@tone.wav", "--at", "1", "-o", "OUT.png"] + _W),
    ("--at twice", ["@noise.wav", "--at", "0.5", "--at", "1.5", "--window", "1", "-o", "OUT.png"] + _W),
    ("--at, the default output", ["@noise.wav", "--at", "1"] + _W),
    ("--at 0 and the end", ["@noise.wav", "--at", "0", "--at", "2"] + _W),
    ("--at past the end", ["@noise.wav", "--at", "3", "-o", "OUT.png"] + _W),
    ("--at -1", ["@noise.wav", "--at=-1", "-o", "OUT.png"] + _W),
    ("--at 00:00:01:00 on a 30 fps clip", ["@sdr.mp4", "--at", "00:00:01:00", "-o", "OUT.png"] + _W),
    ("--at --split-channels --color red", ["@twoaudio.mp4", "--at", "1", "--split-channels", "--color", "red", "-o", "OUT.png"] + _W),
    ("--at --window 0", ["@noise.wav", "--at", "1", "--window", "0", "-o", "OUT.png"] + _W),
    ("--at --window 31", ["@noise.wav", "--at", "1", "--window", "31", "-o", "OUT.png"] + _W),
    ("--at --window 0.0001", ["@noise.wav", "--at", "1", "--window", "0.0001", "-o", "OUT.png"] + _W),
    ("--at, a small picture", ["@noise.wav", "--at", "1", "-o", "OUT.png", "--width", "200", "--height", "240"]),
    ("--at into .jpg", ["@noise.wav", "--at", "1", "-o", "OUT.jpg"] + _W),
    ("--at --fps 30", ["@noise.wav", "--at", "1", "-o", "OUT.png", "--fps", "30"] + _W),
    ("--at --fast --codec hevc", ["@noise.wav", "--at", "1", "-o", "OUT.png", "--fast", "--codec", "hevc"] + _W),
    ("--at --style spectrum", ["@noise.wav", "--at", "1", "-o", "OUT.png", "--style", "spectrum"] + _W),
    ("--at --platform x", ["@noise.wav", "--at", "1", "-o", "OUT.png", "--platform", "x"]),
    ("--at --image", ["@noise.wav", "--at", "1", "-o", "OUT.png", "--image", "@still.png"] + _W),
    ("--at, a dry run", ["@noise.wav", "--at", "1", "-o", "OUT.png", "--dry-run"] + _W),
    ("--at, an existing output", ["@noise.wav", "--at", "1", "-o", "out.png", "WRITE:out.png=x", "--no-overwrite"] + _W),
    ("--at, two existing outputs", ["@noise.wav", "--at", "1", "--at", "1.5", "-o", "out.png", "WRITE:out_01.png=x",
                                    "WRITE:out_02.png=x", "--no-overwrite"] + _W),
    ("--at, two existing outputs replaced", ["@noise.wav", "--at", "1", "--at", "1.5", "-o", "out.png", "WRITE:out_01.png=x",
                                             "WRITE:out_02.png=x"] + _W),
    ("--at, the output is the input", ["@still.png", "--at", "1", "-o", "still.png"] + _W),
    ("--window without --at", ["@tone.wav", "-o", "OUT.mp4", "--window", "2"] + _W),
    ("--window nan", ["@tone.wav", "--at", "1", "-o", "OUT.png", "--window", "nan"] + _W),
]

COLOR_CASES = [
    ("--correct, every value", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--exposure", "0.3", "--contrast", "1.1", "--saturation", "1.05",
                                "--temperature", "5600", "--tint", "-0.05", "--gamma", "1.2", "--lift", "0.04", "--gain", "-0.03"]),
    ("--correct, all defaults", ["@sdr.mp4", "-o", "OUT.mp4", "--correct"]),
    ("--correct --levels-* --curves", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--levels-in-black", "16", "--levels-in-white", "235",
                                       "--levels-out-black", "8", "--levels-out-white", "250", "--curves", "medium_contrast"]),
    ("--correct --curves only", ["@bt601.mp4", "-o", "OUT.mp4", "--correct", "--curves", "vintage"]),
    ("--correct --exposure 3.5", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--exposure", "3.5"]),
    ("--correct --exposure -3", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--exposure=-3"]),
    ("--correct --contrast -0.1", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--contrast=-0.1"]),
    ("--correct --temperature 1999", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--temperature", "1999"]),
    ("--correct --temperature 1e9", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--temperature", "1e9"]),
    ("--correct --tint 2", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--tint", "2"]),
    ("--correct --tint nan", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--tint", "nan"]),
    ("--correct --gamma 0", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--gamma", "0"]),
    ("--correct --lift -1", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--lift=-1"]),
    ("--correct --levels-in-black 300", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--levels-in-black", "300"]),
    ("--correct --levels-in-black -1", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--levels-in-black=-1"]),
    ("--correct black above white", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--levels-in-black", "200", "--levels-in-white", "100"]),
    ("--correct out black above white", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--levels-out-black", "255", "--levels-out-white", "255"]),
    ("--correct --curves bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--curves", "bogus"]),
    ("--correct on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--correct", "--exposure", "0.2"]),
    ("--correct --force on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--correct", "--exposure", "0.2", "--force", "NONDET"]),
    ("--correct, a dry run", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--exposure", "0.2", "--dry-run"]),
    ("--correct, a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--correct", "--dry-run"]),
    ("--correct --legalize bt709", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--legalize", "bt709"]),
    ("--correct --gain 0.4 --legalize ebu-r103", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--gain", "0.4", "--legalize", "ebu-r103"]),
    ("--legalize on a full-range source", ["@fullrange.mp4", "-o", "OUT.mp4", "--correct", "--legalize", "bt709"]),
    ("--legalize, a dry run", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--legalize", "bt709", "--dry-run"]),
    ("--legalize --codec hevc", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--legalize", "bt709", "--codec", "hevc"]),
    ("--legalize --retag", ["@sdr.mp4", "-o", "OUT.mp4", "--retag", "bt709", "--legalize", "bt709"]),
    ("--legalize --strip-dovi", ["@hdr.mp4", "-o", "OUT.mp4", "--strip-dovi", "--legalize", "bt709"]),
    ("--lut", ["@sdr.mp4", "-o", "OUT.mp4", "--lut", "WRITE:look.cube=LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 0.9 0\n1 0.9 0\n0 0 1\n1 0 1\n0 0.9 1\n1 0.9 1\n",
                "look.cube"]),
    ("--lut --lut-strength 0.4", ["@sdr.mp4", "-o", "OUT.mp4", "--lut", "WRITE:look.cube=# a look\nTITLE \"x\"\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n"
                                  "0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n", "look.cube", "--lut-strength", "0.4"]),
    ("--lut --lut-strength 0", ["@bt601.mp4", "-o", "OUT.mp4", "--lut", "WRITE:l.cube=LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n"
                                "1 0 1\n0 1 1\n1 1 1\n", "l.cube", "--lut-strength", "0"]),
    ("--lut --lut-strength 1.5", ["@sdr.mp4", "-o", "OUT.mp4", "--lut", "WRITE:l.cube=LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n"
                                  "1 0 1\n0 1 1\n1 1 1\n", "l.cube", "--lut-strength", "1.5"]),
    ("--lut --codec prores", ["@bt601.mp4", "-o", "OUT.mov", "--lut", "WRITE:l.cube=LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n"
                              "1 0 1\n0 1 1\n1 1 1\n", "l.cube", "--codec", "prores"]),
    ("--lut, rows missing", ["@sdr.mp4", "-o", "OUT.mp4", "--lut", "WRITE:l.cube=LUT_3D_SIZE 3\n0 0 0\n1 1 1\n", "l.cube"]),
    ("--lut, a 1D LUT", ["@sdr.mp4", "-o", "OUT.mp4", "--lut", "WRITE:l.cube=LUT_1D_SIZE 2\n0 0 0\n1 1 1\n", "l.cube"]),
    ("--lut, no size", ["@sdr.mp4", "-o", "OUT.mp4", "--lut", "WRITE:l.cube=0 0 0\n", "l.cube"]),
    ("--lut, not numbers", ["@sdr.mp4", "-o", "OUT.mp4", "--lut", "WRITE:l.cube=LUT_3D_SIZE 2\na b c\n", "l.cube"]),
    ("--lut, a folder", ["@sdr.mp4", "-o", "OUT.mp4", "--lut", "ADIR"]),
    ("--lut missing", ["@sdr.mp4", "-o", "OUT.mp4", "--lut", "nope.cube"]),
    ("--lut on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--lut", "nope.cube"]),
    ("--lut, a .3dl left to lut3d", ["@sdr.mp4", "-o", "OUT.mp4", "--lut", "WRITE:l.3dl=nonsense\n", "l.3dl"]),
    ("--lut-strength without --lut", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--lut-strength", "0.5"]),
    ("--to-sdr on HDR10", ["@hdr.mp4", "-o", "OUT.mp4", "--to-sdr"]),
    ("--to-sdr --tonemap mobius --peak 400 --desat 0.5", ["@hdr.mp4", "-o", "OUT.mp4", "--to-sdr", "--tonemap", "mobius", "--peak", "400",
                                                          "--desat", "0.5"]),
    ("--to-sdr --peak 0", ["@hdr.mp4", "-o", "OUT.mp4", "--to-sdr", "--peak", "0"]),
    ("--to-sdr --peak -1", ["@hdr.mp4", "-o", "OUT.mp4", "--to-sdr", "--peak=-1"]),
    ("--to-sdr --desat -1", ["@hdr.mp4", "-o", "OUT.mp4", "--to-sdr", "--desat=-1"]),
    ("--to-sdr --peak 1e9", ["@hdr.mp4", "-o", "OUT.mp4", "--to-sdr", "--peak", "1e9"]),
    ("--to-sdr on SDR", ["@sdr.mp4", "-o", "OUT.mp4", "--to-sdr"]),
    ("--to-sdr --force on SDR", ["@sdr.mp4", "-o", "OUT.mp4", "--to-sdr", "--force"]),
    ("--to-sdr --legalize", ["@hdr.mp4", "-o", "OUT.mp4", "--to-sdr", "--legalize", "bt709"]),
    ("--to-sdr, a dry run", ["@hdr.mp4", "-o", "OUT.mp4", "--to-sdr", "--dry-run"]),
    ("--tonemap without --to-sdr", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--tonemap", "clip"]),
    ("--peak without --to-sdr", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--peak", "500"]),
    ("--retag bt601", ["@sdr.mp4", "-o", "OUT.mp4", "--retag", "bt601"]),
    ("--retag bt709 on BT.601", ["@bt601a.mp4", "-o", "OUT.mp4", "--retag", "bt709"]),
    ("--retag bt2020-hlg into Matroska", ["@sdr.mp4", "-o", "OUT.mkv", "--retag", "bt2020-hlg"]),
    ("--retag on a full-range source", ["@fullrange.mp4", "-o", "OUT.mp4", "--retag", "bt601"]),
    ("--retag on HEVC", ["@hdr.mp4", "-o", "OUT.mp4", "--retag", "bt2020-hlg"]),
    ("--retag on VP9", ["@webm.webm", "-o", "OUT.webm", "--retag", "bt601"]),
    ("--retag on qtrle (re-encoded)", ["@rgb.mov", "-o", "OUT.mov", "--retag", "bt709"]),
    ("--retag with subtitles", ["@subs.mp4", "-o", "OUT.mp4", "--retag", "bt601"]),
    ("--retag with attachments", ["@attach.mkv", "-o", "OUT.mkv", "--retag", "bt601"]),
    ("--retag with chapters", ["@chapters.mp4", "-o", "OUT.mp4", "--retag", "bt601"]),
    ("--retag, the default output", ["@sdr.mp4", "--retag", "bt601"]),
    ("--retag, a dry run", ["@sdr.mp4", "-o", "OUT.mp4", "--retag", "bt601", "--dry-run"]),
    ("--retag bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--retag", "bogus"]),
    ("--strip-dovi", ["@hdr.mp4", "-o", "OUT.mp4", "--strip-dovi"]),
    ("--strip-dovi, the default output", ["@hdr.mp4", "--strip-dovi"]),
    ("--strip-dovi, a dry run", ["@hdr.mp4", "-o", "OUT.mp4", "--strip-dovi", "--dry-run"]),
    ("--strip-dovi on H.264", ["@sdr.mp4", "-o", "OUT.mp4", "--strip-dovi"]),
    ("no mode", ["@sdr.mp4", "-o", "OUT.mp4"]),
    ("two modes", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--to-sdr"]),
    ("--keep-alpha with --retag", ["@sdr.mp4", "-o", "OUT.mp4", "--retag", "bt709", "--keep-alpha"]),
    ("--drop-alpha with --retag", ["@sdr.mp4", "-o", "OUT.mp4", "--retag", "bt709", "--drop-alpha"]),
    ("--drop-alpha on an opaque source", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--drop-alpha"]),
    ("--alpha-codec without --keep-alpha", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--alpha-codec", "png"]),
    ("--source-alpha-mode without --keep-alpha", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--source-alpha-mode", "premultiplied"]),
    ("--keep-alpha --legalize", ["@sdr.mp4", "-o", "OUT.mov", "--correct", "--keep-alpha", "--legalize", "bt709"]),
    ("an alpha source, a dry run", ["@rgba.png", "-o", "OUT.mp4", "--correct", "--dry-run"]),
    ("a still", ["@still.png", "-o", "OUT.mp4", "--correct", "--exposure", "0.1"]),
    ("a sound only", ["@tone.wav", "-o", "OUT.mp4", "--correct"]),
    ("--audio-stream 1 --correct", ["@twoaudio.mp4", "-o", "OUT.mp4", "--correct", "--audio-stream", "1"]),
    ("--cor shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--cor"]),
]

_PTS = 'WRITE:path.json={"width": 120, "height": 240, "points": [{"t": 0, "x": 0, "y": 0}, {"t": 1, "x": 200, "y": 0}]}'
_RF = ('WRITE:rf.json={"schema": "detection-skill/reframe@1", "frame_size": [320, 240], "windows": ['
       '{"t": 0, "x": 0, "y": 0, "width": 120, "height": 240, "shot": 1}, {"t": 0.5, "x": 100, "y": 0, "shot": 1}, '
       '{"t": 1.2, "x": 200, "y": 0, "shot": 2}]}')
FIT_CASES = [
    ("--duration 1 --method trim", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1", "--method", "trim"]),
    ("--duration 1 --method trim --from-center", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1", "--method", "trim", "--from-center"]),
    ("--duration 1.5 --method speed", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1.5", "--method", "speed"]),
    ("--duration 1.9, a small retime", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1.9"]),
    ("--duration 1 without --method", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1"]),
    ("--duration 3 without --method", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "3"]),
    ("--duration 3 --smooth blend without --method", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "3", "--smooth", "blend"]),
    ("--duration 4 --method speed --smooth blend", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "4", "--method", "speed", "--smooth", "blend"]),
    ("--duration 2.5 --method speed --smooth interpolate", ["@noaudio.mp4", "-o", "OUT.mp4", "--duration", "2.5", "--method", "speed",
                                                             "--smooth", "interpolate"]),
    ("--duration 1 --method speed --max-speed 1.5", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1", "--method", "speed", "--max-speed", "1.5"]),
    ("--duration 0.5 --method speed --max-speed 8", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "0.5", "--method", "speed", "--max-speed", "8"]),
    ("--max-speed 0", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1", "--method", "speed", "--max-speed", "0"]),
    ("--max-speed nan", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1", "--method", "speed", "--max-speed", "nan"]),
    ("--max-speed 1e308", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1", "--method", "speed", "--max-speed", "1e308"]),
    ("--duration 0", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "0", "--method", "trim"]),
    ("--duration -1", ["@sdr.mp4", "-o", "OUT.mp4", "--duration=-1", "--method", "trim"]),
    ("--duration nan", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "nan", "--method", "trim"]),
    ("--duration inf", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "inf", "--method", "trim"]),
    ("--duration 1e308", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1e308", "--method", "trim"]),
    ("--duration 1e308 --method speed", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1e308", "--method", "speed"]),
    ("--duration abc", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "abc"]),
    ("--duration 0:01.5 --method trim", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "0:01.5", "--method", "trim"]),
    ("--duration 00:00:01:00 --method trim", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "00:00:01:00", "--method", "trim"]),
    ("--duration 5 --method trim (longer than the clip)", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "5", "--method", "trim"]),
    ("--duration 0.01 --method trim", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "0.01", "--method", "trim"]),
    ("a trim with no sound", ["@noaudio.mp4", "-o", "OUT.mp4", "--duration", "1.234", "--method", "trim"]),
    ("a trim with no sound from the centre", ["@noaudio.mp4", "-o", "OUT.mp4", "--duration", "1.234", "--method", "trim", "--from-center"]),
    ("a small retime with no sound", ["@noaudio.mp4", "-o", "OUT.mp4", "--duration", "2.0001"]),
    ("a trim of a timecode clip", ["@tc.mov", "-o", "OUT.mov", "--duration", "1", "--method", "trim"]),
    ("a centred trim of a timecode clip", ["@tc25.mov", "-o", "OUT.mov", "--duration", "1", "--method", "trim", "--from-center"]),
    ("a retime of a timecode clip", ["@tc.mov", "-o", "OUT.mov", "--duration", "1.5", "--method", "speed"]),
    ("a retime of chapters", ["@chapters.mp4", "-o", "OUT.mp4", "--duration", "1.5", "--method", "speed"]),
    ("a centred trim of chapters", ["@chapters.mp4", "-o", "OUT.mp4", "--duration", "1", "--method", "trim", "--from-center"]),
    ("a trim of a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--duration", "1", "--method", "trim"]),
    ("a centred trim of a VFR clip", ["@vfraudio.mp4", "-o", "OUT.mp4", "--duration", "1", "--method", "trim", "--from-center"]),
    ("a retime of a VFR clip", ["@vfraudio.mp4", "-o", "OUT.mp4", "--duration", "1.5", "--method", "speed"]),
    ("a trim of MPEG-TS", ["@late.ts", "-o", "OUT.mp4", "--duration", "1", "--method", "trim", "--from-center"]),
    ("a retime of subtitles", ["@subs.mp4", "-o", "OUT.mp4", "--duration", "1.5", "--method", "speed"]),
    ("a trim of subtitles", ["@subs.mp4", "-o", "OUT.mp4", "--duration", "1", "--method", "trim"]),
    ("a trim at --fps 24", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1.5", "--method", "trim", "--fps", "24"]),
    ("a retime at --fps 60", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1.5", "--method", "speed", "--fps", "60"]),
    ("a trim of the second audio track", ["@twoaudio.mp4", "-o", "OUT.mp4", "--duration", "1", "--method", "trim", "--audio-stream", "1"]),
    ("a still --duration", ["@still.png", "-o", "OUT.mp4", "--duration", "1", "--method", "trim"]),
    ("--from-center without --duration", ["@sdr.mp4", "-o", "OUT.mp4", "--from-center", "--aspect", "1:1"]),
    ("--method trim without --duration", ["@sdr.mp4", "-o", "OUT.mp4", "--method", "trim", "--aspect", "1:1"]),
    ("--max-speed with --method trim", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1", "--method", "trim", "--max-speed", "2"]),
    ("--smooth without --duration", ["@sdr.mp4", "-o", "OUT.mp4", "--smooth", "blend", "--aspect", "1:1"]),
    ("nothing to do", ["@sdr.mp4", "-o", "OUT.mp4"]),
    ("--aspect 9:16", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16"]),
    ("--aspect 9:16 --fit crop", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "crop"]),
    ("--aspect 9:16 --fit crop --crop-x 0", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "crop", "--crop-x", "0"]),
    ("--aspect 9:16 --fit crop --crop-x 1", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "crop", "--crop-x", "1"]),
    ("--aspect 21:9 --fit crop --crop-y 0.3", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "21:9", "--fit", "crop", "--crop-y", "0.3"]),
    ("--aspect 9:16 --fit crop --crop-x 0.37 --width 180", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "crop", "--crop-x",
                                                           "0.37", "--width", "180"]),
    ("--fit crop with a trim", ["@talk.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "crop", "--duration", "1.5", "--method", "trim",
                                "--from-center"]),
    ("--fit crop with a retime", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1:1", "--fit", "crop", "--duration", "1.5", "--method", "speed"]),
    ("--fit crop --rotate 90", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "4:3", "--fit", "crop", "--rotate", "90"]),
    ("--fit crop on a vertical clip", ["@vertical.mp4", "-o", "OUT.mp4", "--aspect", "16:9", "--fit", "crop"]),
    ("--fit crop on non-square pixels", ["@sar.mp4", "-o", "OUT.mp4", "--aspect", "1:1", "--fit", "crop"]),
    ("--fit crop on a rotated clip", ["@rotated.mp4", "-o", "OUT.mp4", "--aspect", "1:1", "--fit", "crop"]),
    ("--fit crop on a still", ["@still.png", "-o", "OUT.mp4", "--aspect", "1:1", "--fit", "crop"]),
    ("--fit crop --codec prores", ["@sdr.mp4", "-o", "OUT.mov", "--aspect", "9:16", "--fit", "crop", "--codec", "prores"]),
    ("--aspect 9:16 --fit blur", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "blur"]),
    ("--fit blur --pad-blur 3", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "blur", "--pad-blur", "3"]),
    ("--fit blur --pad-blur 1e6", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "blur", "--pad-blur", "1000000"]),
    ("--fit blur on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "blur", "NONDET"]),
    ("--pad-fill blur", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--pad-fill", "blur"]),
    ("--pad-fill blur --pad-blur 5 --width 68", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--pad-fill", "blur", "--pad-blur", "5",
                                                 "--width", "68"]),
    ("--pad-color red", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--pad-color", "red"]),
    ("--pad-color 0x204060 on BT.601", ["@bt601a.mp4", "-o", "OUT.mp4", "--aspect", "1:1", "--pad-color", "0x204060"]),
    ("--pad-color bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--pad-color", "bogus"]),
    ("--pad-color with --fit crop", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "crop", "--pad-color", "red"]),
    ("--pad-blur without --pad-fill blur", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--pad-blur", "5"]),
    ("--pad-blur 0", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "blur", "--pad-blur", "0"]),
    ("--crop-x without a crop", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--crop-x", "0.2"]),
    ("--crop-x 0.5 without a crop", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--crop-x", "0.5"]),
    ("--crop-x 2", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "crop", "--crop-x", "2"]),
    ("--crop-y -1", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "crop", "--crop-y=-1"]),
    ("--crop-x nan", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "crop", "--crop-x", "nan"]),
    ("--fit crop without a size", ["@sdr.mp4", "-o", "OUT.mp4", "--fit", "crop", "--rotate", "180"]),
    ("--aspect 16:9 on a vertical clip", ["@vertical.mp4", "-o", "OUT.mp4", "--aspect", "16:9"]),
    ("--aspect 1:1 --width 200", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1:1", "--width", "200"]),
    ("--aspect 9:16 --height 400", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--height", "400"]),
    ("--width 640", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "640"]),
    ("--height 121", ["@sdr.mp4", "-o", "OUT.mp4", "--height", "121"]),
    ("--width 300 --height 300", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "300", "--height", "300"]),
    ("--width 0", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "0"]),
    ("--width -2", ["@sdr.mp4", "-o", "OUT.mp4", "--width=-2"]),
    ("--width 99999", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "99999"]),
    ("--width 1.5", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "1.5"]),
    ("--aspect 16/9", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "16/9"]),
    ("--aspect 0:9", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "0:9"]),
    ("--aspect 0:9 --width 200", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "0:9", "--width", "200"]),
    ("--aspect -16:9", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect=-16:9"]),
    ("--aspect 16:0", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "16:0"]),
    ("--aspect ' 4: 3'", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", " 4: 3"]),
    ("--aspect 1_6:9", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1_6:9"]),
    ("--aspect 99999:1", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "99999:1", "--fit", "crop"]),
    ("--aspect 4:3 --codec prores", ["@sdr.mp4", "-o", "OUT.mov", "--aspect", "4:5", "--codec", "prores"]),
    ("--aspect on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--aspect", "1:1", "NONDET"]),
    ("--aspect on an odd-sized picture", ["@odd.mkv", "-o", "OUT.mkv", "--aspect", "9:16"]),
    ("--rotate 90", ["@sdr.mp4", "-o", "OUT.mp4", "--rotate", "90"]),
    ("--rotate 180", ["@sdr.mp4", "-o", "OUT.mp4", "--rotate", "180"]),
    ("--rotate 270 --flip h", ["@sdr.mp4", "-o", "OUT.mp4", "--rotate", "270", "--flip", "h"]),
    ("--flip v", ["@sdr.mp4", "-o", "OUT.mp4", "--flip", "v"]),
    ("--rotate 45", ["@sdr.mp4", "-o", "OUT.mp4", "--rotate", "45"]),
    ("--rotate 090", ["@sdr.mp4", "-o", "OUT.mp4", "--rotate", "090"]),
    ("--flip x", ["@sdr.mp4", "-o", "OUT.mp4", "--flip", "x"]),
    ("--zoom in", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "in"]),
    ("--zoom out --zoom-amount 1.5 --zoom-start 0.5 --zoom-duration 1", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "out", "--zoom-amount", "1.5",
                                                                        "--zoom-start", "0.5", "--zoom-duration", "1"]),
    ("--zoom in toward a corner", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "in", "--crop-x", "0", "--crop-y", "1"]),
    ("--zoom in --aspect 1:1", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "in", "--aspect", "1:1"]),
    ("--zoom in with a trim", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "in", "--duration", "1", "--method", "trim", "--from-center"]),
    ("--zoom in on non-square pixels", ["@sar.mp4", "-o", "OUT.mp4", "--zoom", "in"]),
    ("--zoom in on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--zoom", "in"]),
    ("--zoom in on a still", ["@still.png", "-o", "OUT.mp4", "--zoom", "in"]),
    ("--zoom-amount 1", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "in", "--zoom-amount", "1"]),
    ("--zoom-amount 100", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "in", "--zoom-amount", "100"]),
    ("--zoom-amount -2", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "in", "--zoom-amount=-2"]),
    ("--zoom-start 5", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "in", "--zoom-start", "5"]),
    ("--zoom-start -1", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "in", "--zoom-start=-1"]),
    ("--zoom-duration 3", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "in", "--zoom-duration", "3"]),
    ("--zoom-duration 0", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "in", "--zoom-duration", "0"]),
    ("--zoom-amount without --zoom", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom-amount", "1.5", "--aspect", "1:1"]),
    ("--fade-in 0.5 --fade-out 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--fade-in", "0.5", "--fade-out", "0.5"]),
    ("--fade-out 5", ["@noaudio.mp4", "-o", "OUT.mp4", "--fade-out", "5"]),
    ("--fade-in 1e7", ["@sdr.mp4", "-o", "OUT.mp4", "--fade-in", "1e7"]),
    ("--fade-in -1", ["@sdr.mp4", "-o", "OUT.mp4", "--fade-in=-1"]),
    ("--fade-out with a centred trim", ["@sdr.mp4", "-o", "OUT.mp4", "--fade-out", "0.3", "--duration", "1", "--method", "trim",
                                        "--from-center"]),
    ("--fps 24", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "24"]),
    ("--fps 30000/1001 on a timecode clip", ["@tc25.mov", "-o", "OUT.mov", "--fps", "30000/1001"]),
    ("--fps 0", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "0"]),
    ("a VFR clip --aspect 1:1", ["@vfr.mp4", "-o", "OUT.mp4", "--aspect", "1:1"]),
    ("--crop-path points", ["@sdr.mp4", "-o", "OUT.mp4", _PTS, "--aspect", "1:2", "--fit", "crop", "--crop-path", "path.json"]),
    ("--crop-path step", ["@sdr.mp4", "-o", "OUT.mp4", _PTS, "--aspect", "1:2", "--fit", "crop", "--crop-path", "path.json",
                          "--crop-path-interp", "step", "--height", "120"]),
    ("--crop-path reframe@1", ["@sdr.mp4", "-o", "OUT.mp4", _RF, "--aspect", "1:2", "--fit", "crop", "--crop-path", "rf.json"]),
    ("--crop-path frame_size of another picture", ["@vertical.mp4", "-o", "OUT.mp4", _RF, "--aspect", "1:2", "--fit", "crop",
                                                    "--crop-path", "rf.json"]),
    ("--crop-path a window of another aspect", ["@sdr.mp4", "-o", "OUT.mp4", _PTS, "--aspect", "1:1", "--fit", "crop", "--crop-path", "path.json"]),
    ("--crop-path outside the frame", ["@sdr.mp4", "-o", "OUT.mp4", 'WRITE:p.json={"width": 120, "height": 240, "points": [{"t": 0, "x": 210, "y": 0}]}',
                                       "--aspect", "1:2", "--fit", "crop", "--crop-path", "p.json"]),
    ("--crop-path an odd x", ["@sdr.mp4", "-o", "OUT.mp4", 'WRITE:p.json={"width": 120, "height": 240, "points": [{"t": 0, "x": 3, "y": 0}]}',
                              "--aspect", "1:2", "--fit", "crop", "--crop-path", "p.json"]),
    ("--crop-path an odd window", ["@sdr.mp4", "-o", "OUT.mp4", 'WRITE:p.json={"width": 121, "height": 240, "points": [{"t": 0, "x": 2, "y": 0}]}',
                                   "--aspect", "1:2", "--fit", "crop", "--crop-path", "p.json"]),
    ("--crop-path a fractional width", ["@sdr.mp4", "-o", "OUT.mp4", 'WRITE:p.json={"width": 120.5, "height": 240, "points": [{"t": 0, "x": 2, "y": 0}]}',
                                        "--aspect", "1:2", "--fit", "crop", "--crop-path", "p.json"]),
    ("--crop-path times going back", ["@sdr.mp4", "-o", "OUT.mp4", 'WRITE:p.json={"width": 120, "height": 240, "points": [{"t": 1, "x": 0, "y": 0}, '
                                      '{"t": 0.5, "x": 0, "y": 0}]}', "--aspect", "1:2", "--fit", "crop", "--crop-path", "p.json"]),
    ("--crop-path a negative time", ["@sdr.mp4", "-o", "OUT.mp4", 'WRITE:p.json={"width": 120, "height": 240, "points": [{"t": -1, "x": 0, "y": 0}]}',
                                     "--aspect", "1:2", "--fit", "crop", "--crop-path", "p.json"]),
    ("--crop-path an entry without t", ["@sdr.mp4", "-o", "OUT.mp4", 'WRITE:p.json={"width": 120, "height": 240, "points": [{"x": 0, "y": 0, "note": "a long text to cut off at eighty characters......"}]}',
                                        "--aspect", "1:2", "--fit", "crop", "--crop-path", "p.json"]),
    ("--crop-path no points", ["@sdr.mp4", "-o", "OUT.mp4", 'WRITE:p.json={"width": 120, "height": 240, "points": []}',
                               "--aspect", "1:2", "--fit", "crop", "--crop-path", "p.json"]),
    ("--crop-path a list", ["@sdr.mp4", "-o", "OUT.mp4", 'WRITE:p.json=[1, 2]', "--aspect", "1:2", "--fit", "crop", "--crop-path", "p.json"]),
    ("--crop-path another schema", ["@sdr.mp4", "-o", "OUT.mp4", 'WRITE:p.json={"schema": "x@2", "windows": [{"t": 0, "x": 0, "y": 0}]}',
                                    "--aspect", "1:2", "--fit", "crop", "--crop-path", "p.json"]),
    ("--crop-path a window of its own size", ["@sdr.mp4", "-o", "OUT.mp4", 'WRITE:p.json={"windows": [{"t": 0, "x": 0, "y": 0, "width": 120, '
                                              '"height": 240}, {"t": 1, "x": 0, "y": 0, "width": 100, "height": 200}]}',
                                              "--aspect", "1:2", "--fit", "crop", "--crop-path", "p.json"]),
    ("--crop-path a missing file", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1:2", "--fit", "crop", "--crop-path", "nope.json"]),
    ("--crop-path a folder", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1:2", "--fit", "crop", "--crop-path", "ADIR"]),
    ("--crop-path with --duration", ["@sdr.mp4", "-o", "OUT.mp4", _PTS, "--aspect", "1:2", "--fit", "crop", "--crop-path", "path.json",
                                     "--duration", "1", "--method", "trim"]),
    ("--crop-path with --crop-x 0.5", ["@sdr.mp4", "-o", "OUT.mp4", _PTS, "--aspect", "1:2", "--fit", "crop", "--crop-path", "path.json",
                                       "--crop-x", "0.5"]),
    ("--crop-path without --fit crop", ["@sdr.mp4", "-o", "OUT.mp4", _PTS, "--aspect", "1:2", "--crop-path", "path.json"]),
    ("--crop-path as the output", ["@sdr.mp4", "-o", "path.json", _PTS, "--aspect", "1:2", "--fit", "crop", "--crop-path", "path.json"]),
    ("--crop-path-interp without --crop-path", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1:2", "--fit", "crop", "--crop-path-interp", "step"]),
    ("--crop-path, a dry run", ["@sdr.mp4", "-o", "OUT.mp4", _PTS, "--aspect", "1:2", "--fit", "crop", "--crop-path", "path.json", "--dry-run"]),
    ("--rect 100:80", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "100:80"]),
    ("--rect 100:80:10:11", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "100:80:10:11"]),
    ("--rect 101:80", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "101:80"]),
    ("--rect 1000:80", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "1000:80"]),
    ("--rect 0:80", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "0:80"]),
    ("--rect bad", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "100x80"]),
    ("--rect with --fit crop", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "100:80", "--fit", "crop"]),
    ("--rect with --aspect", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "100:80", "--aspect", "1:1"]),
    ("--rect with --duration crop", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "100:80", "--duration", "crop"]),
    ("--rect with --crop-x 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "100:80", "--crop-x", "0.5"]),
    ("--rect with --fps 24", ["@vfr.mp4", "-o", "OUT.mp4", "--rect", "100:80", "--fps", "24"]),
    ("--rect on non-square pixels", ["@sar.mp4", "-o", "OUT.mp4", "--rect", "100:80:2:2"]),
    ("a dry run, --fit crop", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "crop", "--dry-run"]),
    ("a dry run, a retime", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1.5", "--method", "speed", "--dry-run"]),
    ("a dry run of a missing input, --fit crop", ["MISSING.mp4", "-o", "OUT.mp4", "--aspect", "9:16", "--fit", "crop", "--dry-run"]),
    ("a dry run of a missing input, --duration", ["MISSING.mp4", "-o", "OUT.mp4", "--duration", "1", "--dry-run"]),
    ("a dry run of a missing input, --zoom", ["MISSING.mp4", "-o", "OUT.mp4", "--zoom", "in", "--dry-run"]),
    ("an interlaced clip", ["@interlaced.mp4", "-o", "OUT.mp4", "--aspect", "1:1"]),
    ("--asp shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--asp", "1:1"]),
    ("--crop ambiguous", ["@sdr.mp4", "-o", "OUT.mp4", "--crop", "1"]),
]

EXPORT_CASES = [
    ("--preset youtube", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "youtube"]),
    ("--preset youtube4k --fast", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "youtube4k", "--fast"]),
    ("--preset reels", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels"]),
    ("--preset tiktok --fit crop", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "tiktok", "--fit", "crop"]),
    ("--preset shorts --pad-fill blur", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "shorts", "--pad-fill", "blur"]),
    ("--preset shorts --pad-fill blur --pad-blur 5", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "shorts", "--pad-fill", "blur", "--pad-blur", "5"]),
    ("--preset linkedin --pad-color red", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "linkedin", "--pad-color", "red"]),
    ("--preset facebook", ["@vertical.mp4", "-o", "OUT.mp4", "--preset", "facebook"]),
    ("--preset ig", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "ig", "--fit", "crop"]),
    ("--preset yt, default output name", ["@sdr.mp4", "--preset", "yt", "--fast"]),
    ("--preset twitter", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "twitter"]),
    ("--preset youtube-shorts", ["@vertical.mp4", "-o", "OUT.mp4", "--preset", "youtube-shorts"]),
    ("--preset prores", ["@sdr.mp4", "-o", "OUT.mov", "--preset", "prores"]),
    ("--preset prores, default output name", ["@sdr.mp4", "--preset", "prores"]),
    ("--preset dnxhr-lb", ["@sdr.mp4", "-o", "OUT.mov", "--preset", "dnxhr-lb"]),
    ("--preset dnxhr-hqx", ["@sdr.mp4", "-o", "OUT.mov", "--preset", "dnxhr-hqx"]),
    ("--preset dnxhr-444", ["@noaudio.mp4", "-o", "OUT.mov", "--preset", "dnxhr-444"]),
    ("--preset h265", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "h265", "NONDET"]),
    ("--preset h265 --crf 30", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "h265", "--crf", "30", "NONDET"]),
    ("--preset gif", ["@sdr.mp4", "-o", "OUT.gif", "--preset", "gif"]),
    ("--preset gif, default output name", ["@sdr.mp4", "--preset", "gif"]),
    ("--preset gif of subtitles", ["@subs.mp4", "-o", "OUT.gif", "--preset", "gif"]),
    ("--preset gif into .wav", ["@sdr.mp4", "-o", "OUT.wav", "--preset", "gif"]),
    ("--preset copy", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "copy"]),
    ("--preset copy, a WebM default output name", ["@webm.webm", "--preset", "copy"]),
    ("--preset copy into .m4a", ["@sdr.mp4", "-o", "OUT.m4a", "--preset", "copy"]),
    ("--preset copy --repair", ["@sdr.mp4", "-o", "OUT.mkv", "--preset", "copy", "--repair"]),
    ("--preset copy of MPEG-TS --repair", ["@late.ts", "-o", "OUT.mp4", "--preset", "copy", "--repair"]),
    ("--repair with a re-encode", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "youtube", "--repair"]),
    ("--preset youtube-hdr", ["@hdr.mp4", "-o", "OUT.mp4", "--preset", "youtube-hdr", "NONDET"]),
    ("--preset youtube-hdr --crf 22", ["@hdr.mp4", "-o", "OUT.mp4", "--preset", "youtube-hdr", "--crf", "22", "NONDET"]),
    ("--preset youtube-hdr on SDR", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "youtube-hdr"]),
    ("--preset youtube-av1 --fast", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "youtube-av1", "--fast", "NONDET"]),
    ("--preset youtube on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--preset", "youtube", "--fast", "NONDET"]),
    ("--preset prores on HDR", ["@hdr.mp4", "-o", "OUT.mov", "--preset", "prores"]),
    ("--preset youtube on an RGB source", ["@rgb.mov", "-o", "OUT.mp4", "--preset", "youtube", "--fast"]),
    ("--preset x on BT.601", ["@bt601a.mp4", "-o", "OUT.mp4", "--preset", "x", "--pad-color", "0x204060"]),
    ("--preset reels on non-square pixels", ["@sar.mp4", "-o", "OUT.mp4", "--preset", "reels", "--fit", "crop"]),
    ("--preset reels on a rotated clip", ["@rotated.mp4", "-o", "OUT.mp4", "--preset", "reels"]),
    ("--preset reels without sound", ["@noaudio.mp4", "-o", "OUT.mp4", "--preset", "reels"]),
    ("--preset reels of silent sound", ["@silentav.mp4", "-o", "OUT.mp4", "--preset", "reels"]),
    ("--preset reels of a sound too short to measure", ["@shortav.mp4", "-o", "OUT.mp4", "--preset", "reels"]),
    ("--preset reels --no-normalize", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--no-normalize"]),
    ("--preset reels --normalize", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--normalize"]),
    ("--normalize --no-normalize", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--normalize", "--no-normalize"]),
    ("--normalize with --preset prores", ["@sdr.mp4", "-o", "OUT.mov", "--preset", "prores", "--normalize"]),
    ("--no-normalize with --preset copy", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "copy", "--no-normalize"]),
    ("--preset reels of subtitles", ["@subs.mp4", "-o", "OUT.mp4", "--preset", "reels"]),
    ("--preset youtube of subtitles into Matroska", ["@subs.mp4", "-o", "OUT.mkv", "--preset", "youtube", "--fast"]),
    ("--preset reels of a timecode track", ["@tc.mov", "-o", "OUT.mov", "--preset", "reels"]),
    ("--preset reels of a timecode track into MP4", ["@tc.mov", "-o", "OUT.mp4", "--preset", "reels"]),
    ("--preset youtube of attachments", ["@attach.mkv", "-o", "OUT.mkv", "--preset", "youtube", "--fast"]),
    ("--preset reels of two audio tracks", ["@twoaudio.mp4", "-o", "OUT.mp4", "--preset", "reels"]),
    ("--preset youtube of a VFR clip", ["@vfraudio.mp4", "-o", "OUT.mp4", "--preset", "youtube", "--fast"]),
    ("--preset h265 of a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--preset", "h265", "NONDET"]),
    ("--preset youtube of 120 fps", ["@hfr.mp4", "-o", "OUT.mp4", "--preset", "youtube", "--fast"]),
    ("--preset reels of a long clip", ["@long.mp4", "-o", "OUT.mp4", "--preset", "reels", "--no-scale"]),
    ("--preset reels of a long clip --allow-long", ["@long.mp4", "-o", "OUT.mp4", "--preset", "reels", "--no-scale", "--allow-long"]),
    ("--preset reels of a long clip --duration 100", ["@long.mp4", "-o", "OUT.mp4", "--preset", "reels", "--no-scale", "--duration", "100"]),
    ("--preset reels of a long clip --duration 10", ["@long.mp4", "-o", "OUT.mp4", "--preset", "reels", "--no-scale", "--duration", "10"]),
    ("--preset reels of a long clip, a dry run", ["@long.mp4", "-o", "OUT.mp4", "--preset", "reels", "--dry-run"]),
    ("--no-scale", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "youtube", "--no-scale"]),
    ("--no-scale --fit crop", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "youtube", "--no-scale", "--fit", "crop"]),
    ("--fit crop with --preset prores", ["@sdr.mp4", "-o", "OUT.mov", "--preset", "prores", "--fit", "crop"]),
    ("--pad-color with --fit crop", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--fit", "crop", "--pad-color", "red"]),
    ("--pad-blur without --pad-fill blur", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--pad-blur", "5"]),
    ("--pad-blur 0", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--pad-fill", "blur", "--pad-blur", "0"]),
    ("--pad-color bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--pad-color", "bogus"]),
    ("--allow-long with --preset youtube", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "youtube", "--allow-long"]),
    ("--allow-long with --preset reels", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--allow-long"]),
    ("--crf 30", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "x", "--crf", "30"]),
    ("--crf -1", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "x", "--crf=-1"]),
    ("--crf 99", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "x", "--crf", "99"]),
    ("--crf 1e9", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "x", "--crf", "1000000000"]),
    ("--duration 1", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--duration", "1"]),
    ("--duration 0", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--duration", "0"]),
    ("--duration -1", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--duration=-1"]),
    ("--duration nan", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--duration", "nan"]),
    ("--duration 1e308", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--duration", "1e308"]),
    ("--max-mb 1", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--max-mb", "1"]),
    ("--max-mb 0.05", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "x", "--max-mb", "0.05"]),
    ("--max-mb 1, a dry run", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--max-mb", "1", "--dry-run"]),
    ("--max-mb 1 without sound", ["@noaudio.mp4", "-o", "OUT.mp4", "--preset", "youtube", "--max-mb", "1", "--fast"]),
    ("--max-mb 0", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--max-mb", "0"]),
    ("--max-mb -1", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--max-mb=-1"]),
    ("--max-mb nan", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--max-mb", "nan"]),
    ("--max-mb 1e6", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--max-mb", "1000000"]),
    ("--max-mb 0.001", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--max-mb", "0.001"]),
    ("--max-mb with --crf", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--max-mb", "1", "--crf", "20"]),
    ("--max-mb with --preset prores", ["@sdr.mp4", "-o", "OUT.mov", "--preset", "prores", "--max-mb", "1"]),
    ("--max-mb with --preset gif", ["@sdr.mp4", "-o", "OUT.gif", "--preset", "gif", "--max-mb", "1"]),
    ("--preset prores4444", ["@alpha.mov", "-o", "OUT.mov", "--preset", "prores4444"]),
    ("--preset prores4444xq --alpha-mode premultiplied", ["@alpha.mov", "-o", "OUT.mov", "--preset", "prores4444xq", "--alpha-mode", "premultiplied"]),
    ("--preset qtrle", ["@alpha.mov", "-o", "OUT.mov", "--preset", "qtrle"]),
    ("--preset qtrle, default output name", ["@alpha.mov", "--preset", "qtrle"]),
    ("--preset vp9-alpha", ["@alpha.mov", "-o", "OUT.webm", "--preset", "vp9-alpha"]),
    ("--preset vp9-alpha of VP9 with alpha", ["@alphavp9.webm", "-o", "OUT.webm", "--preset", "vp9-alpha"]),
    ("--preset prores4444 of VP9 with alpha", ["@alphavp9.webm", "-o", "OUT.mov", "--preset", "prores4444"]),
    ("--preset hap-alpha", ["@alpha.mov", "-o", "OUT.mov", "--preset", "hap-alpha"]),
    ("--preset hap-alpha of an odd size", ["@odd.mkv", "-o", "OUT.mov", "--preset", "hap-alpha"]),
    ("--preset prores4444 without alpha", ["@sdr.mp4", "-o", "OUT.mov", "--preset", "prores4444"]),
    ("--preset qtrle of an RGB source without alpha", ["@rgb.mov", "-o", "OUT.mov", "--preset", "qtrle"]),
    ("--preset prores4444, a dry run", ["@alpha.mov", "-o", "OUT.mov", "--preset", "prores4444", "--dry-run"]),
    ("--preset prores4444, a dry run without alpha", ["@sdr.mp4", "-o", "OUT.mov", "--preset", "prores4444", "--dry-run"]),
    ("--preset key-fill", ["@alpha.mov", "-o", "OUT.mov", "--preset", "key-fill"]),
    ("--preset key-fill --alpha-mode premultiplied", ["@alpha.mov", "-o", "OUT.mov", "--preset", "key-fill", "--alpha-mode", "premultiplied"]),
    ("--preset key-fill, a dry run", ["@alpha.mov", "-o", "OUT.mov", "--preset", "key-fill", "--dry-run"]),
    ("--preset key-fill without alpha", ["@sdr.mp4", "-o", "OUT.mov", "--preset", "key-fill"]),
    ("--preset key-fill --max-mb 1", ["@alpha.mov", "-o", "OUT.mov", "--preset", "key-fill", "--max-mb", "1"]),
    ("--preset key-fill over the key of another run", ["@alpha.mov", "-o", "alpha.mov", "--preset", "key-fill"]),
    ("--preset png-sequence", ["@alpha.mov", "-o", "OUT", "--preset", "png-sequence"]),
    ("--preset png-sequence, default output name", ["@alpha.mov", "--preset", "png-sequence"]),
    ("--preset png-sequence of VP9 with alpha", ["@alphavp9.webm", "-o", "OUT", "--preset", "png-sequence", "--alpha-mode", "premultiplied"]),
    ("--preset png-sequence into an existing file", ["@alpha.mov", "-o", "EXISTS.mp4", "--preset", "png-sequence"]),
    ("--preset png-sequence into an empty folder", ["@alpha.mov", "-o", "ADIR", "--preset", "png-sequence"]),
    ("--preset png-sequence, a dry run", ["@alpha.mov", "-o", "OUT", "--preset", "png-sequence", "--dry-run"]),
    ("--preset png-sequence --max-mb 1", ["@alpha.mov", "-o", "OUT", "--preset", "png-sequence", "--max-mb", "1"]),
    ("--alpha-mode with --preset youtube", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "youtube", "--alpha-mode", "straight"]),
    ("--list", ["--list", "NOJSON"]),
    ("--list --json", ["--list"]),
    ("--list --timeout -1", ["--list", "--timeout", "-1"]),
    ("no --preset", ["@sdr.mp4", "-o", "OUT.mp4"]),
    ("no input", ["--preset", "reels"]),
    ("--preset bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "bogus"]),
    ("a still", ["@still.png", "-o", "OUT.mp4", "--preset", "reels"]),
    ("a sound", ["@tone.wav", "-o", "OUT.mp4", "--preset", "reels"]),
    ("a dry run", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--dry-run"]),
    ("a dry run, --fit crop, no sound", ["@noaudio.mp4", "-o", "OUT.mp4", "--preset", "reels", "--fit", "crop", "--dry-run"]),
    ("a dry run of subtitles", ["@subs.mp4", "-o", "OUT.mkv", "--preset", "youtube", "--dry-run"]),
    ("a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--preset", "reels", "--dry-run"]),
    ("--pres shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--pres", "x"]),
    ("--no ambiguous", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "x", "--no"]),
]
_J = ["@sdr.mp4", "@vertical.mp4"]
_LIST = "WRITE:parts.txt=# the parts\nsdr.mp4\n\nfile 'vertical.mp4'\n"
JOIN_CASES = [
    ("two clips", _J + ["-o", "OUT.mp4"]),
    ("three clips, one without sound", ["@sdr.mp4", "@noaudio.mp4", "@vertical.mp4", "-o", "OUT.mp4"]),
    ("two clips without sound", ["@noaudio.mp4", "@noaudio.mp4", "-o", "OUT.mp4"]),
    ("the default output name", _J),
    ("a WebM first, default name", ["@webm.webm", "@sdr.mp4"]),
    ("--transition fade", _J + ["-o", "OUT.mp4", "--transition", "fade"]),
    ("--transition dissolve --duration 0.3", _J + ["-o", "OUT.mp4", "--transition", "dissolve", "--duration", "0.3"]),
    ("--transition fadeblack, three clips", ["@sdr.mp4", "@sdr.mp4", "@sdr.mp4", "-o", "OUT.mp4", "--transition", "fadeblack", "--duration", "0.4"]),
    ("--transition wipeleft --duration 0", _J + ["-o", "OUT.mp4", "--transition", "wipeleft", "--duration", "0"]),
    ("--transition fade --duration 0.45 (too long)", _J + ["-o", "OUT.mp4", "--transition", "fade", "--duration", "0.45"]),
    ("--transition fade --duration -1", _J + ["-o", "OUT.mp4", "--transition", "fade", "--duration=-1"]),
    ("--transition fade --duration nan", _J + ["-o", "OUT.mp4", "--transition", "fade", "--duration", "nan"]),
    ("--transition fade --duration 1e9", _J + ["-o", "OUT.mp4", "--transition", "fade", "--duration", "1e9"]),
    ("--duration without --transition", _J + ["-o", "OUT.mp4", "--duration", "1"]),
    ("--transition none --duration 1", _J + ["-o", "OUT.mp4", "--transition", "none", "--duration", "1"]),
    ("--transition none --duration 0", _J + ["-o", "OUT.mp4", "--transition", "none", "--duration", "0"]),
    ("--transition bogus", _J + ["-o", "OUT.mp4", "--transition", "bogus"]),
    ("--width 640", _J + ["-o", "OUT.mp4", "--width", "640"]),
    ("--height 101", _J + ["-o", "OUT.mp4", "--height", "101"]),
    ("--width 200 --height 200 --fit crop", _J + ["-o", "OUT.mp4", "--width", "200", "--height", "200", "--fit", "crop"]),
    ("--fit crop (mostly cropped)", _J + ["-o", "OUT.mp4", "--fit", "crop"]),
    ("--width 0", _J + ["-o", "OUT.mp4", "--width", "0"]),
    ("--width -2", _J + ["-o", "OUT.mp4", "--width", "-2"]),
    ("--width 99999999", _J + ["-o", "OUT.mp4", "--width", "99999999"]),
    ("--fps 24", _J + ["-o", "OUT.mp4", "--fps", "24"]),
    ("--fps 30000/1001", _J + ["-o", "OUT.mp4", "--fps", "30000/1001"]),
    ("--fps 0", _J + ["-o", "OUT.mp4", "--fps", "0"]),
    ("--fps nan", _J + ["-o", "OUT.mp4", "--fps", "nan"]),
    ("--pad-color red", _J + ["-o", "OUT.mp4", "--pad-color", "red"]),
    ("--pad-color 0x101010", _J + ["-o", "OUT.mp4", "--pad-color", "0x101010"]),
    ("--pad-color bogus", _J + ["-o", "OUT.mp4", "--pad-color", "no;pe"]),
    ("a VFR clip and a 25 fps one", ["@vfr.mp4", "@tc25.mov", "-o", "OUT.mp4"]),
    ("a 25 fps clip first", ["@tc25.mov", "@sdr.mp4", "-o", "OUT.mov"]),
    ("an HDR clip", ["@sdr.mp4", "@hdr.mp4", "-o", "OUT.mp4", "NONDET"]),
    ("non-square pixels", ["@sar.mp4", "@sdr.mp4", "-o", "OUT.mp4"]),
    ("a rotated clip", ["@rotated.mp4", "@sdr.mp4", "-o", "OUT.mp4"]),
    ("a BT.601 and a full-range clip", ["@bt601.mp4", "@fullrange.mp4", "-o", "OUT.mp4"]),
    ("a late sound", ["@late.mp4", "@sdr.mp4", "-o", "OUT.mp4"]),
    ("a sound longer than its picture", ["@longsound.mp4", "@sdr.mp4", "-o", "OUT.mp4"]),
    ("a subtitle track", ["@subs.mp4", "@sdr.mp4", "-o", "OUT.mp4"]),
    ("two audio tracks", ["@twoaudio.mp4", "@sdr.mp4", "-o", "OUT.mp4"]),
    ("--channels 1", _J + ["-o", "OUT.mp4", "--channels", "1"]),
    ("--channels 6", _J + ["-o", "OUT.mp4", "--channels", "6"]),
    ("--channels 3", _J + ["-o", "OUT.mp4", "--channels", "3"]),
    ("--codec hevc", _J + ["-o", "OUT.mp4", "--codec", "hevc", "NONDET"]),
    ("--quality 30 --preset ultrafast", _J + ["-o", "OUT.mp4", "--quality", "30", "--preset", "ultrafast"]),
    ("--audio-lead 0.2", _J + ["-o", "OUT.mp4", "--audio-lead", "0.2"]),
    ("--audio-lag 0.1, three clips", ["@sdr.mp4", "@vertical.mp4", "@noaudio.mp4", "-o", "OUT.mp4", "--audio-lag", "0.1"]),
    ("--audio-lead 0", _J + ["-o", "OUT.mp4", "--audio-lead", "0"]),
    ("--audio-lead -1", _J + ["-o", "OUT.mp4", "--audio-lead=-1"]),
    ("--audio-lead 0.01 (under a frame)", _J + ["-o", "OUT.mp4", "--audio-lead", "0.01"]),
    ("--audio-lead 1.5 (longer than a clip)", _J + ["-o", "OUT.mp4", "--audio-lead", "1.5"]),
    ("--audio-lead 1e9", _J + ["-o", "OUT.mp4", "--audio-lead", "1e9"]),
    ("--audio-lead and --audio-lag", _J + ["-o", "OUT.mp4", "--audio-lead", "0.1", "--audio-lag", "0.1"]),
    ("--audio-lead with a transition", _J + ["-o", "OUT.mp4", "--audio-lead", "0.1", "--transition", "fade"]),
    ("--audio-lead with --copy", _J + ["-o", "OUT.mp4", "--audio-lead", "0.1", "--copy"]),
    ("--audio-lead on sound only", ["@tone.wav", "@tone.wav", "-o", "OUT.wav", "--audio-lead", "0.1"]),
    ("sound only", ["@tone.wav", "@tone.m4a", "-o", "OUT.wav"]),
    ("sound only, crossfade into FLAC", ["@tone.wav", "@noise.wav", "-o", "OUT.flac", "--transition", "fade"]),
    ("sound only into M4A, --sample-rate 22050", ["@tone.wav", "@tone.m4a", "-o", "OUT.m4a", "--sample-rate", "22050"]),
    ("sound only, --sample-rate 0", ["@tone.wav", "@tone.m4a", "-o", "OUT.wav", "--sample-rate", "0"]),
    ("sound only, --sample-rate -1", ["@tone.wav", "@tone.m4a", "-o", "OUT.wav", "--sample-rate=-1"]),
    ("sound only, --sample-rate 1e7", ["@tone.wav", "@tone.m4a", "-o", "OUT.wav", "--sample-rate", "10000000"]),
    ("sound only, --channels 2", ["@tone.wav", "@silence.wav", "-o", "OUT.wav", "--channels", "2"]),
    ("sound only, mono and stereo", ["@tone.wav", "@hot.wav", "-o", "OUT.mp3"]),
    ("sound only, default name", ["@tone.wav", "@tone.m4a"]),
    ("sound only into MP4", ["@tone.wav", "@tone.m4a", "-o", "OUT.mp4"]),
    ("sound only into WMA", ["@tone.wav", "@tone.m4a", "-o", "OUT.wma"]),
    ("sound only, crossfade too long", ["@tone.wav", "@shorttone.wav", "-o", "OUT.wav", "--transition", "fade"]),
    ("sound only, --duration 0 crossfade", ["@tone.wav", "@tone.wav", "-o", "OUT.wav", "--transition", "fade", "--duration", "0"]),
    ("sound only with --copy", ["@tone.wav", "@tone.wav", "-o", "OUT.wav", "--copy"]),
    ("a sound and a clip", ["@tone.wav", "@sdr.mp4", "-o", "OUT.mp4"]),
    ("a clip and a sound", ["@sdr.mp4", "@tone.wav", "-o", "OUT.mp4"]),
    ("a short clip", ["@shorttone.wav", "@tone.wav", "-o", "OUT.wav"]),
    ("a silent input warned", ["@tone.wav", "@silence.wav", "-o", "OUT.wav"]),
    ("a silent input refused", ["@tone.wav", "@silence.wav", "-o", "OUT.wav", "--on-silent", "fail"]),
    ("a silent input skipped", ["@tone.wav", "@silence.wav", "@tone.wav", "-o", "OUT.wav", "--on-silent", "skip"]),
    ("a silent input skipped leaves one", ["@tone.wav", "@silence.wav", "-o", "OUT.wav", "--on-silent", "skip"]),
    ("--allow-silent 2", ["@tone.wav", "@silence.wav", "-o", "OUT.wav", "--allow-silent", "2", "--on-silent", "fail"]),
    ("--allow-silent 0", ["@tone.wav", "@silence.wav", "-o", "OUT.wav", "--allow-silent", "0"]),
    ("--allow-silent 3", ["@tone.wav", "@silence.wav", "-o", "OUT.wav", "--allow-silent", "1,3"]),
    ("--allow-silent x", ["@tone.wav", "@silence.wav", "-o", "OUT.wav", "--allow-silent", "x"]),
    ("--silence-threshold -100", ["@tone.wav", "@silence.wav", "-o", "OUT.wav", "--silence-threshold", "-100"]),
    ("--silence-threshold 0", ["@tone.wav", "@silence.wav", "-o", "OUT.wav", "--silence-threshold", "0"]),
    ("--silence-threshold -1e9", ["@tone.wav", "@silence.wav", "-o", "OUT.wav", "--silence-threshold", "-1e9"]),
    ("--silence-threshold nan", ["@tone.wav", "@silence.wav", "-o", "OUT.wav", "--silence-threshold", "nan"]),
    ("a duplicate", ["@sdr.mp4", "@vertical.mp4", "@sdr.mp4", "-o", "OUT.mp4"]),
    ("a missing input", ["@sdr.mp4", "MISSING.mp4", "-o", "OUT.mp4"]),
    ("a missing input skipped", ["@sdr.mp4", "MISSING.mp4", "@vertical.mp4", "-o", "OUT.mp4", "--on-missing", "skip"]),
    ("a missing input skipped leaves one", ["@sdr.mp4", "MISSING.mp4", "-o", "OUT.mp4", "--on-missing", "skip"]),
    ("an empty input, a folder and a text file", ["@sdr.mp4", "EMPTY.mp4", "ADIR", "TEXT.mp4", "-o", "OUT.mp4"]),
    ("a still", ["@still.png", "@sdr.mp4", "-o", "OUT.mp4"]),
    ("one clip", ["@sdr.mp4", "-o", "OUT.mp4"]),
    ("no input", ["-o", "OUT.mp4"]),
    ("--list", ["-o", "OUT.mp4", _LIST, "--list", "parts.txt", "COPY:sdr.mp4", "COPY:vertical.mp4"]),
    ("--list and inputs", ["@sdr.mp4", "-o", "OUT.mp4", _LIST, "--list", "parts.txt"]),
    ("--list empty", ["-o", "OUT.mp4", "WRITE:parts.txt=# nothing\n\n", "--list", "parts.txt"]),
    ("--list with a directive", ["-o", "OUT.mp4", "WRITE:parts.txt=ffconcat version 1.0\nfile 'sdr.mp4'\ninpoint 1\n", "--list", "parts.txt"]),
    ("--list missing", ["-o", "OUT.mp4", "--list", "nolist.txt"]),
    ("--list as the output", ["-o", "parts.txt", _LIST, "--list", "parts.txt", "COPY:sdr.mp4", "COPY:vertical.mp4"]),
    ("--list of sounds", ["-o", "OUT.wav", "WRITE:parts.txt=tone.wav\nfile\ttone.m4a\n", "--list", "parts.txt", "COPY:tone.wav", "COPY:tone.m4a"]),
    ("a dry run", _J + ["-o", "OUT.mp4", "--dry-run"]),
    ("a dry run with a pending input", ["@sdr.mp4", "MISSING.mp4", "-o", "OUT.mp4", "--dry-run"]),
    ("a dry run, pending first, a transition", ["MISSING.mp4", "@sdr.mp4", "-o", "OUT.mp4", "--dry-run", "--transition", "fade"]),
    ("a dry run, pending sounds", ["pend1.wav", "pend2.wav", "-o", "OUT.wav", "--dry-run"]),
    ("a dry run, a pending sound beside a clip", ["@sdr.mp4", "pend.wav", "-o", "OUT.mp4", "--dry-run"]),
    ("a dry run, pending and --on-missing skip", ["@sdr.mp4", "MISSING.mp4", "-o", "OUT.mp4", "--dry-run", "--on-missing", "skip"]),
    ("a dry run of sounds", ["@tone.wav", "@silence.wav", "-o", "OUT.wav", "--dry-run"]),
    ("a dry run of --copy", ["@sdr.mp4", "@sdr.mp4", "-o", "OUT.mp4", "--dry-run", "--copy"]),
    ("--copy", ["@noaudio.mp4", "@noaudio.mp4", "-o", "OUT.mp4", "--copy"]),
    ("--copy of AAC clips", ["@sdr.mp4", "@sdr.mp4", "-o", "OUT.mkv", "--copy"]),
    ("--copy default name", ["@noaudio.mp4", "@noaudio.mp4", "--copy"]),
    ("--copy mismatched", ["@sdr.mp4", "@vertical.mp4", "-o", "OUT.mp4", "--copy"]),
    ("--copy mismatched layout", ["@sdr.mp4", "@noaudio.mp4", "-o", "OUT.mp4", "--copy"]),
    ("--copy with a transition", ["@noaudio.mp4", "@noaudio.mp4", "-o", "OUT.mp4", "--copy", "--transition", "fade"]),
    ("--copy --width", ["@noaudio.mp4", "@noaudio.mp4", "-o", "OUT.mp4", "--copy", "--width", "100"]),
    ("--copy --channels", ["@noaudio.mp4", "@noaudio.mp4", "-o", "OUT.mp4", "--copy", "--channels", "2"]),
    ("--copy --quality", ["@noaudio.mp4", "@noaudio.mp4", "-o", "OUT.mp4", "--copy", "--quality", "18"]),
    ("--copy --codec", ["@noaudio.mp4", "@noaudio.mp4", "-o", "OUT.mp4", "--copy", "--codec", "h264"]),
    ("--copy over an existing output", ["@noaudio.mp4", "@noaudio.mp4", "-o", "EXISTS.mp4", "--copy", "--no-overwrite"]),
    ("--copy a late sound", ["@late.mp4", "@late.mp4", "-o", "OUT.mp4", "--copy"]),
    ("an existing output without --overwrite", _J + ["-o", "EXISTS.mp4", "--no-overwrite"]),
    ("an existing output replaced", _J + ["-o", "EXISTS.mp4"]),
    ("the output is an input", _J + ["-o", "sdr.mp4"]),
    ("--json-brief", _J + ["-o", "OUT.mp4", "--json-brief"]),
    ("without --json", _J + ["-o", "OUT.mp4", "NOJSON"]),
    ("--fast", _J + ["-o", "OUT.mp4", "--fast"]),
    ("--timeout -1", _J + ["-o", "OUT.mp4", "--timeout", "-1"]),
    ("--tra shortened", _J + ["-o", "OUT.mp4", "--tra", "fade"]),
    ("a misspelt flag", _J + ["-o", "OUT.mp4", "--transtion", "fade"]),
    ("an input after an option", ["@sdr.mp4", "-o", "OUT.mp4", "@vertical.mp4"]),
    ("inputs after the options", ["-o", "OUT.mp4", "@sdr.mp4", "@vertical.mp4"]),
]

_EQ = "WRITE:curve.json={\"grid\": \"octave\", \"gains_db\": {\"63\": 3, \"1000\": -2.5, \"8000\": 1.5}}"
_ENV = "WRITE:env.json={\"interpolation\": \"linear_db\", \"points\": [{\"t\": 0.2, \"gain_db\": 0}, {\"t\": 1.0, \"gain_db\": -12}, {\"t\": 1.6, \"gain_db\": 3}]}"
AUDIO_CASES = [
    ("--denoise", ["@sdr.mp4", "-o", "OUT.mp4", "--denoise"]),
    ("--denoise --denoise-strength 40", ["@tone.wav", "-o", "OUT.wav", "--denoise", "--denoise-strength", "40"]),
    ("--denoise-strength 10", ["@tone.wav", "-o", "OUT.wav", "--denoise", "--denoise-strength", "10"]),
    ("--denoise-strength without --denoise", ["@tone.wav", "-o", "OUT.wav", "--denoise-strength", "30"]),
    ("--voice", ["@sdr.mp4", "-o", "OUT.mp4", "--voice"]),
    ("--voice light --denoise", ["@tone.wav", "-o", "OUT.wav", "--voice", "light", "--denoise"]),
    ("--voice strong", ["@tone.wav", "-o", "OUT.flac", "--voice", "strong"]),
    ("--voice strong with music", ["@tone.wav", "-o", "OUT.wav", "--voice", "strong", "--music", "@bed.m4a"]),
    ("--voice bogus", ["@tone.wav", "-o", "OUT.wav", "--voice", "bogus"]),
    ("--voice before the input", ["--voice", "@tone.wav", "-o", "OUT.wav"]),
    ("--mute", ["@sdr.mp4", "-o", "OUT.mp4", "--mute"]),
    ("--mute a sound", ["@tone.wav", "-o", "OUT.wav", "--mute"]),
    ("--mute a subtitle clip", ["@subs.mp4", "-o", "OUT.mkv", "--mute"]),
    ("--gain -6", ["@tone.wav", "-o", "OUT.wav", "--gain", "-6"]),
    ("--gain 0", ["@tone.wav", "-o", "OUT.wav", "--gain", "0"]),
    ("--gain 200", ["@tone.wav", "-o", "OUT.wav", "--gain", "200"]),
    ("--gain nan", ["@tone.wav", "-o", "OUT.wav", "--gain", "nan"]),
    ("--gain-point", ["@tone.wav", "-o", "OUT.wav", "--gain-point", "0.5=0", "--gain-point", "1.2=-10"]),
    ("--gain-point step", ["@tone.wav", "-o", "OUT.wav", "--gain-point", "0.5=0", "--gain-point", "0.5=-6", "--gain-interpolation", "step"]),
    ("--gain-point linear_amplitude", ["@tone.wav", "-o", "OUT.wav", "--gain-point", "0.3=-3", "--gain-point", "1.5=-20", "--gain-interpolation", "linear_amplitude"]),
    ("--gain-point with --gain", ["@tone.wav", "-o", "OUT.wav", "--gain-point", "0.5=0", "--gain-point", "1=-6", "--gain", "-3"]),
    ("--gain-point not T=DB", ["@tone.wav", "-o", "OUT.wav", "--gain-point", "abc"]),
    ("--gain-point out of order", ["@tone.wav", "-o", "OUT.wav", "--gain-point", "1=0", "--gain-point", "0.5=0"]),
    ("--gain-point before 0", ["@tone.wav", "-o", "OUT.wav", "--gain-point=-1=0"]),
    ("--gain-point past the end", ["@tone.wav", "-o", "OUT.wav", "--gain-point", "5=0"]),
    ("--gain-point out of range", ["@tone.wav", "-o", "OUT.wav", "--gain-point", "0.5=40"]),
    ("--gain-point nan", ["@tone.wav", "-o", "OUT.wav", "--gain-point", "nan=0"]),
    ("--gain-envelope", ["@tone.wav", "-o", "OUT.wav", _ENV, "--gain-envelope", "env.json"]),
    ("--gain-envelope on a clip", ["@sdr.mp4", "-o", "OUT.mp4", _ENV, "--gain-envelope", "env.json"]),
    ("--gain-envelope and --gain-point", ["@tone.wav", "-o", "OUT.wav", _ENV, "--gain-envelope", "env.json", "--gain-point", "1=0"]),
    ("--gain-envelope missing", ["@tone.wav", "-o", "OUT.wav", "--gain-envelope", "noenv.json"]),
    ("--gain-envelope not an object", ["@tone.wav", "-o", "OUT.wav", "WRITE:env.json=[1, 2]", "--gain-envelope", "env.json"]),
    ("--gain-envelope bad interpolation", ["@tone.wav", "-o", "OUT.wav", "WRITE:env.json={\"interpolation\": 3, \"points\": [{\"t\": 0, \"gain_db\": 0}]}", "--gain-envelope", "env.json"]),
    ("--gain-envelope with --gain-interpolation", ["@tone.wav", "-o", "OUT.wav", _ENV, "--gain-envelope", "env.json", "--gain-interpolation", "step"]),
    ("--gain-envelope with --tempo", ["@tone.wav", "-o", "OUT.wav", _ENV, "--gain-envelope", "env.json", "--tempo", "1.5"]),
    ("--gain-envelope-target music", ["@tone.wav", "-o", "OUT.wav", "--music", "@bed.m4a", "--gain-point", "0.2=0", "--gain-point", "1=-10", "--gain-envelope-target", "music"]),
    ("--gain-envelope-target effects without effects", ["@tone.wav", "-o", "OUT.wav", "--gain-point", "0.2=0", "--gain-envelope-target", "effects"]),
    ("--gain-interpolation without an envelope", ["@tone.wav", "-o", "OUT.wav", "--gain-interpolation", "step"]),
    ("--music", ["@sdr.mp4", "-o", "OUT.mp4", "--music", "@bed.m4a"]),
    ("--music into WAV", ["@tone.wav", "-o", "OUT.wav", "--music", "@bed.m4a", "--music-volume", "-20"]),
    ("--music --music-loop --music-fade-out 1", ["@sdr.mp4", "-o", "OUT.mp4", "--music", "@bed.m4a", "--music-loop", "--music-fade-out", "1"]),
    ("--music --music-fade-out 5", ["@tone.wav", "-o", "OUT.wav", "--music", "@bed.m4a", "--music-fade-out", "5"]),
    ("--music --music-start 0.5", ["@tone.wav", "-o", "OUT.wav", "--music", "@bed.m4a", "--music-start", "0.5", "--music-fade-out", "0.3"]),
    ("--music-start past the end", ["@tone.wav", "-o", "OUT.wav", "--music", "@bed.m4a", "--music-start", "3"]),
    ("--music-start beside a picture", ["@sdr.mp4", "-o", "OUT.mp4", "--music", "@bed.m4a", "--music-start", "0.4"]),
    ("--music-start on a late sound", ["@late.mp4", "-o", "OUT.mp4", "--music", "@bed.m4a", "--music-start", "0.1"]),
    ("--music-start -1", ["@tone.wav", "-o", "OUT.wav", "--music", "@bed.m4a", "--music-start=-1"]),
    ("--music-start 1e9", ["@tone.wav", "-o", "OUT.wav", "--music", "@bed.m4a", "--music-start", "1e9"]),
    ("--music-volume without --music", ["@tone.wav", "-o", "OUT.wav", "--music-volume", "-10"]),
    ("--music --duck", ["@talk.mp4", "-o", "OUT.mp4", "--music", "@bed.m4a", "--duck", "--music-loop"]),
    ("--duck options", ["@talk.mp4", "-o", "OUT.wav", "--music", "@bed.m4a", "--duck", "--duck-amount", "6", "--duck-threshold", "-30", "--duck-attack", "10", "--duck-release", "250"]),
    ("--duck-amount 0 (PCM)", ["@talk.mp4", "-o", "OUT.wav", "--music", "@bed.m4a", "--duck", "--duck-amount", "0"]),
    ("--duck-amount 61", ["@talk.mp4", "-o", "OUT.wav", "--music", "@bed.m4a", "--duck", "--duck-amount", "61"]),
    ("--duck-threshold -70", ["@talk.mp4", "-o", "OUT.wav", "--music", "@bed.m4a", "--duck", "--duck-threshold", "-70"]),
    ("--duck-attack 0", ["@talk.mp4", "-o", "OUT.wav", "--music", "@bed.m4a", "--duck", "--duck-attack", "0"]),
    ("--duck without --music", ["@tone.wav", "-o", "OUT.wav", "--duck"]),
    ("--duck on a silent voice", ["@silence.wav", "-o", "OUT.wav", "--music", "@bed.m4a", "--duck"]),
    ("--effects", ["@sdr.mp4", "-o", "OUT.mp4", "--effects", "@noise.wav", "--effects-volume", "-30"]),
    ("--effects --effects-start 0.5", ["@tone.wav", "-o", "OUT.wav", "--effects", "@noise.wav", "--effects-start", "0.5"]),
    ("--music and --effects with --limit", ["@tone.wav", "-o", "OUT.wav", "--music", "@bed.m4a", "--effects", "@noise.wav", "--limit", "--limit-ceiling", "-3"]),
    ("a missing --music", ["@tone.wav", "-o", "OUT.wav", "--music", "nobed.wav"]),
    ("a picture as --music", ["@tone.wav", "-o", "OUT.wav", "--music", "@noaudio.mp4"]),
    ("a text file as --effects", ["@tone.wav", "-o", "OUT.wav", "--effects", "TEXT.mp4"]),
    ("a silent --music", ["@tone.wav", "-o", "OUT.wav", "--music", "@silence.wav"]),
    ("a silent --music refused", ["@tone.wav", "-o", "OUT.wav", "--music", "@silence.wav", "--on-silent", "fail"]),
    ("--silence-threshold -100", ["@tone.wav", "-o", "OUT.wav", "--music", "@silence.wav", "--silence-threshold", "-100"]),
    ("--on-silent without a bed", ["@tone.wav", "-o", "OUT.wav", "--on-silent", "fail"]),
    ("--replace", ["@sdr.mp4", "-o", "OUT.mp4", "--replace", "@tone.wav"]),
    ("--replace with a short sound", ["@sdr.mp4", "-o", "OUT.mp4", "--replace", "@shorttone.wav"]),
    ("--replace into WAV", ["@sdr.mp4", "-o", "OUT.wav", "--replace", "@hot.wav"]),
    ("--replace on a clip with no audio", ["@noaudio.mp4", "-o", "OUT.mp4", "--replace", "@tone.wav"]),
    ("--replace with --tempo", ["@sdr.mp4", "-o", "OUT.mp4", "--replace", "@tone.wav", "--tempo", "1.5"]),
    ("--replace with a late MPEG-TS and a placed bed", ["@sdr.mp4", "-o", "OUT.mp4", "--replace", "@late.ts", "--music", "@bed.m4a", "--music-start", "0.5"]),
    ("--fade-in --fade-out --stereo", ["@sdr.mp4", "-o", "OUT.mp4", "--fade-in", "0.5", "--fade-out", "1", "--stereo"]),
    ("--fade-out longer than the sound", ["@tone.wav", "-o", "OUT.wav", "--fade-out", "5"]),
    ("--fade-in -1", ["@tone.wav", "-o", "OUT.wav", "--fade-in=-1"]),
    ("--mono of stereo", ["@stereo.wav", "-o", "OUT.wav", "--mono"]),
    ("--mono of 5.1", ["@surround.wav", "-o", "OUT.wav", "--mono"]),
    ("--mono of mono", ["@tone.wav", "-o", "OUT.wav", "--mono"]),
    ("--stereo --mono", ["@tone.wav", "-o", "OUT.wav", "--stereo", "--mono"]),
    ("--stereo-widen 0.5", ["@stereo.wav", "-o", "OUT.wav", "--stereo-widen", "0.5"]),
    ("--stereo-widen on mono", ["@tone.wav", "-o", "OUT.wav", "--stereo-widen", "0.5"]),
    ("--stereo-widen on 5.1", ["@surround.wav", "-o", "OUT.wav", "--stereo-widen", "0.5"]),
    ("--stereo-widen with --downmix", ["@surround.wav", "-o", "OUT.wav", "--stereo-widen", "0.3", "--downmix"]),
    ("--stereo-widen with --mono", ["@stereo.wav", "-o", "OUT.wav", "--stereo-widen", "0.3", "--mono"]),
    ("--stereo-widen 2", ["@stereo.wav", "-o", "OUT.wav", "--stereo-widen", "2"]),
    ("--downmix", ["@surround.wav", "-o", "OUT.flac", "--downmix"]),
    ("--pan of mono", ["@tone.wav", "-o", "OUT.wav", "--pan", "-0.5"]),
    ("--pan of stereo, -6 law", ["@stereo.wav", "-o", "OUT.wav", "--pan", "0.7", "--pan-law", "-6"]),
    ("--pan -4.5 law", ["@tone.wav", "-o", "OUT.wav", "--pan", "1", "--pan-law", "-4.5"]),
    ("--pan 0 law", ["@tone.wav", "-o", "OUT.wav", "--pan", "0.25", "--pan-law", "0"]),
    ("--pan of 5.1", ["@surround.wav", "-o", "OUT.wav", "--pan", "0.5"]),
    ("--pan 2", ["@tone.wav", "-o", "OUT.wav", "--pan", "2"]),
    ("--pan-law -2", ["@tone.wav", "-o", "OUT.wav", "--pan", "0", "--pan-law", "-2"]),
    ("--pan-law alone", ["@tone.wav", "-o", "OUT.wav", "--pan-law", "-3"]),
    ("--pan with --stereo", ["@tone.wav", "-o", "OUT.wav", "--pan", "0", "--stereo"]),
    ("--music-pan", ["@tone.wav", "-o", "OUT.wav", "--music", "@bed.m4a", "--music-pan", "-1"]),
    ("--effects-pan without effects", ["@tone.wav", "-o", "OUT.wav", "--effects-pan", "0.5"]),
    ("--channel 1", ["@stereo.wav", "-o", "OUT.wav", "--channel", "1"]),
    ("--channel 0 --stereo", ["@surround.wav", "-o", "OUT.wav", "--channel", "0", "--stereo"]),
    ("--channel 3 of stereo", ["@stereo.wav", "-o", "OUT.wav", "--channel", "3"]),
    ("--channel -1", ["@stereo.wav", "-o", "OUT.wav", "--channel", "-1"]),
    ("--channel with --downmix", ["@surround.wav", "-o", "OUT.wav", "--channel", "1", "--downmix"]),
    ("--sample-rate 22050", ["@tone.wav", "-o", "OUT.wav", "--sample-rate", "22050"]),
    ("--sample-rate beside a picture", ["@sdr.mp4", "-o", "OUT.mp4", "--sample-rate", "32000"]),
    ("--sample-rate 0", ["@tone.wav", "-o", "OUT.wav", "--sample-rate", "0"]),
    ("--sample-rate 500", ["@tone.wav", "-o", "OUT.wav", "--sample-rate", "500"]),
    ("--sample-rate 99999999", ["@tone.wav", "-o", "OUT.wav", "--sample-rate", "99999999"]),
    ("--tempo 1.25", ["@tone.wav", "-o", "OUT.wav", "--tempo", "1.25"]),
    ("--tempo 4 into M4A", ["@tone.wav", "-o", "OUT.m4a", "--tempo", "4"]),
    ("--tempo 0.2", ["@tone.wav", "-o", "OUT.flac", "--tempo", "0.2"]),
    ("--tempo 1", ["@tone.wav", "-o", "OUT.wav", "--tempo", "1"]),
    ("--tempo 0", ["@tone.wav", "-o", "OUT.wav", "--tempo", "0"]),
    ("--tempo 11", ["@tone.wav", "-o", "OUT.wav", "--tempo", "11"]),
    ("--tempo beside a picture", ["@sdr.mp4", "-o", "OUT.mp4", "--tempo", "1.5"]),
    ("--tempo of a clip into WAV", ["@sdr.mp4", "-o", "OUT.wav", "--tempo", "1.5"]),
    ("--length-samples 48000", ["@tone.wav", "-o", "OUT.wav", "--length-samples", "48000"]),
    ("--length-samples into M4A", ["@tone.wav", "-o", "OUT.m4a", "--length-samples", "50000"]),
    ("--length-samples into Opus", ["@tone.wav", "-o", "OUT.opus", "--length-samples", "50000"]),
    ("--length-samples with --sample-rate 48000 into Opus", ["@tone.wav", "-o", "OUT.opus", "--length-samples", "50000", "--sample-rate", "48000"]),
    ("--length-samples with --fade-out", ["@tone.wav", "-o", "OUT.wav", "--length-samples", "44100", "--fade-out", "0.5"]),
    ("--length-samples 0", ["@tone.wav", "-o", "OUT.wav", "--length-samples", "0"]),
    ("--length-samples -5", ["@tone.wav", "-o", "OUT.wav", "--length-samples=-5"]),
    ("--length-samples 1e12 (not an int)", ["@tone.wav", "-o", "OUT.wav", "--length-samples", "1e12"]),
    ("--length-samples beside a picture", ["@sdr.mp4", "-o", "OUT.mp4", "--length-samples", "1000"]),
    ("--compress", ["@tone.wav", "-o", "OUT.wav", "--compress"]),
    ("--compress with every option", ["@tone.wav", "-o", "OUT.wav", "--compress", "--comp-threshold", "-20", "--comp-ratio", "4", "--comp-attack", "5", "--comp-release", "100", "--comp-makeup", "3", "--comp-knee", "6"]),
    ("--comp-ratio 30", ["@tone.wav", "-o", "OUT.wav", "--compress", "--comp-ratio", "30"]),
    ("--comp-knee 18.1", ["@tone.wav", "-o", "OUT.wav", "--compress", "--comp-knee", "18.1"]),
    ("--comp-ratio without --compress", ["@tone.wav", "-o", "OUT.wav", "--comp-ratio", "3"]),
    ("--limit", ["@hot.wav", "-o", "OUT.wav", "--limit", "--limit-ceiling", "-6"]),
    ("--limit true-peak", ["@hot.wav", "-o", "OUT.wav", "--limit", "--limit-mode", "true-peak", "--limit-ceiling", "-1"]),
    ("--limit true-peak at the default ceiling", ["@hot.wav", "-o", "OUT.wav", "--limit", "--limit-mode", "true-peak"]),
    ("--limit true-peak beside a picture", ["@sdr.mp4", "-o", "OUT.mp4", "--limit", "--limit-mode", "true-peak", "--limit-ceiling", "-2", "--limit-attack", "2", "--limit-release", "20"]),
    ("--limit true-peak over the ceiling (a second pass)", ["@noise.wav", "-o", "OUT.wav", "--limit", "--limit-mode", "true-peak", "--limit-ceiling", "-1"]),
    ("--limit true-peak over the default ceiling (Python's TypeError)", ["@noise.wav", "-o", "OUT.wav", "--limit", "--limit-mode", "true-peak"]),
    ("--limit-mode without --limit", ["@hot.wav", "-o", "OUT.wav", "--limit-mode", "sample"]),
    ("--limit-ceiling -30", ["@hot.wav", "-o", "OUT.wav", "--limit", "--limit-ceiling", "-30"]),
    ("--gate", ["@talk.mp4", "-o", "OUT.wav", "--gate", "--gate-threshold", "-40", "--gate-range", "-60", "--gate-ratio", "10", "--gate-attack", "1", "--gate-release", "50", "--gate-knee", "3"]),
    ("--gate --compress --limit", ["@tone.wav", "-o", "OUT.wav", "--gate", "--compress", "--limit"]),
    ("--eq", ["@noise.wav", "-o", "OUT.wav", "--eq", "peak:1000:+3:q=1.0", "--eq", "lowshelf:120:-2", "--eq", "highpass:40"]),
    ("--eq beside a picture", ["@sdr.mp4", "-o", "OUT.mp4", "--eq", "highshelf:8000:1.5", "--eq", "lowpass:12000:order=1"]),
    ("--eq a cut only", ["@noise.wav", "-o", "OUT.wav", "--eq", "peak:500:-6"]),
    ("--eq highpass q", ["@noise.wav", "-o", "OUT.wav", "--eq", "highpass:100:q=2"]),
    ("--eq bogus type", ["@noise.wav", "-o", "OUT.wav", "--eq", "notch:100:3"]),
    ("--eq missing gain", ["@noise.wav", "-o", "OUT.wav", "--eq", "peak:100"]),
    ("--eq gain on a pass band", ["@noise.wav", "-o", "OUT.wav", "--eq", "highpass:100:3"]),
    ("--eq order 1 with q", ["@noise.wav", "-o", "OUT.wav", "--eq", "lowpass:1000:q=1:order=1"]),
    ("--eq order 3", ["@noise.wav", "-o", "OUT.wav", "--eq", "lowpass:1000:order=3"]),
    ("--eq frequency too high", ["@noise.wav", "-o", "OUT.wav", "--eq", "peak:30000:3"]),
    ("--eq frequency 10", ["@noise.wav", "-o", "OUT.wav", "--eq", "peak:10:3"]),
    ("--eq gain 30", ["@noise.wav", "-o", "OUT.wav", "--eq", "peak:1000:30"]),
    ("--eq q 0", ["@noise.wav", "-o", "OUT.wav", "--eq", "peak:1000:3:q=0"]),
    ("--eq nan", ["@noise.wav", "-o", "OUT.wav", "--eq", "peak:nan:3"]),
    ("--eq bad option", ["@noise.wav", "-o", "OUT.wav", "--eq", "peak:1000:3:w=2"]),
    ("--eq --eq-max-gain 2", ["@noise.wav", "-o", "OUT.wav", "--eq", "peak:1000:+3", "--eq-max-gain", "2"]),
    ("--eq-max-gain alone", ["@noise.wav", "-o", "OUT.wav", "--eq-max-gain", "2"]),
    ("--eq --sample-rate 16000", ["@noise.wav", "-o", "OUT.wav", "--eq", "peak:7000:3", "--sample-rate", "16000"]),
    ("--eq-file curve", ["@noise.wav", "-o", "OUT.wav", _EQ, "--eq-file", "curve.json"]),
    ("--eq-file curve, --eq-max-gain 2", ["@noise.wav", "-o", "OUT.wav", _EQ, "--eq-file", "curve.json", "--eq-max-gain", "2"]),
    ("--eq-file bands", ["@noise.wav", "-o", "OUT.wav", "WRITE:b.json={\"bands\": [{\"type\": \"peak\", \"freq_hz\": 2000, \"gain_db\": -4, \"q\": 2}, {\"type\": \"lowpass\", \"freq_hz\": 9000, \"order\": 1}]}", "--eq-file", "b.json"]),
    ("--eq-file bad centre", ["@noise.wav", "-o", "OUT.wav", "WRITE:c.json={\"grid\": \"octave\", \"gains_db\": {\"70\": 1}}", "--eq-file", "c.json"]),
    ("--eq-file bad shape", ["@noise.wav", "-o", "OUT.wav", "WRITE:c.json={\"nothing\": 1}", "--eq-file", "c.json"]),
    ("--eq-file band out of range", ["@noise.wav", "-o", "OUT.wav", "WRITE:c.json={\"bands\": [{\"type\": \"peak\", \"freq_hz\": 5, \"gain_db\": 1}]}", "--eq-file", "c.json"]),
    ("--eq-file missing", ["@noise.wav", "-o", "OUT.wav", "--eq-file", "nocurve.json"]),
    ("--eq-file as the output", ["@noise.wav", "-o", "curve.wav", "WRITE:curve.wav=x", "--eq-file", "curve.wav"]),
    ("--eq and --eq-file", ["@noise.wav", "-o", "OUT.wav", _EQ, "--eq-file", "curve.json", "--eq", "peak:100:1"]),
    ("--track", ["@sdr.mp4", "-o", "OUT.mov", "--track", "@tone.wav", "--track", "@bed.m4a", "--track-name", "Dialogue", "--track-name", "Tone", "--track-lang", "eng", "--track-lang", "jpn"]),
    ("--track into Matroska", ["@sdr.mp4", "-o", "OUT.mkv", "--track", "@tone.wav", "--track-title", "A"]),
    ("--track into MP4 with --bitrate", ["@sdr.mp4", "-o", "OUT.mp4", "--track", "@tone.wav", "--bitrate", "96k"]),
    ("--track into MOV with --bitrate", ["@sdr.mp4", "-o", "OUT.mov", "--track", "@tone.wav", "--bitrate", "96k"]),
    ("--track into WAV", ["@sdr.mp4", "-o", "OUT.wav", "--track", "@tone.wav"]),
    ("--track with --denoise", ["@sdr.mp4", "-o", "OUT.mov", "--track", "@tone.wav", "--denoise"]),
    ("--track a longer sound", ["@vertical.mp4", "-o", "OUT.mov", "--track", "@tone.wav"]),
    ("--track a missing file", ["@sdr.mp4", "-o", "OUT.mov", "--track", "notrack.wav"]),
    ("--track-name alone", ["@sdr.mp4", "-o", "OUT.mov", "--track-name", "Main", "--track-language", "fra"]),
    ("--track-name twice for one track", ["@sdr.mp4", "-o", "OUT.mov", "--track-name", "A", "--track-name", "B"]),
    ("--track-lang english", ["@sdr.mp4", "-o", "OUT.mov", "--track-lang", "english"]),
    ("--track on a clip with no audio", ["@noaudio.mp4", "-o", "OUT.mov", "--track", "@tone.wav"]),
    ("--track from a sound", ["@tone.wav", "-o", "OUT.mkv", "--track", "@hot.wav", "--track-name", "x"]),
    ("--track, a dry run", ["@sdr.mp4", "-o", "OUT.mov", "--track", "@tone.wav", "--track-name", "D", "--dry-run"]),
    ("--bitrate into M4A", ["@tone.wav", "-o", "OUT.m4a", "--bitrate", "96k"]),
    ("--bitrate into WAV", ["@tone.wav", "-o", "OUT.wav", "--bitrate", "96k"]),
    ("--bitrate beside a picture", ["@sdr.mp4", "-o", "OUT.mp4", "--bitrate", "128k"]),
    ("a sound into FLAC", ["@tone.wav", "-o", "OUT.flac"]),
    ("a sound into MP3", ["@tone.wav", "-o", "OUT.mp3"]),
    ("a sound into OGG", ["@tone.wav", "-o", "OUT.ogg"]),
    ("a sound into AIFF", ["@tone.wav", "-o", "OUT.aiff"]),
    ("a late sound into WAV", ["@late.mp4", "-o", "OUT.wav"]),
    ("a late sound in MPEG-TS into WAV", ["@late.ts", "-o", "OUT.wav"]),
    ("a late sound in MPEG-TS beside its picture", ["@late.ts", "-o", "OUT.mkv"]),
    ("--audio-stream 1 into WAV", ["@twoaudio.mp4", "-o", "OUT.wav", "--audio-stream", "1", "--voice"]),
    ("a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.wav", "--dry-run"]),
    ("a dry run with a pending bed", ["@tone.wav", "-o", "OUT.wav", "--music", "pendbed.wav", "--music-fade-out", "1", "--dry-run"]),
    ("a dry run with a pending replace", ["@sdr.mp4", "-o", "OUT.mp4", "--replace", "pend.wav", "--dry-run"]),
    ("a dry run, --music-start", ["@tone.wav", "-o", "OUT.wav", "--music", "@bed.m4a", "--music-start", "0.5", "--dry-run"]),
    ("--mus shortened", ["@tone.wav", "-o", "OUT.wav", "--mus", "@bed.m4a"]),
    ("--m ambiguous", ["@tone.wav", "-o", "OUT.wav", "--m", "x"]),
]

_RECUT = ["@gop.mp4", "-o", "OUT.mp4", "--start", "1", "--end", "2", "--accurate"]
_PROFILE = ('WRITE:p.json={"contract": "pacing-profile@1", "silence_detection": {"noise_floor_db": -55, "noise_floor_offset_db": 10, '
            '"analysis_bandpass_hz": [150, 3500.5], "min_silence_detect_ms": 40}, "pacing": {"max_keep_silence_ms": 200, "target_keep_silence_ms": 120.5, '
            '"pad_before_speech_ms": 0, "pad_after_speech_ms": 0, "trim_leading_max_ms": 40, "trim_trailing_max_ms": 70, "flag_long_pause_above_ms": 300}, '
            '"cut_rules": {"min_clip_frames": 3, "min_removed_frames": 2, "merge_gap_below_ms": 30, "frame_snap_mode": "inclusive_speech"}, '
            '"audio_seam": {"seam_mode": "micro_fade", "micro_fade_ms": 5, "zero_cross_search_ms": 3, "max_boundary_sample_delta": 0.3}, '
            '"loudness": {"target_lufs": null, "true_peak_db": -1, "lra_max": null}, "video_rhythm": {"median_shot_ms": null, "min_shot_ms": null}, '
            '"probe_meta": {"analysis_count": 0, "sample_names": [], "bgm_suspected": false, "confidence": "own", "reasons": []}}')
# calls the ports refused for a while: a plan of each tool, its encode on the graphics chip, inputs of odd sizes
LATER_CASES = {
    "background": [["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--hw"]],
    "reverse": [["@sdr.mp4", "-o", "OUT.mp4", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--hw"]],
    "pad": [["@sdr.mp4", "-o", "OUT.mp4", "--start", "1", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--start", "1", "--hw"]],
    "straighten": [["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "1", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "1", "--hw"]],
    "sphere": [["@sdr.mp4", "-o", "OUT.mp4", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--hw"]],
    "speedramp": [["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--hw"]],
    "freeze": [["@sdr.mp4", "-o", "OUT.mp4", "--hold", "1", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "1", "--hw"]],
    "redact": [["@sdr.mp4", "-o", "OUT.mp4", "--rect", "0:0:20:20", "--plan", "OUT.json"],
               ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "0:0:20:20", "--hw"]],
    "stabilize": [["@sdr.mp4", "-o", "OUT.mp4", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--hw"]],
    "grid": [["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4", "--plan", "OUT.json"],
             ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4", "--hw"],
             ["@sdr.mp4", "@ラベル.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"]],
    "crop": [["@sdr.mp4", "-o", "OUT.mp4", "--rect", "100:80", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "100:80", "--hw"],
             ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "9" * 40 + "8:80"]],
    "sequence": [["--dir", "@frames", "--pattern", "f_%04d.png", "-o", "OUT.mp4", "--plan", "OUT.json"],
                 ["--dir", "@frames", "--pattern", "f_%04d.png", "-o", "OUT.mp4", "--hw"],
                 ["--dir", "@frames", "--pattern", "**/*.png", "-o", "OUT.mp4"]],
    "broll": [["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@vertical.mp4", "--at", "0.5", "--plan", "OUT.json"],
              ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@vertical.mp4", "--at", "0.5", "--hw"]],
    "loop": [["@sdr.mp4", "-o", "OUT.mp4", "--times", "1000000", "--timeout", "5"], 
             ["@sdr.mp4", "-o", "OUT.mp4", "--times", "2", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--times", "2", "--hw"]],
    "metadata": [["@sdr.mp4", "-o", "OUT.mp4", "--title", "x", "--plan", "OUT.json"],
                 ["@tone.wav", "-o", "OUT.wma", "--title", "x"]],
    "loudness": [["@tone.wav", "-o", "OUT.wav", "--plan", "OUT.json"], ["@tone.wav", "--measure-only", "--plan", "OUT.json"],
                 ["@tone.wav", "--versions", "streaming,-16/-1.5", "--plan", "OUT.json"],
                 ["@tone.wav", "--versions", "streaming", "--plan", "OUT.json", "NOJSON"]],
    "export": [["@sdr.mp4", "-o", "OUT.mp4", "--preset", "reels", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mov", "--preset", "prores", "--hw"],
               ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "x", "--hw", "--max-mb", "1"],
               ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "x", "ENV:FFMPEG_SKILL_HW=1"], ["@alpha.mov", "-o", "OUT.mov", "--preset", "prores4444", "--hw"],
               ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "x", "ENV:FFMPEG_SKILL_ENCODE=codec=hevc,quality=30,preset=slow,hw=1"],
               ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "x", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "x", "--hw"]],
    "graphics": [["@sdr.mp4", "-o", "OUT.mp4", "--template", "title", "--title", "Hi", "--plan", "OUT.json"],
                 ["@sdr.mp4", "-o", "OUT.mp4", "--template", "title", "--title", "Hi", "--hw"],
                 ["@sdr.mp4", "-o", "OUT.mp4", "--template", "title", "--title", "Episode — 12"],
                 ["@sdr.mp4", "-o", "OUT.mp4", "--template", "title", "--title", "Hi", "--lang", "vi"]],
    "overlay": [["@sdr.mp4", "-o", "OUT.mp4", "--text", "Hi", "--plan", "OUT.json"],
                ["@sdr.mp4", "-o", "OUT.mp4", "--text", "one\ntwo"], ["@sdr.mp4", "-o", "OUT.mp4", "--text", "bell \x07 here"],
                ["@sdr.mp4", "-o", "OUT.mp4", "--image", "@still.png", "--plan", "OUT.json"],
                ["@sdr.mp4", "-o", "OUT.mp4", "--text", "Hi", "--hw"],
                ["@sdr.mp4", "-o", "OUT.mp4", "--text", "\u3053\u3093\u306b\u3061\u306f"],
                ["@sdr.mp4", "-o", "OUT.mp4", "--image", "@still.png", "--position", "1" + "0" * 20 + ",0"]],
    "fit": [["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1", "--plan", "OUT.json"],
            ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1:1", "--plan", "OUT.json", "NOJSON"],
            ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1:1", "--plan", "sdr.mp4"],
            ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1:1", "--plan", "OUT.mp4"],
            ["MISSING.mp4", "-o", "OUT.mp4", "--aspect", "1:1", "--plan", "OUT.json"],
            ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1:1", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1:1", "--hw"],
            ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:p.json={nope", "--aspect", "1:2", "--fit", "crop", "--crop-path", "p.json"],
            ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1" * 40 + ":9"]],
    "audio": [["@tone.wav", "-o", "OUT.wav", "--plan", "OUT.json"],
              ["@tone.wav", "-o", "OUT.wav", "WRITE:e.json=[1, 2,]", "--eq-file", "e.json"],
              ["@tone.wav", "-o", "OUT.wav", "WRITE:e.json={\"points\": [NaN]}", "--gain-envelope", "e.json"]],
    "join": [["@sdr.mp4", "@vertical.mp4", "-o", "OUT.mp4", "--plan", "OUT.json"],
             ["@sdr.mp4", "@vertical.mp4", "-o", "OUT.mp4", "--hw"]],
    "silence": [["@pauses.mp4", "-o", "OUT.mp4", "--plan", "OUT.json"], ["@pauses.mp4", "-o", "OUT.mp4", "--hw"],
                ["@pauses.mp4", "--list", "--plan", "OUT.json"], ["@pauses.mp4", "-o", "OUT.mp4", "--fillers", "--plan", "OUT.json"],
                *([f"@{src}", "-o", f"OUT.{ext}", "--profile", name] for src in ("pauses.mp4", "talk.mkv")
                  for ext in ("mkv", "mp4") for name in ("sns-short", "youtube-talk", "podcast-natural")),
                ["@talk.mkv", "-o", "OUT.mkv", "--profile", "sns-short", "--dry-run"],
                ["@talk.mkv", "-o", "OUT.mkv", "--profile", "sns-short", "--plan", "OUT.json"],
                ["@talk.mkv", "-o", "OUT.mkv", "--profile", "sns-short", "--max-cuts", "1"],
                ["@talk.mkv", "-o", "OUT.mkv", "--profile", "sns-short", "--protect-ranges", "p.json",
                 'WRITE:p.json=[{"start_ms": 900, "end_ms": 1900, "reason": "a beat"}]'],
                ["@talk.mkv", "-o", "OUT.mkv", "--profile", "sns-short", "--protect-ranges", "p.json", 'WRITE:p.json=[{"start_ms": 900}]'],
                ["@talk.mkv", "-o", "OUT.mkv", "--profile", "sns-short", "--protect-ranges", "p.json",
                 'WRITE:p.json=[{"start_ms": 900, "end_ms": 900000, "reason": "past the end"}]'],
                ["@talk.mkv", "-o", "OUT.mkv", "--profile", "p.json", _PROFILE],
                ["@talk.mkv", "-o", "OUT.mkv", "--profile", "p.json", _PROFILE.replace("micro_fade\"", "none\"")],
                ["@talk.mkv", "-o", "OUT.mkv", "--profile", "p.json", _PROFILE.replace('"min_clip_frames": 3', '"min_clip_frames": 0')],
                ["@talk.mkv", "-o", "OUT.mkv", "--profile", "p.json", _PROFILE.replace('"trim_leading_max_ms": 40, ', "")],
                ["@talk.mkv", "-o", "OUT.mkv", "--profile", "p.json", 'WRITE:p.json={"contract": "other"}'],
                ["@talk.mkv", "--extract-profile"], ["@talk.mkv", "-o", "OUT.json", "--extract-profile", "--references", "@pauses.mp4", "@talk.mkv"],
                ["@talk.mkv", "--extract-profile", "--profile", "sns-short"], ["@talk.mkv", "--references", "talk.mkv"],
                ["@talk.mkv", "--protect-ranges", "p.json"], ["@talk.mkv", "--profile", "sns-short"], ["@tone.wav", "-o", "OUT.mkv", "--profile", "sns-short"],
                ["@talk.mkv", "-o", "OUT.mov", "--profile", "sns-short"], ["@talk.mkv", "-o", "OUT.mkv", "--profile", "sns-short", "--margin", "0.1"],
                ["@talk.mkv", "--extract-profile", "--references"], ["@noaudio.mp4", "-o", "OUT.mkv", "--profile", "sns-short"]],
    "caption": [["@sdr.mp4", "-o", "OUT.mp4", "WRITE:t.txt=0-1 Hi", "--text", "t.txt", "--plan", "OUT.json"],
                ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:t.txt=0-1 Hi", "WRITE:b.json={\"caption\": {\"size\": 30}}", "--text", "t.txt",
                 "--brand", "b.json", "--plan", "OUT.json"],
                ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:t.txt=0-1 Hi", "--text", "t.txt", "--hw"],
                ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:t.txt=0-1 \u3053\u3093\u306b\u3061\u306f", "--text", "t.txt"],
                ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:t.txt=0-1 Caf\u00e9 \U0001f389", "--text", "t.txt"],
                ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:t.txt=0-1 Xin chao", "--text", "t.txt", "--lang", "vi"]],
    "cut": [["@gop.mp4", "-o", "OUT.mp4", "--start", "1", "--end", "2", "--plan", "OUT.json"],
            ["@gop.mp4", "-o", "OUT.mp4", "--segments", "0-1,2-3", "--accurate", "--plan", "OUT.json"],
            ["@gop.mp4", "-o", "OUT.mp4", "--start", "1", "--end", "2", "--accurate", "--hw"],
            ["@gop.mp4", "-o", "OUT.mp4", "--start", "1", "--end", "2", "--accurate", "--hw", "--codec", "av1"],
            ["@gop.mp4", "-o", "OUT.mp4", "--start", "1", "--end", "2", "--accurate", "--hw", "--codec", "hevc"],
            ["@gop.mp4", "-o", "OUT.mp4", "--start", "1", "--end", "2", "--accurate", "--hw", "--no-hw"],
            ["@gop.mp4", "-o", "OUT.mp4", "--start", "1", "--end", "2", "--accurate", "--hw", "--dry-run"],
            *([*_RECUT, *more] for more in (
                ["ENV:FFMPEG_SKILL_HW=1"], ["ENV:FFMPEG_SKILL_HW=yes", "--no-hw"], ["ENV:FFMPEG_SKILL_HW=0", "--hw"],
                ["ENV:_FFMPEG_SKILL_HW_EXPLICIT=1", "ENV:FFMPEG_SKILL_HW=1"], ["ENV:_FFMPEG_SKILL_HW_EXPLICIT=1", "ENV:FFMPEG_SKILL_HW=0"],
                ["ENV:FFMPEG_SKILL_ENCODE=codec=hevc,quality=30,preset=veryfast,locked"], ["ENV:FFMPEG_SKILL_ENCODE=hw=1, quality=30"],
                ["ENV:FFMPEG_SKILL_ENCODE=quality=30,locked", "--quality", "20"], ["ENV:FFMPEG_SKILL_ENCODE=quality=30,locked", "--quality", "30"],
                ["ENV:FFMPEG_SKILL_ENCODE=quality=30", "--quality", "20"], ["ENV:FFMPEG_SKILL_ENCODE=hw=0,locked", "--hw"],
                ["ENV:FFMPEG_SKILL_ENCODE=hw=1,locked", "--no-hw"], ["ENV:FFMPEG_SKILL_ENCODE=preset=slow,locked", "--fast"],
                ["ENV:FFMPEG_SKILL_ENCODE=preset=slow", "--fast"], ["ENV:FFMPEG_SKILL_ENCODE=quality=high"], ["ENV:FFMPEG_SKILL_ENCODE=,"],
                ["ENV:FFMPEG_SKILL_ENCODE=quality=99"], ["ENV:FFMPEG_SKILL_ENCODE=preset=slow,locked", "--preset", "fast"])),
            ["@gop.mp4", "-o", "OUT.mp4", "--start", "1", "--end", "2", "--hw"]],
    "insert": [["@still.png", "-o", "OUT.mp4", "--duration", "1", "--plan", "OUT.json"],
               ["@still.png", "-o", "OUT.mp4", "--duration", "1", "--hw"]],
    "sync": [["@camA.mp4", "@camB.mp4", "--plan", "OUT.json"], ["@camA.mp4", "@camB.mp4", "--trim-second", "-o", "OUT.mp4", "--hw"]],
    "multicam": [["@camA.mp4", "@camB.mp4", "--auto", "1", "-o", "OUT.mp4", "--plan", "OUT.json"],
                 ["@camA.mp4", "@camB.mp4", "--auto", "1", "-o", "OUT.mp4", "--hw"]],
    "waveform": [["@tone.wav", "-o", "OUT.mp4", "--title", "Episode"], ["@tone.wav", "-o", "OUT.mp4", "--srt", "s.srt"],
                 ["@tone.wav", "-o", "OUT.mp4", "--text", "s.srt"], ["@tone.wav", "-o", "OUT.mp4", "--brand", "b.json"],
                 ["@tone.wav", "-o", "OUT.mp4", "--plan", "OUT.json"], ["@tone.wav", "-o", "OUT.mp4", "--hw"]],
    "color": [["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--plan", "OUT.json"],
              ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--hw"]],
}

WRITE_TOOLS = ("deinterlace", "denoise", "proxy", "reverse", "pad", "straighten", "sphere", "background",
               "speedramp", "freeze", "redact", "stabilize", "insert", "crop", "grid", "sequence", "loudness", "metadata", "loop", "broll",
               "sync", "multicam", "waveform", "color", "fit", "export",
               "join", "audio", "silence", "graphics", "overlay", "caption", "cut", "render", "batch")
_ADDR = re.compile(r"@ (0x)?[0-9a-fA-F]+\]")


def make_media(specs, fx: Path) -> None:
    """Each (name, ffmpeg options) made in `fx`; every one this FFmpeg cannot make is named at once."""
    import shlex
    failed = [name for name, spec in specs
              if subprocess.run(["ffmpeg", "-y", "-v", "error", *shlex.split(spec), name], cwd=fx).returncode]
    if failed:
        sys.exit(f"this FFmpeg could not make the fixtures {', '.join(failed)}")


def make_write_fixtures(fx: Path) -> None:
    import shlex
    fx.mkdir()
    (fx / "meta.txt").write_text(";FFMETADATA1\ntitle=Chaptered\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=1000\ntitle=One\n"
                                 "[CHAPTER]\nTIMEBASE=1/1000\nSTART=1000\nEND=2000\ntitle=Two\n", encoding="utf-8")
    (fx / "s.srt").write_text("1\n00:00:00,000 --> 00:00:01,000\nhi\n", encoding="utf-8")
    make_media(WRITE_FIXTURES, fx)
    # sequence.py's frame folders
    def frames(folder, spec, pattern="f_%04d.png", start=0):
        (fx / folder).mkdir()
        subprocess.run(["ffmpeg", "-y", "-v", "error", *shlex.split(spec), "-start_number", str(start), pattern],
                       cwd=fx / folder, check=True)
    frames("frames", "-f lavfi -i testsrc2=s=160x120:r=10:d=1")
    frames("gapframes", "-f lavfi -i testsrc2=s=160x120:r=10:d=1")
    for n in (5, 9):
        (fx / "gapframes" / f"f_{n:04d}.png").unlink()
    frames("badframes", "-f lavfi -i testsrc2=s=160x120:r=10:d=0.5")
    (fx / "badframes" / "f_0002.png").write_text("not an image\n")
    frames("natural", "-f lavfi -i testsrc2=s=160x120:r=10:d=0.4", "img%d.png", 1)
    (fx / "natural" / "img4.png").rename(fx / "natural" / "IMG10.png")
    (fx / "natural" / "sub").mkdir()
    frames("oddframes", "-f lavfi -i testsrc2=s=161x121:r=10:d=0.3")
    frames("sarframes", "-f lavfi -i testsrc2=s=352x240:r=10:d=0.3 -vf setsar=10/11")
    frames("jpgframes", "-f lavfi -i testsrc2=s=160x120:r=10:d=0.3", "f_%04d.jpg")
    # graphics.py and overlay.py --font-file, caption.py --fonts-dir and a brand's font_file: a font file of the machine's own, copied in
    for font in ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
                 "/System/Library/Fonts/Supplemental/Arial Bold.ttf", r"C:\Windows\Fonts\arialbd.ttf"):
        if os.path.isfile(font):
            shutil.copy(font, fx / "font.ttf")
            shutil.copy(font, fx / "フォント.ttf")
            break


def plan_text(text: str) -> str:
    """A plan without what two runs of one call differ in: when it was made and by which version, the times of its
    inputs, where this machine's ffmpeg is."""
    try:
        plan = json.loads(text)
    except ValueError:
        return text
    if isinstance(plan, dict) and plan.get("contract"):  # a pacing profile: 880 and 880.0 are one length
        return json.dumps(json.loads(text, parse_int=float), indent=1, ensure_ascii=False)
    if not isinstance(plan, dict) or "plan_version" not in plan:
        return text
    plan = json.loads(text, parse_int=float)
    plan["created"] = "<when>"
    plan["plan_version"] = "<whose>"
    plan.pop("made_by", None)
    for source in plan.get("inputs") or []:
        source["mtime_ns"] = "<mtime>"
    if "sequence_frames_sha256" in plan:  # of the frames' paths and times too: each side has its own copies
        plan["sequence_frames_sha256"] = "<frames>"
    plan["commands"] = [re.sub(r"^(\[dry-run\] )?\S*ffmpeg ", r"\1ffmpeg ", c) for c in plan.get("commands") or []]
    return json.dumps(plan, indent=1, ensure_ascii=False)


def _normalise(value, d: Path):
    """The parts of a document that differ between two correct runs: the folder each side runs in,
    a file's mtime, the absolute ffmpeg path at the head of a command, a pid in a staging name, and
    ffmpeg's context addresses."""
    if isinstance(value, dict):
        # 5.0 names the files that a run which failed had written already
        if value.get("status") == "failed" and isinstance(value.get("notes"), list):
            notes = [n for n in value["notes"] if not str(n).endswith("was written before this went wrong")]
            value = {k: v for k, v in {**value, "notes": notes}.items() if k != "notes" or notes}
        return {k: ("<mtime>" if k == "mtime_ns" else _normalise(v, d)) for k, v in value.items()}
    if isinstance(value, list):
        return [_normalise(v, d) for v in value]
    if isinstance(value, str):
        # by the case's own name too: inside a filter, a repr or a file: URL the path is spelt otherwise
        value = value.replace(str(d), "<dir>").replace(d.name, "<case>")
        value = re.sub(r"ffskill-(vis-|titled-)?\d+", r"ffskill-\1<pid>", value)
        value = re.sub(r"ffskill-(join|smart)-\d+", r"ffskill-\1-<pid>", value)
        value = re.sub(r"(ffmpeg-skill-(?:text|vidstab|measure)-)[A-Za-z0-9_]+(?=[/\\])", r"\1<tmp>", value)
        value = re.sub(r"([/\\])chapters-\d+-", r"\1chapters-<pid>-", value)
        value = re.sub(r"([/\\])tmp[a-z0-9_]{8}\.txt", r"\1tmp<tmp>.txt", value)
        value = re.sub(r"([/\\])(?:tmp|ffskill_pacing_)[a-z0-9_]{8}(?=[/\\](?:master|delivery|expected|audio)\.)", r"\1<tmp>", value)
        value = re.sub(r"ffskill_croppath_[a-z0-9_]{8}\.cmd", "ffskill_croppath_<tmp>.cmd", value)
        value = re.sub(r"\.normalize-\d+\.", ".normalize-<pid>.", value)
        value = re.sub(r"(ffskill_2pass_|ffmpeg-skill-sequence-|ffskill_loop_|ffskill_meta_|ffskill-chapters-|ffskill_levels_|ffskill_join_|ffskill_silence_|ffskill_compare_|ffskill_audition_|ffskill_cut_)[A-Za-z0-9_]+", r"\1<tmp>", value)
        value = re.sub(r"\b[A-Z0-9_]{1,6}~\d+", "<8.3>", value)  # a folder's short name on Windows
        value = re.sub(r"\b(I=-?\d+|TP=-?\d+|LRA=\d+)\.0(?=:)", r"\1", value)  # loudnorm's targets, -16 or -16.0
        return _ADDR.sub("@ ADDR]", value)
    return value


def write_outcome(rc, stdout, stderr, d: Path):
    o = {"exit": rc}
    try:
        doc = json.loads(stdout)
    except ValueError:
        doc = None
    if rc == 2:
        # a call that is refused: under --json the failure document, its hint
        # the answer to a mistyped option
        o["json"] = doc is not None
        if isinstance(doc, dict):
            o["doc"] = _normalise(doc, d)
        return o, None
    if isinstance(doc, dict):
        doc = _normalise(doc, d)
        if isinstance(doc.get("commands"), list):
            doc["commands"] = [re.sub(r"^\S*ffmpeg ", "ffmpeg ", c) for c in doc["commands"]]
        o["doc"] = doc
        if isinstance(doc.get("commands"), int) or "command_count" in doc:
            o["order"] = list(doc)[:6]  # --json-brief opens as the full document does
    else:
        o["stdout"] = _normalise(stdout, d)
    # what the tool says on stderr besides the commands it echoes and ffmpeg's progress
    o["said"] = [_normalise(ln, d) for ln in stderr.splitlines()
                 if ln.startswith(("wrote ", "[dry-run] would write", "error: ", "hint: ", "warning: "))]
    out = None
    if isinstance(doc, dict) and doc.get("status") == "completed" and not doc.get("dry_run") and doc.get("output"):
        out = d / doc["output"]
    elif doc is None and rc == 0 and stdout.strip():
        out = d / stdout.strip()
    return o, out


def decoded(out: Path, nondet: bool):
    """The output as a decoder sees it: picture and sound decoded, other streams' packets. For a
    case whose encoder the reference itself does not reproduce bit for bit (NONDET: x265, and x264
    fed a 10-bit picture), the frame hashes are left out and the frames' times and sizes kept."""
    if not out or not out.is_file():
        return None
    av = subprocess.run(["ffmpeg", "-v", "error", "-i", str(out), "-map", "0:v?", "-map", "0:a?", "-f", "framemd5", "-"],
                        capture_output=True, text=True)
    kinds = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0", str(out)],
                           capture_output=True, text=True).stdout.split()
    other = None
    if {"subtitle", "data"} & set(kinds):
        other = subprocess.run(["ffmpeg", "-v", "error", "-i", str(out), "-map", "0:s?", "-map", "0:d?", "-c", "copy",
                                "-f", "framemd5", "-"], capture_output=True, text=True).stdout
    frames = av.stdout
    if nondet:
        frames = "\n".join(ln.rsplit(",", 1)[0] if not ln.startswith("#") else ln for ln in frames.splitlines())
    return {"av": frames, "av_ok": av.returncode == 0, "other": other, "streams": kinds}


_SIZES = ("size", "size_bytes", "bitrate")


def _mask_sizes(value):
    if isinstance(value, dict):
        return {k: ("<size>" if k in _SIZES and isinstance(v, int) else _mask_sizes(v)) for k, v in value.items()}
    if isinstance(value, list):
        return [_mask_sizes(v) for v in value]
    return value


def run_write_case(base, argv, d: Path, fx: Path):
    d.mkdir()
    cmd = list(base)
    first = None
    asked = {}
    for a in argv:
        if a.startswith("ENV:"):
            name, _, asked[name] = a[4:].partition("=")
            continue
        if a in ("--no-overwrite", "NOJSON", "NONDET", "NODEG", "NOHOLD", "NORECT"):
            continue
        if a.startswith("WRITE:"):
            name, _, body = a[6:].partition("=")
            (d / name).write_text(body, encoding="utf-8")
            continue
        if a.startswith("COPY:"):
            shutil.copytree(fx / a[5:], d / a[5:]) if (fx / a[5:]).is_dir() else shutil.copy(fx / a[5:], d / a[5:])
            continue
        if a.startswith("@"):
            if (fx / a[1:]).is_dir():
                shutil.copytree(fx / a[1:], d / a[1:])
            else:
                shutil.copy(fx / a[1:], d / a[1:])
            first = first or a[1:]
            a = a[1:]
        elif a.startswith("OUT"):
            a = "out" + a[3:]
        elif "OUT" in a:
            a = a.replace("OUT", "out")
        elif a == "EXISTS.mp4":
            (d / "exists.mp4").write_bytes(b"x")
            a = "exists.mp4"
        elif a == "LINK":
            (d / "link.mp4").symlink_to(d / first)
            a = "link.mp4"
        elif a == "ADIR":
            (d / "adir").mkdir(exist_ok=True)
            a = "adir"
        elif a == "EMPTY.mp4":
            (d / "empty.mp4").write_bytes(b"")
            a = "empty.mp4"
        elif a == "TEXT.mp4":
            (d / "text.mp4").write_text("not media\n")
            a = "text.mp4"
        elif a == "LIST.m3u8":
            (d / "list.m3u8").write_text("#EXTM3U\n#EXTINF:1,\nsdr.mp4\n")
            a = "list.m3u8"
        elif a == "MISSING.mp4":
            a = "missing.mp4"
        elif a.startswith("ABS:"):
            a = str(d / a[4:])
        elif a.startswith("SUB:"):
            (d / "sub").mkdir(exist_ok=True)
            shutil.copy(fx / a[4:], d / "sub" / a[4:])
            a = "sub/" + a[4:]
        cmd.append(a)
    if "NOJSON" not in argv and "--json-brief" not in argv:
        cmd.append("--json")
    if "--no-overwrite" not in argv:
        cmd.append("--overwrite")
    before = {p.name: p.read_bytes() for p in d.iterdir() if p.is_file() and not p.is_symlink()}
    # libvidstab spreads its motion search over OpenMP threads and its result depends on their
    # timing (two runs of the Python version differ under load): one thread makes it reproducible
    env = dict(os.environ, OMP_NUM_THREADS="1", **asked)
    proc = subprocess.run(cmd, cwd=d, capture_output=True, text=True, encoding="utf-8", errors="replace", env=env)
    changes.listen(cmd, proc.stdout, proc.stderr)
    o, out = write_outcome(proc.returncode, proc.stdout, proc.stderr, d)
    if "NONDET" in argv and "doc" in o:
        o["doc"] = _mask_sizes(o["doc"])
    o["decoded"] = decoded(out, "NONDET" in argv)
    # a tool that writes several files (loudness.py --versions) lists them in `outputs`
    if isinstance(o.get("doc"), dict) and isinstance(o["doc"].get("outputs"), list) and not o["doc"].get("dry_run"):
        o["decoded_outputs"] = [decoded(d / p, "NONDET" in argv) for p in o["doc"]["outputs"]]
    # every input is as it was, and nothing is left beside the output (a staging file, a lock)
    o["inputs_unchanged"] = all((d / n).read_bytes() == b for n, b in before.items()
                                if not (out and n == out.name) and (d / n).is_file()) and all((d / n).exists() for n in before)
    o["files"] = sorted(p.name for p in d.iterdir())
    # the text of a side file the run wrote itself (multicam's --edl and --write-project, caption's
    # .srt/.ass)
    o["sidecars"] = {p.name: _normalise(plan_text(p.read_text(encoding="utf-8", errors="replace")), d) for p in d.iterdir()
                     if p.is_file() and p.suffix in (".edl", ".json", ".srt", ".ass") and p.name not in before}
    return o


# ffmpeg-skill 4.40.41 to 4.40.43 (#931, #932, #933): an empty value refused, a negative or huge time
# refused, the ranges help states (> 0, 0.0005..1000000 for a rate), plain whole numbers, a list of
# files read across the options between them, a dry run on a pending input, a dry run's summary
# without the stub's readings, JSON written with non-ASCII as typed, and the shared fixes.
COMMON_WRITE_CASES.append(("an empty -o", ["@sdr.mp4", "-o", ""]))
TOOL_WRITE_CASES["pad"] += [
    ("--start empty", ["@sdr.mp4", "-o", "OUT.mp4", "--start", ""]),
    ("--start blank", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "  "]),
    ("--start=-1", ["@sdr.mp4", "-o", "OUT.mp4", "--start=-1"]),
    ("--end=-0:01", ["@sdr.mp4", "-o", "OUT.mp4", "--end=-0:01"]),
    ("--start 1e13", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "1e13"]),
]
TOOL_WRITE_CASES["proxy"] += [
    ("--fps 0.0001", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "0.0001"]),
    ("--fps 1000001", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "1000001"]),
    ("--fps 1/10000", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "1/10000"]),
]
TOOL_WRITE_CASES["straighten"] += [
    ("--degrees nan (one spelling in the message)", ["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "nan"]),
    ("--angle nan", ["@sdr.mp4", "-o", "OUT.mp4", "--angle", "nan"]),
]
TOOL_WRITE_CASES["speedramp"] += [
    ("--start 0.00001 (no exponent in the span)", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--start", "0.00001", "--end", "1"]),
    ("--speed 2 on a pending input, a dry run", ["MISSING.mp4", "-o", "OUT.mp4", "--speed", "2", "--dry-run"]),
    ("--end empty", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--end", ""]),
]
TOOL_WRITE_CASES["stabilize"] += [
    ("--strength 11", ["@sdr.mp4", "-o", "OUT.mp4", "--strength", "11"]),
    ("--shakiness 0", ["@sdr.mp4", "-o", "OUT.mp4", "--shakiness", "0"]),
    ("--smoothing 1001", ["@sdr.mp4", "-o", "OUT.mp4", "--smoothing", "1001"]),
]
TOOL_WRITE_CASES.setdefault("redact", []).extend([
    ("--x -2", ["@sdr.mp4", "-o", "OUT.mp4", "--x=-2", "--y", "0", "--width", "40", "--height", "40"]),
])
TOOL_WRITE_CASES.setdefault("denoise", []).extend([
    ("--chroma-temporal nan", ["@sdr.mp4", "-o", "OUT.mp4", "--chroma-temporal", "nan"]),
])
INSERT_CASES += [
    ("--duration 0.0004 (0.000 to the millisecond)", ["@still.png", "-o", "OUT.mp4", "--duration", "0.0004"]),
    ("--duration 0.0006", ["@still.png", "-o", "OUT.mp4", "--duration", "0.0006"]),
    ("--duration empty", ["@still.png", "-o", "OUT.mp4", "--duration", ""]),
    ("--duration=-1", ["@still.png", "-o", "OUT.mp4", "--duration=-1"]),
    ("--height 0", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--height", "0"]),
    ("--fps 0.0001", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "0.0001"]),
    ("a pending still, a dry run", ["MISSING.png", "-o", "OUT.mp4", "--duration", "1", "--dry-run"]),
    ("a pending still, a dry run --width 320", ["MISSING.png", "-o", "OUT.mp4", "--duration", "1", "--width", "320", "--dry-run"]),
    ("a dry run without --json", ["@still.png", "-o", "OUT.mp4", "--duration", "1", "--dry-run", "NOJSON"]),
]
GRID_CASES += [
    ("--font-size 0", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4", "--font-size", "0"] + _C),
    ("--gap 3", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4", "--gap", "3"] + _C),
    ("--gap -2", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4", "--gap=-2"] + _C),
    ("a clip after the options", ["@sdr.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4", "@noaudio.mp4"] + _C),
    ("--font empty", ["@sdr.mp4", "@noaudio.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4", "--font", ""] + _C),
]
JOIN_CASES += [
    ("a clip after -o", ["@sdr.mp4", "-o", "OUT.mp4", "@vertical.mp4"]),
    ("clips either side of two options", ["@sdr.mp4", "-o", "OUT.mp4", "@vertical.mp4", "--transition", "fade", "@sdr.mp4"]),
    ("--width 0", _J + ["-o", "OUT.mp4", "--width", "0"]),
    ("--height -2", _J + ["-o", "OUT.mp4", "--height=-2"]),
    ("--sample-rate 0", ["@tone.wav", "@tone.wav", "-o", "OUT.wav", "--sample-rate", "0"]),
    ("--allow-silent with a superscript digit", ["@sdr.mp4", "@noaudio.mp4", "-o", "OUT.mp4", "--allow-silent", "\u00b2"]),
    ("--fps 0.0001", _J + ["-o", "OUT.mp4", "--fps", "0.0001"]),
]
SYNC_CASES += [
    ("a third source after --fix-drift", _S + ["--fix-drift", "@mic.wav", "NOJSON"]),
    ("the second source after an option", ["@camA.mp4", "--max-offset", "5", "@camB.mp4"]),
    ("--max-offset 0", _S + ["--max-offset", "0"]),
    ("--analyze-seconds -1", _S + ["--analyze-seconds=-1"]),
    ("--drift-window 0", _S + ["--fix-drift", "--drift-window", "0"]),
    ("--drift-window nan", _S + ["--fix-drift", "--drift-window", "nan"]),
]
MULTICAM_CASES += [
    ("a camera after an option", ["@camA.mp4", "--offsets-only", "@camB.mp4"]),
    ("--auto 0", _M + ["--auto", "0", "-o", "OUT.mp4"]),
    ("--auto -1", _M + ["--auto=-1", "-o", "OUT.mp4"]),
    ("--width 0", _M + ["--switch", "0.5-2:1", "-o", "OUT.mp4", "--width", "0"]),
    ("--switch empty", _M + ["--switch", "", "-o", "OUT.mp4"]),
    ("--write-project of a camera named outside ASCII", ["@カメラ.mp4", "@camB.mp4", "--switch", "0.5-2:1", "-o", "OUT.mp4",
                                                         "--write-project", "proj.json"]),
]
CUT_CASES += [
    ("--start=-1", ["@sdr.mp4", "-o", "OUT.mp4", "--start=-1", "--end", "1"]),
    ("--end=-1", ["@sdr.mp4", "-o", "OUT.mp4", "--end=-1"]),
    ("--end empty", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "0.5", "--end", ""]),
    ("--duration 1e300", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "0.5", "--duration", "1e300"]),
    ("--remove=-1-0.5 (a range before the start)", ["@sdr.mp4", "-o", "OUT.mp4", "--remove=-1-0.5"]),
    ("--remove=--1-0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--remove=--1-0.5"]),
    ("--segments=-1-0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--segments=-1-0.5"]),
]
LOUDNESS_CASES += [
    ("--start=-1", ["@tone.wav", "--measure-only", "--start=-1"]),
    ("--end before --start", ["@tone.wav", "--measure-only", "--start", "1", "--end", "0.5"]),
    ("--end 0", ["@tone.wav", "--measure-only", "--end", "0"]),
    ("--end empty", ["@tone.wav", "--measure-only", "--end", ""]),
]
AUDIO_CASES += [
    ("--duck-threshold 5", ["@sdr.mp4", "-o", "OUT.mp4", "--music", "@bed.m4a", "--duck", "--duck-threshold", "5"]),
    ("--duck-threshold -61", ["@sdr.mp4", "-o", "OUT.mp4", "--music", "@bed.m4a", "--duck", "--duck-threshold=-61"]),
    ("--duck-attack 0", ["@sdr.mp4", "-o", "OUT.mp4", "--music", "@bed.m4a", "--duck", "--duck-attack", "0"]),
    ("--duck-release 9001", ["@sdr.mp4", "-o", "OUT.mp4", "--music", "@bed.m4a", "--duck", "--duck-release", "9001"]),
    ("--duck-amount 0 (no negative zero)", ["@sdr.mp4", "-o", "OUT.mp4", "--music", "@bed.m4a", "--duck", "--duck-amount", "0", "--dry-run"]),
    ("--limit --limit-mode true-peak without a ceiling", ["@hot.wav", "-o", "OUT.wav", "--limit", "--limit-mode", "true-peak"]),
    ("--fade-in=-1", ["@tone.wav", "-o", "OUT.wav", "--fade-in=-1"]),
    ("--music empty", ["@tone.wav", "-o", "OUT.wav", "--music", ""]),
]
BROLL_CASES += [
    ("a still A-roll", ["@still.png", "-o", "OUT.mp4", "--insert", "@noaudio.mp4", "--at", "0", "--duration", "0.4"]),
    ("--at=-1", ["@sdr.mp4", "-o", "OUT.mp4", "--insert", "@noaudio.mp4", "--at=-1", "--duration", "0.4"]),
]
COLOR_CASES += [
    ("--correct --exposure -0 (no negative zero)", ["@sdr.mp4", "-o", "OUT.mp4", "--correct", "--exposure", "-0", "--dry-run"]),
    ("--lut-strength 2", ["@sdr.mp4", "-o", "OUT.mp4", "--lut-strength", "2"]),
]
# a picture somebody can see through, kept (--keep-alpha, --transparent) or lost
_CUBE = "WRITE:l.cube=LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 0.9 0\n1 0.9 0\n0 0 1\n1 0 1\n0 0.9 1\n1 0.9 1\n"
_KA = ["--correct", "--exposure", "0.3", "--keep-alpha"]
_LINES = (("prores4444", "mov"), ("prores4444", "mkv"), ("qtrle", "mov"), ("png", "mov"), ("png", "mkv"), ("vp9", "webm"), ("vp9", "mkv"))
COLOR_CASES += [
    *((f"alpha: --correct --keep-alpha --alpha-codec {c}, .{e}, of {src}", [f"@{src}", "-o", f"OUT.{e}", *_KA, "--alpha-codec", c])
      for c, e in _LINES for src in ("alpha.mov", "yuva709.mov")),
    *((f"alpha: --correct --keep-alpha of {src}", [f"@{src}", "-o", "OUT.mov", *_KA])
      for src in ("yuva601.mov", "alphavp9.webm", "canvas.mov", "vfralpha.mov", "rgba.png", "rgba.mov")),
    *((f"alpha: --lut --keep-alpha, strength {k}, {c}, of {src}",
       [f"@{src}", "-o", f"OUT.{e}", _CUBE, "--lut", "l.cube", "--lut-strength", k, "--keep-alpha", "--alpha-codec", c])
      for k in ("0", "0.5", "1") for c, e in (("prores4444", "mov"), ("qtrle", "mov")) for src in ("alpha.mov", "yuva601.mov")),
    *((f"alpha: --source-alpha-mode premultiplied, {c}, of {src}",
       [f"@{src}", "-o", f"OUT.{e}", *_KA, "--alpha-codec", c, "--source-alpha-mode", "premultiplied"])
      for c, e in (("prores4444", "mov"), ("qtrle", "mov"), ("vp9", "webm")) for src in ("alpha.mov", "yuva709.mov")),
    ("alpha: premultiplied in, straight out", ["@alpha.mov", "-o", "OUT.mov", *_KA, "--source-alpha-mode", "premultiplied", "--alpha-mode", "straight"]),
    ("alpha: --source-alpha-mode straight", ["@alpha.mov", "-o", "OUT.mov", *_KA, "--source-alpha-mode", "straight"]),
    ("alpha: straight in, premultiplied out", ["@yuva709.mov", "-o", "OUT.mov", *_KA, "--alpha-mode", "premultiplied"]),
    ("alpha: every stage of the grade", ["@alpha.mov", "-o", "OUT.mov", *_KA, "--curves", "vintage", "--levels-in-black", "10", "--temperature", "5000"]),
    ("alpha: --keep-alpha, default output name", ["@alpha.mov", *_KA]),
    ("alpha: --keep-alpha --alpha-codec vp9, default output name", ["@alpha.mov", *_KA, "--alpha-codec", "vp9"]),
    ("alpha: --lut --keep-alpha, default output name", ["@alpha.mov", _CUBE, "--lut", "l.cube", "--keep-alpha"]),
    ("alpha: --keep-alpha, a dry run", ["@alpha.mov", "-o", "OUT.mov", *_KA, "--dry-run"]),
    ("alpha: lost in --correct", ["@alpha.mov", "-o", "OUT.mp4", "--correct"]),
    ("alpha: lost in --lut", ["@yuva709.mov", "-o", "OUT.mp4", _CUBE, "--lut", "l.cube"]),
    ("alpha: lost in --to-sdr", ["@rgba.png", "-o", "OUT.mp4", "--to-sdr", "--force"]),
    ("alpha: lost in --correct --legalize", ["@alpha.mov", "-o", "OUT.mp4", "--correct", "--legalize", "bt709"]),
    ("alpha: lost in a re-encoded --retag", ["@alpha.mov", "-o", "OUT.mov", "--retag", "bt709"]),
    ("alpha: --drop-alpha", ["@alpha.mov", "-o", "OUT.mp4", "--correct", "--drop-alpha"]),
    ("alpha: kept by --codec prores?", ["@alpha.mov", "-o", "OUT.mov", "--correct", "--codec", "prores"]),
    ("alpha: --keep-alpha of an opaque source", ["@sdr.mp4", "-o", "OUT.mov", *_KA]),
    ("alpha: --keep-alpha of an opaque source, a dry run", ["@sdr.mp4", "-o", "OUT.mov", *_KA, "--dry-run"]),
    ("alpha: --keep-alpha into .mp4", ["@alpha.mov", "-o", "OUT.mp4", *_KA]),
    ("alpha: --keep-alpha --alpha-codec qtrle into .mkv", ["@alpha.mov", "-o", "OUT.mkv", *_KA, "--alpha-codec", "qtrle"]),
    ("alpha: --keep-alpha --drop-alpha", ["@alpha.mov", "-o", "OUT.mov", *_KA, "--drop-alpha"]),
    ("alpha: --keep-alpha --codec prores", ["@alpha.mov", "-o", "OUT.mov", *_KA, "--codec", "prores"]),
    ("alpha: --keep-alpha --to-sdr", ["@alpha.mov", "-o", "OUT.mov", "--to-sdr", "--force", "--keep-alpha"]),
    ("--lut of a LUT_3D_SIZE past any file", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:l.cube=LUT_3D_SIZE 4000000\n0 0 0\n", "--lut", "l.cube"]),
]
_TK = ["--keep-alpha"]
_DRAWN = (("lower-third", ["--name", "Ada Lovelace", "--title", "Analyst"]), ("title", ["--title", "Hello", "--subtitle", "there"]),
          ("chapter", ["--title", "One"]), ("progress", []), ("countdown", []), ("bug", ["--title", "LIVE"]), ("sticker", ["--title", "Wow"]),
          ("hook", ["--title", "Wait for it"]), ("meme", ["--title", "Top", "--subtitle", "Bottom"]))
GRAPHICS_CASES += [
    *((f"alpha: {t} --keep-alpha", ["@canvas.mov", "-o", "OUT.mov", "--template", t, *o, *_TK]) for t, o in _DRAWN),
    *((f"alpha: {t} --keep-alpha through libass", ["@canvas.mov", "-o", "OUT.mov", "--template", t, *o, *_TK, "--text-render", "ass"])
      for t, o in _DRAWN if t not in ("progress", "countdown")),
    *((f"alpha: lower-third --keep-alpha --alpha-codec {c}, .{e}, of {src}",
       [f"@{src}", "-o", f"OUT.{e}", "--template", "lower-third", "--name", "Ada", *_TK, "--alpha-codec", c])
      for c, e in _LINES for src in ("canvas709.mov", "alpha.mov")),
    ("alpha: sticker --keep-alpha with an emoji", ["@canvas.mov", "-o", "OUT.mov", "--template", "sticker", "--title", "Wow \U0001f389", *_TK, "--emoji-assets", "ADIR"]),
    ("alpha: title --keep-alpha of VP9 with alpha", ["@alphavp9.webm", "-o", "OUT.webm", "--template", "title", "--title", "Hi", *_TK, "--alpha-codec", "vp9"]),
    ("alpha: lower-third --keep-alpha of BT.601", ["@yuva601.mov", "-o", "OUT.mov", "--template", "lower-third", "--name", "Ada", *_TK]),
    ("alpha: lower-third --keep-alpha of a VFR source", ["@vfralpha.mov", "-o", "OUT.mov", "--template", "lower-third", "--name", "Ada", *_TK]),
    ("alpha: title --keep-alpha of a VFR source", ["@vfralpha.mov", "-o", "OUT.mov", "--template", "title", "--title", "Hi", *_TK]),
    ("alpha: title --alpha-mode premultiplied", ["@canvas709.mov", "-o", "OUT.mov", "--template", "title", "--title", "Hi", *_TK, "--alpha-mode", "premultiplied"]),
    ("alpha: title --keep-alpha, default output name", ["@canvas.mov", "--template", "title", "--title", "Hi", *_TK]),
    ("alpha: title --keep-alpha, a dry run", ["@canvas.mov", "-o", "OUT.mov", "--template", "title", "--title", "Hi", *_TK, "--dry-run"]),
    ("alpha: title loses it", ["@alpha.mov", "-o", "OUT.mp4", "--template", "title", "--title", "Hi"]),
    ("alpha: title --drop-alpha", ["@alpha.mov", "-o", "OUT.mp4", "--template", "title", "--title", "Hi", "--drop-alpha"]),
    ("alpha: title --keep-alpha of an opaque source", ["@sdr.mp4", "-o", "OUT.mov", "--template", "title", "--title", "Hi", *_TK]),
]
OVERLAY_CASES += [
    *((f"alpha: --text --keep-alpha of {src}", [f"@{src}", "-o", "OUT.mov", "--text", "Hi there", *_TK, *more])
      for src in ("canvas.mov", "canvas709.mov", "alpha.mov", "yuva601.mov", "vfralpha.mov") for more in ([], ["--box"])[:1 if src != "canvas.mov" else 2]),
    *((f"alpha: --image --keep-alpha --alpha-codec {c}, .{e}, of {src}", [f"@{src}", "-o", f"OUT.{e}", "--image", "@rgba.png", *_TK, "--alpha-codec", c])
      for c, e in _LINES for src in ("canvas709.mov", "alpha.mov")),
    ("alpha: --image --opacity --fade --keep-alpha", ["@canvas.mov", "-o", "OUT.mov", "--image", "@rgba.png", "--opacity", "0.5", "--fade", "0.3", "--start", "0.2", "--end", "1.5", *_TK]),
    *((f"alpha: --video {pip} --keep-alpha of {src}", [f"@{src}", "-o", "OUT.mov", "--video", f"@{pip}", "--scale", "100", *_TK])
      for pip in ("rgba.mov", "alpha.webm", "sdr.mp4") for src in ("canvas.mov", "canvas709.mov", "alpha.mov")),
    *((f"alpha: --video {pip} --chromakey --keep-alpha of {src}", [f"@{src}", "-o", "OUT.mov", "--video", f"@{pip}", "--chromakey", "0x00FF00", *_TK])
      for pip in ("rgb.mov", "sdr.mp4") for src in ("canvas709.mov", "alpha.mov")),
    ("alpha: --video --place --keep-alpha", ["@canvas.mov", "-o", "OUT.mov", "--video", "@rgba.mov", "--place", "0-0.4@0.2", "--place", "0.5-0.9@1", *_TK]),
    ("alpha: --video --position odd --keep-alpha", ["@canvas709.mov", "-o", "OUT.mov", "--video", "@rgba.mov", "--position", "11,7", *_TK]),
    ("alpha: --text --alpha-mode premultiplied", ["@canvas709.mov", "-o", "OUT.mov", "--text", "Hi", *_TK, "--alpha-mode", "premultiplied"]),
    ("alpha: --text --keep-alpha, default output name", ["@canvas.mov", "--text", "Hi", *_TK]),
    ("alpha: --image loses it", ["@alpha.mov", "-o", "OUT.mp4", "--image", "@rgba.png"]),
    ("alpha: --text --keep-alpha of an opaque source", ["@sdr.mp4", "-o", "OUT.mov", "--text", "Hi", *_TK]),
    ("alpha: --keep-alpha into .mp4", ["@canvas.mov", "-o", "OUT.mp4", "--text", "Hi", *_TK]),
]
_BG = ["--duration", "1", "--width", "320", "--height", "240", "--transparent"]
BACKGROUND_CASES += [
    *((f"alpha: --transparent --alpha-codec {c}, .{e}", ["-o", f"OUT.{e}", *_BG, "--alpha-codec", c]) for c, e in _LINES),
    ("alpha: --transparent", ["-o", "OUT.mov", *_BG]),
    ("alpha: --transparent --fps 30000/1001", ["-o", "OUT.mov", *_BG, "--fps", "30000/1001"]),
    ("alpha: --transparent --alpha-mode premultiplied", ["-o", "OUT.mov", *_BG, "--alpha-mode", "premultiplied"]),
    ("alpha: --transparent, a dry run", ["-o", "OUT.mov", *_BG, "--dry-run"]),
    ("alpha: --transparent into .mp4", ["-o", "OUT.mp4", *_BG]),
    ("alpha: --transparent --gradient", ["-o", "OUT.mov", *_BG, "--gradient", "red:blue"]),
    ("alpha: --transparent --color red", ["-o", "OUT.mov", *_BG, "--color", "red"]),
    ("alpha: --transparent --color black", ["-o", "OUT.mov", *_BG, "--color", "black"]),
    ("alpha: --transparent --angle", ["-o", "OUT.mov", *_BG, "--angle", "30"]),
    ("alpha: --transparent --codec prores", ["-o", "OUT.mov", *_BG, "--codec", "prores"]),
]
FIT_CASES += [
    ("--aspect +16:9", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "+16:9"]),
    ("--aspect 1_6:9", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1_6:9"]),
    ("--aspect 0:9", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "0:9", "--width", "200"]),
    ("--aspect ' 16:9'", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", " 16:9"]),
    ("--aspect 016:09", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "016:09"]),
    ("--rect with --fit crop", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "100:80", "--fit", "crop"]),
    ("--rect with --pad-color crop", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "100:80", "--pad-color", "crop"]),
    ("--rect with --duration crop", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "100:80", "--duration", "crop"]),
    ("--aspect empty", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", ""]),
]
EXPORT_CASES += [
    ("--crf 52", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "youtube", "--crf", "52"]),
]
OVERLAY_CASES += [
    ("--position 1_0,10", ["@sdr.mp4", "-o", "OUT.mp4", "--text", "Hi", "--position", "1_0,10"]),
    ("--position +5,5", ["@sdr.mp4", "-o", "OUT.mp4", "--text", "Hi", "--position", "+5,5"]),
    ("--position ' 5,5'", ["@sdr.mp4", "-o", "OUT.mp4", "--text", "Hi", "--position", " 5,5"]),
    ("--position -20,-10", ["@sdr.mp4", "-o", "OUT.mp4", "--text", "Hi", "--position=-20,-10"]),
    ("--fade=-1", ["@sdr.mp4", "-o", "OUT.mp4", "--text", "Hi", "--fade=-1"]),
    ("--text empty", ["@sdr.mp4", "-o", "OUT.mp4", "--text", ""]),
]
SILENCE_CASES += [
    ("--timemap of a sound named outside ASCII", ["@音.wav", "-o", "OUT.wav", "--timemap", "OUT.json"]),
    ("--margin=-1", _P + ["--margin=-1"]),
    ("--min-silence nan", _P + ["--min-silence", "nan"]),
]
CAPTION_CASES += [
    ("--offset empty", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:cues.txt=0-0.8 Hello there", "--text", "cues.txt", "--offset", ""]),
    ("--offset=-0.5", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:cues.txt=0-0.8 Hello there\n1-1.6 Two", "--text", "cues.txt", "--offset=-0.5"]),
    ("--offset=--0.5", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:cues.txt=0-0.8 Hello there", "--text", "cues.txt", "--offset=--0.5"]),
    ("--gap=-1", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:cues.txt=0-0.8 Hello there", "--text", "cues.txt", "--gap=-1"]),
]

# What the systems read differently: a drive letter in a path, in a filter and in a list, a name's
# case, a program in the working folder, a font drawtext cannot open, a graph too long for a command
# line. `--every` keeps these whatever it leaves out.
_LONG_ENV = "WRITE:env.json=" + json.dumps({"interpolation": "linear_db", "points": [
    {"t": round(0.005 * i, 3), "gain_db": -(i % 7)} for i in range(400)]})
if os.name != "nt":
    # not on Windows: there the Python version ends the package manager's shim and then waits for the
    # ffmpeg it started, so its --timeout only takes effect when that has finished
    BACKGROUND_CASES.append(("--timeout reached", ["-o", "OUT.mp4", "--duration", "36000", "--timeout", "4"]))
COMMON_WRITE_CASES.append(("path: in a folder, with / and no -o", ["SUB:sdr.mp4"]))
ANALYSIS_PATH_CASES = [
    ("path: in a folder, with /", ["COPYTO:full.mp4:sub/full.mp4", "sub/full.mp4"]),
    ("path: in a folder, with /, without --json", ["COPYTO:full.mp4:sub/full.mp4", "sub/full.mp4", "NOJSON"]),
]
TOOL_WRITE_CASES["proxy"] += [
    ("path: absolute in and out", ["COPY:sdr.mp4", "ABS:sdr.mp4", "-o", "ABS:out.mp4"]),
    ("path: ./ and no -o", ["COPY:sdr.mp4", "./sdr.mp4"]),
    ("path: the input in another case as the output", ["@sdr.mp4", "-o", "SDR.MP4"]),
    ("path: programs in the working folder", ["WRITE:ffmpeg=x", "WRITE:ffmpeg.exe=x", "WRITE:ffprobe=x", "WRITE:ffprobe.exe=x", "@sdr.mp4", "-o", "OUT.mp4"]),
    ("path: no such output folder", ["@sdr.mp4", "-o", "ABS:none/out.mp4"]),
]
CAPTION_CASES.append(("path: an absolute cue file", _K + [_SRT, "--srt", "ABS:a.srt"]))
COLOR_CASES.append(("path: an absolute --lut", ["@sdr.mp4", "-o", "OUT.mp4", "WRITE:l.cube=LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 0.9 0\n1 0.9 0\n0 0 1\n1 0 1\n0 0.9 1\n1 0.9 1\n",
                                                "--lut", "ABS:l.cube"]))
GRAPHICS_CASES += [
    ("path: an absolute --font-file", _G + ["--template", "title", "--title", "Hi", "COPY:font.ttf", "--font-file", "ABS:font.ttf"]),
    ("path: a font named outside ASCII", _G + ["--template", "title", "--title", "Hi", "COPY:フォント.ttf", "--font-file", "フォント.ttf"]),
]
AUDIO_CASES.append(("path: a graph too long for a Windows command", ["@tone.wav", "-o", "OUT.wav", _LONG_ENV, "--gain-envelope", "env.json"]))
JOIN_CASES.append(("path: an absolute --list, copied", ["COPY:sdr.mp4", "WRITE:l.txt=sdr.mp4\nsdr.mp4\n", "--list", "ABS:l.txt", "--copy", "-o", "OUT.mp4"]))
SEQUENCE_CASES.append(("path: an absolute --dir", ["COPY:frames", "--dir", "ABS:frames", "--pattern", "F_*.png", "-o", "OUT.mp4"]))

# The same command does not always write the same file. x264 does not: on GitHub's Linux runners (FFmpeg 8.0.1) one plain
# encode of one clip, 300 times over and four at a time, wrote other H.264 bytes 23 to 42 times on five machines, a cut of
# 4.x 5 to 14 times, and the frames that reach the encoder were the same in all 300 (2026-12-25). FFmpeg 9.1 on Windows
# does it too. vidstab gave two pictures with one OpenMP thread, and audio's --duck other AAC packets. So a difference in
# any tool that writes a file is checked against a second run of each side before it counts, and how often is said.
REFERENCE_MAY_VARY = set(WRITE_TOOLS)
SECOND_RUNS = []


def what_varied(a, b):
    """In words, what two answers differ in: an encoder's other samples are one thing, another time or count is not."""
    said = []
    a, b = json.loads(json.dumps(a)), json.loads(json.dumps(b))
    da, db = (x.pop("decoded", None) or {} for x in (a, b))
    rows, heads = [], []
    for d in (da, db):
        text, names, seen = d.pop("av", None) or "", {}, []
        for stream, kind in re.findall(r"^#media_type (\d+): (\w+)", text, re.M):
            kind = {"video": "picture", "audio": "sound"}.get(kind, kind)
            seen.append(kind)
            names[stream] = kind if seen.count(kind) == 1 else f"{kind} {seen.count(kind)}"
        lines = [[f.strip() for f in line.split(",")] for line in text.splitlines() if line and line[0] != "#"]
        rows.append([[names.get(r[0], f"stream {r[0]}"), *r[1:]] for r in lines])
        about = re.findall(r"^#(\w+) (\d+): (.*)", text, re.M)
        heads.append({(what, names.get(stream, f"stream {stream}")): value for what, stream, value in about if what != "media_type"})
    for what in sorted({r[0] for part in rows for r in part}):
        one, two = ([r for r in part if r[0] == what] for part in rows)
        if len(one) != len(two):
            said.append(f"COUNT of the {what}: {len(one)} and {len(two)}")
        elif [r[1:4] for r in one] != [r[1:4] for r in two]:
            said.append(f"TIMES of the {what}")
        other = sum(x[-1] != y[-1] for x, y in zip(one, two))
        if other:
            said.append(f"samples of the {what} in {other} of {len(one)}")
    for what, stream in sorted(set(heads[0]) & set(heads[1])):
        if heads[0][what, stream] != heads[1][what, stream]:
            said.append(f"{'TIME BASE' if what == 'tb' else what} of the {stream}")
    if da != db:
        said.append("what is said of the streams")
    said += [f"the answer's {k}" for k in sorted(set(a) | set(b)) if a.get(k) != b.get(k)]
    return "; ".join(said) or "nothing"


def compare_write_tool(tool, before, program, work: Path, fx: Path, twice: bool, only: str = ""):
    if tool == "render":  # projects, not one input: its own fixtures, cases and runner
        import compare_render
        return compare_render.compare(before, program, work, twice, only, EVERY, may_vary=True, second=SECOND_RUNS)
    if tool == "batch":  # folders of clips, likewise
        import compare_batch
        # what a run does that is stopped or held up differs from system to system: never less than every fourth
        return compare_batch.compare(before, program, work, twice, only, may_vary=True, second=SECOND_RUNS, every=min(EVERY, 4))
    if tool == "background":
        cases = BACKGROUND_CASES
    elif tool == "insert":
        cases = INSERT_CASES
    elif tool == "grid":
        cases = GRID_CASES
    elif tool == "sequence":
        cases = SEQUENCE_CASES
    elif tool == "join":
        cases = list(JOIN_CASES)
    elif tool in ("sync", "multicam"):
        cases = SYNC_CASES if tool == "sync" else MULTICAM_CASES
    elif tool in ("graphics", "overlay"):
        extra = TOOL_EXTRA[tool]
        cases = [(n, a + extra) for n, a in COMMON_WRITE_CASES] + (GRAPHICS_CASES if tool == "graphics" else OVERLAY_CASES)
    elif tool == "caption":
        cases = [(n, a + TOOL_EXTRA[tool]) for n, a in COMMON_WRITE_CASES] + CAPTION_CASES
    else:
        extra = TOOL_EXTRA.get(tool, [])
        cases = [(n, a + extra) for n, a in COMMON_WRITE_CASES]
        for n, a in TOOL_WRITE_CASES.get(tool, []) + {"loudness": LOUDNESS_CASES, "metadata": METADATA_CASES, "loop": LOOP_CASES, "broll": BROLL_CASES,
                                                       "waveform": WAVEFORM_CASES, "color": COLOR_CASES,
                                                       "fit": FIT_CASES, "export": EXPORT_CASES, "audio": AUDIO_CASES,
                                                       "silence": SILENCE_CASES, "cut": CUT_CASES}.get(tool, []):
            if tool == "straighten" and not {"--degrees", "--angle", "--deg", "NODEG"} & set(a):
                a = a + extra
            elif tool == "sphere" and not {"--width", "--height"} & set(a):
                a = a + extra
            elif tool == "freeze" and not {"--hold", "--duration", "--ho", "NOHOLD"} & set(a):
                a = a + extra
            elif tool in ("redact", "crop") and not {"--rect", "--x", "--y", "--width", "--height", "NORECT"} & set(a) \
                    and not any(x.startswith(("--rect=", "--wid", "--hei")) for x in a):
                a = a + extra
            cases.append((n, a))
    cases = list(cases) + [(" ".join(argv).replace("\n", " "), argv) for argv in LATER_CASES.get(tool, [])]
    cases = sample([c for c in cases if only in c[0]])

    def one(case):
        """(it counts, it is wrong, what there is to say)"""
        i, (name, argv) = case
        out = []
        asked = changes.call(tool, argv)
        results = {}
        sides = (("old", [str(before)]), ("new", [str(before if twice else program)]))

        def run(base, name, more=()):
            return changes.alike(run_write_case(base, asked + list(more), work / name, fx))
        for side, base in sides:
            results[side] = run(base, f"{tool}_{i:02d}_{side}")
        if tool == "audio" and name == "--duck-amount 0 (no negative zero)" and not twice:
            # Upgrade only the old dry-run graph. Still compare the sign of the
            # gain, both exact block sizes, and every other byte of the command.
            doc = results["old"].get("doc", {})
            if isinstance(doc.get("commands"), list):
                # FFmpeg 6 needs the same dry-branch reblocking as the gate.
                if re.match(rb"ffprobe version n?6[.]\d", subprocess.check_output(["ffprobe", "-version"])):
                    doc["commands"] = [c.replace("[main]asplit=2[mainA][sc]",
                                                 "[main]asplit=2[voice][sc];[voice]asetnsamples=n=1024:p=0[mainA]")
                                       for c in doc["commands"]]
                doc["commands"] = [c.replace("apad[mwet]", "apad,asetnsamples=n=1024:p=0[mwet]")
                                   .replace("dcshift=shift=0.000001[key]", "dcshift=shift=0.000001,asetnsamples=n=1024:p=0[key]")
                                   for c in doc["commands"]]
        same = results["old"] == results["new"]
        label = "same" if same else "DIFF"
        if not same and not twice and tool in REFERENCE_MAY_VARY and "NONDET" not in argv:
            # Run each side once more. A version that builds a different picture differs on every
            # run; an encoder's own variation (an occasional run that comes out different)
            # does not, so one exact pair of runs, one of each side, is enough to agree. If none
            # agrees and either side's two runs differ from each other, the picture is not
            # reproducible here and the case is compared as NONDET (all but frame hashes and byte
            # sizes). Two identical runs of each side that still disagree are a DIFF.
            before2 = run(sides[0][1], f"{tool}_{i:02d}_old2")
            now2 = run(sides[1][1], f"{tool}_{i:02d}_new2")
            of_before, of_now = [results["old"], before2], [results["new"], now2]
            # One of a few files, by chance: overlay's letters, and FFmpeg 8 and 9 end --duck in one of three ways (the
            # last 0.03 s; 36, 2 and 2 times of 40 from one command line, 40 of 40 the same with 6.1). Then each side
            # may give the same twice and not the other's. What is really built another way never gives an exact pair.
            for n in range(3):
                if any(a == b for a in of_before for b in of_now):
                    break
                of_before.append(run(sides[0][1], f"{tool}_{i:02d}_old{n + 3}"))
                of_now.append(run(sides[1][1], f"{tool}_{i:02d}_new{n + 3}"))
            if any(a == b for a in of_before for b in of_now):
                same, label = True, "same (on a second run)"
                SECOND_RUNS.append(f"{tool} {name} [{what_varied(results['old'], results['new'])}]")
            elif before2 != results["old"] or now2 != results["new"]:
                for side, base in sides:
                    results[side] = run(base, f"{tool}_{i:02d}_{side}_nd", ["NONDET"])
                same = results["old"] == results["new"]
                label = "same (output varies)" if same else "DIFF"
                SECOND_RUNS.append(f"{tool} {name} [{what_varied(of_before[0], of_now[0])}]")
            else:
                results["new"] = now2
        if not same and changes.meant(tool, name):
            return True, False, [f"meant  {tool} {name}"]
        out.append(f"{label}  {tool} {name}")
        if not same:
            import difflib
            a = json.dumps(results["old"], indent=1, sort_keys=True).splitlines()
            b = json.dumps(results["new"], indent=1, sort_keys=True).splitlines()
            for line in list(difflib.unified_diff(a, b, "old", "new", lineterm=""))[2:60]:
                out.append("      " + line[:300])
        return True, not same, out
    return tally(one, cases)


# The analysis tools (cropdetect, scenes, check) write no media of their own (scenes' --sheet PNG
# and --edl list aside): a case compares the exit code, the whole result or failure document (or
# the text a tool prints without --json), every line the tool says on stderr, and the bytes of
# every file it leaves. Fixtures are made here by ffmpeg, as for the writing tools; IDENTITY in a
# case is the first fixture's SIZE:MTIME_NS (copied with its mtime, so both sides agree).
ANALYSIS_FIXTURES = [
    *MUSIC,
    ("full.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -f lavfi -i sine=d=2 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                 "-c:a aac -shortest"),
    ("lb.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=4 -f lavfi -i sine=d=4 -vf drawbox=x=0:y=0:w=320:h=30:color=black:t=fill,"
               "drawbox=x=0:y=210:w=320:h=30:color=black:t=fill -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -shortest"),
    ("pillar.mp4", "-f lavfi -i testsrc2=s=240x240:r=25:d=2 -vf pad=320:240:40:0 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("cuts.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=3 -f lavfi -i smptebars=s=320x240:r=30:d=3 -f lavfi -i mandelbrot=s=320x240:r=30 "
                 "-f lavfi -i sine=f=300:d=9 -f lavfi -i sine=f=900:d=9 -filter_complex "
                 "\"[2:v]trim=duration=3,setpts=PTS-STARTPTS[m];[0:v][1:v][m]concat=n=3:v=1:a=0[v];"
                 "[4:a]volume=enable='between(t,3,6)':volume=8[b];[3:a][b]amix=inputs=2[a]\" "
                 "-map [v] -map [a] -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -shortest"),
    ("noaudio.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("tone.wav", "-f lavfi -i sine=f=440:d=3 -c:a pcm_s16le"),
    ("tone22.wav", "-f lavfi -i sine=f=440:d=1:sample_rate=22050 -c:a pcm_s16le"),
    ("silent.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -f lavfi -i anullsrc=r=48000:cl=stereo -c:v libx264 -preset veryfast "
                   "-pix_fmt yuv420p -c:a aac -t 2"),
    ("short.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=0.3 -f lavfi -i sine=d=0.3 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                  "-c:a aac -shortest"),
    ("sar.mp4", "-f lavfi -i testsrc2=s=352x240:r=30:d=2 -vf setsar=10/11 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("sarsq.mp4", "-i sar.mp4 -vf scale=320:240,setsar=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("interlaced.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                       "-vf setfield=tff -flags +ilme+ildct"),
    ("rotated.mp4", "-display_rotation:v:0 90 -i lb.mp4 -c copy"),
    ("tenbit.mkv", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p10le"),
    ("hdr.mp4", "-f lavfi -i testsrc2=s=320x240:r=25:d=1 -c:v libx265 -preset ultrafast -pix_fmt yuv420p10le -x265-params "
                "colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:log-level=error"),
    ("bt601.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                  "-colorspace smpte170m -color_primaries smpte170m -color_trc smpte170m"),
    ("tagged709.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                      "-colorspace bt709 -color_primaries bt709 -color_trc bt709"),
    ("vfr.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -vf \"setpts='if(lt(N,30),N/30,1+(N-30)/15)/TB'\" -fps_mode vfr "
                "-c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("vertical.mp4", "-f lavfi -i testsrc2=s=1080x1920:r=30:d=1 -f lavfi -i sine=d=1 -c:v libx264 -preset ultrafast -pix_fmt yuv420p "
                     "-c:a aac -shortest"),
    ("subs.mp4", "-i full.mp4 -i s.srt -map 0 -map 1 -c copy -c:s mov_text -metadata:s:s:0 language=eng"),
    ("subsnolang.mkv", "-i full.mp4 -i s.srt -map 0 -map 1 -c copy -c:s srt"),
    ("episode.m4a", "-f lavfi -i sine=d=2 -i meta.txt -map 0 -map_metadata 1 -map_chapters 1 -c:a aac"),
    ("surround.m4a", "-f lavfi -i sine=d=2 -af pan=5.1|c0=c0|c1=c0|c2=c0|c3=c0|c4=c0|c5=c0 -c:a aac"),
    ("stream.ts", "-i lb.mp4 -c copy -f mpegts"),
    ("rgb.mov", "-f lavfi -i testsrc2=s=160x120:r=10:d=1 -c:v qtrle -pix_fmt rgb24"),
    ("still.png", "-f lavfi -i testsrc2=s=320x240:d=1 -frames:v 1"),
    ("onefr.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=0.034 -c:v libx264 -preset veryfast -pix_fmt yuv420p -frames:v 1"),
    ("bt2020sdr.mkv", "-f lavfi -i testsrc2=s=320x240:r=25:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p10le "
                      "-color_primaries bt2020 -color_trc bt709 -colorspace bt2020nc"),
    ("square.mp4", "-f lavfi -i testsrc2=s=240x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("tone.flac", "-f lavfi -i sine=f=330:d=2 -c:a flac"),
    ("u8.wav", "-f lavfi -i sine=d=1 -ar 8000 -c:a pcm_u8"),
    # check --content: black and frozen, a one-frame flash, short holes in the sound, frames missing, no stated length
    ("black.mp4", "-f lavfi -i testsrc2=s=160x90:r=10:d=1 -f lavfi -i color=c=black:s=160x90:r=10:d=3 -f lavfi -i sine=d=4 "
                  "-filter_complex concat=n=2:v=1:a=0 -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac"),
    ("flash.mp4", "-f lavfi -i testsrc2=s=160x90:r=10:d=2 -vf \"drawbox=c=white:t=fill:enable='between(n,7,7)+between(n,14,14)'\" "
                  "-c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("drops.mp4", "-f lavfi -i testsrc2=s=160x90:r=10:d=3 -f lavfi -i sine=d=3 -af "
                  "\"volume=enable='between(t,0.5,0.7)+between(t,1,1.4)+between(t,2,2.9)':volume=0\" "
                  "-c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a pcm_s16le -f mov"),
    ("gap.mp4", "-f lavfi -i testsrc2=s=160x90:r=10:d=3 -vf \"select='not(between(n,8,11)+eq(n,20))'\" -fps_mode passthrough "
                "-c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    # check --compare: a box drawn and a gain over a part, and a part cut out
    ("edit.mp4", "-i full.mp4 -vf drawbox=x=50:y=50:w=30:h=30:c=red:t=fill:enable='between(t\\,0.5\\,1)' "
                 "-af volume=enable='between(t\\,1\\,1.5)':volume=0.3 -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac"),
    ("cutout.mp4", "-i full.mp4 -vf select='not(between(t\\,0.499\\,0.99))',setpts=N/30/TB -af aselect='not(gte(t\\,0.5)*lt(t\\,1))',asetpts=N/SR/TB "
                   "-c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac"),
]

ANALYSIS_COMMON = [
    ("a missing input", ["MISSING.mp4"]),
    ("a folder as input", ["ADIR"]),
    ("an empty input", ["EMPTY.mp4"]),
    ("a text file as input", ["TEXT.mp4"]),
    ("a playlist as input", ["LIST.m3u8"]),
    ("a dry run of a missing input", ["MISSING.mp4", "--dry-run"]),
    ("--json-brief", ["@full.mp4", "--json-brief"]),
    ("--timeout -1", ["@full.mp4", "--timeout", "-1"]),
    ("--timeout 60", ["@full.mp4", "--timeout", "60"]),
    ("--fast", ["@full.mp4", "--fast"]),
    ("a misspelt flag", ["@full.mp4", "--overwrit"]),
    ("a shared flag shortened", ["@full.mp4", "--dry"]),
    ("--codec (not an option here)", ["@full.mp4", "--codec", "h264"]),
    ("no input", []),
]

ANALYSIS_CASES = {
    "cropdetect": [
        ("letterbox", ["@lb.mp4"]),
        ("letterbox without --json", ["@lb.mp4", "NOJSON"]),
        ("letterbox --motion-centre", ["@lb.mp4", "--motion-centre"]),
        ("no bars", ["@full.mp4"]),
        ("pillarbox", ["@pillar.mp4", "--motion-centre"]),
        ("non-square pixels", ["@sar.mp4", "--motion-centre"]),
        ("a rotated clip", ["@rotated.mp4", "--motion-centre"]),
        ("MPEG-TS", ["@stream.ts"]),
        ("VFR", ["@vfr.mp4"]),
        ("an RGB source", ["@rgb.mov"]),
        ("10-bit --limit 1", ["@tenbit.mkv", "--limit", "1"]),
        ("--limit 1", ["@lb.mp4", "--limit", "1"]),
        ("--limit 0", ["@lb.mp4", "--limit", "0"]),
        ("--limit 0.5", ["@lb.mp4", "--limit", "0.5"]),
        ("--limit 1.5", ["@lb.mp4", "--limit", "1.5"]),
        ("--limit nan", ["@lb.mp4", "--limit", "nan"]),
        ("--limit abc", ["@lb.mp4", "--limit", "abc"]),
        ("--samples 1", ["@lb.mp4", "--samples", "1"]),
        ("--samples 2 --seconds 30", ["@lb.mp4", "--samples", "2", "--seconds", "30", "--motion-centre"]),
        ("--samples 0", ["@lb.mp4", "--samples", "0"]),
        ("--samples 101", ["@lb.mp4", "--samples", "101"]),
        ("--seconds 0", ["@lb.mp4", "--seconds", "0"]),
        ("--seconds -1", ["@lb.mp4", "--seconds", "-1"]),
        ("--duration 0.2", ["@lb.mp4", "--duration", "0.2"]),
        ("--round 2", ["@lb.mp4", "--round", "2"]),
        ("--round 3", ["@lb.mp4", "--round", "3"]),
        ("--round 1", ["@lb.mp4", "--round", "1"]),
        ("--round 0", ["@lb.mp4", "--round", "0"]),
        ("--round -4", ["@lb.mp4", "--round", "-4"]),
        ("--sam shortened", ["@lb.mp4", "--sam", "2"]),
        ("no video", ["@tone.wav"]),
        ("no audio", ["@noaudio.mp4", "--dry-run"]),
        ("a dry run", ["@lb.mp4", "--dry-run"]),
    ],
    "scenes": [
        ("three scenes", ["@cuts.mp4"]),
        ("without --json", ["@cuts.mp4", "NOJSON"]),
        ("--threshold 20", ["@cuts.mp4", "--threshold", "20"]),
        ("--threshold 101", ["@cuts.mp4", "--threshold", "101"]),
        ("--ratio 0.5", ["@cuts.mp4", "--ratio", "0.5"]),
        ("--ratio -1", ["@cuts.mp4", "--ratio", "-1"]),
        ("--min-scene 4", ["@cuts.mp4", "--min-scene", "4"]),
        ("--highlights 2", ["@cuts.mp4", "--highlights", "2"]),
        ("--highlights 2 --rank-by duration", ["@cuts.mp4", "--highlights", "2", "--rank-by", "duration"]),
        ("--highlights 3 --target 3", ["@cuts.mp4", "--highlights", "3", "--target", "3"]),
        ("--highlights 1 --max-scene 0.7", ["@cuts.mp4", "--highlights", "1", "--max-scene", "0.7"]),
        ("--highlights 9 (more than scenes)", ["@cuts.mp4", "--highlights", "9", "--target", "5"]),
        ("--highlights 1 --target 0.004", ["@cuts.mp4", "--highlights", "1", "--target", "0.004"]),
        ("--highlights 2 --edl", ["@cuts.mp4", "--highlights", "2", "--edl", "OUT.txt"]),
        ("--edl under --dry-run", ["@cuts.mp4", "--highlights", "2", "--edl", "OUT.txt", "--dry-run"]),
        ("--edl over an existing file", ["@cuts.mp4", "--highlights", "2", "--edl", "EXISTS.mp4", "--no-overwrite"]),
        ("--edl replacing a file", ["@cuts.mp4", "--highlights", "2", "--edl", "EXISTS.mp4"]),
        ("--edl is the input", ["@cuts.mp4", "--highlights", "2", "--edl", "cuts.mp4"]),
        ("--edl is the --sheet", ["@cuts.mp4", "--highlights", "2", "--edl", "OUT.png", "--sheet", "OUT.png"]),
        ("--edl in a missing folder", ["@cuts.mp4", "--highlights", "2", "--edl", "nodir/x.txt"]),
        ("--edl without --highlights", ["@cuts.mp4", "--edl", "OUT.txt"]),
        ("--target without --highlights", ["@cuts.mp4", "--target", "5"]),
        ("--rank-by without --highlights", ["@cuts.mp4", "--rank-by", "duration"]),
        ("--rank-by audio without --highlights", ["@cuts.mp4", "--rank-by", "audio"]),
        ("--no-timecode without --sheet", ["@cuts.mp4", "--no-timecode"]),
        ("--beat-step without --beats", ["@cuts.mp4", "--beat-step", "0.02"]),
        ("--beat-range without --beats", ["@cuts.mp4", "--beat-range", "80-120"]),
        ("--highlights -1", ["@cuts.mp4", "--highlights", "-1"]),
        ("--highlights 1 --target 0", ["@cuts.mp4", "--highlights", "1", "--target", "0"]),
        ("--highlights 1 --max-scene 0", ["@cuts.mp4", "--highlights", "1", "--max-scene", "0"]),
        ("--rank-by bogus", ["@cuts.mp4", "--highlights", "1", "--rank-by", "bogus"]),
        ("--shots", ["@cuts.mp4", "--shots"]),
        ("--audio-peaks --speech", ["@cuts.mp4", "--audio-peaks", "--speech"]),
        ("everything", ["@cuts.mp4", "--shots", "--audio-peaks", "--speech", "--highlights", "2", "--edl", "OUT.txt",
                        "--sheet", "OUT.png"]),
        ("--sheet", ["@cuts.mp4", "--sheet", "OUT.png"]),
        ("--sheet --no-timecode", ["@cuts.mp4", "--sheet", "OUT.png", "--no-timecode"]),
        ("--sheet of non-square pixels", ["@sar.mp4", "--sheet", "OUT.png"]),
        ("--sheet of a rotated clip", ["@rotated.mp4", "--sheet", "OUT.png", "--shots"]),
        ("--sheet of a BT.601 clip", ["@bt601.mp4", "--sheet", "OUT.png"]),
        ("--sheet under --dry-run", ["@cuts.mp4", "--sheet", "OUT.png", "--dry-run"]),
        ("--sheet over an existing file", ["@cuts.mp4", "--sheet", "EXISTS.mp4", "--no-overwrite"]),
        ("--sheet .txt", ["@cuts.mp4", "--sheet", "OUT.txt"]),
        ("audio only", ["@tone.wav"]),
        ("audio only --speech --audio-peaks --highlights 1", ["@tone.wav", "--speech", "--audio-peaks", "--highlights", "1"]),
        ("audio only --shots --sheet", ["@tone.wav", "--shots", "--sheet", "OUT.png"]),
        ("no audio", ["@noaudio.mp4", "--audio-peaks", "--speech", "--highlights", "1"]),
        ("a silent track", ["@silent.mp4", "--audio-peaks", "--speech"]),
        ("MPEG-TS", ["@stream.ts", "--shots"]),
        ("VFR", ["@vfr.mp4", "--shots"]),
        ("a dry run", ["@cuts.mp4", "--dry-run"]),
        ("a dry run of a missing input with --shots", ["MISSING.mp4", "--dry-run", "--shots", "--speech"]),
        ("--hi shortened", ["@cuts.mp4", "--hi", "1"]),
    ],
    "check": [
        ("no platform", ["@full.mp4"]),
        ("no platform, text", ["@full.mp4", "NOJSON"]),
        ("youtube", ["@full.mp4", "--platform", "youtube"]),
        ("youtube, text", ["@full.mp4", "--platform", "youtube", "NOJSON"]),
        ("tiktok", ["@full.mp4", "--platform", "tiktok"]),
        ("tiktok, vertical", ["@vertical.mp4", "--platform", "tiktok"]),
        ("tiktok, vertical, text", ["@vertical.mp4", "--platform", "tiktok", "NOJSON"]),
        ("reels an HDR clip", ["@hdr.mp4", "--platform", "reels"]),
        ("youtube an HDR clip", ["@hdr.mp4", "--platform", "yt"]),
        ("x a BT.601 clip", ["@bt601.mp4", "--platform", "twitter"]),
        ("a tagged BT.709 clip", ["@tagged709.mp4"]),
        ("a 10-bit clip", ["@tenbit.mkv", "--platform", "custom"]),
        ("an RGB clip", ["@rgb.mov"]),
        ("non-square pixels", ["@sar.mp4", "--platform", "ig"]),
        ("a rotated clip", ["@rotated.mp4", "--platform", "shorts"]),
        ("VFR", ["@vfr.mp4", "--platform", "linkedin"]),
        ("broadcast", ["@full.mp4", "--platform", "broadcast"]),
        ("facebook, text", ["@full.mp4", "--platform", "fb", "NOJSON"]),
        ("podcast, a tone", ["@tone.wav", "--platform", "podcast"]),
        ("podcast, chapters", ["@episode.m4a", "--platform", "podcast"]),
        ("podcast, 5.1", ["@surround.m4a", "--platform", "podcast"]),
        ("podcast, no audio", ["@noaudio.mp4", "--platform", "podcast"]),
        ("custom, no audio", ["@noaudio.mp4", "--platform", "custom"]),
        ("custom --tp -3", ["@full.mp4", "--platform", "custom", "--tp", "-3"]),
        ("custom --tp 0, text", ["@full.mp4", "--platform", "custom", "--tp", "0", "NOJSON"]),
        ("a 22.05 kHz tone", ["@tone22.wav"]),
        ("a silent track", ["@silent.mp4", "--platform", "youtube"]),
        ("a silent track, --no-loudness", ["@silent.mp4", "--no-loudness"]),
        ("a silent track, custom", ["@silent.mp4", "--platform", "custom"]),
        ("shorter than a loudness block", ["@short.mp4", "--platform", "youtube"]),
        ("--no-loudness", ["@full.mp4", "--no-loudness"]),
        ("subtitles tagged", ["@subs.mp4"]),
        ("subtitles untagged", ["@subsnolang.mkv"]),
        ("--max-duration 1", ["@full.mp4", "--max-duration", "1"]),
        ("--max-duration 1 on youtube", ["@full.mp4", "--platform", "youtube", "--max-duration", "1"]),
        ("--max-duration 0", ["@full.mp4", "--max-duration", "0"]),
        ("--max-duration -1", ["@full.mp4", "--max-duration", "-1"]),
        ("--max-mb 0.01", ["@full.mp4", "--platform", "x", "--max-mb", "0.01"]),
        ("--max-mb nan", ["@full.mp4", "--max-mb", "nan"]),
        ("--aspect 4:3", ["@full.mp4", "--platform", "youtube", "--aspect", "4:3"]),
        ("--aspect 1:1, 9:16", ["@full.mp4", "--platform", "youtube", "--aspect", "1:1, 9:16"]),
        ("--lufs -23 --tp -2", ["@full.mp4", "--platform", "youtube", "--lufs", "-23", "--tp", "-2"]),
        ("--platform bogus", ["@full.mp4", "--platform", "bogus"]),
        ("--levels-window -1", ["@full.mp4", "--levels-window", "-1"]),
        ("--levels-tolerance 150", ["@full.mp4", "--levels-tolerance", "150"]),
        ("--levels bt709", ["@full.mp4", "--levels", "bt709"]),
        ("--levels ebu-r103", ["@full.mp4", "--levels", "ebu-r103", "--platform", "broadcast"]),
        ("--levels, text", ["@cuts.mp4", "--levels", "bt709", "NOJSON"]),
        ("--levels --levels-window 1", ["@cuts.mp4", "--levels", "bt709", "--levels-window", "1"]),
        ("--levels --levels-window 0", ["@cuts.mp4", "--levels", "bt709", "--levels-window", "0"]),
        ("--levels --levels-tolerance 100", ["@full.mp4", "--levels", "bt709", "--levels-tolerance", "100"]),
        ("--levels --levels-tolerance 0", ["@full.mp4", "--levels", "bt709", "--levels-tolerance", "0"]),
        ("--levels of ten bits", ["@tenbit.mkv", "--levels", "bt709"]),
        ("--levels of a sound", ["@tone.wav", "--levels", "bt709"]),
        ("--levels of a missing input, a dry run", ["MISSING.mp4", "--levels", "bt709", "--dry-run"]),
        ("--expect-identity", ["@full.mp4", "--expect-identity", "IDENTITY"]),
        ("--expect-identity wrong", ["@full.mp4", "--expect-identity", "1:2"]),
        ("--expect-identity junk", ["@full.mp4", "--expect-identity", "abc"]),
        ("--expect-identity empty", ["@full.mp4", "--expect-identity="]),
        ("--expect-identity on a missing file", ["MISSING.mp4", "--expect-identity", "1:2"]),
        ("a dry run", ["@full.mp4", "--dry-run"]),
        ("a dry run, text", ["@full.mp4", "--dry-run", "NOJSON"]),
        ("--plat shortened", ["@full.mp4", "--plat", "x"]),
        ("--lev ambiguous", ["@full.mp4", "--lev", "3"]),
    ],
}

_PACK = ("| platform | file | size | duration | check |\n|---|:--:|---|---|---|\n"
         "| tiktok | a_tiktok.mp4 | 1.2 MB | 0:10 | PASS |\n| x | a \\| b.mp4 | 2 MB | 0:10 | FAIL: loudness |\n")
ANALYSIS_CASES["report"] = [
    ("--after", ["--after", "@full.mp4"]),
    ("--after without --json", ["--after", "@full.mp4", "NOJSON"]),
    ("--after --before", ["--after", "@full.mp4", "--before", "lb.mp4", "COPY:lb.mp4"]),
    ("--before missing", ["--after", "@full.mp4", "--before", "missing.mp4"]),
    ("--after missing", ["--after", "missing.mp4"]),
    ("--after a folder", ["--after", "ADIR"]),
    ("--platform youtube", ["--after", "@full.mp4", "--platform", "youtube", "--no-sheets"]),
    ("--platform tiktok, vertical", ["--after", "@vertical.mp4", "--platform", "tiktok"]),
    ("--platform youtube, a silent track", ["--after", "@silent.mp4", "--platform", "youtube", "--no-sheets"]),
    ("--platform bogus", ["--after", "@full.mp4", "--platform", "bogus", "--no-sheets"]),
    ("--platform podcast, a tone", ["--after", "@tone.wav", "--platform", "podcast"]),
    ("--no-sheets", ["--after", "@full.mp4", "--no-sheets"]),
    ("a silent track", ["--after", "@silent.mp4", "--no-sheets"]),
    ("shorter than a loudness block", ["--after", "@short.mp4"]),
    ("audio only", ["--after", "@tone.wav"]),
    ("no audio", ["--after", "@noaudio.mp4"]),
    ("an HDR clip", ["--after", "@hdr.mp4", "--no-sheets"]),
    ("a still", ["--after", "@still.png"]),
    ("non-square pixels before a rotated clip", ["--after", "@rotated.mp4", "--before", "sar.mp4", "COPY:sar.mp4", "--no-sheets"]),
    ("5.1", ["--after", "@surround.m4a"]),
    ("a dry run", ["--after", "@full.mp4", "--dry-run"]),
    ("a dry run, --before, text", ["--after", "@full.mp4", "--before", "lb.mp4", "COPY:lb.mp4", "--dry-run", "NOJSON"]),
    ("-o OUT.html", ["--after", "@full.mp4", "-o", "OUT.html", "--no-sheets"]),
    ("-o in a missing folder", ["--after", "@full.mp4", "-o", "nodir/x.html", "--no-sheets"]),
    ("-o an existing file without --overwrite", ["--after", "@full.mp4", "-o", "EXISTS.mp4", "--no-overwrite"]),
    ("-o the input", ["--after", "@full.mp4", "-o", "full.mp4"]),
    ("-o the --notes file", ["--after", "@full.mp4", "--notes", "n.md", "WRITE:n.md=hi", "-o", "n.md"]),
    ("--title", ["--after", "@full.mp4", "--title", "Ep <12> & 'cut' \"x\"", "--no-sheets"]),
    ("--commands --notes", ["--after", "@full.mp4", "--commands", "c.txt", "WRITE:c.txt=ffmpeg -i a b\r\nfit.py x\n\n",
                            "--notes", "n.md", "WRITE:n.md=\ufeff# Notes\r<b>bold</b>\n", "--no-sheets"]),
    ("--commands empty", ["--after", "@full.mp4", "--commands", "c.txt", "WRITE:c.txt=", "--no-sheets"]),
    ("--commands missing", ["--after", "@full.mp4", "--commands", "nope.txt", "--no-sheets"]),
    ("--commands a folder", ["--after", "@full.mp4", "--commands", "ADIR", "--no-sheets"]),
    ("--notes not UTF-8", ["--after", "@full.mp4", "--notes", "n.bin", "WRITE:n.bin=ok\\xff\\xfe", "--no-sheets"]),
    ("--notes cut UTF-8", ["--after", "@full.mp4", "--notes", "n.bin", "WRITE:n.bin=ok\\xe3\\x81", "--no-sheets"]),
    ("no --after", []),
    ("--pack", ["--pack", "talk_pack.md", "WRITE:talk_pack.md=" + _PACK]),
    ("--pack without --json", ["--pack", "talk_pack.md", "WRITE:talk_pack.md=" + _PACK, "NOJSON"]),
    ("--pack --title -o", ["--pack", "talk_pack.md", "WRITE:talk_pack.md=" + _PACK, "--title", "Pack & co", "-o", "OUT.html"]),
    ("--pack a dry run", ["--pack", "talk_pack.md", "WRITE:talk_pack.md=" + _PACK, "--dry-run"]),
    ("--pack after text, then a second table", ["--pack", "p.md", "WRITE:p.md=# Pack\n\n" + _PACK + "\nmore\n| a | b |\n"]),
    ("--pack other columns", ["--pack", "p.md", "WRITE:p.md=| a | b |\n|---|---|\n| 1 | 2 |\n"]),
    ("--pack no delimiter", ["--pack", "p.md", "WRITE:p.md=| platform | file | size | duration | check |\n| x | y | z | w | PASS |\n"]),
    ("--pack a short row", ["--pack", "p.md", "WRITE:p.md=| platform | file | size | duration | check |\n|---|---|---|---|---|\n| x | y |\n"]),
    ("--pack header only", ["--pack", "p.md", "WRITE:p.md=| platform | file | size | duration | check |\n|---|---|---|---|---|\n"]),
    ("--pack no table", ["--pack", "p.md", "WRITE:p.md=just text\n"]),
    ("--pack missing", ["--pack", "nope.md"]),
    ("--pack is the output", ["--pack", "p.md", "WRITE:p.md=" + _PACK, "-o", "p.md"]),
    ("--pack and --after", ["--pack", "talk_pack.md", "WRITE:talk_pack.md=" + _PACK, "--after", "@full.mp4"]),
    ("--aft shortened", ["--aft", "@full.mp4", "--no-sheets"]),
    ("--no ambiguous", ["--after", "@full.mp4", "--no"]),
    ("a misspelt flag", ["--after", "@full.mp4", "--platfrom", "x"]),
    ("a positional", ["@full.mp4"]),
    ("--json-brief", ["--after", "@full.mp4", "--json-brief", "--no-sheets"]),
    ("--timeout -1", ["--after", "@full.mp4", "--timeout", "-1"]),
    ("--timeout 60, forwarded", ["--after", "@full.mp4", "--timeout", "60", "--platform", "x"]),
    ("--fast, forwarded", ["--after", "@full.mp4", "--fast"]),
    ("--dry shortened", ["--after", "@full.mp4", "--dry"]),
]

ANALYSIS_CASES["verify"] = [
    ("path: in a folder, with /", ["COPYTO:tone.wav:sub/tone.wav", "sub/tone.wav", "--quick"]),
    ("path: a folder of files", ["COPYTO:tone.wav:sub/tone.wav", "COPYTO:tone.wav:sub/b/Tone2.wav", "sub/", "--quick", "--report", "OUT.md"]),
    ("a sound file, --quick", ["@tone.wav", "--quick"]),
    ("a sound file, --quick, text", ["@tone.wav", "--quick", "NOJSON"]),
    ("--report", ["@tone.wav", "--quick", "--report", "OUT.md"]),
    ("--report, text", ["@tone.wav", "--quick", "--report", "OUT.md", "NOJSON"]),
    ("--out", ["@tone.wav", "--quick", "--out", "outdir"]),
    ("--out nested, --report inside it", ["@tone.wav", "--quick", "--out", "o/p", "--report", "o/p/r.md"]),
    ("--out ., --keep", ["@tone.wav", "--quick", "--out", ".", "--keep"]),
    ("--keep without --out", ["@tone.wav", "--quick", "--keep"]),
    ("an .m4a, --quick", ["@episode.m4a", "--quick"]),
    ("a FLAC file, --quick, --seconds 1", ["@tone.flac", "--quick", "--seconds", "1"]),
    ("5.1, --quick", ["@surround.m4a", "--quick"]),
    ("two files", ["@tone.wav", "@episode.m4a", "--quick"]),
    ("the same stem twice, folders", ["a", "b", "--quick", "COPYTO:tone.wav:a/clip.wav", "COPYTO:tone22.wav:b/clip.wav",
                                      "COPYTO:episode.m4a:b/Clip.m4a", "COPYTO:tone.wav:b/clip_1.wav", "COPYTO:still.png:b/x.png"]),
    ("a folder of stills", ["f", "--quick", "COPYTO:still.png:f/a.png", "COPYTO:still.png:f/b.jpg"]),
    ("a folder and a file", ["f", "@tone22.wav", "--quick", "COPYTO:tone.wav:f/sub/z.wav", "COPYTO:tone.wav:f/a-b.wav"]),
    ("an empty input", ["EMPTY.mp4"]),
    ("a text file", ["TEXT.mp4", "--quick"]),
    ("a text file, text", ["TEXT.mp4", "NOJSON"]),
    ("a playlist", ["LIST.m3u8"]),
    ("an empty input and a sound file", ["EMPTY.mp4", "@tone.wav", "--quick"]),
    ("an empty folder", ["ADIR"]),
    ("a missing input", ["MISSING.mp4"]),
    ("a missing input after a good one", ["@tone.wav", "MISSING.mp4", "--quick"]),
    ("--seconds 0", ["@tone.wav", "--quick", "--seconds", "0"]),
    ("--seconds -1", ["@tone.wav", "--quick", "--seconds", "-1"]),
    ("--seconds nan", ["@tone.wav", "--quick", "--seconds", "nan"]),
    ("--seconds 1e308", ["@tone.wav", "--quick", "--seconds", "1e308"]),
    ("--duration 0.5", ["@tone.wav", "--quick", "--duration", "0.5"]),
    ("--timeout -1", ["@tone.wav", "--quick", "--timeout", "-1"]),
    ("--timeout 0", ["@tone.wav", "--quick", "--timeout", "0"]),
    ("--timeout 1e9", ["@tone.wav", "--quick", "--timeout", "1e9"]),
    ("--dry-run (ignored)", ["@tone.wav", "--quick", "--dry-run"]),
    ("--dry-run (ignored), a failure", ["EMPTY.mp4", "--dry-run"]),
    ("--json-brief", ["@tone.wav", "--quick", "--json-brief"]),
    ("without --overwrite", ["@tone.wav", "--quick", "--no-overwrite"]),
    ("a rerun into the same --out", ["@tone.wav", "--quick", "--out", ".", "COPYTO:tone.wav:tone_cut.mp4"]),
    ("--report an existing file without --overwrite", ["@tone.wav", "--quick", "--report", "EXISTS.mp4", "--no-overwrite"]),
    ("--report the input", ["@tone.wav", "--quick", "--report", "tone.wav"]),
    ("--report a file in the folder walked", ["f", "--quick", "--report", "f/a.wav", "COPYTO:tone.wav:f/a.wav"]),
    ("--report a step's output", ["@tone.wav", "--quick", "--out", "o", "--report", "o/tone_cut.mp4"]),
    ("--report in a missing folder", ["@tone.wav", "--quick", "--report", "nodir/r.md"]),
    ("a step output that is an input", ["x.wav", "x_cut.mp4", "--quick", "--out", ".", "COPYTO:tone.wav:x.wav",
                                        "COPYTO:episode.m4a:x_cut.mp4"]),
    ("--qu shortened", ["@tone.wav", "--qu"]),
    ("--s ambiguous", ["@tone.wav", "--quick", "--s", "1"]),
    ("a misspelt flag", ["@tone.wav", "--quik"]),
    ("a path after an option", ["@tone.wav", "--quick", "tone22.wav", "COPY:tone22.wav"]),
    ("no input", ["--quick"]),
    ("--codec (not an option here)", ["@tone.wav", "--quick", "--codec", "h264"]),
]

ANALYSIS_CASES["look"] = [
    ("a contact sheet", ["@full.mp4"]),
    ("a contact sheet without --json", ["@full.mp4", "NOJSON"]),
    ("a contact sheet -o OUT.png", ["@full.mp4", "-o", "OUT.png"]),
    ("a contact sheet -o OUT (a stem)", ["@full.mp4", "-o", "OUT"]),
    ("a contact sheet -o OUT.jpg", ["@full.mp4", "-o", "OUT.jpg"]),
    ("--tiles 2x2 --width 640", ["@full.mp4", "--tiles", "2x2", "--width", "640"]),
    ("--tiles 3X1", ["@full.mp4", "--tiles", "3X1"]),
    ("--tiles 0x3", ["@full.mp4", "--tiles", "0x3"]),
    ("--tiles -1x3", ["@full.mp4", "--tiles", "-1x3"]),
    ("--tiles 4", ["@full.mp4", "--tiles", "4"]),
    ("--tiles axb", ["@full.mp4", "--tiles", "axb"]),
    ("--tiles 4x3x2", ["@full.mp4", "--tiles", "4x3x2"]),
    ("--tiles 100x100 (more than frames)", ["@full.mp4", "--tiles", "100x100"]),
    ("--tiles of 40 digits", ["@full.mp4", "--tiles", "9" * 40 + "x2"]),
    ("--tiles 1_0x1", ["@full.mp4", "--tiles", "1_0x1"]),
    ("--width 0", ["@full.mp4", "--width", "0"]),
    ("--width -5", ["@full.mp4", "--width", "-5"]),
    ("--width 1", ["@full.mp4", "--width", "1"]),
    ("--width 2", ["@full.mp4", "--width", "2", "--tiles", "1x1"]),
    ("--width 16385", ["@full.mp4", "--width", "16385"]),
    ("--width 1e3", ["@full.mp4", "--width", "1e3"]),
    ("--width nan", ["@full.mp4", "--width", "nan"]),
    ("a one-frame clip", ["@onefr.mp4"]),
    ("a still", ["@still.png"]),
    ("a still --at 0", ["@still.png", "--at", "0"]),
    ("a still --at 1", ["@still.png", "--at", "1"]),
    ("--at 1", ["@full.mp4", "--at", "1"]),
    ("--at 1 without --json", ["@full.mp4", "--at", "1", "NOJSON"]),
    ("--at 0.5 --at 1.5", ["@full.mp4", "--at", "0.5", "--at", "1.5"]),
    ("--at twice without --json", ["@full.mp4", "--at", "0.5", "--at", "1.5", "NOJSON"]),
    ("--at 1 -o OUT.png", ["@full.mp4", "--at", "1", "-o", "OUT.png"]),
    ("--at 1 -o OUT.PNG", ["@full.mp4", "--at", "1", "-o", "OUT.PNG"]),
    ("--at twice -o OUT.png", ["@full.mp4", "--at", "0.5", "--at", "1", "-o", "OUT.png"]),
    ("--at 1 -o OUT (a stem)", ["@full.mp4", "--at", "1", "-o", "OUT"]),
    ("--at 0:01.5", ["@full.mp4", "--at", "0:01.5"]),
    ("--at 00:00:01:15", ["@full.mp4", "--at", "00:00:01:15"]),
    ("--at -1", ["@full.mp4", "--at=-1"]),
    ("--at 3 (past the end)", ["@full.mp4", "--at", "3"]),
    ("--at nan", ["@full.mp4", "--at", "nan"]),
    ("--at 1e308", ["@full.mp4", "--at", "1e308"]),
    ("--at abc", ["@full.mp4", "--at", "abc"]),
    ("--at 0", ["@full.mp4", "--at", "0"]),
    ("--at 1 --width 100", ["@full.mp4", "--at", "1", "--width", "100"]),
    ("--at 1 --no-timecode", ["@full.mp4", "--at", "1", "--no-timecode"]),
    ("--no-timecode sheet", ["@full.mp4", "--no-timecode"]),
    ("--compare", ["@full.mp4", "--at", "1", "--compare", "lb.mp4", "COPY:lb.mp4"]),
    ("--compare -o OUT.png", ["@full.mp4", "--at", "1", "--compare", "lb.mp4", "-o", "OUT.png", "COPY:lb.mp4"]),
    ("--compare --compare-at", ["@full.mp4", "--at", "1", "--compare", "lb.mp4", "--compare-at", "2", "COPY:lb.mp4"]),
    ("--compare twice", ["@full.mp4", "--at", "0.5", "--at", "1", "--compare", "lb.mp4", "COPY:lb.mp4"]),
    ("--compare a vertical clip", ["@full.mp4", "--at", "0.5", "--compare", "vertical.mp4", "COPY:vertical.mp4"]),
    ("--compare a still", ["@full.mp4", "--at", "0", "--compare", "still.png", "COPY:still.png"]),
    ("--compare a still --at 1", ["@full.mp4", "--at", "1", "--compare", "still.png", "COPY:still.png"]),
    ("--compare past its end", ["@lb.mp4", "--at", "3", "--compare", "full.mp4", "COPY:full.mp4"]),
    ("--compare an HDR clip", ["@full.mp4", "--at", "0.5", "--compare", "hdr.mp4", "COPY:hdr.mp4"]),
    ("--compare no video", ["@full.mp4", "--at", "0.5", "--compare", "tone.wav", "COPY:tone.wav"]),
    ("--compare missing", ["@full.mp4", "--at", "0.5", "--compare", "missing.mp4"]),
    ("--compare without --at", ["@full.mp4", "--compare", "lb.mp4", "COPY:lb.mp4"]),
    ("--compare-at without --compare", ["@full.mp4", "--at", "1", "--compare-at", "1"]),
    ("--compare-at count", ["@full.mp4", "--at", "1", "--at", "1.5", "--compare", "lb.mp4", "--compare-at", "1", "COPY:lb.mp4"]),
    ("--compare --width 3", ["@full.mp4", "--at", "1", "--compare", "lb.mp4", "--width", "3", "COPY:lb.mp4"]),
    ("--compare --guides 4:3 on a square clip", ["@full.mp4", "--at", "1", "--compare", "square.mp4", "--guides", "title", "COPY:square.mp4"]),
    ("--safe tiktok", ["@vertical.mp4", "--at", "0.5", "--safe", "tiktok"]),
    ("--safe reels on a wide clip", ["@full.mp4", "--safe", "ig"]),
    ("--safe yt", ["@full.mp4", "--safe", "yt", "--at", "1"]),
    ("--safe podcast", ["@full.mp4", "--safe", "podcast"]),
    ("--safe custom", ["@full.mp4", "--safe", "custom"]),
    ("--safe shorts sheet", ["@vertical.mp4", "--safe", "shorts", "--tiles", "2x1"]),
    ("--safe bogus", ["@full.mp4", "--safe", "bogus"]),
    ("--guides action,title", ["@full.mp4", "--guides", "action,title", "--at", "1"]),
    ("--guides 4:3", ["@lb.mp4", "--guides", "4:3", "--at", "1"]),
    ("--guides 4:3 on a 4:3 clip", ["@full.mp4", "--guides", "4:3"]),
    ("--guides title,title, ", ["@full.mp4", "--guides", "title,title, "]),
    ("--guides bogus", ["@full.mp4", "--guides", "action,bogus"]),
    ("--guides ,", ["@full.mp4", "--guides", ","]),
    ("--guides 4:3 --compare", ["@lb.mp4", "--guides", "4:3", "--at", "1", "--compare", "square.mp4", "COPY:square.mp4"]),
    ("--ink sheet", ["@full.mp4", "--ink", "--tiles", "2x2", "--width", "320"]),
    ("--ink --at", ["@full.mp4", "--ink", "--at", "1", "--width", "200"]),
    ("--ink --at twice", ["@lb.mp4", "--ink", "--at", "1", "--at", "2", "--width", "160"]),
    ("--ink --compare", ["@full.mp4", "--ink", "--at", "1", "--compare", "lb.mp4", "--width", "320", "COPY:lb.mp4"]),
    ("--ink a dry run", ["@full.mp4", "--ink", "--dry-run"]),
    ("an HDR clip", ["@hdr.mp4"]),
    ("an HDR clip --at", ["@hdr.mp4", "--at", "0.5"]),
    ("a BT.2020 SDR clip", ["@bt2020sdr.mkv", "--at", "0.5"]),
    ("non-square pixels", ["@sar.mp4"]),
    ("non-square pixels --at", ["@sar.mp4", "--at", "1"]),
    ("a rotated clip", ["@rotated.mp4", "--tiles", "2x1"]),
    ("MPEG-TS", ["@stream.ts"]),
    ("MPEG-TS --at", ["@stream.ts", "--at", "2"]),
    ("VFR", ["@vfr.mp4"]),
    ("a BT.601 clip", ["@bt601.mp4", "--at", "0.5"]),
    ("an RGB clip", ["@rgb.mov"]),
    ("a 10-bit clip", ["@tenbit.mkv"]),
    ("no video", ["@tone.wav"]),
    ("an existing output without --overwrite", ["@full.mp4", "-o", "EXISTS.mp4", "--no-overwrite"]),
    ("--at, an existing output without --overwrite", ["@full.mp4", "--at", "1", "-o", "OUT.png", "PRE:out.png", "--no-overwrite"]),
    ("the output is the input", ["@still.png", "--at", "0", "-o", "still.png"]),
    ("a dry run", ["@full.mp4", "--dry-run"]),
    ("a dry run --at", ["@full.mp4", "--dry-run", "--at", "1"]),
    ("--tile shortened", ["@full.mp4", "--tile", "2x1"]),
    ("--comp ambiguous", ["@full.mp4", "--at", "1", "--comp", "lb.mp4"]),
]

# calls the ports refused for a while
ANALYSIS_LATER = {
    "cropdetect": [["@lb.mp4", "--plan", "OUT.json"], ["@lb.mp4", "--plan", "OUT.json", "NOJSON"]],
    "scenes": [["@cuts.mp4", "--plan", "OUT.json"]],
    "look": [["@full.mp4", "--plan", "OUT.json"]],
    "report": [["--after", "@full.mp4", "--plan", "OUT.json"]],
    "verify": [["@full.mp4"], ["@full.mp4", "--quick"], ["@tone.wav"], ["@noaudio.mp4", "--quick"], ["@full.mp4", "--fast", "NOJSON"],
               ["@full.mp4", "--quick", "--out", "ADIR/made", "--report", "OUT.md"], ["@full.mp4", "--quick", "--duration", "0.1"],
               ["@full.mp4", "--quick", "--out", ".", "--no-overwrite", "COPYTO:tone.wav:full_cues.txt"],
               ["@full.mp4", "--quick", "--out", ".", "COPYTO:tone.wav:full_cues.txt"], ["@full.mp4", "--quick", "--timeout", "0.01"],
               ["@tone.wav", "--quick", "--plan", "OUT.json"], ["@tone.wav", "--quick", "--fast"], ["@u8.wav", "--quick"],
               ["@tone.wav", "--quick", "--out", "TEXT.mp4/x"],
               ["@tone.wav", "--quick", "--out", ".", "--no-overwrite", "COPYTO:tone.wav:tone_cut.mp4"]],
    "check": [["@full.mp4", "--plan", "OUT.json"]],
}

ANALYSIS_TOOLS = ("cropdetect", "scenes", "check", "look", "report", "verify")
_FFMPEG_ECHO = re.compile(r"^((?:\[dry-run\] )?\$ )\S*/ffmpeg ")


def make_analysis_fixtures(fx: Path) -> None:
    fx.mkdir()
    (fx / "meta.txt").write_text(";FFMETADATA1\ntitle=Episode\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=1000\ntitle=One\n"
                                 "[CHAPTER]\nTIMEBASE=1/1000\nSTART=1000\nEND=2000\ntitle=Two\n", encoding="utf-8")
    (fx / "s.srt").write_text("1\n00:00:00,000 --> 00:00:01,000\nhi\n", encoding="utf-8")
    make_media(ANALYSIS_FIXTURES, fx)
    # written to a pipe: neither the container nor a stream states its length
    piped = subprocess.run(["ffmpeg", "-v", "error", "-i", "full.mp4", "-c", "copy", "-f", "matroska", "-"], cwd=fx,
                           capture_output=True, check=True).stdout
    (fx / "piped.mkv").write_bytes(piped)


def _mask_times(value):
    """verify's step times: how long a step ran differs between two correct runs."""
    if isinstance(value, dict):
        return {k: ("<s>" if k == "seconds" and isinstance(v, float) and "step" in value else _mask_times(v))
                for k, v in value.items()}
    if isinstance(value, list):
        return [_mask_times(v) for v in value]
    if isinstance(value, str):
        value = re.sub(r"ffskill_verify_[A-Za-z0-9_]+", "ffskill_verify_<tmp>", value)
        value = re.sub(r"^(  (?:PASS|FAIL)  .{16}) +[0-9.]+s", r"\1 <t>s", value, flags=re.M)
        return re.sub(r"\| [0-9]+\.[0-9]s \|", "| <t>s |", value)
    return value


def run_analysis_case(base, argv, d: Path, fx: Path, mask=None):
    d.mkdir()
    cmd = list(base)
    first = None
    for a in argv:
        if a in ("--no-overwrite", "NOJSON"):
            continue
        if a.startswith("COPY:"):
            shutil.copy2(fx / a[5:], d / a[5:])
            continue
        if a.startswith("PRE:"):
            (d / a[4:]).write_bytes(b"x")
            continue
        if a.startswith("COPYTO:"):
            src, _, dst = a[7:].partition(":")
            (d / dst).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(fx / src, d / dst)
            continue
        if a.startswith("WRITE:"):
            name, _, body = a[6:].partition("=")
            (d / name).write_bytes(body.encode("utf-8").decode("unicode_escape").encode("latin-1")
                                   if name.endswith(".bin") else body.encode("utf-8"))
            continue
        if a.startswith("@"):
            shutil.copy2(fx / a[1:], d / a[1:])
            first = first or a[1:]
            a = a[1:]
        elif a.startswith("OUT"):
            a = "out" + a[3:]
        elif a == "IDENTITY":
            st = os.stat(d / first)
            a = f"{st.st_size}:{st.st_mtime_ns}"
        elif a == "EXISTS.mp4":
            (d / "exists.mp4").write_bytes(b"x")
            a = "exists.mp4"
        elif a in ("ADIR", "ADIR/made"):
            (d / "adir").mkdir(exist_ok=True)
            a = a.lower()
        elif a == "EMPTY.mp4":
            (d / "empty.mp4").write_bytes(b"")
            a = "empty.mp4"
        elif a in ("TEXT.mp4", "TEXT.mp4/x"):
            (d / "text.mp4").write_text("not media\n")
            a = a.lower()
        elif a == "LIST.m3u8":
            (d / "list.m3u8").write_text("#EXTM3U\n#EXTINF:1,\nfull.mp4\n")
            a = "list.m3u8"
        elif a == "MISSING.mp4":
            a = "missing.mp4"
        cmd.append(a)
    if "NOJSON" not in argv and "--json-brief" not in argv:
        cmd.append("--json")
    if "--no-overwrite" not in argv:
        cmd.append("--overwrite")
    before = {p.name: p.read_bytes() for p in d.iterdir() if p.is_file()}
    proc = subprocess.run(cmd, cwd=d, capture_output=True, text=True, encoding="utf-8", errors="replace")
    changes.listen(cmd, proc.stdout, proc.stderr)
    o = {"exit": proc.returncode}
    try:
        doc = json.loads(proc.stdout)
    except ValueError:
        doc = None
    if proc.returncode == 2:
        o["json"] = doc is not None
        if isinstance(doc, dict):
            o["doc"] = _normalise(doc, d)
    else:
        if isinstance(doc, dict):
            doc = _normalise(doc, d)
            if isinstance(doc.get("commands"), list):
                doc["commands"] = [re.sub(r"^\S*ffmpeg ", "ffmpeg ", c) for c in doc["commands"]]
            o["doc"] = doc
        else:
            o["stdout"] = _normalise(proc.stdout, d)
        o["said"] = [_FFMPEG_ECHO.sub(r"\1ffmpeg ", _normalise(ln, d)) for ln in proc.stderr.splitlines()]
    import hashlib
    def digest(p):
        data = p.read_bytes()
        if p.suffix in (".html", ".md"):
            # a report names the folder it was made in (the --after's absolute path)
            data = data.replace(str(d).encode("utf-8"), b"<dir>").replace(d.name.encode("utf-8"), b"<case>")
            data = changes.alike(data.decode("utf-8")).encode("utf-8")
            if mask:
                data = mask(data.decode("utf-8")).encode("utf-8")
        elif p.suffix == ".json" and p.name not in before:
            data = _normalise(plan_text(data.decode("utf-8")), d).encode("utf-8")
        return hashlib.sha256(data).hexdigest()
    o["files"] = {p.name: (digest(p) if p.is_file() else "dir") for p in sorted(d.iterdir())}
    o["inputs_unchanged"] = all((d / n).is_file() and (d / n).read_bytes() == b for n, b in before.items()
                                if n not in ("exists.mp4",))
    return mask(o) if mask else o

# 4.40.41 to 4.40.43: plain whole numbers, a dry run on a pending input, an empty value
ANALYSIS_CASES["look"] += [
    ("--tiles 1_0x1", ["@full.mp4", "--tiles", "1_0x1"]),
    ("--tiles +2x2", ["@full.mp4", "--tiles", "+2x2"]),
    ("--tiles ' 2x2'", ["@full.mp4", "--tiles", " 2x2"]),
    ("--tiles 02x02", ["@full.mp4", "--tiles", "02x02"]),
    ("--at=-1", ["@full.mp4", "--at=-1"]),
]
ANALYSIS_CASES["cropdetect"] += [
    ("a pending input, a dry run", ["MISSING.mp4", "--dry-run"]),
    ("a pending input, a dry run --motion-centre", ["MISSING.mp4", "--dry-run", "--motion-centre"]),
    ("a pending input, a dry run without --json", ["MISSING.mp4", "--dry-run", "NOJSON"]),
]
# check --content, and --compare with what an edit declared (render's templates and --compare-project)
_CC = ["@full.mp4", "--compare", "edit.mp4", "COPY:edit.mp4"]
_CS = ["@full.mp4", "--compare", "full.mp4", "--no-loudness"]
ANALYSIS_CASES["check"] += [
    *[(f"--content {n}", [f"@{n}", "--content"]) for n in
      ("full.mp4", "cuts.mp4", "noaudio.mp4", "tone.wav", "silent.mp4", "short.mp4", "vfr.mp4", "stream.ts", "onefr.mp4", "still.png",
       "rotated.mp4", "black.mp4", "flash.mp4", "drops.mp4", "gap.mp4", "piped.mkv")],
    ("--content --platform x", ["@drops.mp4", "--content", "--platform", "x"]),
    ("--content without --json", ["@flash.mp4", "--content", "NOJSON"]),
    ("--content a dry run", ["@full.mp4", "--content", "--dry-run"]),
    ("--compare the same file", _CS),
    ("--compare an edit", _CC + ["--no-loudness"]),
    ("--compare another size", ["@full.mp4", "--compare", "square.mp4", "COPY:square.mp4", "--no-loudness"]),
    ("--compare a sound", ["@full.mp4", "--compare", "tone.wav", "COPY:tone.wav", "--no-loudness"]),
    ("--compare a longer one", ["@full.mp4", "--compare", "lb.mp4", "COPY:lb.mp4", "--no-loudness"]),
    ("--compare a missing file", ["@full.mp4", "--compare", "none.mp4"]),
    ("--compare a missing file, a dry run", ["@full.mp4", "--compare", "none.mp4", "--dry-run", "--expect-changed", "none"]),
    ("--compare an MPEG-TS", ["@stream.ts", "--compare", "lb.mp4", "COPY:lb.mp4", "--expect-changed", "none", "--expect-audio-changed", "none"]),
    ("--expect-changed none, the same file", _CS + ["--expect-changed", "none", "--expect-audio-changed", "none"]),
    ("--expect-changed a span nothing changed in", _CS + ["--expect-changed", "0-1", "--expect-changed", "1.5-2@0,0,10,10", "--expect-audio-changed", "0-0.5"]),
    ("--expect-changed none, an edit", _CC + ["--expect-changed", "none", "--expect-audio-changed", "none"]),
    ("--expect-changed the edit", _CC + ["--expect-changed", "0.5-1", "--expect-audio-changed", "0.95-1.55"]),
    ("--expect-changed the edit's place", _CC + ["--expect-changed", "0.5-1@40,40,60,60", "--expect-audio-changed", "1-1.2", "NOJSON"]),
    ("--expect-changed another place", _CC + ["--expect-changed", "0.5-1@200,100,60,60"]),
    ("--expect-changed two overlapping", _CC + ["--expect-changed", "0.4-0.8", "--expect-changed", "0.6-1.2@40,40,60,60"]),
    ("--expect-removed", ["@cutout.mp4", "--compare", "full.mp4", "COPY:full.mp4", "--no-loudness", "--expect-changed", "none",
                          "--expect-audio-changed", "none", "--expect-removed", "0.5-1"]),
    ("--expect-removed not declared", ["@cutout.mp4", "--compare", "full.mp4", "COPY:full.mp4", "--expect-changed", "none", "--expect-audio-changed", "none"]),
    ("--expect-removed the wrong span", ["@cutout.mp4", "--compare", "full.mp4", "COPY:full.mp4", "--expect-changed", "none", "--expect-audio-changed", "none",
                                         "--expect-removed", "0.5-0.8"]),
    ("--change-floor 200", _CC + ["--expect-changed", "none", "--change-floor", "200"]),
    ("--change-grid 64 on a small picture", _CC + ["--expect-changed", "none", "--change-grid", "64"]),
    ("--change-grid 40", _CC + ["--expect-changed", "none", "--change-grid", "40"]),
    ("--change-grid without --expect-changed", _CC + ["--change-grid", "64"]),
    ("--change-floor 0", _CC + ["--expect-changed", "none", "--change-floor", "0"]),
    ("--change-floor 255", _CC + ["--expect-changed", "none", "--change-floor", "255"]),
    ("--expect-changed without --compare", ["@full.mp4", "--expect-changed", "0-1"]),
    ("--expect-audio-changed without --compare", ["@full.mp4", "--expect-audio-changed", "none"]),
    ("--expect-removed alone", ["@full.mp4", "--expect-removed", "0-1"]),
    ("--expect-removed none", _CS + ["--expect-changed", "none", "--expect-removed", "none"]),
    ("--expect-removed overlapping", _CS + ["--expect-changed", "none", "--expect-removed", "0-1", "--expect-removed", "0.5-1.5"]),
    ("--expect-removed empty", _CS + ["--expect-changed", "none", "--expect-removed", "1-1"]),
    ("--expect-changed none and a span", _CS + ["--expect-changed", "none", "--expect-changed", "0-1"]),
    ("--expect-changed a word", _CS + ["--expect-changed", "all"]),
    ("--expect-changed backwards", _CS + ["--expect-changed", "2-1"]),
    ("--expect-changed a rectangle of three", _CS + ["--expect-changed", "0-1@1,2,3"]),
    ("--expect-changed a rectangle outside", _CS + ["--expect-changed", "0-1@300,0,40,40"]),
    ("--expect-audio-changed with a rectangle", _CS + ["--expect-audio-changed", "0-1@1,2,3,4"]),
    ("--expect-changed of a silent picture", ["@noaudio.mp4", "--compare", "full.mp4", "COPY:full.mp4", "--expect-changed", "none", "--expect-audio-changed", "none"]),
    ("--expect-changed non-square pixels", ["@sar.mp4", "--compare", "sar.mp4", "--expect-changed", "none"]),
]
_HI = [_said("Hello, 0.1 0.4", "WORLD 0.5 0.9", "so 2.0 2.2", "hello 2.3 2.6", "wor 3.0 3.2", "ld! 3.2 3.4"), "--words", "w.json"]
ANALYSIS_CASES["scenes"] += [
    ("--highlights -1", ["@full.mp4", "--highlights=-1"]),
    ("--beats", ["@beat.wav", "--beats"]),
    ("--beats of a video", ["@beat.mp4", "--beats"]),
    ("--beats, a wandering beat", ["@swing.wav", "--beats"]),
    ("--beats, three to a bar", ["@waltz.wav", "--beats"]),
    ("--beats of a hiss", ["@hiss.wav", "--beats"]),
    ("--beats of a tone", ["@tone.wav", "--beats"]),
    ("--beats without sound", ["@noaudio.mp4", "--beats"]),
    ("--beats without --json", ["@waltz.wav", "--beats", "NOJSON"]),
    ("--beats of a missing input, a dry run", ["MISSING.mp4", "--beats", "--dry-run"]),
    ("--beat-range 60-90", ["@beat.wav", "--beats", "--beat-range", "60-90"]),
    ("--beat-range 100 - 240", ["@waltz.wav", "--beats", "--beat-range", "100 - 240"]),
    ("--beat-range 90-60", ["@beat.wav", "--beats", "--beat-range", "90-60"]),
    ("--beat-range fast", ["@beat.wav", "--beats", "--beat-range", "fast"]),
    ("--beat-step 0.02", ["@beat.wav", "--beats", "--beat-step", "0.02"]),
    ("--beat-step 0", ["@beat.wav", "--beats", "--beat-step", "0"]),
    ("--min-confidence 0.99", ["@swing.wav", "--beats", "--min-confidence", "0.99"]),
    ("--beats with --audio-peaks and --speech", ["@beat.wav", "--beats", "--audio-peaks", "--speech"]),
    ("--beats with --highlights", ["@beat.mp4", "--beats", "--highlights", "2"]),
    ("--find a word", ["@beat.wav", "--find", "hello", *_HI]),
    ("--find a phrase over broken words", ["@beat.wav", "--find", "Hello world", *_HI]),
    ("--find --nth 2", ["@beat.wav", "--find", "hello", "--nth", "2", *_HI]),
    ("--find --nth 5", ["@beat.wav", "--find", "hello", "--nth", "5", *_HI]),
    ("--find --nth 0", ["@beat.wav", "--find", "hello", "--nth", "0", *_HI]),
    ("--find what is not said", ["@beat.wav", "--find", "goodbye", *_HI]),
    ("--find a part of a word", ["@beat.wav", "--find", "hell", *_HI]),
    ("--find in full-width letters", ["@beat.wav", "--find", "ＨＥＬＬＯ", *_HI]),
    ("--find marks alone", ["@beat.wav", "--find", "...", *_HI]),
    ("--find, Japanese", ["@beat.wav", "--find", "金えー", _JA, "--words", "w.json"]),
    ("--find, how sure", ["@beat.wav", "--find", "a b", "--words", "w.json",
                          'WRITE:w.json=[{"word": "A", "start": 1, "end": 1.2, "probability": 0.9}, {"word": "b", "start": 1.3, "end": 1.5, "probability": 0.7}]']),
]


# after 4.40.44: what argparse refuses answers a --json caller with the failure document, its hint
# the corrected call
FIT_CASES += [
    ("a flag no tool has", ["@sdr.mp4", "--nope"]),
    ("a mistyped flag, corrected", ["@sdr.mp4", "--aspect", "9:16", "--widht", "200"]),
    ("another tool's flag", ["@sdr.mp4", "--segment", "1:2"]),
    ("a flag a help mentions", ["@sdr.mp4", "--letterbox"]),
    ("a flag with no value", ["@sdr.mp4", "--aspect"]),
    ("a bad choice", ["@sdr.mp4", "--fit", "padd"]),
    ("a bad choice by another word", ["@sdr.mp4", "--fit", "blurred"]),
    ("a number with its unit", ["@sdr.mp4", "--width", "200px"]),
    ("a bad choice, --json-brief", ["@sdr.mp4", "--fit", "cro", "--json-brief"]),
]
TOOL_WRITE_CASES["denoise"] += [("a strength by another word", ["@sdr.mp4", "--strength", "strong"])]
ANALYSIS_CASES["check"] += [("a mistyped --platform", ["@full.mp4", "--platfrom", "youtube"])]


# the losses said of a source: its audio tracks' layouts, the first of several outputs compared with
# it, a subtitle track that is in no output of several sources, and --json-brief's first keys
FIT_CASES += [("--json-brief opens with status, wrote", ["@sdr.mp4", "-o", "OUT.mp4", "--aspect", "1:1", "--json-brief"])]
LOUDNESS_CASES += [
    ("--versions of two audio tracks and subtitles", ["@twoaudio.mp4", "--versions", "youtube,podcast"]),
    ("--versions of HDR10", ["NONDET", "@hdr.mp4", "--versions", "youtube"]),
]
GRID_CASES += [("subtitles of an input, lost", ["@subs.mp4", "@sdr.mp4", "-o", "OUT.mp4"])]
MULTICAM_CASES += [("subtitles of a camera, lost", ["@camA.mp4", "@camB.mp4", "WRITE:s.srt=1\n00:00:00,000 --> 00:00:01,000\nhi\n",
                                                   "-o", "OUT.mp4", "--auto", "1"])]
SYNC_CASES += [("--trim-second, subtitles", ["@sdr.mp4", "@subs.mp4", "--trim-second", "-o", "OUT.mp4"])]


# an odd frame in a -filter_complex and for x265, an interlaced source encoded as it is, the output
# names now probed, a clamped CRF on the HDR default line, and the source's own rate kept exact
TOOL_WRITE_CASES["freeze"] += [("an odd frame in a filter graph", ["@odd.mkv", "-o", "OUT.mp4", "--at", "0.4", "--duration", "0.4"])]
OVERLAY_CASES += [("an odd frame under an image", ["@odd.mkv", "@rgba.png", "--image", "rgba.png", "-o", "OUT.mp4"])]
LOOP_CASES += [("an odd frame crossfaded", ["@odda.mkv", "-o", "OUT.mp4", "--crossfade", "0.2", "--times", "2"])]
CUT_CASES += [("an odd frame, several ranges", ["@odda.mkv", "-o", "OUT.mp4", "--segments", "0-0.3,0.5-0.8", "--accurate"])]
TOOL_WRITE_CASES["denoise"] += [
    ("an odd frame with --codec hevc", ["@odd.mkv", "-o", "OUT.mp4", "--codec", "hevc", "NONDET"]),
    ("an odd frame with --codec av1", ["@odd.mkv", "-o", "OUT.mp4", "--codec", "av1", "NONDET"]),
    ("an interlaced source", ["@interlaced.mp4", "-o", "OUT.mp4"]),
    ("an interlaced source, a dry run", ["@interlaced.mp4", "-o", "OUT.mp4", "--dry-run"]),
    ("an HDR source at --quality 50", ["@hdr.mp4", "-o", "OUT.mp4", "--quality", "50", "NONDET"]),
    ("-o .flv", ["@sdr.mp4", "-o", "OUT.flv"]),
    ("-o .mpg", ["@sdr.mp4", "-o", "OUT.mpg"]),
]
TOOL_WRITE_CASES["speedramp"] += [("a 30000/1001 source", ["@ntsc.mp4", "-o", "OUT.mp4", "--segment", "0-1:0.5"]),
                                  ("a last segment short of the end", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1:2"])]
TOOL_WRITE_CASES["deinterlace"] += [("--mode field on 30000/1001", ["@ntsc.mp4", "-o", "OUT.mp4", "--mode", "field"])]
FIT_CASES += [("--smooth blend on 30000/1001", ["@ntsc.mp4", "-o", "OUT.mp4", "--duration", "2", "--smooth", "blend"]),
              ("--smooth interpolate to 30000/1001", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "3", "--smooth",
                                                      "interpolate", "--fps", "30000/1001"])]
MULTICAM_CASES += [("--fps 30000/1001", ["@camA.mp4", "@camB.mp4", "-o", "OUT.mp4", "--auto", "2", "--fps", "30000/1001"])]
GRAPHICS_CASES += [("a layer on a 30000/1001 source", ["@ntsc.mp4", "-o", "OUT.mp4", "--template", "title", "--text", "Hi"])]
WAVEFORM_CASES += [
    ("--fps 30000/1001", ["@tone.wav", "-o", "OUT.mp4", "--fps", "30000/1001", "--width", "320", "--height", "180"]),
    ("--at with --platform", ["@tone.wav", "-o", "OUT.png", "--at", "1", "--platform", "tiktok"]),
    ("--at with --style and --on-silent", ["@tone.wav", "-o", "OUT.png", "--at", "1", "--style", "spectrum", "--on-silent", "fail"]),
    ("--at with --fps and --opacity", ["@tone.wav", "-o", "OUT.png", "--at", "1", "--fps", "30", "--opacity", "0.5"]),
]


# interlaced and non-square deliveries, clips shorter than cropdetect's footage, a report's pack
# guidance and unknown platform, and what silence says when nothing would be kept
ANALYSIS_CASES["check"] += [
    ("an interlaced delivery", ["@interlaced.mp4", "--platform", "youtube"]),
    ("--compare non-square with its square copy", ["@sar.mp4", "--platform", "youtube", "--compare", "@sarsq.mp4"]),
]
ANALYSIS_CASES["cropdetect"] += [("a clip shorter than the footage", ["@short.mp4"]),
                                 ("a two-second clip", ["@full.mp4"]), ("--motion-centre on a short clip", ["@full.mp4", "--motion-centre"])]
ANALYSIS_CASES["report"] += [
    ("--pack a pass with guidance", ["--pack", "p.md", "WRITE:p.md=| platform | file | size | duration | check |\n|---|---|---|---|---|\n"
                                     "| x | y | z | w | pass (upload-limit guidance: big) |\n| x | y | z | w | passed |\n"]),
    ("--platform unknown", ["--after", "full.mp4", "@full.mp4", "--platform", "youtub"]),
    ("--platform nothing near", ["--after", "full.mp4", "@full.mp4", "--platform", "zzz"]),
]
SILENCE_CASES += [
    ("nothing kept, all under --threshold", ["@tone.wav", "-o", "OUT.wav", "--threshold", "-5"]),
    ("nothing kept, a silent track", ["@silence.wav", "-o", "OUT.wav"]),
    ("nothing kept, pieces under --min-keep", ["@pauses.wav", "-o", "OUT.wav", "--min-keep", "100"]),
]


def compare_analysis_tool(tool, before, program, work: Path, fx: Path, twice: bool, only: str = ""):
    common = {"verify": [], "report": ANALYSIS_PATH_CASES}.get(tool, ANALYSIS_COMMON + ANALYSIS_PATH_CASES)  # their own cases
    later = [(" ".join(argv), argv) for argv in ANALYSIS_LATER[tool]]
    cases = sample([c for c in common + ANALYSIS_CASES[tool] + later if only in c[0]])

    def one(case):
        i, (name, argv) = case
        asked = changes.call(tool, argv)
        results = {}
        for side, base in (("old", [str(before)]), ("new", [str(before if twice else program)])):
            o = run_analysis_case(base, asked, work / f"{tool}_{i:02d}_{side}", fx, _mask_times if tool == "verify" else None)
            results[side] = changes.alike(o)
        same = results["old"] == results["new"]
        if not same and changes.meant(tool, name):
            return True, False, [f"meant  {tool} {name}"]
        out = [f"{'same' if same else 'DIFF'}  {tool} {name}"]
        if not same:
            import difflib
            a = json.dumps(results["old"], indent=1, sort_keys=True).splitlines()
            b = json.dumps(results["new"], indent=1, sort_keys=True).splitlines()
            for line in list(difflib.unified_diff(a, b, "old", "new", lineterm=""))[2:60]:
                out.append("      " + line[:300])
        return True, not same, out
    return tally(one, cases)


# --every N: a sample, each Nth case of a tool, for a system whose full run is too long for CI
EVERY = 1


# Cases at the same time, each in its own folder
JOBS = 1


def tally(one, cases):
    """How many cases there are and how many differ; what each has to say is printed in their order."""
    count = failures = 0
    with ThreadPoolExecutor(JOBS) as pool:
        for counts, wrong, out in pool.map(one, enumerate(cases)):
            count, failures = count + counts, failures + wrong
            for line in out:
                print(line)
    return count, failures


def sample(cases):
    return [c for i, c in enumerate(cases) if i % EVERY == 0 or c[0].startswith("path: ")]


EXE = ".exe" if os.name == "nt" else ""


def named_tools(rs: Path, into: Path) -> Path:
    """The one program under each tool's name, as a link to it: what a caller of `cut` alone has.
    All of them: a batch or a project calls tools that are not the one being compared."""
    program = rs / ("ffmpeg-skill" + EXE)
    if not program.is_file():
        sys.exit(f"not found: {program}")
    into.mkdir()
    for t in ["probe", *WRITE_TOOLS, *ANALYSIS_TOOLS]:
        name = into / (t + EXE)
        try:
            os.symlink(program, name)
        except OSError:  # Windows lets only some accounts make one
            os.link(program, name)
    return into


# How long each tool's cases took (2026-12-24, three tools at a time on four cores), in minutes: to share them out
MINUTES = {"cut": 30, "join": 16, "graphics": 14, "overlay": 13, "caption": 13, "silence": 10, "color": 9, "audio": 7, "waveform": 6, "broll": 5,
           "straighten": 5, "loop": 5, "loudness": 5, "reverse": 5}


def shard(tools, i, n):
    """The Ith of N parts, the longest tools dealt out first, each to the part that is the shortest so far."""
    parts = [[0, []] for _ in range(n)]
    for t in sorted(tools, key=lambda t: -MINUTES.get(t, 3)):
        part = min(parts, key=lambda p: p[0])
        part[0] += MINUTES.get(t, 3)
        part[1].append(t)
    return parts[i - 1][1]


def main() -> int:
    global EVERY, JOBS
    sys.stdout.reconfigure(encoding="utf-8", errors="replace", line_buffering=True)
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--before", required=True, help="the folder with the version that is out (.github/scripts/out.py fetches it)")
    ap.add_argument("--now", required=True, help="the folder with the built program (target/release)")
    ap.add_argument("--tool", choices=["probe", *WRITE_TOOLS, *ANALYSIS_TOOLS, "all"], default="all")
    ap.add_argument("--only", default="", help="run only the writing tools' cases whose name contains this text")
    ap.add_argument("--every", type=int, default=1, help="run only every Nth case of each writing and analysis tool")
    ap.add_argument("--jobs", type=int, default=os.cpu_count() or 1, help="cases at the same time (default: one for each processor)")
    ap.add_argument("--shard", metavar="I/N", help="with every tool: only the Ith of N parts of about the same length, I from 1")
    ap.add_argument("--twice", action="store_true",
                    help="run the version that is out on both sides: shows that the comparison itself is steady "
                         "(x264, x265 and the masks)")
    args = ap.parse_args()
    EVERY, JOBS = args.every, args.jobs
    rs = Path(args.now).resolve()
    tools = ["probe", *WRITE_TOOLS, *ANALYSIS_TOOLS] if args.tool == "all" else [args.tool]
    if args.shard:
        i, n = map(int, args.shard.split("/"))
        tools = shard(tools, i, n)
        print("tools:", *tools)
    work = Path(tempfile.mkdtemp(prefix="ffskill-compare-")).resolve()  # as the tools say it: no RUNNER~1
    rs = named_tools(rs, work / "new")
    before = named_tools(Path(args.before).resolve(), work / "old")
    changes.read_meant(Path(args.before) / ("ffmpeg-skill" + EXE))
    total, failures = 0, 0
    if "probe" in tools:
        n, f = compare_probe(before / ("probe" + EXE), rs / ("probe" + EXE), work, args.twice)
        total, failures = total + n, failures + f
    writing = [t for t in tools if t in WRITE_TOOLS]
    if writing:
        fx = work / "fixtures"
        if set(writing) - {"render", "batch"}:
            make_write_fixtures(fx)
        for t in writing:
            n, f = compare_write_tool(t, before / (t + EXE), rs / (t + EXE),
                                      work, fx, args.twice, args.only)
            print(f"  {t}: {n - f} of {n} cases agree")
            total, failures = total + n, failures + f
    analysis = [t for t in tools if t in ANALYSIS_TOOLS]
    if analysis:
        afx = work / "analysis_fixtures"
        make_analysis_fixtures(afx)
        for t in analysis:
            n, f = compare_analysis_tool(t, before / (t + EXE), rs / (t + EXE),
                                         work, afx, args.twice, args.only)
            print(f"  {t}: {n - f} of {n} cases agree")
            total, failures = total + n, failures + f
    shutil.rmtree(work, ignore_errors=True)
    for line, call in changes.OF_PYTHON.items():
        print(f"PYTHON {line!r}\n       ... {call}")
    print(f"\n{total - failures} of {total} cases agree")
    if changes.MET:
        print(f"{len(changes.MET)} of them differ as tests/meant.txt says: {', '.join(changes.MET)}")
    if SECOND_RUNS:
        print(f"{len(SECOND_RUNS)} of them on a second run, since the first differed in:")
        for run in SECOND_RUNS:
            print(f"      {run}")
    return 1 if failures or changes.OF_PYTHON else 0


if __name__ == "__main__":
    sys.exit(main())
