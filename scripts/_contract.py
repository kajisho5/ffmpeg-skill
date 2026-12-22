#!/usr/bin/env python3
"""Machine-readable execution contract for ffmpeg-skill (internal module, not a tool).

    python3 scripts/_contract.py --json              # the contract, with detected capabilities
    python3 scripts/_contract.py --json --static     # same, without environment detection
    python3 scripts/_contract.py --json --tool cut   # only cut under `tools` (repeatable)
    python3 scripts/_contract.py doctor [--json]     # which required capabilities this machine has
    ffmpeg-skill contract --json                     # the same through the npm entry point

The contract describes every public tool in scripts/ (one ToolSpec per script that does
not start with "_"): what it needs, what it takes, what it writes, how to verify the
result, and whether an agent can plan it with --dry-run. Input schemas are generated
from each script's argparse parser, so the CLI stays the single source of truth; the
per-tool facts that cannot be read from a parser (role, verification policy, required
ffmpeg components) live in TOOL_META below and are checked against the scripts by
tests/test_contract.py.

The contract has its own version (CONTRACT_VERSION) that only changes when the shape of
this document changes; the skill version comes from package.json.
"""
import argparse
import functools
import importlib.metadata
import importlib.util
import json
import os
import platform
import re
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any, Dict, List, Optional

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
SKILL_ID = "ffmpeg-skill"
CONTRACT_VERSION = "2.0"
# `doctor`'s own introspection calls (-filters/-encoders/-bsfs/-version) are meant to be fast,
# bounded, non-media operations; a hang here would silently freeze the one tool meant to report
# whether the machine is broken. Media-processing scripts (cut, fit, ...) are NOT bounded this
# way -- a legitimate --accurate re-encode of a long file can take a long time, so no timeout is
# applied there (see README, "Development").
_DETECT_TIMEOUT = 10

ROLES = {
    "analysis": "reads media and reports measurements; writes no media",
    "analysis_and_execution": "measures by default or with a flag, and can also write a transformed artifact",
    "execution": "writes a new media artifact from the input(s); the input is never modified",
    "verification": "checks or shows an artifact (probe numbers, compliance rows, contact sheets); writes no media",
}

# Facts that are not derivable from the argparse parsers. Capability names:
#   ffmpeg / ffprobe            the binaries on PATH
#   encoder:<name>              `ffmpeg -encoders`
#   decoder:<name>              `ffmpeg -decoders`
#   filter:<name>               `ffmpeg -filters`
#   bsf:<name>                  `ffmpeg -bsfs`
#   external:whisper            a local whisper engine (whisper.cpp / faster-whisper / openai-whisper)
#   external:parakeet           a local Parakeet engine (parakeet-mlx, or parakeet-cli with a .gguf model);
#                               English. Either external engine satisfies --transcribe.
# "optional" entries name the flag or condition under which the capability is needed.
FF = ["ffmpeg", "ffprobe"]
X264 = "encoder:libx264"
X265 = "encoder:libx265"
# --codec (1.8, every tool that re-encodes): the encoder the flag names, on top of the tool's own list
CODEC_CAPS = [{"capability": X265, "when": "--codec hevc"},
              {"capability": "encoder:libsvtav1", "when": "--codec av1 (libaom-av1 is the fallback)"},
              {"capability": "encoder:prores_ks", "when": "--codec prores"}]
AAC = "encoder:aac"
HDR_X265 = {"capability": X265, "when": "the source is HDR (kept as HEVC Main10)"}
AUDIO_OUT = [
    {"capability": "encoder:libmp3lame", "when": "output extension is .mp3"},
    {"capability": "encoder:libopus", "when": "output extension is .opus"},
    {"capability": "encoder:libvorbis", "when": "output extension is .ogg"},
    {"capability": "encoder:flac", "when": "encoding audio for a .flac or .mka output"},
]

TOOL_META: Dict[str, Dict[str, Any]] = {
    "probe": dict(role="analysis", inputs=["media (video or audio, any container ffprobe reads)"], outputs=["measurement JSON on stdout (no file)"],
                  required=["ffprobe"], optional=[{"capability": "ffmpeg", "when": "--analyze"}, {"capability": "filter:signalstats", "when": "--analyze"}],
                  video_required=False, audio_only=True, visual=False, verify=[], produces_artifact=False, idempotency="bit_exact", deterministic=True),
    "cut": dict(role="execution", inputs=["video or audio asset"], outputs=["cut video/audio artifact (same container family, or audio extracted when -o has an audio extension)"],
                required=FF, optional=[{"capability": X264, "when": "re-encode: --accurate, VFR source, or a keyframe farther than --tolerance; --smart (the partial GOPs at the cut points)"},
                                       {"capability": "bsf:filter_units", "when": "--smart"}, {"capability": "bsf:h264_mp4toannexb", "when": "--smart"},
                                       dict(HDR_X265, when=HDR_X265["when"] + "; on an SDR HEVC source (the default since 3.0.0; --no-keep-hevc uses x264)"), {"capability": AAC, "when": "re-encode of a video container"}] + AUDIO_OUT,
                video_required=False, audio_only=True, visual=False, verify=["probe"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "fit": dict(role="execution", inputs=["video asset"], outputs=["video artifact at the requested duration / aspect / fps"],
                required=FF + [X264, AAC], optional=[HDR_X265, {"capability": "filter:minterpolate", "when": "--smooth interpolate"},
                                                     {"capability": "filter:boxblur", "when": "--pad-fill blur or --fit blur"},
                                                     {"capability": "filter:eq", "when": "--fit blur (the background copy is dimmed)"}],
                video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "crop": dict(role="execution", inputs=["video asset"], outputs=["video artifact cropped to the given pixel rectangle"],
                 required=FF + [X264, AAC], optional=[HDR_X265],
                 video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "deinterlace": dict(role="execution", inputs=["video asset"], outputs=["deinterlaced (progressive) video artifact"],
                        required=FF + [X264, AAC, "filter:yadif"], optional=[HDR_X265],
                        video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "denoise": dict(role="execution", inputs=["video asset"], outputs=["denoised video artifact"],
                    required=FF + [X264, AAC, "filter:hqdn3d"], optional=[HDR_X265],
                    video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "cropdetect": dict(role="analysis", inputs=["video asset"], outputs=["detected crop rectangle JSON on stdout (no file)"],
                       required=FF + ["filter:cropdetect"], optional=[],
                       video_required=True, audio_only=False, visual=False, verify=[], produces_artifact=False, idempotency="environment_dependent", deterministic=False),
    "redact": dict(role="execution", inputs=["video asset"], outputs=["video artifact with the given pixel rectangle blurred, pixelated, or interpolated away (--mode delogo)"],
                   required=FF + [X264, AAC, "filter:boxblur"],
                   optional=[HDR_X265, {"capability": "filter:delogo", "when": "--mode delogo"}],
                   video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "waveform": dict(role="execution", inputs=["audio or video asset (audio track only)"], outputs=["waveform or spectrum video, or waveform PNGs at supplied times"],
                     required=FF + [X264, AAC, "filter:showwaves"], optional=[{"capability": "filter:showspectrum", "when": "--style spectrum"},
                                                                                {"capability": "filter:showwavespic", "when": "--at"},
                                                                                {"capability": "filter:drawtext", "when": "--title (graphics.py draws it) or --at"},
                                                                                {"capability": "filter:subtitles", "when": "--srt (caption.py burns it)"}, {"capability": "filter:ass", "when": "--srt contains a complex script (caption.py burns it)"}],
                     video_required=False, audio_only=True, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "sphere": dict(role="execution", inputs=["360/spherical video asset"], outputs=["flat rectilinear video artifact of the chosen viewport"],
                    required=FF + [X264, AAC, "filter:v360"], optional=[HDR_X265],
                    video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "grid": dict(role="execution", inputs=["cols*rows video assets, filled left-to-right top-to-bottom"], outputs=["composited grid video artifact"],
                 required=FF + [X264, "filter:xstack"], optional=[{"capability": "filter:drawtext", "when": "--label auto (the default; without drawtext the cells are not labelled, fallback grid_no_drawtext)"}, {"capability": AAC, "when": "--audio-from"}],
                 video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "straighten": dict(role="execution", inputs=["video asset"], outputs=["video artifact rotated by the given angle (horizon correction)"],
                       required=FF + [X264, AAC, "filter:rotate"], optional=[HDR_X265],
                       video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "freeze": dict(role="execution", inputs=["video asset"], outputs=["video artifact with a frame held for the given duration"],
                   required=FF + [X264, AAC, "filter:tpad"], optional=[HDR_X265],
                   video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "pad": dict(role="execution", inputs=["video asset"], outputs=["video artifact with black/silent padding added at the start/end"],
                required=FF + [X264, AAC, "filter:tpad"], optional=[HDR_X265],
                video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "speedramp": dict(role="execution", inputs=["video asset"], outputs=["video artifact with a stepped speed ramp applied across segments"],
                      required=FF + [X264, AAC], optional=[HDR_X265],
                      video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "broll": dict(role="execution", inputs=["A-roll video asset", "one or more B-roll video assets (--insert)"], outputs=["video artifact of exactly the A-roll's length with the B-roll shown during each cutaway window"],
                  required=FF + [X264, AAC, "filter:overlay", "filter:amix"], optional=[HDR_X265],
                  video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "metadata": dict(role="execution", inputs=["video or audio asset", "chapters text file (--chapters)"], outputs=["the same streams, stream-copied, with chapter markers and/or title/artist/comment tags written", "proposed chapter list and YouTube description block (--auto-chapters --chapters-out/--description-out)"],
                     required=FF, optional=[{"capability": "filter:silencedetect", "when": "--auto-chapters"},
                                            {"capability": "filter:scdet", "when": "--auto-chapters --from scenes|both"}],
                     video_required=False, audio_only=True, visual=False, verify=["probe"], produces_artifact=True, idempotency="bit_exact", deterministic=True),
    "loop": dict(role="execution", inputs=["video asset"], outputs=["video artifact repeated to the requested count or duration (--boomerang: played forward then backward, silent)"],
                 required=FF + [X264, AAC], optional=[HDR_X265, {"capability": "filter:reverse", "when": "--boomerang"}, {"capability": "filter:loop", "when": "--boomerang"}, {"capability": "filter:xfade", "when": "--crossfade"}, {"capability": "encoder:ffv1", "when": "--crossfade"}, {"capability": "encoder:flac", "when": "--crossfade"}],
                 video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "insert": dict(role="execution", inputs=["still image"], outputs=["silent video artifact of the requested duration / frame size / fps"],
                   required=FF + [X264], optional=[{"capability": "filter:zoompan", "when": "--zoom / --pan"}],
                   video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "background": dict(role="execution", inputs=[], outputs=["generated solid-colour or gradient video artifact", "transparent canvas in an alpha line (--transparent)"],
                        required=FF + [X264], optional=[{"capability": "filter:gradients", "when": "--gradient"}],
                        video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="bit_exact", deterministic=True),
    "reverse": dict(role="execution", inputs=["video asset"], outputs=["reversed video artifact"],
                    required=FF + [X264, "filter:reverse"], optional=[HDR_X265, {"capability": "filter:areverse", "when": "the input has audio and --no-audio is not given"}, {"capability": AAC, "when": "the input has audio and --no-audio is not given"}],
                    video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "stabilize": dict(role="execution", inputs=["video asset"], outputs=["motion-stabilised video artifact"],
                       required=FF + [X264, "filter:vidstabdetect", "filter:vidstabtransform"], optional=[HDR_X265, {"capability": AAC, "when": "the input has audio"}],
                       video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "sequence": dict(role="execution", inputs=["a directory of numbered/globbed still images"], outputs=["video artifact built from the frame sequence"],
                      required=FF + [X264], optional=[],
                      video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "caption": dict(role="execution", inputs=["video asset", "SRT/ASS file or timed text (--text)"], outputs=["video artifact with burnt-in captions (--mode burn)", "video artifact with one or several language-tagged soft subtitle streams (--mode mux, --srt file:lang repeated)", "generated .srt / .ass sidecar"],
                    required=FF + [X264, AAC, "filter:subtitles"], optional=[{"capability": "filter:ass", "when": "--ass, --animate, --karaoke, or a complex script"}, HDR_X265, {"capability": "external:whisper", "when": "--transcribe"}, {"capability": "external:parakeet", "when": "--transcribe (English; either engine family satisfies it)"},
                                            {"capability": "encoder:mov_text", "when": "--mode mux with a .mp4/.m4v/.mov output"}, {"capability": "encoder:webvtt", "when": "--mode mux with a .webm output"}, {"capability": "encoder:srt", "when": "--mode mux with a .mkv output"}],
                    video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "overlay": dict(role="execution", inputs=["video asset", "image (--image / --logo), text (--text), or a second video (--video) to composite"], outputs=["video artifact with the overlay composited"],
                    required=FF + [X264, AAC], optional=[{"capability": "filter:drawtext", "when": "--text"}, {"capability": "filter:chromakey", "when": "--chromakey"}, HDR_X265],
                    video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "graphics": dict(role="execution", inputs=["video asset"], outputs=["video artifact with the drawn template"],
                     required=FF + [X264, AAC, "filter:drawtext"],
                     optional=[HDR_X265, {"capability": "filter:ass", "when": "--text-render ass, a script drawtext cannot shape, or emoji drawn through libass or as PNGs"}],
                     video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "sync": dict(role="analysis_and_execution", inputs=["reference recording (video or audio)", "second recording (video or audio)"], outputs=["offset / drift JSON on stdout", "aligned artifact with --replace-audio / --trim-second / --fix-drift -o"],
                 required=FF, optional=[{"capability": AAC, "when": "writing a video container"}] + AUDIO_OUT,
                 video_required=False, audio_only=True, visual=False, verify=["probe"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "multicam": dict(role="execution", inputs=["reference camera", "other cameras / recorders"], outputs=["switched multicam video artifact"],
                     required=FF + [X264, AAC], optional=[HDR_X265],
                     video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "audio": dict(role="execution", inputs=["video or audio asset", "music bed (--music) or replacement track (--replace)", "effects/atmos track (--effects)"], outputs=["artifact with the processed audio (video stream-copied, or dropped when -o has an audio extension)"],
                  required=FF, optional=[{"capability": "filter:afftdn", "when": "--denoise / --voice"}, {"capability": "filter:sidechaingate", "when": "--duck"}, {"capability": "filter:dcshift", "when": "--duck"},
                                        {"capability": "filter:acompressor", "when": "--compress / --voice"}, {"capability": "filter:alimiter", "when": "--limit / --voice strong"}, {"capability": "filter:agate", "when": "--gate"},
                                        {"capability": "filter:deesser", "when": "--voice medium (the default) / --voice strong"},
                                        {"capability": "filter:extrastereo", "when": "--stereo-widen"},
                                        {"capability": "filter:atempo", "when": "--tempo"},
                                        {"capability": "filter:pan", "when": "--pan / --music-pan / --effects-pan"},
                                        {"capability": AAC, "when": "output extension isn't .wav/.aif/.aiff/.caf/.mp3/.opus/.ogg/.flac/.mka (audio_codec_for()'s default)"}] + AUDIO_OUT,
                  video_required=False, audio_only=True, visual=False, verify=["probe"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "loudness": dict(role="analysis_and_execution", inputs=["video or audio asset"], outputs=["loudness measurement JSON (--measure-only)", "normalised artifact (video copied when the output keeps picture, audio extracted for an audio-only extension)"],
                     required=FF + ["filter:loudnorm"], optional=[{"capability": "filter:biquad", "when": "--bands or --stereo-width"}, {"capability": "filter:astats", "when": "--bands or --stereo-width"}, {"capability": "filter:ametadata", "when": "--bands or --stereo-width"}, {"capability": "filter:asetnsamples", "when": "--bands or --stereo-width"}, {"capability": AAC, "when": "output extension isn't .wav/.aif/.aiff/.caf/.mp3/.opus/.ogg/.flac/.mka (audio_codec_for()'s default)"}] + AUDIO_OUT,
                     video_required=False, audio_only=True, visual=False, verify=["probe", "check"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "silence": dict(role="analysis_and_execution", inputs=["video or audio asset"], outputs=["silence list JSON (--list)", "artifact with silences removed", "EDL text (--edl)", "pacing-profile@1 (--extract-profile)", "pacing-cut-plan@1 and verified MKV master or MP4 delivery (--profile)"],
                    required=FF + ["filter:silencedetect"], optional=[{"capability": "encoder:ffv1", "when": "--profile renders a master"},
                                                                    {"capability": "bsf:setts", "when": "--profile preserves the kept final frame duration"},
                                                                    {"capability": "filter:scdet", "when": "--extract-profile on video"},
                                                                    {"capability": "filter:loudnorm", "when": "--extract-profile"},
                                                                    {"capability": X264, "when": "editing an ordinary video or encoding a pacing MP4 delivery"}, HDR_X265, {"capability": AAC, "when": "removing silences from a video"},
                                                                    {"capability": "external:whisper", "when": "--transcribe (with --filler or a sentence flag)"},
                                                                    {"capability": "external:parakeet", "when": "--transcribe (with --filler or a sentence flag; English; either engine family satisfies it)"}] + AUDIO_OUT,
                    video_required=False, audio_only=True, visual=False, verify=["probe"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "join": dict(role="execution", inputs=["two or more video assets, or two or more audio-only assets"], outputs=["concatenated video artifact", "concatenated audio artifact (audio-only inputs, audio output extension)"],
                 required=FF + ["filter:xfade", "filter:acrossfade"],
                 optional=[{"capability": X264, "when": "joining video inputs"}, {"capability": AAC, "when": "joining video inputs, or an audio-only join whose output extension isn't .wav/.aif/.aiff/.caf/.mp3/.opus/.ogg/.flac/.mka"}, HDR_X265] + AUDIO_OUT,
                 video_required=False, audio_only=True, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "color": dict(role="execution", inputs=["video asset", ".cube LUT (--lut)"], outputs=["video artifact with converted colour"],
                  required=FF, optional=[{"capability": X264, "when": "--to-sdr / --lut / --correct"}, {"capability": "filter:zscale", "when": "--to-sdr"}, {"capability": "filter:tonemap", "when": "--to-sdr"},
                                         {"capability": "filter:lut3d", "when": "--lut"}, {"capability": "filter:lutyuv", "when": "--legalize"}, {"capability": "filter:signalstats", "when": "--legalize (the measurement of the written file)"}, {"capability": "bsf:filter_units", "when": "--strip-dovi"}, {"capability": "bsf:h264_metadata", "when": "--retag on H.264 (without it the video is re-encoded)"},
                                         {"capability": "bsf:hevc_metadata", "when": "--retag on HEVC (without it the video is re-encoded)"},
                                         {"capability": "bsf:mpeg2_metadata", "when": "--retag on MPEG-2 (without it the video is re-encoded)"}, {"capability": "bsf:av1_metadata", "when": "--retag on AV1 (without it the video is re-encoded)"},
                                         {"capability": "bsf:vp9_metadata", "when": "--retag on VP9 (without it the video is re-encoded)"}, {"capability": X265, "when": "--lut on an HDR source"}, {"capability": AAC, "when": "re-encode"},
                                         {"capability": "filter:exposure", "when": "--correct"}, {"capability": "filter:eq", "when": "--correct"},
                                         {"capability": "filter:colorbalance", "when": "--correct"}, {"capability": "filter:colortemperature", "when": "--correct"},
                                         {"capability": "filter:colorlevels", "when": "--correct with any --levels-*"}, {"capability": "filter:curves", "when": "--correct --curves"}],
                  video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "proxy": dict(role="execution", inputs=["video asset"], outputs=["low-resolution, low-bitrate proxy artifact for downstream analysis, preview or editing decisions"],
                  required=FF + [X264, AAC], optional=[HDR_X265],
                  video_required=True, audio_only=False, visual=True, verify=["probe", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "export": dict(role="execution", inputs=["video asset"], outputs=["delivery artifact in the preset's format"],
                   required=FF, optional=[{"capability": X264, "when": "preset youtube / youtube4k / reels / x"}, {"capability": AAC, "when": "preset youtube / youtube4k / reels / x / h265 (prores and dnxhr-* use pcm_s16le, copy stream-copies, gif has no audio)"},
                                          {"capability": X265, "when": "preset h265 / youtube-hdr"}, {"capability": "encoder:libsvtav1", "when": "preset youtube-av1 (libaom-av1 is the fallback)"}, {"capability": "encoder:prores_ks", "when": "preset prores"}, {"capability": "encoder:dnxhd", "when": "preset dnxhr-lb / dnxhr-sq / dnxhr-hq / dnxhr-hqx / dnxhr-444"}, {"capability": "encoder:prores_ks", "when": "preset prores4444 / prores4444xq / key-fill"}, {"capability": "encoder:qtrle", "when": "preset qtrle"}, {"capability": "encoder:libvpx-vp9", "when": "preset vp9-alpha"}, {"capability": "encoder:hap", "when": "preset hap-alpha (an ffmpeg built with snappy)"}, {"capability": "filter:alphaextract", "when": "an alpha preset (the alpha is read back)"},
                                          {"capability": "filter:palettegen", "when": "preset gif"}, {"capability": "encoder:gif", "when": "preset gif"}, {"capability": "filter:boxblur", "when": "--pad-fill blur"},
                                          {"capability": "filter:loudnorm", "when": "preset youtube / youtube4k / reels / x with audio: the written file is measured against the platform's loudness target (result `loudness`)"}],
                   video_required=True, audio_only=False, visual=False, verify=["probe", "check"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "check": dict(role="verification", inputs=["media artifact"], outputs=["compliance rows JSON on stdout (no file)"],
                  required=["ffprobe"], optional=[{"capability": "ffmpeg", "when": "loudness rows (default); the audio row's volumedetect silence test when loudness is skipped"}, {"capability": "filter:loudnorm", "when": "loudness rows (default)"},
                                                  {"capability": "filter:blackdetect", "when": "--content (black row)"}, {"capability": "filter:freezedetect", "when": "--content (frozen row)"},
                                                  {"capability": "filter:silencedetect", "when": "--content (silence row)"},
                                                  {"capability": "filter:signalstats", "when": "--levels (legal levels row)"}, {"capability": "filter:lutyuv", "when": "--levels (legal levels row)"},
                                                  {"capability": "filter:blend", "when": "--expect-changed (change_scope row)"},
                                                  {"capability": "filter:astats", "when": "--expect-audio-changed (audio_change_scope row)"}, {"capability": "filter:amerge", "when": "--expect-audio-changed (audio_change_scope row)"}],
                  video_required=False, audio_only=True, visual=False, verify=[], produces_artifact=False, idempotency="bit_exact", deterministic=True),
    "scenes": dict(role="analysis", inputs=["video asset", "audio asset (after 3.2.0: one scene; --beats, --audio-peaks, --speech, --highlights; --sheet and --shots need a picture)"], outputs=["scene / audio-peak / highlight JSON on stdout", "EDL text (--edl)", "per-scene contact sheet PNG (--sheet)"],
                   required=FF + ["filter:scdet"], optional=[{"capability": "filter:drawtext", "when": "--sheet"}, {"capability": "filter:tile", "when": "--sheet"},
                                                            {"capability": "ffmpeg", "when": "--beats (one audio decode for the onset pass)"}],
                   video_required=False, audio_only=True, visual=False, verify=[], produces_artifact=True, idempotency="bit_exact", deterministic=True),
    "look": dict(role="verification", inputs=["video artifact"], outputs=["PNG contact sheet / frames / side-by-side"],
                 required=FF + ["filter:tile"], optional=[{"capability": "filter:drawtext", "when": "timecode stamps (default; without drawtext the sheet is drawn without them, fallback look_no_drawtext)"},
                                                          {"capability": "filter:drawbox", "when": "--safe NAME (the platform's occluded zones)"}, {"capability": "filter:zscale", "when": "HDR source"}, {"capability": "filter:tonemap", "when": "HDR source"}],
                 video_required=True, audio_only=False, visual=False, verify=[], produces_artifact=True, idempotency="bit_exact", deterministic=True),
    "render": dict(role="execution", inputs=["project.json (clips, transitions, captions, overlays, audio, loudness, export, check)", "media asset plus --template NAME (a shipped delivery template)"], outputs=["final video artifact", "one artifact per destination plus a pack table (--template all)", "work directory of stage outputs (--keep / --work)", "editor timeline (.fcpxml / .xml / .edl / .otio) instead of a render (--export-timeline)"],
                   required=FF, optional=[{"capability": "delegated", "when": "each stage (and each destination of --template) runs cut / join / fit / caption / graphics / overlay / audio / loudness / export / check with their capabilities"}],
                   video_required=False, audio_only=True, visual=True, verify=["probe", "check", "look"], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
    "batch": dict(role="execution", inputs=["folder of media", "batch.json recipe (steps or a render project)"], outputs=["one artifact per input file in the recipe's output_dir (none for a steps recipe, not a render project, in which no step names {out}: its rows carry written: false)", "content-hash cache"],
                  required=FF, optional=[{"capability": "delegated", "when": "each recipe step runs the named script with its capabilities"}],
                  video_required=False, audio_only=True, visual=False, verify=["probe"], produces_artifact=True, idempotency="cached", deterministic=True),
    "verify": dict(role="verification", inputs=["media files and/or folders"], outputs=["PASS/FAIL JSON per step", "Markdown report (--report)", "step outputs (--out / --keep)"],
                   required=FF, optional=[{"capability": "delegated", "when": "runs cut / fit / caption / export / loudness / color on each file"}],
                   video_required=False, audio_only=True, visual=False, verify=[], produces_artifact=True, idempotency="environment_dependent", deterministic=False),
    "report": dict(role="verification", inputs=["deliverable (--after)", "source (--before)", "commands / notes text"], outputs=["single-file HTML delivery report"],
                   required=FF + ["filter:loudnorm"], optional=[{"capability": "delegated", "when": "runs look (sheets) and check (--platform)"}],
                   video_required=False, audio_only=True, visual=False, verify=[], produces_artifact=True, idempotency="content_equivalent", deterministic=True),
}

# Dry-run behaviour a parser cannot express (measured in tests/test_contract.py with a fake ffmpeg
# on PATH). "analysis_only": ffmpeg still decodes/measures the input under --dry-run, but nothing
# is encoded and no file is written. Every other tool with the flag runs no ffmpeg at all.
DRY_RUN_ANALYSIS = {
    # #466 A193: probe was "none" with an ffprobe note while --analyze decoded with ffmpeg
    "probe": "read-only tool; --dry-run changes nothing: ffprobe still runs, and only with --analyze ffmpeg decodes the first 20 s of each video input to sample picture levels",
    "sync": "audio is decoded to find the offset; the aligned output is not written",
    "multicam": "audio is decoded to align the cameras; the switched output is not written",
    "scenes": "scene and audio-peak measurement runs; --sheet and --edl are not written; --find reads only the --words file and answers as a real run does",
    "report": "probe and loudness measurements run (and check.py, with --platform); contact sheets are not drawn under --dry-run (a report_section_dry_run skip); the HTML is not written",
    "cropdetect": "the cropdetect filter runs over the sampled windows to measure bars; this tool never writes a file regardless of --dry-run",
    "silence": "with --profile or --extract-profile, pacing measurements run without publishing any file; otherwise silencedetect runs so the reported silences and keep ranges are real; the cut output is not written. --filler --transcribe also runs the speech engine (its word timings are what the filler spans are planned on), which may download a model on first use; so does --transcribe with --sentence-min-silence or --sentence-margin-tail",
    "loudness": "the loudnorm measurement pass runs so input_i and the planned pass-2 command are real; the normalised output is not written --measure-only --bands and --stereo-width run their own decode, as a real run does",
    "check": "read-only tool; the loudness measurement (or, when it is skipped, the audio row's volumedetect) and the --content decode run under --dry-run too, so every row is present",
    "stabilize": "vidstabdetect (pass 1, into a temp file) runs; the stabilised output (pass 2) is not written",
    "metadata": "only with --auto-chapters: its silence and scene measurement decodes the input so the proposed chapters are real; otherwise no ffmpeg runs, and the tagged output is never written",
    "cut": "only with --snap beats (and no --snap-source): the audio is decoded to find the beat grid the in/out points snap to; and with --onset-search, a window of the audio around each word start is decoded so the measured onsets in word_segments are real; otherwise no ffmpeg runs, and the cut is never written",
    "render": "each stage runs as its own --dry-run, so a stage whose input exists measures it as that tool does under --dry-run (a clip's --snap beats cut, a loudness or silence pass on a source); a stage whose input an earlier stage would write is not measured (measurement_input_pending); nothing is written",
    "batch": "each recipe step runs as its own --dry-run on the item's source, so a step that measures (loudness, silence, check, a --snap beats cut, a render project's stages) measures it; an item a real run would serve from the cache is served as that run serves it (cached: true, its row as the run that stored it measured, no step planned); nothing is written",
    "overlay": "only for a multi-line --text on FFmpeg 8.0, 8.0.1 or 8.1.0: one drawtext measures each line on a generated one-frame picture (the input is not read), so the planned per-line positions are the ones a run uses; otherwise no ffmpeg runs and the composited output is never written",
}
DRY_RUN_NOTES = {
    "verify": "in the legacy footage suite the flag is accepted but the steps run and outputs are written; --profile runs a read-only source/output gate, including under --dry-run",
    "sequence": "no ffmpeg runs; ffprobe decodes every frame of the sequence once, and when that check completes a frame that does not decode as an image is refused (still_unreadable) as in a real run; when ffprobe fails on the frame list or reads back no frame, a note says the frames were not checked and the dry run completes; the video is not written",
}

# Whether a tool re-encodes each stream *when that stream is present in the input* -- not whether
# the tool touches the file at all. "always"/"never" are unconditional given that stream exists;
# "conditional" means it depends on flags or on how far a lossless attempt misses (see "note").
# Read from each script's actual encode/copy args, not from role or intent, since several tools
# (fit, caption, overlay, graphics, color, join, multicam, silence) always transcode audio to AAC
# alongside a video filter even though the audio itself is untouched content -- there is no
# "-c:a copy while re-encoding video" path in this codebase, so a soft-subtitle-style passthrough
# of the original audio codec never happens on those tools.
REENCODE_META: Dict[str, Dict[str, str]] = {
    "probe":     dict(video="never", audio="never", note="analysis only, no artifact"),
    "cut":       dict(video="conditional", audio="conditional", note="lossless -c copy preferred; --smart copies the whole GOPs inside a cut and re-encodes the partial ones at its ends; re-encodes on --accurate, --codec, a VFR source (--vfr-guard), a keyframe snap past --tolerance, or a --segments join the parts cannot stream-copy (see cut.py --json: mode, reencode_reason, keyframe_snapped)"),
    "fit":       dict(video="always", audio="always", note="always re-encodes to AAC when audio is present, even if only --fps or --aspect was asked for"),
    "crop":      dict(video="always", audio="always", note="the crop filter always forces a re-encode of both streams"),
    "deinterlace": dict(video="always", audio="always", note="the yadif filter always forces a re-encode of the video stream; audio is re-encoded to AAC when present"),
    "denoise":   dict(video="always", audio="always", note="the hqdn3d filter always forces a re-encode of the video stream; audio is re-encoded to AAC when present"),
    "cropdetect": dict(video="never", audio="never", note="analysis only, no artifact"),
    "redact":    dict(video="always", audio="always", note="the boxblur, pixelate or delogo graph always forces a re-encode of the video stream; audio is re-encoded to AAC when present"),
    "waveform":  dict(video="always", audio="conditional", note="a visualization clip is always encoded fresh, and the source audio re-encoded to AAC in it; --at writes waveform PNGs and no audio at all"),
    "sphere":   dict(video="always", audio="always", note="the v360 filter always forces a re-encode of the video stream; audio is passed through to AAC unchanged"),
    "straighten": dict(video="always", audio="always", note="the rotate filter always forces a re-encode of the video stream; audio is re-encoded to AAC when present"),
    "grid":      dict(video="always", audio="conditional", note="the xstack composite always forces a re-encode of the video stream; there is no audio at all unless --audio-from picks one input's track, which is then re-encoded to AAC"),
    "freeze":   dict(video="always", audio="always", note="the tpad/concat filter graph always forces a re-encode of the video stream; audio is re-encoded to AAC when present"),
    "pad":      dict(video="always", audio="always", note="the tpad filter always forces a re-encode of the video stream; audio is re-encoded to AAC when present"),
    "speedramp": dict(video="always", audio="always", note="setpts/atempo per segment always forces a re-encode of both streams"),
    "broll":    dict(video="always", audio="conditional", note="the overlay graph always re-encodes the video stream; A's audio is stream-copied under --audio a and re-encoded to AAC under --audio b/mix"),
    "metadata": dict(video="never", audio="never", note="-c copy on every stream; only the container's chapters and tags change -- --auto-chapters decodes to measure, but still writes with -c copy"),
    "loop":     dict(video="always", audio="conditional", note="the repeats (the concat demuxer, the file listed once per repeat) always re-encode both streams; the audio codec is always AAC when present. --crossfade first writes one repeat losslessly (FFV1 + FLAC, a temporary file) and repeats that, so the output still has one lossy encode. --boomerang re-encodes the video through reverse/loop filters and drops the audio"),
    "insert":    dict(video="always", audio="never", note="always encodes a fresh silent clip from the still image; there is no audio stream to touch"),
    "background": dict(video="always", audio="never", note="always encodes a fresh generated clip; there is no input to copy from"),
    "reverse":   dict(video="always", audio="conditional", note="video always re-encodes (reverse buffers and re-emits every frame); audio re-encodes to AAC when present and not dropped by --no-audio"),
    "stabilize": dict(video="always", audio="conditional", note="video always re-encodes (two-pass vidstab); audio is re-encoded to AAC when present, never touched by the stabilization filters themselves"),
    "sequence":  dict(video="always", audio="never", note="always encodes a fresh clip from the frame sequence; there is no audio stream"),
    "caption":   dict(video="conditional", audio="conditional", note="--mode burn (default) always re-encodes both streams to render pixels; --mode mux copies video and audio untouched and only adds a subtitle stream"),
    "overlay":   dict(video="always", audio="always"),
    "graphics":  dict(video="always", audio="always"),
    "sync":      dict(video="conditional", audio="conditional", note="video is -c:v copy only for --replace-audio (the reference picture) while that copy succeeds; --trim-second always re-encodes a video second file, since a copy would start at the keyframe before the trim point; a sound-only second file that started earlier is stream-copied"),
    "multicam":  dict(video="always", audio="always"),
    "audio":     dict(video="never", audio="always", note="video stream is always -c:v copy when present; this tool's job is the audio"),
    "loudness":  dict(video="never", audio="always"),
    "silence":   dict(video="always", audio="always", note="removing gaps requires cutting on non-keyframe boundaries"),
    "join":      dict(video="conditional", audio="conditional", note="--copy --transition none is -c copy of the first video and audio stream (clips with matching parameters only); every other join re-encodes both"),
    "color":     dict(video="conditional", audio="conditional", note="--strip-dovi and --retag (when the stream copy succeeds) are -c copy of both streams; --retag falls back to re-encoding only if the copy attempt fails or ffprobe still reads the old tags on the copy (a codec with no metadata bitstream filter here); --to-sdr / --lut / --correct always re-encode both"),
    "proxy":     dict(video="always", audio="conditional", note="video is always re-encoded at proxy-grade quality; audio is re-encoded when present, dropped entirely with --no-audio or when the source has none"),
    "export":    dict(video="conditional", audio="conditional", note="--preset copy is -c:v copy -c:a copy (no re-encode); every other preset re-encodes both"),
    "check":     dict(video="never", audio="never", note="read-only, no artifact"),
    "scenes":    dict(video="never", audio="never", note="analysis only; --sheet renders a new contact-sheet PNG, not a re-encode of the source"),
    "look":      dict(video="never", audio="never", note="renders a new contact-sheet/frame PNG, not a re-encode of the source"),
    "render":    dict(video="conditional", audio="conditional", note="delegated: depends on which stages a project.json runs and how each one behaves"),
    "batch":     dict(video="conditional", audio="conditional", note="delegated: depends on which script each recipe step runs"),
    "verify":    dict(video="conditional", audio="conditional", note="delegated: runs cut/fit/caption/export/loudness/color internally as checks"),
    "report":    dict(video="never", audio="never", note="measures via look/check; produces an HTML report, not a re-encoded artifact"),
}

# what each tool's `stability` says. "beta" was read as "less reliable" (#945): it is about names
STABILITY = {
    "stable": "the tool's name, options, output keys and exit codes stay as they are for the whole of this major version",
    "beta": "an option or an output key may still be renamed or removed in a minor release, after one minor release of notice in "
            "`deprecated`; this says nothing about how well the tool works, which is tested and measured as a stable tool's is",
}

IDEMPOTENCY = {
    "bit_exact": "same inputs and flags give byte-identical output (with the CPU encoders: under --hw / $FFMPEG_SKILL_HW a "
                 "VideoToolbox or NVENC encode is content_equivalent at best)",
    "content_equivalent": "same inputs and flags give the same media content; bytes may differ between encoder builds",
    "cached": "re-runs skip inputs whose content hash and recipe are unchanged",
    "environment_dependent": "output includes timings or machine state and differs between runs",
}


# ----------------------------------------------------------------------------- parsers
class _Captured(Exception):
    def __init__(self, parser: argparse.ArgumentParser) -> None:
        self.parser = parser


def _capture_parser(script: Path) -> argparse.ArgumentParser:
    """Import the script and run main() until parse_args() to get its live parser."""
    original = argparse.ArgumentParser.parse_args, argparse.ArgumentParser.parse_intermixed_args

    def fake_parse(self: argparse.ArgumentParser, *a: Any, **k: Any) -> Any:
        raise _Captured(self)

    # a tool with a list of inputs parses them intermixed with its options (runner.add_common)
    argparse.ArgumentParser.parse_args = argparse.ArgumentParser.parse_intermixed_args = fake_parse  # type: ignore[assignment]
    sys_argv = sys.argv
    try:
        sys.argv = [str(script)]
        spec = importlib.util.spec_from_file_location("ffskill_tool_" + script.stem, script)
        module = importlib.util.module_from_spec(spec)
        assert spec.loader is not None
        spec.loader.exec_module(module)
        module.main()
    except _Captured as cap:
        return cap.parser
    finally:
        argparse.ArgumentParser.parse_args, argparse.ArgumentParser.parse_intermixed_args = original  # type: ignore[assignment]
        sys.argv = sys_argv
    raise RuntimeError(f"{script.name}: main() returned before parse_args()")


def _json_type(action: argparse.Action) -> Dict[str, Any]:
    if isinstance(action, argparse._StoreTrueAction):
        return {"type": "boolean"}
    if isinstance(action, argparse._AppendAction) or action.nargs in ("+", "*"):
        return {"type": "array", "items": {"type": "string"}}
    if action.type is int:
        return {"type": "integer"}
    if action.type is float or getattr(action.type, "json_type", None) == "number":
        return {"type": "number"}
    return {"type": "string"}


def input_schema(parser: argparse.ArgumentParser) -> Dict[str, Any]:
    props: Dict[str, Any] = {}
    required: List[str] = []
    positional: List[str] = []
    common = {"dry_run", "json", "progress", "fast", "timeout", "overwrite", "plan", "codec", "quality", "hw", "no_hw"}
    for action in parser._actions:
        if isinstance(action, argparse._HelpAction):
            continue
        prop: Dict[str, Any] = _json_type(action)
        default = action.default
        if action.help and action.help != argparse.SUPPRESS:
            prop["description"] = action.help % {"default": default} if "%(default)" in action.help else action.help
        if action.choices:
            prop["enum"] = list(action.choices)
        if default not in (None, False, argparse.SUPPRESS):
            prop["default"] = default
        if action.option_strings:
            prop["cli"] = list(action.option_strings)
            if action.required:
                required.append(action.dest)
        else:
            prop["cli"] = "positional"
            positional.append(action.dest)
            if action.nargs not in ("?", "*"):
                required.append(action.dest)
        if action.dest in common:
            prop["common"] = True
        if action.dest in props:
            # one property per dest: a second action (a store_false --no-x beside a store_true --x)
            # would replace the first, and the contract and MCP would publish only the second flag
            # under the first one's name -- an MCP `x: true` would then send --no-x
            first = props[action.dest]["cli"]
            raise RuntimeError(f"{parser.prog}: {'/'.join(action.option_strings) or action.dest} shares dest {action.dest!r} "
                               f"with {'/'.join(first) if isinstance(first, list) else 'a positional'}; give each flag its own dest")
        props[action.dest] = prop
    groups = [g for g in getattr(parser, "_mutually_exclusive_groups", []) if g._group_actions]
    schema: Dict[str, Any] = {"type": "object", "properties": props, "required": required, "positional": positional, "additionalProperties": False}
    if groups:
        schema["mutually_exclusive"] = [[a.dest for a in g._group_actions] for g in groups]
        schema["one_of_required"] = [[a.dest for a in g._group_actions] for g in groups if g.required]
    return schema


# The collector's records (docs/design-decisions.md, "Nothing happens silently"): on success and
# failure documents alike, present only when one list is not empty.
DIAGNOSTICS_SCHEMA = {
    "type": "object",
    "description": "what the run decided on its own, recorded as it happened (each also a stderr line): warnings (something went "
                   "other than asked), fallbacks (another route was taken and the run went on), skipped (a step that would "
                   "normally run did not). Each entry is {code, message, ...facts}; an entry a render.py stage reported carries "
                   "`stage`. Absent when all three are empty",
    "properties": {k: {"type": "array", "items": {"type": "object", "properties": {"code": {"type": "string"}, "message": {"type": "string"}}}}
                   for k in ("warnings", "fallbacks", "skipped")},
}

# error.reason: a stable code for why a refusal happened, beside `kind` (which says what class of
# failure it is). Every refuse() call in scripts/ names one of these (a test reads the sources).
ERROR_REASONS = {
    "step_writes_without_out": "kind input: batch.py: a recipe step names no {out} (and no -o of its own) but its --json document reports an output file, its own default output, which the next step does not read and the batch does not deliver; the batch stops at that item (later items: skipped recipe_refused). Under --dry-run nothing is written; a real run has written that one file and leaves it. details: {step, tool, file, written, files, written_files, not_started}",
    "disk_full": "kind ffmpeg: ffmpeg reported \"No space left on device\" while writing; the hint says to free space or write elsewhere; details: {}",
    "filter_missing": "kind ffmpeg: this ffmpeg build lacks a filter the command names: for a command run() is given (not a run_analysis() measurement pass), refused before ffmpeg runs, dry runs included, when the build's filter list was read and lacks it, else ffmpeg's own \"No such filter\"; render.py and waveform.py with a title or captions run their own dry run first and are refused with its document (the stage's message, details and stage) before the first stage encodes; details: {name}; the hint points at doctor",
    "input_incomplete": "kind ffmpeg: the input has no index (\"moov atom not found\") or the demuxer reports premature EOF/partial file, even with exit 0; missing media cannot be rebuilt; details: {}",
    "input_unreadable": "kind ffmpeg: ffmpeg could not read the input as media (\"Invalid data found when processing input\"); details: {}",
    "ffmpeg_unsupported": "kind missing_tool: the ffmpeg/ffprobe on PATH reports a version older than 6.1, which 3.0.0 no longer supports (5.x was deprecated in 2.14.0); details: {version, required}",
    "encode_policy": "kind input: $FFMPEG_SKILL_ENCODE (the house encoder settings, #576) refused the call before ffmpeg ran, dry runs included: an entry that does not read (details: {entry}), or, with `locked`, --codec, --quality, an x264 --preset or --hw/--no-hw given with another value than the house one, or --fast where a preset is pinned (details: {key, asked, policy})",
    "read_only_plan_refused": "--plan in a process run with FFMPEG_SKILL_READ_ONLY=1 (mcp/server.py sets it for the tools annotated readOnlyHint: probe, check, cropdetect), which must write no file; details: {plan}",
    "output_exists": "an output already exists and --overwrite was not given; details.outputs: [{path, resolved, size, mtime_ns}]",
    "output_is_input": "the output resolves to the same file as an input; details: {output, input, resolved}",
    "output_is_directory": "the output path is a directory; details: {output}",
    "media_path_is_playlist": "an input is a playlist that ffmpeg would follow to the files or URLs it names: HLS .m3u8/.m3u or an ffconcat list (by name or by its first bytes), a DASH manifest or an IMF composition playlist (by name or by the content ffmpeg's own probe looks for, whatever the file is called); the skill takes media files only; details: {path}",
    "media_path_has_line_break": "a path written into a concat list (loop.py, join.py --copy, sequence.py, multi-part cuts) contains a line break, which the concat format cannot hold: each line is a directive, so the name would add entries to the list; details: {path}",
    "still_unreadable": "an input read by an image demuxer (a .png, .jpg, ... name) has a picture stream with no frame size: the file is not an image ffmpeg can decode (a text file named .png); details: {path, format, codec}. sequence.py: a frame of the sequence that does not decode (every frame is decoded once before the encode; when that check cannot be made, a note says so and nothing is refused); details: {path (the first), frames, frames_unreadable, frames_total}",
    "input_is_directory": "an input given where a media file is read is a directory; details: {path}",
    "input_empty": "an input is an empty file (0 bytes): the trace of a recording, download or render step that wrote nothing; details: {path}",
    "input_not_media": "ffprobe could not read an input as media (a text file, a file cut short): the message carries ffprobe's own lines without their context addresses; details: {path}",
    "input_permission_denied": "an input exists or may exist but the user this runs as may not read it, or may not search a directory on the way to it (EACCES, as opposed to a path that is not there, which stays \"input not found\" with no reason); dry runs included; details: {path}",
    "media_path_not_a_file": "an input exists but is not a regular file (a FIFO or a device), which ffmpeg would block on or read as a stream; details: {path}",
    "join_copy_mismatch": "join.py --copy: a clip's streams do not match the first clip's, it hides pre-roll frames with an edit list, or its picture and sound end more than 50 ms apart, or (AAC) a copy join would put the sound more than 50 ms behind or ahead of the picture at some clip (each later clip's priming played at its seam plus the difference between each clip's sound and picture; details also aac_drift_ms, negative when ahead, and tolerance_ms); details: {clips: [{index?, path, differs}]}",
    "source_alpha_mode_needs_keep_alpha": "kind input: color.py --source-alpha-mode without --keep-alpha: the alpha is not kept, so there is no colour to divide it from",
    "audio_cut_transition": "join.py --audio-lead/--audio-lag with a transition: the J-cut or L-cut is a plain cut (--transition none)",
    "audio_cut_copy": "join.py --audio-lead/--audio-lag with --copy: picture and sound are cut at different times, which a stream copy cannot do",
    "audio_cut_both_flags": "join.py --audio-lead and --audio-lag together: a J-cut and an L-cut are two different cuts",
    "audio_cut_too_long": "join.py --audio-lead/--audio-lag under one frame of the output rate, or not shorter than a clip it takes from",
    "track_container": "audio.py --track with an output that cannot hold several named audio streams: anything but .mov, .mkv or .mp4 (a WAV, FLAC or MP3 holds one stream; FFmpeg's MXF muxer writes no track names or languages and cuts every track to the shortest); details: {output, extension}",
    "track_rebuilds_sound": "audio.py --track beside a flag that changes the sound (--voice, --gain, --gain-envelope, --music, --replace, --stereo, --sample-rate, ...): --track writes every track as it is; details: {flags}",
    "track_labels": "audio.py: more --track-name or --track-lang values than tracks (the input's own sound is track 0, then each --track); details: {flag, given, tracks}",
    "pan_range": "audio.py --pan, --music-pan or --effects-pan outside -1..1 (or not a number), or --pan-law other than -3, -4.5, -6 or 0 (#809); details: {flag, value}",
    "pan_conflict": "audio.py (#809): --pan-law with nothing to pan, --music-pan or --effects-pan with no such bed, --pan beside --mono or --stereo, or --mono beside a bed pan: a pan writes stereo and a layout flag says another; details: {flags}",
    "pan_channels": "audio.py --pan (or a bed pan) on a track of more than two channels: add --downmix, or pick one with --channel N (a bed of more than two channels is not panned); details: {source, channels}",
    "track_language": "audio.py --track-lang is not an ISO 639-2 code (three lowercase letters); details: {language}",
    "gain_envelope_invalid": "kind input: audio.py --gain-envelope / --gain-point (#808): the file is not there, not a regular file, not valid JSON or not an object with a non-empty `points` list (at most 10000), a point is not {t, gain_db} of finite numbers, `interpolation` is not linear_db, linear_amplitude or step, or a --gain-point is not T=DB; details: {path}",
    "gain_envelope_order": "kind input: audio.py --gain-envelope / --gain-point (#808): a time before 0, or not after the point before it (equal times are a jump, accepted with interpolation step only); details: {point, t}",
    "gain_envelope_range": "kind input: audio.py --gain-envelope / --gain-point (#808): a gain outside -96..24 dB, refused and never clamped; details: {point, gain_db}",
    "gain_envelope_past_end": "kind input: audio.py --gain-envelope / --gain-point (#808): a point later than the end of the media (10 ms of slack for a container's rounded length); not checked for a dry run's pending input; details: {point, t, duration}",
    "gain_envelope_conflict": "kind input: audio.py (#808): --gain-envelope together with --gain-point, or with --gain-interpolation (the file holds its own), the envelope with --tempo (which moves the clock its t is on), or --gain-envelope-target music/effects without that --music/--effects bed; details: {flags} or {target, tempo}",
    "eq_band_invalid": "kind input: audio.py --eq / --eq-file (#804): a band that is not TYPE:FREQ[:GAIN][:q=Q][:order=1|2] with TYPE peak, lowshelf, highshelf, highpass or lowpass (an unknown type or option, a missing or non-numeric frequency, a gain on a pass band or none on a peak or shelf, order on anything but a pass band, order other than 1 or 2, q beside order 1, nan or inf); details: {band}",
    "eq_out_of_range": "kind input: audio.py --eq / --eq-file (#804): a frequency outside 20 Hz..min(20 kHz, 0.45 x the sample rate the bands run at: the track's, or --sample-rate when lower), a gain outside -24..+24 dB, a Q outside 0.1..20 (not checked for order 1), or more than 31 bands; refused, never clamped; details: {band, field, value, minimum, maximum}",
    "eq_over_max_gain": "kind input: audio.py --eq-max-gain (#804): a band whose gain, in either direction, is beyond the maximum; for a curve file the requested gains and the gains applied (fitted: neighbouring bands overlap) are both held to it; details: {band, gain_db, max_gain_db}",
    "eq_grid_centre": "kind input: audio.py --eq-file (#804): a `gains_db` key that is not a centre of the file's grid (octave: 31.5 Hz..16 kHz, third_octave: ISO 266 25 Hz..20 kHz); details: {centre, grid}",
    "eq_file_invalid": "kind input: audio.py --eq-file (#804): not a regular file that is there (a path an earlier --dry-run stage will write is not refused by a dry run), over 1 MB, not JSON, or neither {grid, gains_db} nor {bands: [...]} (both given, an unknown grid, no gains, no bands); details: {path}",
    "eq_flags": "kind input: audio.py (#804): --eq with --eq-file (two ways to give one EQ), or --eq-max-gain with neither of them",
    "crop_path_invalid": "kind input: fit.py --crop-path (#803): the path file is not a regular file that is there, is over 32 MB, is not valid JSON or a detection-skill/reframe@1 / {width, height, points} document, holds no point or more than 100000, or has an entry that is not numeric t, x, y (whole pixels), a time before 0 or earlier than the entry before it (equal times are a jump); details: {path}",
    "crop_path_window": "kind input: fit.py --crop-path (#803): the window or a point is one the picture cannot take, refused before ffmpeg runs and never clamped: an odd size, x or y (4:2:0), a window outside the displayed frame at some point, a size that is not the --aspect (a side may be 1 px off for evenness), a reframe@1 `frame_size` that is not the input's displayed size, or a window of another size inside a document; details: {path, ...the numbers}",
    "fit_method_required":"fit.py --duration would retime the clip beyond 1.15x in either direction without a method or an explicit slow-motion filter; details: {factor, threshold, source_duration, target_duration}",
    "output_path_taken": "two files one run writes (a side file and the output, or two side files) resolve to the same path, so the second would replace the first; details: {output, other}",
    "output_looks_like_option": "the output starts with '-' (other than '-' for stdout), which ffmpeg would read as an option; ./name writes a file of that name; details: {output}",
    "path_outside_roots": "kind input: FFMPEG_SKILL_ROOTS is set (os.pathsep-separated absolute directories) and an input or output does not resolve, symlinks followed, under one of them; the system temp directory is always allowed, and reading the skill's own templates/; a font is not checked; an entry that is not absolute allows nothing; dry runs included; details: {path, resolved, roots, ignored}",
    "output_outside_batch": "kind input: a batch.py recipe step names an output or a side file (-o, --edl, --write-srt, --plan, ...) that does not resolve, symlinks followed, under the batch's input folder, its output directory, its work directory or the system temp directory; a recipe is untrusted, so a step writes nowhere else; details: {path, resolved, roots}",
    "media_path_is_url": "an input or output has a protocol prefix (tcp:, http://, file:, ...) that ffmpeg would open as a URL; the skill reads and writes local files only; details: {path, scheme}",
    "output_dir_missing": "the output's directory does not exist; details: {output, directory}",
    "output_extension_missing": "a media output with no file extension (and no -f naming its format), so ffmpeg could not choose a container; refused before ffmpeg runs, dry runs included; details: {output}",
    "output_extension_unknown": "a media output whose extension this ffmpeg build maps to no muxer (out.xyz), with no -f naming its format: ffmpeg chooses the container by the extension alone, so it could not; judged from the build's own muxer list (`ffmpeg -muxers`, each muxer's common extensions), asked only for an extension outside the common ones, and not refused when the build cannot be asked; refused before ffmpeg runs, dry runs included; the hint names extensions the tools write; details: {output, extension}",
    "output_extension_unsupported": "an output name ffmpeg would split into files it names itself (.m3u8, .m3u, .mpd, or a numbered pattern such as frame%03d.png in an image name: the skill writes one file per -o); or a media output named .wma (from -o or the input's default name) that the run would encode into: the skill has no WMA encoder line and writes .wma only as a stream copy of WMA sound (wmav1, wmav2, wmapro, wmalossless, wmavoice) with no picture; the hint names the audio extensions it writes (.wav, .flac, .mp3, .m4a, .aac, .ogg, .opus, .aif, .aiff, .caf, .mka); refused before ffmpeg runs (loudness.py and silence.py before their measuring pass), dry runs included; details: {output, extension, written}",
    "output_extension_audio_only": "a media output named with an audio-only extension (.wav, .m4a, .mp3, ...: every one the skill reads) whose command encodes a picture, that export.py, metadata.py or render.py would copy a picture into, or given to waveform.py: refused before delivery, dry runs included; name a video container, or extract the sound with cut.py or audio.py; details: {output, extension, encoders (empty for a copy and for waveform.py)}",
    "output_dir_not_writable": "the output's directory is not writable; details: {output, directory}",
    "output_container_codecs": "a .webm, .mxf, .avi, .wmv, .asf, .flv, .mpg or .mpeg output whose command encodes video or sound the container cannot hold (H.264/HEVC, AAC; WebM takes VP8/VP9/AV1 and Opus/Vorbis, MXF MPEG-2/DNxHD and PCM, MPEG-PS no AAC, AVI/ASF, which store no presentation time for B-frame video, and FLV, whose seek to its start fails with it, no H.264/HEVC nor a stream copy of B-frame video from another container), refused before ffmpeg runs; details: {output, container, encoders}",
    "timemap_path_taken": "silence.py --timemap names the same file as -o, --edl or --plan; details: {timemap, flag, path}",
    "output_locked": "another run holds the output's lock, or is taking a stale one over (why: takeover_in_progress), or a stale lock cannot be taken over safely because the filesystem gives no OS file lock (why: takeover_unavailable: delete it by hand); details: {lock, output, pid, pid_alive, deadline, why}",
    "plan_inputs_changed": "render.py PLAN: a fingerprinted input is missing or changed, or the ordered sequence differs; details: {plan, plan_sha256, checked_at, "
                           "inputs: [{path, status: unchanged|changed|missing, expected: {size, sha256_head_tail}, actual: {size, "
                           "sha256_head_tail} | \"missing\"}], unbound_inputs, audit_log}; sequence rows include sha256_full "
                           "when the plan records it. A sequence selection mismatch can instead "
                           "report {expected_frame_digest, actual_frame_digest}",
    "plan_version_unsupported": "render.py PLAN: plan_version is not one this version executes; details: {plan, plan_sha256, checked_at, plan_version, supported, audit_log}",
    "project_diff_not_derivable": "render.py --compare-project OLD.json: a difference between the two projects that no span states (a clip added, removed or re-timed beyond a later in on the first clip and an earlier out on the last, a transition, silence, fit, frame, audiogram or snap change, a time not in seconds); refused before the first stage, dry runs included; details: {project, reference, not_derivable: one reason per difference, differences}",
    "plan_unknown_tool": "render.py PLAN: the plan names no tool render.py can run; details: {plan, plan_sha256, checked_at, tool, audit_log}",
    "plan_cwd_missing": "render.py PLAN: the directory the plan was made in is gone; details: {plan, plan_sha256, checked_at, cwd, audit_log}",
    "plan_argv_invalid": "render.py PLAN: argv is not a list; details: {plan, plan_sha256, checked_at, argv_type, audit_log}",
    "plan_field_invalid": "render.py PLAN: inputs, unbound_inputs, verify (objects), commands (strings) or cwd has the wrong JSON type, "
                          "or sequence_frames_sha256 is not a SHA-256 digest; "
                          "details: {plan, plan_sha256, checked_at, field, field_type, audit_log}",
    "decoder_missing": "color.py / graphics.py / overlay.py: a VP9 source or --video layer stored with an alpha layer, on a build with no libvpx-vp9 decoder (FFmpeg's own VP9 decoder drops the alpha), kind missing_tool; details: {name}",
    "encoder_missing": "--codec av1/prores: the build's encoder list was read and has no encoder for the codec (kind missing_tool; details: {codec, encoders}); or a command run() is given names an encoder the build lacks for a stream the output keeps (an HDR source kept as HEVC, --codec hevc, a preset's encoder; not -c:a for a source with no sound, or with -an): refused before ffmpeg runs, dry runs included, when the build's encoder list was read and lacks it, else ffmpeg's own \"Unknown encoder\" (kind ffmpeg; details: {name}; the hint points at doctor); render.py and waveform.py with a title or captions run their own dry run first and are refused with its document before the first stage encodes",
    "asr_engine_missing": "kind missing_tool: --transcribe (caption.py; silence.py with --filler or a sentence flag) found no local speech-to-text engine; the message lists the install lines; details: {}",
    "encoder_list_unreadable": "--codec av1/prores: the build's encoder list could not be read, so whether it has the encoder is unknown (kind ffmpeg); details: {codec, encoders, error}",
    "audio_too_short": "kind input: loudness.py: the audio has a true peak but is shorter than one 400 ms gating block, so it has no integrated loudness to normalise from (not silence); details: {input_tp}",
    "no_speech": "kind input: --transcribe (caption.py; silence.py with --filler or a sentence flag) ran a local speech engine that heard no speech in the input; details: {engine}; also top-level reason and engine",
    "engine_failed": "kind input: --transcribe: an installed speech engine ran and failed (a named --engine, or every engine --engine auto found); details: {engine, detail | engines: [{engine, reason, detail}]}; also top-level reason, engine and detail/engines",
    "english_only": "kind input: --transcribe under --engine auto found only Parakeet engines, which it runs for English speech only, and the language is not English or (4.0.0) is not known: no language was named, none could be detected, and the model is English-only; details: {engine, engines}; also top-level reason, engine and engines",
}

# The codes of the collector's records (docs/design-decisions.md, "Nothing happens silently"):
# code -> (bucket, what it records). Every warn()/record_fallback()/record_skip() literal under
# scripts/ is listed here under its bucket (a test reads the sources), so a caller can switch on
# a code the contract publishes.
DIAGNOSTIC_CODES = {
    # infrastructure (part 1)
    "stale_lock_taken_over": ("fallbacks", "a dead or past-deadline writer's output lock was taken over; {lock, output, pid, pid_alive, deadline, why}"),
    "output_unlocked": ("warnings", "no output lock could be created and the run went on without one; {lock, output, error}"),
    "lock_deadline_unset": ("warnings", "the lock's deadline (its mtime) could not be set; {lock, error}"),
    "audit_log_unwritable": ("warnings", "an audit record could not be appended; never fails the run; {path, event, error}"),
    "usage_record_refused": ("warnings", "FFMPEG_SKILL_USAGE_LOG names a file this run does not append to, known before the run: not absolute, outside FFMPEG_SKILL_ROOTS, a path the command line names, or not a regular file; no record is written and the run is unaffected; {why: not_absolute | outside_roots | named_on_command_line | not_a_regular_file}"),
    "plan_unbound_inputs": ("warnings", "render.py PLAN: inputs that did not exist when the plan was made, so were not checked; {paths}"),
    "plan_sequence_unbound": ("warnings", "render.py PLAN: an older sequence plan does not bind the ordered frame list"),
    # the runner
    "odd_dimensions_scaled_even": ("fallbacks", "an encode that failed on odd dimensions was run again scaled to even ones, or a graph the retry cannot reach (broll.py's filter_complex) was scaled to even ones up front (the frame loses a row or column); {output, scale}"),
    "measurement_input_pending": ("skipped", "--dry-run: a measurement skipped because its input is an earlier stage's output that does not exist yet; {path}"),
    "non_av_streams_dropped": ("fallbacks", "a subtitle or data stream could not be written into the output's container, so the command ran again without it; one record per retry: {output, returncode, error: the failed attempt's last stderr lines, dropped: the stream types that retry leaves out (data alone first, then subtitle too)}. dropped_non_av_streams says whether a stream is missing from the written file. metadata.py records it when a copied timecode track is refused by the MP4 muxer and the copy runs again without that track (the muxer writes it from the picture's timecode tag)"),
    "ffmpeg_list_unreadable": ("warnings", "`ffmpeg -encoders` / `-bsfs` could not be read; what needs the list says so instead of 'the build lacks it'; {list, tool, error}"),
    "timeout_env_invalid": ("warnings", "FFMPEG_SKILL_TIMEOUT was not a number (the default was used), or was negative or above 500000 s (read as 0, no limit); {value, timeout}"),
    # encoder decisions
    "av1_encoder_libaom": ("fallbacks", "--codec av1 on a build without libsvtav1: libaom-av1 encoded instead; {wanted, used}"),
    "crf_clamped": ("warnings", "the CRF handed to the encoder was above its maximum and was capped (the HEVC HDR line adds 2); {encoder, requested, asked, used}"),
    "large_speed_change": ("warnings", "fit.py: the requested whole-clip retime is beyond 1.15x in either direction; {factor, threshold, source_duration, target_duration}"),
    # fonts and text
    "emoji_not_drawn": ("warnings", "caption.py / graphics.py --emoji auto: no glyph, colour path or PNG asset draws these emoji here (doctor fonts.emoji mode none), so they were left out of the drawn text; also graphics.py --text-render drawtext, which has no font fallback; {count, reason}"),
    "emoji_mono_drawn_in_colour": ("warnings", "caption.py / graphics.py --emoji mono on a build whose libass draws the emoji face in colour: nothing makes the glyph monochrome, so the result's emoji.mode is color (graphics.py --text-render drawtext draws none: mode none, emoji_not_drawn)"),
    "hdr10_metadata_dropped": ("warnings", "a PQ output measured without the source's HDR10 mastering-display and/or content-light metadata (an encoder with no option for it, e.g. prores_ks or libaom on FFmpeg before 7); {dropped, codec}"),
    "source_items_dropped": ("warnings", "the written file lacks a subtitle track, chapters, a cover picture, surround channels, attached files or a second video stream the first input carried (source_carry lists everything kept and dropped, tags included); not repeated for a subtitle track the tool already reports through dropped_non_av_streams. A result with several sources (sync, multicam, grid, a render of several clips) has no source_carry and says this for a subtitle track alone; {dropped, paths: the inputs it was in, several sources only}"),
    "audio_tracks_dropped": ("warnings", "the source has more audio tracks than the output kept (the tools write one; cut.py also reports dropped_audio_streams). Not compared when two or more inputs have sound (grid --audio-from, a mix): which source the output carries is the tool's choice; overlay.py --video names the layer's sound it leaves out; {source, kept, dropped}"),
    "audio_lead_dropped": ("warnings", "cut.py: an audio-only stream copy of a source whose sound starts after --start (by at least one frame of its picture) begins at the sound's first packet, so that much silence is left out and the extraction is early against the picture; kept as a copy within --tolerance, as a start that snaps is (--accurate pads it); a dry run reports it from the source, also where a run may re-encode instead (length_unjudged); {seconds: the total, segments: [{index, seconds}]}"),
    "ffmpeg_version_untested": ("warnings", "once per run: the FFmpeg on PATH is outside the majors the test suite runs (TESTED_FFMPEG_MAJORS, 6.x-9.x), a git or vendor build, or its version could not be read; the run goes on as before (#556); {version, build: release|git|unknown, tested}"),
    "copy_drift_large": ("warnings", "cut.py: a stream copy landed more than 0.25 s (half the default --tolerance) from the requested in or out, measured against the keyframes it can land on (snapped_segments against requested_*); the copy is kept and --accurate cuts on the frame; {seconds: the largest in or out drift, threshold}"),
    "grid_no_drawtext": ("fallbacks", "grid.py --label auto on a build without the drawtext filter: the cells were not labelled, as with --label none"),
    "scenes_sheet_no_drawtext": ("fallbacks", "scenes.py --sheet on a build without the drawtext filter: the sheet was drawn without timecode stamps, as with --no-timecode"),
    "look_no_drawtext": ("fallbacks", "look.py on a build without the drawtext filter: the sheet was drawn without timecode stamps, as with --no-timecode"),
    "font_substituted": ("fallbacks", "the asked font family is not installed: fontconfig or the Windows Fonts folder gave another (font_used names it); {asked, file, family, via}"),
    "font_lacks_script": ("warnings", "an explicit --font does not cover the text's script and is kept as asked; {font, script}"),
    "font_coverage_unverified": ("warnings", "whether a font covers the text's script could not be checked (no fontconfig / fc-scan); {script, fonts_dir?}"),
    "font_path_copied": ("fallbacks", "a --font-file under a non-ASCII path was copied to an ASCII one, because drawtext cannot open it on Windows; {font, file}"),
    "font_path_not_ascii": ("warnings", "a --font-file under a non-ASCII path could not be given an ASCII form on Windows; drawtext may not open it; {font}"),
    "fonts_dir_lacks_script": ("fallbacks", "no face in --fonts-dir covers the text's script, so one was picked by script; {fonts_dir, script}"),
    "font_variant_missing": ("fallbacks", "--lang named Traditional Chinese but no Traditional face is installed, so a Simplified one draws it (some glyph forms differ); {lang, file}"),
    "emoji_monochrome": ("warnings", "caption.py / graphics.py: emoji drawn monochrome through libass (no colour path here). overlay.py --text: emoji left to the one font drawtext loads, which has no fallback, so a font without the glyph draws an empty box"),
    "words_outside_input": ("warnings", "silence.py --filler --words: word timings that start at or after the end of the input (a transcript of another file, or times in milliseconds); {count, words, duration}"),
    "emoji_stripped": ("warnings", "overlay.py --emoji none: emoji removed from the drawn text; {mode}"),
    "emoji_assets_missing": ("warnings", "--emoji-assets has no PNG for these clusters; they stay in the text for libass, and the message says whether libass draws an emoji glyph on this build; {missing}"),
    "drawtext_newline_glyph": ("warnings", "graphics.py --text-render drawtext on FFmpeg 8.0-8.0.1/8.1.0: a box is drawn at each line break of a multi-line label; {text_render}"),
    "timeline_parse_failed": ("warnings", "render.py --export-timeline: the written file does not read back as its format (the parse step is ok: false); {path, format, error}"),
    # captions
    "ass_lines_unshifted": ("warnings", "caption.py --ass --offset: Dialogue lines whose timestamps could not be read were copied unshifted; {path, count, offset}"),
    "ass_lines_malformed": ("warnings", "caption.py --ass: Dialogue lines that could not be read (fields or start/end) are not counted as cues; {path, count}"),
    "cues_outside_video": ("warnings", "caption.py: cues wholly outside the video are not drawn; {count, duration}"),
    # analysis
    "speed_length_placeholder": ("skipped", "render.py --dry-run: a clip's length could not be read before its cut exists, so its speed stage was planned on a stand-in 10 s; {stage, clip, path, placeholder_seconds}"),
    "drift_correction_skipped": ("skipped", "sync.py / multicam.py --fix-drift not applied for a source (drift_skipped_reason); {path, reason: too_short | low_confidence, ...}"),
    "sync_low_confidence": ("warnings", "sync.py / multicam.py: a source's offset has a correlation confidence below 0.1; {path, confidence}"),
    "cropdetect_windows_failed": ("warnings", "cropdetect.py: sampled windows ffmpeg could not decode (windows_failed); {failed, windows, starts}"),
    "crop_content_off_centre": ("warnings", "fit.py --fit crop: aggregate or per-point luma motion/detail crosses the crop threshold. Up to 9 pairs of gray frames over the kept source range contribute. With motion: motion_outside exceeds discarded_fraction by >= 0.15. With no motion: detail_outside exceeds discarded_fraction by >= 0.15. Advisory. The warning carries the crop_check measurement keys, including the kept range and review_points."),
    "filler_words_untimed": ("warnings", "silence.py --filler: listed words in the transcript with no usable timing were not removed (filler.matched_untimed); {count}"),
    "sentence_ends_not_found": ("warnings", "silence.py --sentence-min-silence / --sentence-margin-tail: the transcript has no sentence-final punctuation, so every silence used --min-silence and --margin-tail (sentence.sentence_end_words is 0)"),
    "cut_near_sound": ("warnings", "silence.py: a cut point's level is within CUT_SOUND_MARGIN_DB of --threshold, so it may land in a breath or a word's weak tail (cut_warnings lists them)"),
    "cut_levels_unmeasured": ("warnings", "silence.py: the source could not be decoded to measure the level at each cut; cut_points and cut_warnings are null (unmeasured, not silent)"),
    "filler_removal_caution": ("warnings", "silence.py --filler: a removed word that is often an ordinary word, or a discourse marker added with --filler-extra (also in filler.warnings)"),
    # media and defaults
    "track_longer_than_picture": ("warnings", "audio.py --track: a track is longer than the picture (by more than one frame); it is kept whole; {tracks, picture_seconds}"),
    "silent_track_mixed": ("warnings", "audio.py --on-silent warn: a silent track was mixed anyway; {tracks}"),
    "silent_inputs": ("warnings", "join.py --on-silent warn: silent inputs joined anyway (silent); {count}"),
    "silent_input": ("warnings", "waveform.py: the input audio is silent and the visualisation is a flat line; {path, peak_db}"),
    "short_inputs": ("warnings", "join.py: inputs shorter than two frames joined anyway (short_segments); {count}"),
    "duplicate_inputs": ("warnings", "join.py: an input listed more than once is joined each time (duplicates); {count}"),
    "sequence_gap": ("warnings", "sequence.py: a frame is missing from the numbering and the frames after it are not in the video; {missing, frames_left_out, first_left_out}"),
    "memory_heavy": ("warnings", "reverse.py / loop.py --boomerang hold every decoded frame in memory and this input is large"),
    "dovi_not_detected": ("warnings", "color.py --strip-dovi on a stream with no Dolby Vision metadata: unregistered SEI removed anyway"),
    "frame_from_export_preset": ("warnings", "render.py: frame.width/height taken from the export preset for a frame given only an aspect; {preset, width, height}"),
    "normalize_on_by_default": ("warnings", "render.py: a platform export preset with no loudness stage got export.py --normalize by default; {preset}"),
    # degraded or partial results (part 2)
    "colour_not_converted": ("warnings", "export.py: an HDR or wide-gamut source written by a preset that tags SDR BT.709 without converting it; {preset, hdr_format}"),
    "output_audio_silent": ("warnings", "export.py: the written audio is silent (-inf LUFS and no true peak above the silence floor), so no gain meets the platform's loudness; {platform}"),
    "flash_pass_failed": ("warnings", "check.py --content: the flash pass failed, so the flashes row is not measured (WARN, could not measure); the other rows stand"),
    "repair_incomplete": ("warnings", "export.py --repair: decode errors remain after the remux (a damaged frame needs a re-encode); {timestamp_warnings, decode_errors}"),
    "legalize_residual": ("warnings", "color.py --legalize: samples of the encoded file are still outside the legal range after the clamp (the encoder's error around clamped areas); the shares are in legalize.output"),
    "picture_small_in_frame": ("warnings", "export.py, fit.py (--fit pad with a solid colour): the picture fills less than half of the frame it was padded into, as a 9:16 clip in a 16:9 preset does (32%); the file is the frame asked for; {fraction, source, frame}"),
    "picture_mostly_cropped": ("warnings", "export.py, fit.py, join.py (--fit crop): the crop keeps less than half of the picture, as a 16:9 clip cropped to 9:16 keeps 32%; {fraction, source, frame}. The file is what was asked; --fit pad or blur keeps all of it (#688)"),
    "frame_smaller_than_source": ("warnings", "fit.py --aspect with no --width/--height: the standard canvas has fewer pixels than the source frame, as a 4K clip made 9:16 on the 1080x1920 canvas does; --width/--height override the canvas; {source, frame} (#860)"),
    "chapters_not_retimed": ("warnings", "any tool: the output's length differs from the source's by more than 0.1 s and its chapters were carried at the source's times by a tool that declared no time map; {source_chapters, output_chapters}. The guard of the time class (docs/defect-guards.json): a tool that moves the picture in time maps its chapters (runner.with_mapped_chapters) or says why FFmpeg's own handling is right (runner.declare_time_map)"),
    "size_over_limit": ("warnings", "export.py --max-mb: the written file is over the size asked for (the encoder overshot its bitrate); {size, limit}"),
    "loudness_outside_spec": ("warnings", "export.py: the written file's loudness is outside the platform's spec (normalized: after --normalize too); {platform, lufs, tp, normalized}"),
    "smart_fallback": ("fallbacks", "cut.py --smart could not make or verify the smart cut, so the whole cut was re-encoded as --accurate would (smart.reason says why); {reason_code}"),
    "camera_not_started": ("fallbacks", "multicam.py: a range asked for a camera that had not started; camera 0 played it ({start, end, requested_camera, camera, starts_at}); `cuts` names the camera rendered"),
    "loudness_not_measured": ("warnings", "export.py: the written file's loudness could not be read, or the audio is shorter than one 400 ms gating block (loudness.too_short), so the platform's loudness was not verified (loudness.ok null, a failing loudness verification step)"),
    "loudness_no_audio": ("skipped", "export.py: a platform preset's loudness check, on a source with no audio"),
    "report_section_missing": ("warnings", "report.py: a loudness, compliance or contact-sheet section could not be built (also a failing verification step naming the section)"),
    "report_section_dry_run": ("skipped", "report.py --dry-run draws no contact sheet"),
    "check_dry_run": ("skipped", "render.py --dry-run does not run a check stage, a plan's check step or the --compare-project check"),
    "check_preview": ("skipped", "render.py --preview does not run the check stage: a preview is not the delivery (#581)"),
    "caption_timecode_rate_mismatch": ("warnings", "caption.py: an SMPTE cue rate differs from the probed video rate; {cue_fps, source_fps, cue_timecode, drift_seconds}. Drift compares the chosen time to reading the same label at the source rate, or null when that reading is unavailable or the source is suspected VFR"),
    "caption_srt_not_delivered": ("skipped", "render.py: the captions stage's generated SRT is not delivered beside the output: the stage was served from --cache (reason cached), or a later stage changed the timeline (reason timeline_changed: the export trimmed the delivery); {reason, path, trimmed}"),
    "batch_cache_inputs_changed": ("skipped", "batch.py: an item's source or a side input changed while it was processed (its cache key, made again when the item ends, is not the one it was looked up with), so its output is not stored in the cache; {file}"),
    "batch_side_file_not_delivered": ("skipped", "batch.py: a step before the last wrote side files beside its intermediate (caption.py's .srt, an .ass), which go with the item's work directory; only the last step's side files land beside the output; {file, step, tool, files}"),
    "check_no_output": ("skipped", "render.py PLAN: the tool reported no output for the plan's check step"),
    "check_nothing_to_check": ("skipped", "render.py: a \"check\" stage with neither \"platform\" nor \"content\": true"),
    "check_output_unparsed": ("warnings", "render.py: check.py printed no JSON document; `check` is a failure document (error.reason check_output_unparsed)"),
    "cache_entry_damaged": ("warnings", "render.py --cache: a sidecar that does not parse or an artifact of the wrong size (also an audit line in the cache directory); the stage runs again"),
    "cache_store_failed": ("warnings", "render.py --cache: a stage's artifact could not be stored; the run is unaffected"),
    "cache_input_unreadable": ("warnings", "render.py --cache: an input could not be fingerprinted and is keyed as \"missing\""),
    "cache_ffmpeg_banner_unreadable": ("fallbacks", "render.py --cache: the ffprobe banner could not be read; keyed on major.minor, so builds of one release share entries"),
    "cache_inputs_changed": ("skipped", "render.py --cache: a stage's inputs (its files, a --brand file's logo or font) changed while it ran (its key, made again when the stage ends, is not the one it was looked up with), so its artifact is not stored; {stage}"),
    "cache_result_unrecorded": ("skipped", "render.py --cache: a hit from an entry that recorded no stage result, so what that stage verified is unknown"),
    "recipe_project_unreadable": ("warnings", "batch.py: recipe.project could not be read; the cache key covers the recipe only"),
    "batch_cache_reset": ("warnings", "batch.py: .ffskill_cache.json did not parse and was started empty (also an audit line)"),
    "batch_cache_output_changed": ("warnings", "batch.py: a cached item's output was replaced or edited since the batch wrote it; the item runs again"),
    "batch_cache_entry_unverifiable": ("warnings", "batch.py: a cache entry from before output identities; the item runs again"),
    "alpha_dropped": ("warnings", "color.py / graphics.py / overlay.py: the source's alpha channel is used and the output does not keep it (no --keep-alpha); the `alpha` verification step fails with reason alpha_dropped, and --drop-alpha says an opaque output is wanted"),
}


# The alpha path beyond export.py (_common.alpha): --keep-alpha on the tools that grade or
# composite, --transparent on background.py. One description, so the four cannot drift.
ALPHA_LINE_TOOLS = ("color", "graphics", "overlay", "background")
ALPHA_LINE_OPTIONAL = [{"capability": "encoder:prores_ks", "when": "--keep-alpha / --transparent with --alpha-codec prores4444 (the default)"},
                       {"capability": "encoder:qtrle", "when": "--alpha-codec qtrle"}, {"capability": "encoder:png", "when": "--alpha-codec png"},
                       {"capability": "encoder:libvpx-vp9", "when": "--alpha-codec vp9"},
                       {"capability": "encoder:libopus", "when": "--alpha-codec vp9 on an input with audio (color, graphics, overlay)"},
                       {"capability": "decoder:libvpx-vp9", "when": "an alpha source or overlay --video layer stored as VP9 with alpha (refused without it, error.reason decoder_missing)"},
                       {"capability": "filter:alphaextract", "when": "an alpha source or --keep-alpha / --transparent (the alpha is read back)"}]


def alpha_result_schema(name: str) -> Dict[str, Any]:
    flag = "--transparent" if name == "background" else "--keep-alpha"
    out: Dict[str, Any] = {
        "alpha_codec": {"enum": ["png", "prores4444", "qtrle", "vp9"], "description": f"{flag} only: the alpha line written (--alpha-codec, default prores4444); the source's colour tags are kept and no matrix is converted, as --codec prores does"},
        "alpha_mode": {"enum": ["straight", "premultiplied"], "description": f"{flag} only: how the colour was written beside the alpha (--alpha-mode, default straight)"},
    }
    if name == "background":
        out["alpha_codec"]["description"] += ". The `alpha` verification step reads every written frame back and expects alpha 0 (provenance specification)"
        return out
    out["alpha_codec"]["description"] += " (an RGB source that is neither HDR nor BT.2020, on a prores4444/vp9 line has no matrix to keep: it is converted to BT.709 and tagged so; an HDR or BT.2020 one is not: FFmpeg's own conversion makes its YUV, as before)"
    out["alpha_dropped"] = {"type": "boolean", "description": "true when the source's alpha is used (a frame below opaque, or a stored alpha plane that could not be read) and the output does not keep it (color.py --retag too, when its copy fell back to an H.264 re-encode): without --keep-alpha the `alpha` verification step fails (reason alpha_dropped, attribution artifact, with an alpha_dropped warning); with --drop-alpha there is no such step and a note says the alpha was dropped on purpose. Absent on a source without alpha"}
    if name == "color":
        out["alpha_codec"]["description"] += ". --correct / --lut only: the grade works on the colour (at 4:4:4) and the source's alpha is merged back onto that 8-bit picture (an 8-bit alpha unchanged; a 10- or 12-bit ProRes 4444 alpha keeps 8 bits of precision); the `alpha` step compares the written alpha with the source's frame by frame, tolerance 2 of 255 (comparison {ok, paired, worst_delta, worst_frame}; frames {expected, measured}; written {codec, pix_fmt, alpha_plane})"
    else:
        out["alpha_codec"]["description"] += ". Drawn on the input's alpha at 4:4:4 (layers composited with their alpha, text drawn into it); the `alpha` step (property alpha_at_least_source) passes when the written stream stores an alpha plane, every frame's alpha is at or above the source's (tolerance 2 of 255) and the output did not turn opaque in every frame the source was transparent in (reason: opaque_everywhere, alpha_below_source or no_alpha_plane when it fails)"
    out["alpha_codec"]["description"] += ". A source that stores an alpha plane whose alpha could not be read is never taken as opaque: its step fails with reason source_alpha_unmeasured"
    return out


# `font_used` on the tools that draw text: which font the text was drawn with, so a run that
# drew with a substitute says so (with a font_substituted fallback)
FONT_USED_SCHEMA = {
    "type": "object",
    "description": "the font face the text was drawn with: {asked, file, family, how, substituted, via?, fonts_dir?}. file and family "
                   "name that one face; drawtext (overlay.py, graphics.py, grid.py) draws every glyph from it (a glyph it lacks "
                   "is its missing-glyph box), while libass (caption.py) draws a glyph it lacks from another face, which is not "
                   "recorded. how: font_file (the "
                   "caller's file), script (picked to cover the text's script), resolved (the asked family resolved to a file by "
                   "fc-match or the Windows Fonts folder; for libass, the file fontconfig picks for the family), by_name (no file "
                   "resolved: ffmpeg/libass look the family up themselves, file null), fonts_dir (caption.py: --fonts-dir is searched for the asked "
                   "family, read by fc-scan; only faces with outline true are candidates; file names its face in exactly the asked style (upright, weight 400, or 700 with "
                   "--bold), or the face whose full or PostScript name was asked, which libass takes first (an installed copy "
                   "that ties is the same family and style); file null, with a note, when the folder holds the family only in "
                   "other styles (libass picks among those and the installed faces; not measured) or could not be read; a "
                   "literal miss also reports file null, how fonts_dir and the family as asked: libass may select a directory face through a "
                   "fontconfig alias, so the face is not established), ass_styles (caption.py --ass: the file's own styles name the fonts). substituted: true when the "
                   "file is not the asked family (also a diagnostics.fallbacks entry, font_substituted), false when it is, and null wherever file is null: no face was established, so nothing was measured. overlay.py: with --text; "
                   "grid.py: with --label auto",
}


# the tools whose --json carries `dropped_non_av_streams` (a test reads the sources)
NON_AV_STREAM_TOOLS = frozenset({"audio", "broll", "color", "crop", "cut", "deinterlace", "denoise", "export", "fit", "freeze",
                                 "graphics", "join", "loudness", "overlay", "pad", "proxy", "redact", "speedramp",
                                 "sphere", "stabilize", "straighten"})


# Top-level keys a tool emits that its own branch in output_schema() does not list (#466 A194: the
# schemas were written by hand and left these out). tests/test_contract.py's
# test_every_emitted_top_level_key_is_in_the_output_schema runs each tool and fails on a key that
# is in neither.
EMITTED_KEYS: Dict[str, Dict[str, Any]] = {
    "overlay": {"placement": {"type": "object", "description": "where what the run drew landed in the frame it wrote, measured, not computed (#547): {measured, x, y, width, height, frame_width, frame_height, touches_edge, samples}. The run's own filter graph is rendered over a black and over a white frame of the written size at the instants the layer is on screen (one filter thread), and the box is the bounding rectangle of the pixels the layer changed in either render, its outline, box and any opacity above a few percent included. One instant: the end of the layer's fade-in (halfway through a shorter window), or the first placed piece of a --video; a moving or chroma-keyed video layer covers what its frame at that instant does. touches_edge lists the frame edges the box reaches (left, right, top, bottom): a layer cut by the frame and one flush with it by design (--margin 0, a full-width bar) look the same in the pixels, so it says where the box is, not why. samples: how many instants were rendered. {measured: false, reason} (and a note) when the render gave no frame or nothing of the layer was in it at those instants. Absent under --dry-run. A measured placement removes rendered_placement from the result's unverified; legibility stays"}},
    "caption": {"placement": {"type": "object", "description": "where what the run drew landed in the frame it wrote, measured, not computed (#547): {measured, x, y, width, height, frame_width, frame_height, touches_edge, samples}. The run's own filter graph is rendered over a black and over a white frame of the written size at the instants the layer is on screen (one filter thread), and the box is the bounding rectangle of the pixels the layer changed in either render, its outline, box and any opacity above a few percent included. --mode burn: the union of the cues' boxes, rendered at the middle of each cue (above 12 cues, 12 spread through the list and always the longest text). touches_edge lists the frame edges the box reaches (left, right, top, bottom): a layer cut by the frame and one flush with it by design (--margin 0, a full-width bar) look the same in the pixels, so it says where the box is, not why. samples: how many instants were rendered. {measured: false, reason} (and a note) when the render gave no frame or nothing of the layer was in it at those instants. Absent under --dry-run. A measured placement removes rendered_placement from the result's unverified; legibility stays"}},
    "fit": {
        "timing": {"type": "object", "description": "--duration only, in dry-run JSON, saved plans and real results. {method, source_duration, target_duration, speed_factor, retimed}: lengths in seconds, the computed source/target ratio for speed or 1 for trim, and whether the command retimes the source. Ratios within 0.0001 of 1 keep the speed unchanged. A dry run without a usable input length has null source_duration, speed_factor and retimed for speed."},
        "picture": {"type": "object", "description": "after a real run that sized the frame (--aspect, --width or --height): where the picture sits in the frame written, measured, not judged (#519): {measured, x, y, width, height, frame_width, frame_height, frame_share, scale, cropped {left, right, top, bottom}}. ffmpeg runs the frame's own filters (the scale and pad, the blur graph with its background drawn black, or the scale and crop) on one white and one black frame of the source's displayed size and pixel format, ending in the written file's pixel format; the picture is the rectangle where the two differ (no frame of the source is decoded), and frame_width/frame_height are the written file's. frame_share: picture area over frame area (1.0 for --fit crop). scale: the picture's width over the source's displayed width (for --fit crop, the width it was scaled to before the crop); a note says so when it is below 1 and no --width or --height was given. cropped: source pixels --fit crop cut on each side, each axis at its own scale (all 0 otherwise). {measured: false, reason} (and a note) when the measurement gave no frame of the written size. Absent under --dry-run. Whether the subject is in the rectangle is still a look: subject_framing stays in unverified"},
        "crop_check": {"type": "object", "description": "after a real --fit crop with a discarded margin: where the source's luma motion or edge detail sits. {axis: x|y, kept: {start,end} as fractions of that axis, discarded_fraction, motion_outside, detail_outside, centroid, suggested_anchor, samples, basis: luma_motion_proxy, signal: motion|detail|null, verdict: ok|review|unmeasured, review_points: [{source_time, output_time_estimate, signal, motion_outside, detail_outside, centroid, suggested_anchor}]}. Review points are flagged sample seek times; output_time_estimate accounts for trimming and retiming, or is null without a usable time. Review emits crop_content_off_centre. subject_framing stays in unverified."},
        "crop": {"type": "object", "description": "--fit crop with a known source size, in dry-run JSON, saved plans and real results (#581): the window kept, planned from the numbers the crop filter is built from: {x, y, width, height} in the source's displayed pixels (rounded), source_width, source_height, scaled: {x, y, width, height, frame_width, frame_height} (the offset and size in the scaled frame the crop cuts from). Absent for a dry run whose input is not there yet. picture, after a real run, is the measurement"},
        "crop_path": {"type": "object", "description": "--crop-path only (#803), in dry-run JSON, saved plans and real results: the moving window as run, {source (the path file as given), schema (detection-skill/reframe@1 or plain), points, interpolation (step|linear), window {width, height} in source pixels, first_t, last_t (seconds on the input's clock; the first point holds before first_t and the last after last_t, a note says when that is part of the clip), clamped_points (always 0: a window outside the frame is refused, never moved)}. crop, picture and crop_check are not reported with it: the window is not one rectangle"},
        "placed": {"type": "object", "description": "--fit pad or --fit blur with a known source size, in dry-run JSON, saved plans and real results (#581): where the picture lands in the frame, planned from the filters' own rules: {x, y, width, height, frame_width, frame_height, scale (width over the source's displayed width), source_width, source_height}. Pad floors the picture's size and offset to the chroma grid of the line written (4:2:0; 4:2:2 for --codec prores), the blur graph floors only the offset, to the source's. picture, after a real run, is the measurement"},
        "zoom": {"type": "object", "description": "--zoom only (#647): the move as run, {direction: in|out, from, to, start, end (output seconds), anchor {x, y}, frame {width, height}}, and after a real run check: {measured: true, source_frames, output_frames, max_timestamp_drift, source_duration, output_duration, source_fps, output_fps, frames_match, timestamps_match, duration_match, fps_match} read from both files' packets, or {measured: false, reason} when the frame times could not be read or the run also trims, retimes or regrids the picture."}},
    "cropdetect": {
        "file": {"type": "string", "description": "the input path, as given"},
        "source_width": {"type": "integer", "description": "the displayed frame's width (a 90/270 degree rotation swaps the stored size; a non-square-pixel source is squared at its display aspect): the frame crop and motion_centre are in"},
        "source_height": {"type": "integer", "description": "the displayed frame's height, as source_width"},
        "crop": {"type": ["object", "null"], "description": "{width, height, x, y}: the rectangle cropdetect read most often over the sampled windows, in source pixels (the full frame when there are no bars); null when it produced no reading"},
        "confidence": {"type": "number", "description": "present with a crop: the share of readings (0..1) that gave that rectangle"},
        "motion_centre": {"type": "array", "description": "--motion-centre only: [{time, x, y, x_frac, y_frac, motion}] per second over the same windows; x/y null for a window with no measured motion. Report only"}},
    "graphics": {
        "placement": {"type": "object", "description": "where what the run drew landed in the frame it wrote, measured, not computed (#547): {measured, x, y, width, height, frame_width, frame_height, touches_edge, samples}. The run's own filter graph is rendered over a black and over a white frame of the written size at the instants the layer is on screen (one filter thread), and the box is the bounding rectangle of the pixels the layer changed in either render, its outline, box and any opacity above a few percent included. The union over four instants of the template's own span (0.2, 0.5, 0.8 and 0.97 of it; the hook's span is --duration), so a bar that slides or fills is its widest. touches_edge lists the frame edges the box reaches (left, right, top, bottom): a layer cut by the frame and one flush with it by design (--margin 0, a full-width bar) look the same in the pixels, so it says where the box is, not why. samples: how many instants were rendered. {measured: false, reason} (and a note) when the render gave no frame or nothing of the layer was in it at those instants. Absent under --dry-run. A measured placement removes rendered_placement from the result's unverified; legibility stays"},
        "template": {"type": "string", "description": "the --template drawn"},
        "text_renderer": {"enum": ["ass", "drawtext"], "description": "what drew the text: libass (a generated .ass) or drawtext"},
        "script": {"type": "string", "description": "the writing system detected in the text, which picks the font (latin, han, ...)"},
        "ass": {"type": "string", "description": "text_renderer ass only: the generated .ass path (--write-ass, else <output>_gfx.ass); under --dry-run the path that would be written"},
        "emoji": {"type": "object", "description": "text with emoji only: {mode, count, clusters, assets, missing, overlays}"},
        "broken_inside_word": {"type": "integer", "description": "present when above 0: words hard-sliced because they did not fit a line alone"}},
    "loudness": {
        "loudnorm_mode": {"enum": ["linear", "dynamic", None], "description": "--dry-run only (a real run reports it in result): the mode loudnorm's planned pass 2 runs in for the measured input; null when the input does not exist yet"},
        "bands": {"type": "object", "description": "--measure-only --bands only (#805): {grid, weighting: none, unit, window: {start, end}, gate: {kind, absolute_dbfs, relative_db, threshold_dbfs, block_seconds, blocks_used, blocks_total}, levels: [{centre_hz, low_hz, high_hz, level_db}], per_channel (--per-channel: [{channel, levels}], else null), method, decode_passes, notes}; level_db is the mean power of the gated blocks through a band-pass at the band's own edges, null (with a note) when no block passed the gate; a band whose upper edge is not below Nyquist is left out and named in notes"},
        "stereo_width": {"type": "object", "description": "--measure-only --stereo-width only (#805): {correlation (-1..1), side_to_mid_db, gate_threshold_dbfs, window, method, decode_passes, note}, over the same gated blocks as bands; null values with a note for anything but two channels or when no block passed the gate"}},
    "join": {
        "reencoded": {"type": "boolean", "description": "--copy --transition none only: false, the clips were joined by stream copy"},
        "audio_substituted": {"type": "array", "items": {"type": "string"}, "description": "a re-encoded video join: the clips with no audio stream, whose span of the join is generated silence (notes says the same); [] when every clip has sound"},
        "inputs_duration": {"type": ["number", "null"], "description": "the clips' own total length, seconds"},
        "transition_shortening": {"type": ["number", "null"], "description": "how much the transitions took out of inputs_duration, seconds"}},
    "multicam": {
        "inputs": {"type": "array", "items": {"type": "string"}, "description": "the input paths as given, reference first; a camera number in cuts indexes this list"}},
    "broll": {
        "cutaways": {"type": "array", "description": "[{insert, at, end, from}] per cutaway: the B clip, where it starts and ends on A's timeline (seconds), and where in B it starts"},
        "audio": {"enum": ["a", "b", "mix"], "description": "--audio: what plays under a cutaway"}},
    "grid": {
        "cols": {"type": "integer"}, "rows": {"type": "integer"},
        "clips": {"type": "integer", "description": "how many input clips the grid holds"}},
    "scenes": {
        "highlights": {"type": "array", "description": "--highlights only: [{start, end, duration}] the proposed ranges"},
        "highlights_total": {"type": "number", "description": "--highlights only: the ranges' total seconds"},
        "highlights_rank_by": {"enum": ["audio", "duration"], "description": "--highlights only: --rank-by"},
        "sheet": {"type": "string", "description": "--sheet only: the contact sheet path (under --dry-run the path that would be written; nothing is drawn)"},
        "find": {"type": "object", "description": "--find only (#692; no scene, scenes or audio_peaks then): {text, words_file, count (times said), nth, matches: [{text, start, end (the words' own times), confidence (the lowest word probability; null when a word has none), words: [first, last] (the indices cut.py --word-segments takes)}]}; matching ignores case, punctuation and full/half width and takes whole consecutive words; not said is completed with matches [] and a note"}},
    "batch": {
        "jobs": {"type": "integer", "description": "the parallelism actually applied"},
        "jobs_requested": {"type": ["integer", "null"], "description": "the --jobs asked for (auto resolved to a number)"},
        "wall_seconds": {"type": "number", "description": "the batch's wall clock"},
        "item_seconds_total": {"type": "number", "description": "the sum of the per-item times"},
        "timed_out": {"type": "boolean", "description": "whether the shared --timeout budget ran out (a timed-out item's row carries skipped: timeout)"}},
    "render": {
        "preview": {"type": "boolean", "description": "--preview only (#581): true; output is <output>_preview.mp4, the project rendered at its own frame (every stage veryfast) and made small by proxy.py (the short side 540, never enlarged), with no check stage; the project's output is not written"},
        "clips": {"type": "array", "description": "#581: one entry per project clip, in dry-run JSON and real results: {clip, src, speed_factor (its speed stage's source/target factor, 1.0 with no speed; in a dry run whose clip is cut first, from the planned length its --duration is built from), crop and placed (fit.py's window and placement for a one-clip project: the fit stage's, or, in a dry run whose fit input is a cut not yet written, fit.py's own dry run of the clip's picture; null with several clips, which join.py frames)}"},
        "timing": {"type": "object", "description": "the fit stage's timing (fit.py --duration), as fit.py states it"},
        "picture": {"type": "object", "description": "the last sizing stage's picture report in the output frame (same fields as fit.py); omitted when the last sizing stage has no report or under --dry-run"},
        "stage_pictures": {"type": "object", "description": "recorded picture reports keyed by fit or export; coordinates and source crop are relative to each stage's own output and input respectively (also replayed from cache when recorded)"},
        "template": {"type": "string", "description": "--write-project only: the template the written project was filled from"},
        "pack": {"type": "array", "description": "--template naming several destinations (a social pack) only: one row per destination {platform, file, path, size_bytes, duration, check, guidance, ok}; output is then the <stem>_pack.md table"},
        "outputs": {"type": "array", "items": {"type": "string"}, "description": "a social pack only: each destination's output path"}},
    "report": {
        "pack": {"type": "array", "description": "--pack only: the pack table's rows as {column: cell} objects, as read from the file"}},
}


def output_schema(name: str, meta: Dict[str, Any], hw: bool = False) -> Dict[str, Any]:
    """What the tool prints on stdout with --json (keys observed in the implementation). `hw`: the
    tool takes --hw, so its `notes` can also carry a VideoToolbox encode's quality line."""
    if name == "probe":
        return {"type": "object", "description": "one probe document, or an array of them for several inputs",
                "properties": {"file": {"type": "string"}, "format": {"type": ["string", "null"]},
                               "dry_run": {"type": "boolean", "description": "true on an unmeasured input that does not exist yet"},
                               "duration": {"type": ["number", "null"]}, "size_bytes": {"type": ["integer", "null"]},
                               "video": {"type": ["object", "null"]}, "audio": {"type": ["object", "null"]},
                               "timecode": {"type": "object", "description": "3.0.0: the source's start timecode {value, drop_frame, source}: the first HH:MM:SS[:;.]FF timecode tag from the video stream, then a tmcd data stream, then the container; all three null when none carries one"},
                               "chapters": {"type": "array", "description": "the container's chapter markers [{index, start, end, title}]"},
                               "subtitle_stream_details": {"type": "array", "description": "every subtitle stream in file order [{index (the n of -map 0:s:n), codec, language, title, default (the stream's default disposition)}]"},
                               "keyframes": {"type": "array", "description": "--keyframes-near only: one entry per time [{at, window, keyframes (the video keyframes within window seconds of it), before (the nearest of those at or before it, or null when none is within the window), after (at or after it, likewise)}], seconds from the file's start; a failed keyframe read fails the run (kind ffmpeg)"},
                               "start_time": {"type": ["number", "null"], "description": "where the container's timeline starts, seconds (an MPEG-TS file often starts above 0)"},
                               "bitrate": {"type": ["integer", "null"], "description": "the container's overall bit rate, bits per second, as ffprobe reads it; null when it states none"},
                               "subtitle_streams": {"type": ["integer", "null"], "description": "how many subtitle streams the file carries"},
                               "data_streams": {"type": ["integer", "null"], "description": "how many data streams (a tmcd timecode track, telemetry) the file carries"},
                               "stream_counts": {"type": "object", "description": "{video, audio}: picture streams (a cover picture is not one) and sound streams"},
                               "tags": {"type": "object", "description": "the container's title, artist, album, comment, date and genre tags that are set, keys lower-cased"},
                               "audio_streams": {"type": "array", "description": "every audio stream in file order [{index (the n of -map 0:a:n), codec, channels, channel_layout, sample_rate, language, title}]"},
                               "levels": {"type": "object", "description": "--analyze only, on an input with a video stream: picture levels sampled at 2 fps over the first 20 s, on an 8-bit scale {scale, y_min, y_max, y_avg, y_low_p5, y_high_p95, saturation_avg, looks_like_log, note}; {error} when no frame was analysed. Measured under --dry-run too"}},
                "additionalProperties": True}
    base = {"status": {"enum": ["completed"]}, "output": {"type": ["string", "null"], "description": "path written, or null"},
            "wrote": {"type": "string", "description": "one line about the file written, first in the document: its length, `(ASKED N s: M s longer|shorter)` when the length misses expected_duration by more than 40 ms, the frame and rate, and whether it holds picture and sound; absent under --dry-run and for an output that is not media"},
            "dry_run": {"type": "boolean"}, "commands": {"type": "array", "items": {"type": "string"}, "description": "the ffmpeg command lines this run planned or ran to write its output (render.py and waveform.py: their stages' too), shell-quoted; a line that names a file the tool wrote for the run and removed when it exited (such as a concat list, an ffmetadata file, a drawtext text file, a two-pass log or a stage's intermediate) cannot be run again as printed; a measurement pass is listed only where the tool records it (e.g. loudness.py pass 1, check.py, stabilize.py pass 1), and batch.py lists none of its steps' (each results row's step documents carry their own)"},
            "probe": {"type": "object", "description": "probe of the output when a file was written"},
            "output_identity": {"type": "object", "description": "2.24: {size, mtime_ns} of the file this run wrote, absent under --dry-run; pass it to check.py --expect-identity SIZE:MTIME_NS so the check grades this file and not whatever later sits at the path"},
            "encoder": {"type": "string", "description": "the video encoder the last ffmpeg command used (after any GPU->CPU fallback; under --dry-run the planned one; render.py and waveform.py: their stages' commands included), `copy` for a stream copy; absent when no command encoded video"},
            "hw": {"type": "object", "description": "present when the GPU (VideoToolbox; NVENC off macOS) was asked for (--hw, $FFMPEG_SKILL_HW, a render.py stage, a batch.py item), on export.py when $FFMPEG_SKILL_HW=1 is set but its delivery preset does not take it, and when this ffmpeg build has no libx264/libx265 and an encode ran on VideoToolbox instead: {requested: whether this run's encodes were asked onto VideoToolbox (false for that export, and for the build without libx264/libx265), source: flag|env|auto (auto: nobody asked, the build has no libx264/libx265 and this Apple Silicon machine ran VideoToolbox in its place), used: true|false whether the encoder that ran last is a GPU one (VideoToolbox, NVENC), null under --dry-run (nothing ran) and when this process ran no encode itself (batch.py: its stages are child processes; its top-level hw gathers the items' requested/source/fallback/notes and each results row carries its item's encoder and hw), fallback: a job the GPU encoder refused (encoder open or compression session failure; nothing else is retried) was re-encoded on the CPU, notes: why an encode stayed on or fell back to the CPU, and, when $FFMPEG_SKILL_HW chose the GPU and it ran, what that costs and that --no-hw opts out}. A GPU encode also adds a top-level notes line: its quality is not CRF-equivalent. A kind: ffmpeg failure under --hw / $FFMPEG_SKILL_HW carries encoder and hw too"},
            "encode": {"type": "object", "description": "#576: the settings the last video encode ran with, read off its command line (absent when nothing encoded video): {codec: h264|hevc|av1|prores (or the encoder's own name), crf (null where the encoder takes none: prores, VideoToolbox, NVENC), preset (null where it has none), hw: whether it is a GPU encoder (VideoToolbox, NVENC), policy: {locked, applied: the keys $FFMPEG_SKILL_ENCODE set for this tool's own flags, the call not giving them} or null when the variable is unset}; batch.py: on each results row"},
            "preview": {"type": "boolean", "description": "#576: true when --fast made this a preview (x264 preset veryfast), never a final; absent otherwise"},
            "plan": {"type": "string", "description": "with --plan FILE: the plan document written (the run itself is a dry run)"},
            "verified": {"type": "boolean", "description": "true only with a successful artifact probe or equivalent file check and when every self-check (verification) passed; false under --dry-run"},
            "lossless": {"type": "boolean", "description": "true only when the runner can prove the written artifact came from a successful all-stream copy with no re-encode in the run; false under --dry-run or without execution evidence"},
            "verification": {"type": "array", "items": {"type": "object", "properties": {"step": {"type": "string"}, "ok": {"type": "boolean"}, "stage": {"type": "string"}, "property": {"type": "string"}, "expected": {}, "measured": {}, "delta": {}, "tolerance": {}, "provenance": {"enum": ["specification", "user_specified", "independent_measurement", "input_premeasurement"]}, "attribution": {"enum": ["artifact", "reference", "instrument", "provenance", "unresolved"]}}}, "description": "what the tool itself verified: probe, plus loudness (loudness.py, export platform presets; ok false with reason not_measured when it could not be read), check and compare_project (render), report.py's sections (loudness, compliance, contact_sheet) and batch.py's items (item). render.py also lists every stage's own steps beyond its artifact probe, tagged with `stage` (a cached stage's as recorded), so its `verified` is the conjunction of every stage's. Since 2.18 a step may carry the property it measured with expected, measured, delta, tolerance and the provenance of the expected value; cut, join and export add a `streams` step comparing the output's video/audio streams with the input's; a step with ok false carries `attribution` (unresolved until a tool knows the cause)"},
            "unverified": {"type": "array", "items": {"type": "string"}, "description": "2.18: the properties of the output this tool did not measure (the unverified range), e.g. caption's rendered_placement; `verified` covers the measured properties only"},
            "source_carry": {"type": "object", "description": "what the first input carried besides its picture and sound, compared with the written file: {kept: [...], dropped: [...]} over subtitles, chapters, cover_art, audio_channels (a surround source only), attachments (Matroska attached files, such as a subtitle track's fonts), video_streams (a source with more than one playable picture), creation_time, audio_language, timecode (kept only when the written start timecode is the label of the frame the output starts on: the source's own, or moved there by a tool that moved the picture's start; a join of several ranges writes none). Present only when the source had at least one of them; absent under --dry-run, for a still or GIF output, and when two or more inputs have a picture or sound (render.py: a project whose clips are one file, with no music, replacement, effects track or video layer, is compared with that file). A report, not a check: `verified` does not depend on it. A dropped subtitles/chapters/cover_art/audio_channels/attachments/video_streams also records a source_items_dropped warning"},
            "diagnostics": DIAGNOSTICS_SCHEMA}
    extra: Dict[str, Any] = {}
    if name == "check":
        extra = {"platform": {"type": "string"}, "ok": {"type": "boolean"}, "failed": {"type": "integer"}, "warnings": {"type": "integer"},
                 "input_identity": {"type": "object", "description": "2.24: {size, mtime_ns} of the file graded, the same shape as a writing tool's output_identity"},
                 "levels": {"type": "object", "description": "--levels only: {standard, reference, bit_depth, legal {y, c}: inclusive legal code ranges at the file's depth, window_seconds, frames, out_of_range_pct {y, u, v, chroma}: share of samples outside them (chroma: Cb and Cr samples together), brng_pct (signalstats BRNG: pixels with any component outside the fixed BT.601/709 nominal range), worst_frame {time, y_pct, chroma_pct}, min {y, u, v}, max {y, u, v}, windows: the same per --levels-window seconds ({start, end, ...})}"},
                 "change_scope": {"type": "object", "description": "--expect-changed only, when the two files could be compared: {declared [{start, end, rect}], observed [{start, end, frames, rect [x, y, w, h], peak}]: every span with a tile above the floor, undeclared: the same for the tiles no declaration covers, declared_unchanged: declared spans in which nothing changed, floor (the --change-grid's own unless --change-floor), tile [columns, rows]: the grid used (--change-grid), frames, quiet_peak: the largest tile at or under the floor}. Times are this file's presentation times in seconds, rectangles are displayed pixels; removed [{start, end}]: the --expect-removed spans, in the reference's time"},
                 "audio_change_scope": {"type": "object", "description": "--expect-audio-changed only, when the two files could be compared: {declared [{start, end}], observed [{start, end, windows, peak}]: every run of windows that changed (peak: the largest difference against the signal in dB, null when only the level moved), undeclared: the same for the windows no declaration covers, declared_unchanged: declared spans in which nothing changed, window: seconds per window, floor {relative_db, level_db}, windows, quiet_peak: the largest difference against the signal in a window that did not change, in dB, null when none was above -70 dBFS}. Times are this file's seconds; only whole windows are compared; removed [{start, end}]: the --expect-removed spans, in the reference's time"},
                 "notes": {"type": "array", "items": {"type": "string"}, "description": "present when no --platform was named (youtube was assumed and judgement rows are WARN), when --compare paired a different number of frames than the reference has, or when --expect-changed or --expect-audio-changed compared two files that are not encoded alike"},
                 "checks": {"type": "array", "items": {"type": "object", "properties": {"check": {"type": "string", "description": "row name; --content adds black, frozen and silence; --compare adds similarity; --expect-changed adds change_scope; --expect-audio-changed adds audio_change_scope; --levels adds legal levels; --expect-identity adds identity; audio FAILs when the track is present but silent (peak <= -50 dBFS). A value that could not be read is \"could not measure\", never a PASS: duration FAILs under a --max-duration the caller stated (WARN under the platform table's limit or without one) when the file states no length, and black, frozen and silence are then WARN rows; loudness is WARN for audio shorter than one 400 ms block; --tp without --lufs (custom) measures the true peak row"}, "status": {"enum": ["PASS", "WARN", "FAIL"]}, "value": {}, "expected": {}, "fix": {"type": "string"}, "kind": {"enum": ["format", "judgement"]}, "basis": {"enum": ["requirement", "guidance"], "description": "where the expected value comes from. guidance: the duration and file size rows when their limit is the platform table's upload limit (scripts/_platforms.py, dated UPLOAD_LIMITS_AS_OF); such a row is PASS or WARN, never FAIL, is not counted in failed, and its reason says the uploader checks the platform's current limit. requirement: every other row, and the same two rows under --max-duration / --max-mb (the caller's own limit), which FAIL"}}}}}
    elif name == "caption":
        extra = {"transcription": {"type": "object", "description": "with --transcribe: {engine, model, language, routing (why auto chose it), detected_language when auto detected it}"},
                 "caption": {"type": "object", "description": "cue layout: shifted / wrapped / rebalanced / split / extended / dropped counts, plus wrap ('phrase' or 'measured'), phrase_breaks (1.16), broken_inside_word -- atoms hard-sliced at the column edge because they did not fit alone even at the size floor (1.18.4) -- and overlong -- now residual: a single character alone wider than the column. Burn mode: cues_burned -- non-blank cues that overlap [0, duration] and are drawn -- and cues_outside -- non-blank cues wholly outside it (2.2.6); a burn with no visible cue is refused, kind input. --ass: ass_malformed -- Dialogue lines that could not be read and are not counted -- and with --offset ass_shifted / ass_unshifted -- lines moved, and lines whose timestamps could not be read, copied as they were (each count above 0 is also a diagnostics.warnings entry)"},
                 "tracks": {"type": "array", "description": "--mode mux: one entry per subtitle stream in the output ({index, file, language, title, codec, default, cues, kept_from_input}); a stream the input already carried has file null and kept_from_input true (1.16)"},
                 "subtitle_tracks": {"type": "integer", "description": "--mode mux: how many subtitle streams the output carries"},
                 "emoji": {"type": "object", "description": "how the emoji in the text were drawn (mode, overlays, missing)"},
                 "notes": {"type": "array", "items": {"type": "string"}}}
    elif name == "metadata":
        extra = {"chapters": {"type": "array", "description": "the chapter markers read back off the written file"},
                 "tags": {"type": "object"}, "streams_copied": {"type": "boolean"},
                 "auto_chapters": {"type": "object", "description": "--auto-chapters: {source, min_chapter, max_chapters, proposed, kept, titles, chapters, description_block, files}. titles is always 'placeholder' -- the skill proposes where a chapter starts, never what it is called (1.16)"},
                 "notes": {"type": "array", "items": {"type": "string"}}}
    elif name == "waveform":
        extra = {"audiogram": {"type": "object", "description": "{style, background ('image' or 'color'), image, position, vis_height, platform, captions, title, stages, verified} on visualization video runs"},
                 "waveforms": {"type": "array", "description": "--at: one row per written PNG {output, time, start, end, window_seconds, marker_x}; seconds are on the input's clock"},
                 "planned_waveforms": {"type": "array", "description": "--at under --dry-run: the paths and planned windows, with no PNG written"},
                 "outputs": {"type": "array", "items": {"type": "string"}, "description": "--at: PNG paths in request order, planned under --dry-run"},
                 "silent": {"type": ["boolean", "null"], "description": "true when the input audio's whole-file peak is at or below --silence-threshold (default -50 dBFS) and --on-silent warn (default) rendered the flat line anyway, with a notes line; false when audible; null under --dry-run (nothing measured). --on-silent fail refuses as kind input instead; verified is unaffected"},
                 "notes": {"type": "array", "items": {"type": "string"}}}
    elif name == "scenes":
        extra = {"file": {"type": "string"}, "duration": {"type": "number"}, "scene_count": {"type": "integer"}, "scenes": {"type": "array"}, "audio_peaks": {"type": "array"},
                 "shots": {"type": "array", "description": "--shots (1.18): [{start, end, label, flow_magnitude}]"},
                 "audio_peaks_db": {"type": "array", "description": "--audio-peaks (1.18): [{time, level}] measured dBFS, distinct from audio_peaks above"},
                 "speech": {"type": "array", "description": "--speech (1.18): [{time, speech_music_ratio}]"},
                 "audio_only": {"type": "boolean", "description": "After 3.2.0: present (true) when the input has no video stream: no scene detection ran and the file is one scene, 0 to its duration"},
                 "beats": {"type": "array", "description": "--beats (1.17): the regular beat grid, seconds"},
                 "beat_grid": {"type": "object", "description": "--beats (1.17): {supported_beats, tempo_bpm, interval, confidence, phase, onsets, supported, unsupported, method, step_s (the envelope's real step: 220/22050 s for --beat-step 0.01, after 3.2.0), range_bpm, usable, onset_refinement (after 3.2.0: pcm-window-ratio when each onset was placed on the decoded samples, else null), alternatives (up to 5 other grids the audio repeats at, another tempo or the same on another phase, strongest first: {tempo_bpm, phase, strength})}"}}
    elif name == "silence":
        extra = {"silences": {"type": "array"}, "keep": {"type": "array"}, "input_duration": {"type": "number"}, "kept_duration": {"type": "number"}, "removed_seconds": {"type": "number"},
                 "margins": {"type": "object", "description": "{lead, tail}: the seconds of each silence kept before speech starts (--margin-lead) and after it ends (--margin-tail); both are --margin unless one is named; absent under --filler with neither --speech-aware nor a sentence flag, which removes no silences"},
                 "silence_positions": {"type": "array", "description": "--sentence-min-silence / --sentence-margin-tail: per entry of silences, sentence_end when the transcript word before it ends in sentence-final punctuation, else inside"},
                 "sentence": {"type": "object", "description": "--sentence-min-silence / --sentence-margin-tail: {min_silence, margin_tail (the floor and tail given to a silence after a sentence end), source, word_timings, sentence_end_words (transcript words that end a sentence; 0 means none did, so every silence used --min-silence and --margin-tail), silences (how many of silences are sentence_end)}"},
                 "removed_seconds_total": {"type": "number", "description": "--filler: seconds removed in all, silence plus filler words (removed_seconds stays the silence alone)"},
                 "cut_points": {"type": ["array", "null"], "description": "2.22: per cut {source_time, output_time, edge (out|in), rms_dbfs (the loudest channel 50 ms either side on the source; null for digital silence), filler (true on a removed filler word's edge)}; null when the source could not be decoded for it (cut_levels_unmeasured warning)"},
                 "cut_warnings": {"type": ["array", "null"], "description": "the cut_points (not filler cuts) within 10 dB of --threshold: where to listen (a cut_near_sound warning); verified is unchanged"},
                 "timemap": {"type": "string", "description": "--timemap FILE: the source-to-output time map written (JSON or CSV)"},
                 "audition": {"type": "object", "description": "--audition DIR (#581): {dir, index (DIR/index.json: the same document, with source in place of index), seconds, height (the clips' lines: at most 360, never enlarged; null for a sound-only cut), count, cuts: [{cut_index, source_out, source_in, output_t (the join's time in the cut), clip (DIR/cut_NNN.mp4, .m4a for a sound-only cut), clip_source ([[start, end], [start, end]]: the source times the clip joins), join_at (seconds into the clip), duration and audio (measured on the written clip; null under --dry-run)}]}. One clip per join between two kept ranges, made by the join the cut itself uses (no fade), each side at most --audition-seconds and at most its own range; a range removed at the file's start or end joins nothing and has no clip. Written under --list too (the clips are all that is rendered), before the cut otherwise (they need none), nothing under --dry-run"},
                 "silence_kinds": {"type": "array", "description": "2.20: per detected silence, digital (at or below -90 dBFS) or below_threshold"},
                 "silence_breakdown": {"type": "object", "description": "2.20: {digital, below_threshold}: the count and seconds of each, with the level that defines it"},
                 "hint": {"type": "string", "description": "when nothing sat below --threshold: the peak of the quietest --min-silence stretch and the --threshold 3 dB above it that finds that pause"},
                 "speech_aware": {"type": "object", "description": "--speech-aware (1.18): {min_silence, floor, breaths_kept, breaths_kept_seconds, breaths}"},
                 "filler": {"type": "object", "description": "--filler: {lang, source (whisper-json:FILE | whisper:ENGINE | parakeet:ENGINE), engine, transcription (with --transcribe: {engine, model, language, routing}), removed, removed_count, matched_untimed (listed words in the transcript with no usable timing, not removed), matched_too_long (listed words longer than a filler, kept), ...}"}}
    elif name == "sync":
        extra = {"reference": {"type": "string"}, "second": {"type": "string"}, "offset_seconds": {"type": "number"}, "confidence": {"type": "number"}, "meaning": {"type": "string"}, "drift": {"type": "object"},
                 "sources": {"type": "array", "description": "1.18: [{path, offset_s, confidence, drift_ppm}], one per SOURCE; the only per-source shape once more than one SOURCE is given; with --fix-drift each also carries drift_skipped_reason"},
                 "drift_skipped_reason": {"type": ["string", "null"], "enum": ["too_short", "low_confidence", None], "description": "--fix-drift, one SOURCE: why the drift correction was not applied (too_short: no tail window far enough from the head; low_confidence: the tail did not correlate), null when it was; also a diagnostics.skipped entry, drift_correction_skipped"}}
    elif name == "look":
        extra = {"outputs": {"type": "array", "items": {"type": "string"}},
                 "comparisons": {"type": "array", "description": "--compare only: {output, input_seek, compare_seek} per PNG. Seek positions are requested seconds on the two input clocks, also reported in a dry run. They convey no match verdict."},
                 "guides": {"type": "array", "description": "--guides only: each outline drawn on the PNG, {guide: action|title, fraction (0.93 / 0.90 of the frame, SMPTE ST 2046-1), of: frame} or {guide: 4:3, window, action: 0.90, title: 0.80}; drawn on the preview only"}}
    elif name == "render":
        extra = {"stages": {"type": "array", "items": {"type": "string"}}, "check": {"type": ["object", "null"], "description": "check.py's document for a \"check\" stage with a platform, \"content\": true, or both; when check.py printed none, a failure document with error.reason check_output_unparsed"},
                 "cache": {"type": ["object", "null"], "description": "--cache: {dir, ffmpeg, hits, misses, miss_reasons: [{stage, reason: not_cached|sidecar_missing|artifact_missing|sidecar_corrupt|artifact_truncated|no_output_path|destination_not_owned, ...}], saved_seconds, entries, would_hit (--dry-run)}"},
                 "caption_srt": {"type": ["string", "null"], "description": "the captions stage's SRT generated from a captions \"text\" cue file, delivered as <output>.srt beside the output (guarded with the output, before the first stage: an existing file is refused without --overwrite, an input is never replaced); under --dry-run the planned path; null when there is none (captions from \"srt\" or \"ass\", --stop-after before export) or it was not delivered (a caption_srt_not_delivered skip: the stage came from --cache, or the export trimmed the delivery so the cue times are not its own)"},
                 "caption": {"type": ["object", "null"], "description": "the caption stage's own block, forwarded verbatim from caption.py (cue-layout counts and fit-size keys); null without a caption stage"},
                 "snap": {"type": ["object", "null"], "description": "a project's \"snap\": cut.py's snap block for the first snapped clip, with every clip's in clips; null when nothing was snapped"},
                 "render_path": {"type": "string", "enum": ["fused", "staged"], "description": "#357: fused when the picture and the sound were encoded once (one uncut clip whose stages are fit, captions, graphics, still or text overlays, loudness and a platform export: each stage planned by its own tool, the export reading the source through their filters), staged when each stage wrote a file; on a result that reached the delivery"},
                 "render_path_reason": {"type": ["string", "null"], "description": "#357: why the render was staged, null when fused: staged_requested (--staged), cache, stop_after, preview, no_encoding_export, export_not_a_platform_preset, clips_cut_or_joined, audiogram_stage, silence_stage, graphics_stage (a plan not read into the one graph), overlays_stage (a video or keyed layer, or one not read into the one graph), audio_stage, source_variable_frame_rate, source_rotated_or_anamorphic, source_hdr, source_subtitle_or_data_streams, source_several_audio_tracks, fit_not_planned / captions_not_planned / loudness_not_planned (the stage refused or failed its plan; the staged path runs it and says why), fit_not_one_picture_chain (a retime, trim or fade), fit_changes_frame_rate, captions_not_one_picture_chain (a sound filter, or a graph over another stream)"},
                 "intermediate_preset": {"type": ["string", "null"], "description": "2.15: the x264/x265 preset of the intermediates (stages before an encoding export; clip cuts before a join of 2+ clips): --intermediate-preset, superfast since 2.16; null when no stage received it (--fast, a copy export, a --stop-after before them)"},
                 "notes": {"type": "array", "items": {"type": "string"}, "description": "each stage's own notes, prefixed with its tool (\"export: loudness ... is outside x's ...\")"},
                 "compare_project": {"type": ["object", "null"], "description": "--compare-project OLD.json (#442 phase 4): {project, reference: OLD's output, the previous render; differences: [{key, picture: [[start, end]] or \"whole\", sound: \"whole\", removed: [[start, end]]}], one per project key that differs, expect_changed / expect_audio_changed / expect_removed: the check.py values derived from them (picture and sound spans in this render's time, removed spans in the previous render's; [\"none\"] when nothing may change; null for a stream the previous render lacks), check: check.py --compare's document, ok: whether its change_scope and audio_change_scope rows passed (its other rows are not this question); check and ok null under --dry-run}. ok false fails the render (kind verification); null without the flag"},
                 "plan": {"type": "string", "description": "when the argument was a plan.json (written by <tool> --plan): its path"},
                 "plan_sha256": {"type": ["string", "null"], "description": "plan execution: sha256 of the plan file as executed"},
                 "unbound_inputs": {"type": "array", "items": {"type": "string"}, "description": "plan execution: inputs that did not exist when the plan was made, so carry no fingerprint and were not checked (also a diagnostics.warnings entry, code plan_unbound_inputs)"},
                 "tool": {"type": "string", "description": "plan execution: the tool the plan ran"},
                 "tool_result": {"type": "object", "description": "plan execution: the tool's own --json document"},
                 "timeline": {"type": "object", "description": "--export-timeline: format, rate, duration, frames, clips, transition, "
                              "transition_frames, music, markers, notes, and not_exported (what the project asks for that an "
                              "editor timeline cannot carry)"},
                 "templates": {"type": "array", "description": "--list-templates --json: one row per shipped template, {template, "
                               "destination, frame: {width, height} or null (audio), fit, max_duration, lufs, safe: {top, bottom, "
                               "left, right}}; without --json the same rows are a table"}}
    elif name == "verify":
        extra = {"report": {"type": ["string", "null"]},
                 "files": {"type": "array", "description": "one entry per file: {file, probe, steps, skipped}. A step is {step, ok, seconds, error (one line, for the table)}, plus the tool's verified when it completed, and on a failure its own kind, reason, message, details and exit_code (reason step_timeout or step_output_unparsed when the tool printed no failure document); skipped lists the steps that do not apply as {step, reason: quick|no_video|no_audio|not_hdr|not_multichannel|input_unreadable, message}"},
                 "failed": {"type": "integer"}, "total": {"type": "integer"},
                 "out_dir": {"type": ["string", "null"], "description": "the folder the steps' outputs are in when they are kept: --out, or with --keep alone a new folder that outlives the run; null when they were written to a temporary folder and deleted"}}
    elif name == "batch":
        extra = {"results": {"type": "array", "description": "one row per input, every input (an interrupted batch included): ok (every step completed), verified (every step also verified what it wrote; false under --dry-run, except on a row served from the cache, cached: true, which carries what the run that stored it verified, as a real run's served row does) and unverified ([{step, tool, failed}] naming the steps that did not); a failed row's error {step, tool, kind, message, code, reason, details, hint, exit_code} from the failing step's own document; diagnostics from its steps (tagged with step); cache_miss {reason: output_missing|output_changed|entry_unverifiable|entry_predates_output_check, ...} when a cache entry was not served (entry_predates_output_check: the recipe has a step that names no {out} and the entry was stored before batch checked such a step's own output, so it runs once more and is stored again), or {reason: side_input_unresolved, step, argument} for an item never served from the cache because a later step names a side input built from its {in} (an intermediate that does not exist before the item runs; a first step's {in}-derived side input is keyed by its content per item); skipped \"timeout\" or \"interrupted\" for an item that never started, \"recipe_refused\" for one not started because an earlier item's step wrote a file without naming {out} (error.reason step_writes_without_out) and interrupted true for one stopped while running (with kept: the final path, when the stopped last step had written a file there that was not there before it started, as export.py --normalize keeps its encode: on disk, unverified); under --watch, skipped \"settling\" (ok false, not cached) for a source that changed since the previous poll, or, first seen, was modified within one poll interval: it is processed on a later pass. A row whose recipe ran cut.py carries cut_reencoded (each cut.py call's reencoded) and cut_reencode_reasons (each reason those calls named, once per call), and under --dry-run cut_possible_reencode_reason (per cut.py call, that call's possible_reencode_reason: what a real run may still re-encode a planned copy for), except on a row served from the cache (cached: true), whose cut_reencoded and cut_reencode_reasons are what the run that stored it measured"},
                 "processed": {"type": "integer"}, "total": {"type": "integer"},
                 "cut_stream_copy": {"type": ["object", "null"], "description": "cut.py calls across the folder: {calls, stream_copy, reencoded, stream_copy_rate}; under --dry-run the calls' plans, where a planned stream copy may still re-encode in a real run (cut.py's possible_reencode_reason), and the calls of a row served from the cache (cached: true) as the run that stored it measured them, as a real run counts them; null when no cut.py step ran"},
                 "cut_reencode_reasons": {"type": ["object", "null"], "description": "how many cut.py calls named each reencode_reason ({} when none re-encoded); a re-encoded call whose row came from a cache an earlier 2.x batch wrote, which recorded no reasons, counts as unknown; null when no cut.py step ran"}}
    elif name == "report":
        extra = {"report": {"type": "string"}, "check": {"type": ["object", "null"], "description": "check.py's document for --platform; null when it was not asked for or could not run (a failing compliance verification step then says why)"}}
    elif name == "export":
        extra = {"picture": {"type": "object", "description": "after an export with both preset frame dimensions and scaling enabled: measured pad, blur-fill foreground or crop rectangle in the written frame (same fields as fit.py); omitted under --dry-run"},
                 "repair": {"type": "object", "description": "--repair (2.24): {before, after}, each {timestamp_warnings, decode_errors} counted over one full decode at -v warning"},
                 "loudness": {"type": "object", "description": "platform presets with audio: the written file's lufs/tp against target_lufs/target_tp. ok is true when inside the spec. normalized says whether export ran loudness.py to correct the file. silent true (lufs \"-inf\", ok false, normalized false) when the written audio is silent. measured false (lufs, tp and ok null, reason not_measured) when unreadable; too_short true (lufs and ok null, tp measured) for audio shorter than one 400 ms gating block."},
                 "alpha_mode": {"enum": ["straight", "premultiplied"], "description": "alpha presets only (prores4444, prores4444xq, qtrle, vp9-alpha, hap-alpha, png-sequence): how the colour was written, from --alpha-mode (default straight). The `alpha` verification step compares the written file's alpha with the source's frame by frame, tolerance 2 of 255 per frame (comparison: {ok, paired, worst_delta, worst_frame}; with a different frame count the mean and the most transparent frame, paired false; frames: {expected, measured}, each {mean, min, frames}); `codec` compares the written codec and profile with the preset's"},
                 "key": {"type": "object", "description": "--preset key-fill only: the key file {output (<out stem>_key.mov), identity, sha256, timecode (the source's start timecode written on both, or null)}. Verification adds key_fill_pair (width, height, frame count, rate and the video streams' lengths equal on both files) and key_level (the key's level against the source's alpha frame by frame, tolerance 2 of 255); the source's subtitle/data streams are not written (non_av_streams.dropped, reason key_fill)"},
                 "fill_sha256": {"type": "string", "description": "--preset key-fill only: the fill file's SHA-256 (the key's is key.sha256)"},
                 "sequence": {"type": "object", "description": "--preset png-sequence only (#841): {frames, rate (the source's r_frame_rate), start_timecode, pix_fmt (rgba, or rgba64be for a source deeper than 8 bits), width, height}; the folder is in outputs, and verification adds frames (the count against the source's) beside alpha"},
                 "outputs": {"type": "array", "items": {"type": "string"}, "description": "--preset png-sequence only: [the folder of frames] (top-level output is null)"},
                 "manifest": {"type": "string", "description": "--preset png-sequence only: the folder's manifest.json, which holds sequence's fields and files [{name, sha256}]"},
                 "trimmed": {"type": "object", "description": "present when the source was longer than the preset's platform maximum and the export was cut to it (no --allow-long): {from, to} in seconds; notes says so too"},
                 "non_av_streams": {"type": "object", "description": "the source's subtitle and data streams: {kept: [{type: subtitle|data, index (n-th of its type), codec, language (subtitle), output_codec}], dropped: [{type, index, codec, language, reason: write_failed|gif|key_fill|not_in_output}]}, read back from the written file (under --dry-run, as planned). A subtitle track is copied when the container holds it as it is, else converted to the container's text track (mov_text in .mp4/.mov, SubRip in .mkv); a trimmed export cuts it at the same point. Both lists are empty for a source with neither"},
                 "dropped_non_av_streams": {"type": "boolean", "description": "true when non_av_streams.dropped is not empty; a notes line says so too"},
                 "notes": {"type": "array", "items": {"type": "string"}}}
    elif name == "loudness":
        extra = {"measured": {"type": "object", "description": "the loudnorm measurement of the input (input_i, input_tp, input_lra, input_thresh, target_offset); with --measure-only it is the whole result. silent true (input_i \"-inf\") when the audio has no sound; too_short true (input_i null, input_tp measured) when it is shorter than one 400 ms gating block: not silence, and a normalisation is refused with error.reason audio_too_short. Every value null under --dry-run for an input that does not exist yet (diagnostics.skipped: measurement_input_pending)"},
                 "targets": {"type": "object", "description": "the requested lufs / tp / lra"},
                 "result": {"type": "object", "description": "the written file measured again (input_i, input_tp, input_lra, ...), plus tp_ceiling_used, audio_bitrate_used, encodes and loudnorm_mode (linear, or dynamic when loudnorm could not apply one linear gain: the input's true peak plus the gain passes the ceiling, or its range is 0 or above --lra); note says why the loudness missed the target, naming dynamic mode when that is the cause. A loudness step on an output with no integrated loudness is ok false with reason not_measured"},
                 "versions": {"type": "array", "description": "--versions only (output is then null): one row per target, {target, output, targets, result}; every row's loudness and duration steps are in verification with a `version` key, and verified is true only when every version met its own target"},
                 "outputs": {"type": "array", "items": {"type": "string"}, "description": "--versions only: the files written, in the order asked"}}
    elif name == "color":
        extra = {"dropped_non_av_streams": {"type": "boolean"},
                 "sdr_path": {"enum": ["tonemap", "gamut"], "description": "--to-sdr only: tonemap for PQ / HLG / Dolby Vision (and --force on an untagged file); gamut for BT.2020 primaries on an SDR transfer, converted to BT.709 without a tone map"},
                 "notes": {"type": "array", "items": {"type": "string"}, "description": "--to-sdr: which path was taken and why; --retag: why the video was re-encoded (the stream copy failed, or ffprobe still read the old tags on it)"},
                 "reencoded": {"type": "boolean", "description": "--retag: true when the stream copy could not carry the tags and the video was re-encoded with them on its frames"},
                 "measurements": {"type": "object", "description": "--correct only: signalstats levels of input and output"},
                 "legalize": {"type": "object", "description": "--legalize only: {standard, reference, legal {y, c}, output}: output is check.py --levels' levels document for the written file (window 0); its verification step legal_levels fails when one frame keeps more than 1 % of its luma or chroma samples out of range after the encode"}}
    elif name == "loop":
        extra = {"boomerang": {"type": "boolean", "description": "--boomerang: frames 0..N-1 then N-2..1, repeated, so neither turnaround frame is shown twice"},
                 "crossfade": {"type": "number", "description": "--crossfade only: the fade used, in seconds, rounded to whole frames; one repeat is the clip minus this"},
                 "expected_duration": {"type": "number", "description": "seconds requested: --duration, or --times x one repeat (the clip, the clip minus the crossfade, or a boomerang round trip); the duration verification step compares the file against it within 1.5 frames"},
                 "seam": {"type": "object", "description": "not with --boomerang: the first seam of the written file measured (at: between_repeats, or end_to_start for one repeat; time; video_step and video_typical_step, the mean luma change across the seam and the median one between neighbouring frames on a 64x36 grey copy, 0-255; audio_level_step_db, the RMS level 20 ms after the seam minus 20 ms before). A measurement, not a pass/fail: a step far above the typical one is a visible jump"},
                 "notes": {"type": "array", "items": {"type": "string"}, "description": "--boomerang on a source with audio: the audio was dropped"}}
    elif name == "cut":
        extra = {"expected_duration": {"type": "number", "description": "seconds requested"},
                 "mode": {"enum": ["copy", "hybrid", "accurate", "smart"], "description": "copy: nothing re-encoded at any stage, the join included; accurate: --accurate was asked for or forced (or --smart fell back, reason in smart.reason); hybrid: asked for lossless but a segment or the join re-encoded anyway (reencode_reason says why); smart: --smart re-encoded only the partial GOPs at the cut points and copied the rest, verified"},
                 "possible_reencode_reason": {"type": "array", "items": {"enum": ["copy_failed", "stream_lost", "tolerance", "concat_fallback", "smart_fallback"]},
                                              "description": "--dry-run only (else []): the reencode_reason values a real run may still add to a plan of mode copy or smart, which it would then report as hybrid or accurate, since the dry run does not write or measure the output cut (a --segments dry run does read the source's packets; see below): copy_failed and stream_lost on every planned copy; tolerance when a copied part is judged by its written length (a single segment, video or audio-only; a --segments part of a source with no B-frames, a Matroska/MPEG-TS part, or an audio-only part; not under --tolerance -1), so a copy that lands --tolerance or more from the requested cut is re-encoded; concat_fallback on a --segments stream-copy join; smart_fallback for mode smart, whose checks run on the written cut. A notes line says the same. [] for a plan that already re-encodes. A --segments dry run reads the source's packets and judges each part against --tolerance from them, as a real run does; tolerance is listed when a part is also judged by its written length"},
                 "smart": {"type": "object", "description": "--smart only: {applied: true, parts [{segment, kind: reencode|copy, start, end, frames}], reencoded_frames, copied_frames, matched (the source parameters the re-encoded parts reproduce: codec_name, profile, level, pix_fmt, width, height, sample_aspect_ratio, has_b_frames, colour tags), encoder (the libx264 arguments), checks {frames, grid_worst_seconds, copied_packets_equal, frames_decoded_equal, time_base}, time_base}; or {applied: false, reason, reason_code} when the cut could not be made or did not verify and the whole cut was re-encoded instead (reason_code: no_video, pending_input, vfr, codec, hold, params_unreadable, container, pix_fmt, profile, interlaced, reorder_depth, frame_rate, hdr, packets, no_frames, segments, av_offset, open_gop, seek, encode, copy_count, encode_count, params_mismatch, frames, decode, time_base)"},
                 "audition": {"type": ["object", "null"], "description": "--audition DIR (#581): silence.py's audition document for the joins of this cut, cut from the written file after the cut: {dir, index, seconds, path (the cut's mode: copy joins at the keyframes it landed on, accurate/hybrid/smart on the frame), made_from (the output), height, count, cuts: [{cut_index, source_out, source_in (where the parts end and begin on the source: snapped_segments for a copy), output_t, clip, clip_source ([[start, end]]: the range of the written cut the clip holds), join_at, duration, audio}], commands (the clips' ffmpeg lines; the result's commands and encoder are the cut's)}; null without --audition; nothing written and duration null under --dry-run"},
                 "requested_start": {"type": ["number", "null"], "description": "one segment: the requested start, clamped to the media's duration (null for --segments)"},
                 "requested_end": {"type": ["number", "null"], "description": "one segment: the requested end, clamped to the media's duration (null for --segments)"},
                 "requested_segments": {"type": ["array", "null"], "description": "--segments: [[start, end], ...] requested, clamped to the media's duration (null for one segment)"},
                 "snapped_segments": {"type": ["array", "null"], "description": "a stream copy of video, measured against the source's keyframes: [[in, out], ...], one pair per segment, on the source's clock, where the copy can land (compare requested_start/requested_end/requested_segments): in is the keyframe it begins at, or the first picture at or after the start when an MP4 edit list hides the pre-roll; out is the end keyframe of a --segments part, or the requested end (a copy ends within a frame and the source's reorder depth of it). The step cut_total_duration holds the written length to the sum of the spans. null for a re-encode, an audio-only copy and --dry-run"},
                 "word_segments": {"type": ["array", "null"], "description": "--word-segments (#449): one entry per range: {words: [first, last] word indices, text, transcript: [start of the first word, end of the last] as the transcript has them, onset: null without --onset-search, else {transcript, measured} or {transcript, measured: null, reason} (not measured: no rise in the window, the transcript time was used), cut: [start, end] seconds actually cut, on the source's frame grid}; null otherwise"},
                 "requested_duration": {"type": "number", "description": "the requested length, as expected_duration"},
                 "output_duration": {"type": ["number", "null"], "description": "the written file's length, measured (null under --dry-run)"},
                 "duration_delta_seconds": {"type": ["number", "null"], "description": "output_duration minus requested_duration (null under --dry-run)"},
                 "nearest_keyframes": {"type": ["array", "null"], "description": "the keyframes within 5 s of a start whose stream copy snapped past --tolerance and was re-encoded (null otherwise)"},
                 "snap": {"type": ["object", "null"], "description": "--snap beats: {mode, tolerance, confidence, tempo_bpm, grid, grid_points, moved, snapped, unchanged, source}; null otherwise"},
                 "dropped_audio_streams": {"type": "integer", "description": "audio tracks of the source this cut did not write (cut writes one, on a stream copy as on a re-encode); 0 for a source with one or none. A notes line and an audio_tracks_dropped warning say so too"},
                 "duration_error_ms": {"type": ["number", "null"], "description": "written minus requested, measured by ffprobe (null under --dry-run)"},
                 "precision": {"enum": ["packet", "sample", "codec_frame", "frame"],
                               "description": "since 3.0.0 the least exact segment's (as least_exact_precision; 2.x: the whole run's, packet only when nothing re-encoded): packet: stream copy on a packet/keyframe boundary; sample: decoded audio trimmed to the sample, lossless output; codec_frame: sample-trimmed then framed by a lossy encoder (priming delay adds to the length); frame: re-encoded video"},
                 "least_exact_precision": {"enum": ["packet", "sample", "codec_frame", "frame"],
                                           "description": "the least exact segment's precision (the order packet, codec_frame, frame, sample); differs from precision only for an audio-only --segments join of copied and re-encoded parts"},
                 "keyframe_snapped": {"type": ["boolean", "null"], "description": "since 3.0.0 equal to start_snapped: a copied start really moved (2.x: precision was packet, the run a stream copy end to end)"},
                 "start_snapped": {"type": ["boolean", "null"], "description": "measured: true when a copied segment's picture starts more than one frame from its requested start (the keyframe the copy's seek lands on, measured with the seek ffmpeg makes); false when every start is where asked (an MP4 edit list hides the pre-roll, the start is a keyframe, an audio-only copy, or everything re-encoded); null when a copied start was not measured (--dry-run)"},
                 "reencoded": {"type": "boolean"},
                 "reencode_reason": {"type": "array", "items": {"enum": ["requested", "codec", "vfr", "vfr_inconclusive", "pcm_container", "copy_failed", "stream_lost", "tolerance", "concat_fallback", "smart", "smart_fallback"]},
                                     "description": "why anything was re-encoded, distinct values in first-seen order ([] when nothing was): smart (--smart re-encoded the partial GOPs at the cut points), smart_fallback (--smart could not be made or verified: the whole cut was re-encoded, smart.reason says why), requested (--accurate), codec (--codec), vfr (a variable-frame-rate source forced --accurate), vfr_inconclusive (its frame timing could not be measured), pcm_container (compressed audio into a .wav), copy_failed (the stream copy errored), stream_lost (the copy wrote no video or no audio, as an MPEG-TS copy with no keyframe in its window does), tolerance (a keyframe snap past --tolerance), concat_fallback (--segments parts could not be joined by stream copy)"},
                 "segment_precision": {"type": ["array", "null"], "items": {"enum": ["packet", "sample", "codec_frame", "frame"]},
                                       "description": "--segments only: each segment's precision in order; least_exact_precision is the least exact of them (null for a single segment)"},
                 "edit_list": {"type": "boolean", "description": "a single MP4/MOV stream copy kept the edit list it wrote instead of -avoid_negative_ts make_zero, so the keyframe's pre-roll is stored but hidden and the picture and the sound start at the requested time (the default since 3.0.0; false under --no-edit-list and for every other path)"},
                 "stored_preroll_seconds": {"type": ["number", "null"], "description": "with edit_list: seconds decoded from the keyframe the copy's seek lands on up to the requested start and hidden by the edit list (a player that ignores edit lists shows them); null otherwise"},
                 "av_start_skew_seconds": {"type": ["number", "null"], "description": "the output's audio start minus its video start (null when either is missing or under --dry-run); reported, never repaired: on a stream copy only, a warning in notes when it is more than max(2 frames, 0.1 s) away from the source's own skew where the copy's picture starts (the keyframe it began from; the requested start with an edit list), naming --accurate (and the edit list for a single MP4/MOV copy whose start snapped under --no-edit-list)"},
                 "notes": {"type": "array", "items": {"type": "string"}, "description": "stored pre-roll behind an edit list, or an edit-list copy judged by its video; an A/V start skew with its remedies; a source --vfr-guard average took for VFR whose sampled timing is constant (naming --vfr-guard sampled), or a sampled measurement that forced or (--vfr-guard off) skipped a re-encode; a --segments segment ended with the video, or held on its last frame for its sound; a --segments join re-cut because the source uses open GOPs, because a later B-frame .mp4/.mov segment starts between keyframes, or because its join check failed; under --dry-run, a plan of mode copy or smart that a real run may still re-encode (possible_reencode_reason)"},
                 "vfr_check": {"type": "object", "description": "the sampled frame timing of a video input that could still stream-copy: under --vfr-guard average (2.x's default) only when its nominal and average frame rates differ, which re-encodes it (reason vfr) whatever the sample says; under sampled (the default since 3.0.0) or off on every such input (absent for audio-only input or output, --accurate, --codec, or a --dry-run input a plan has not written yet): {heuristic: true, measured, method: \"sampled\", guard, windows, deltas}. measured is sampled_cfr (every packet interval in up to five 6 s windows within a tick, at least 1 ms and at most half a frame, of its window's median, and the windows agree; the file-start window's first interval is ignored, and a seeked window is read from its first keyframe on, because a seek lands mid-GOP and the frames before it are not a full run), vfr (under sampled, forces a re-encode, reason vfr) or inconclusive (fewer than 20 intervals or ffprobe failed; under sampled, reason vfr_inconclusive). --vfr-guard off keeps the copy either way, with a note. Variable timing between the windows is not seen"},
                 "lossless_alternative": {"type": ["string", "null"], "description": "when a lossless cut re-encoded because of the keyframe snap: the --start that would stream-copy instead, and how far it is from the request"},
                 "join_check": {"type": ["object", "null"], "description": "--segments video stream-copy join: the written file measured by demuxing, {packets, expected_packets, max_step_seconds, audio_offset_ms, audio_parts_checked, ok}. expected_packets counts the source's video packets from each part's start keyframe to its end (or the end of the video); max_step_seconds is the largest presentation step (null when vfr_check measured anything but sampled_cfr, e.g. a --vfr-guard off join of variable timing, which checks the count only), and each step at a join must be the step its parts predict within 1 ms; audio_offset_ms is, per part, its sound's shift minus its picture's (+ = sound late) from audio packets matched by CRC32 to the source stream shaped like the joined audio (FFmpeg's default selection may copy one other than a:0; an MPEG-TS source's AAC is hashed without its ADTS headers) (null for a part with no unique match, e.g. digital silence; null as a whole when the source has no audio or the video check failed), and audio_parts_checked counts the measured parts; ok is the conjunction (counts, steps, every measured part within 5 ms), and false means the join was re-cut from the source (concat_fallback) and this is the failed measurement. null for a single segment, audio, --dry-run, --accurate/--codec/a forced re-encode, a segment that re-encoded, or a join that fell back before a copy join was attempted (open GOPs, a later B-frame segment starting between keyframes, parts that differ, a concat error)"},
                 "declick_ms": {"type": ["number", "null"], "description": "--segments joined by the re-encode (--accurate, a forced re-encode or concat_fallback): the fade in ms asked for on each side of every join, so butted cuts do not click (20 by default, --declick-ms; 0 under --no-declick; the file's own start and end are not faded). Each fade is capped at half its segment, so a segment shorter than twice this is faded for half its length. null when there is no join to fade: a single segment, a source with no audio, or a stream-copy join, whose sound is copied and not faded"},
                 "segment_end_snap_seconds": {"type": ["array", "null"], "items": {"type": ["number", "null"]}, "description": "--segments stream-copy join: per segment, the signed seconds its end moved to the keyframe the copied part stops at (the first keyframe at or after the requested end, never an earlier one; null for a part that runs to the end of the video, a part of a source with no B-frames, which is cut to its requested end as in every 2.x release, or a Matroska/MPEG-TS part, which is not snapped). null as a whole unless the output is those copied parts: a single segment, audio, --dry-run, or any re-encode or fallback"}}
    elif name == "multicam":
        extra = {"cuts": {"type": "array", "description": "[[start, end, camera], ...] on the reference timeline: the camera actually rendered. A range whose camera had not started yet plays camera 0, and diagnostics.fallbacks names the camera asked for (code camera_not_started)"},
                 "offsets_seconds": {"type": "array"}, "confidence": {"type": "array"},
                 "drift_ppm": {"type": "array", "items": {"type": ["number", "null"]}, "description": "--fix-drift: per input, the drift measured against the reference (the reference itself 0, the clock); null for a camera whose drift was not measured, with the reason in drift_skipped_reason (also a diagnostics.skipped entry, drift_correction_skipped)"},
                 "drift_skipped_reason": {"type": "array", "items": {"enum": ["too_short", "low_confidence", None]}, "description": "--fix-drift: per input, why its drift was not measured (too_short: no tail window far enough from the head; low_confidence: the tail did not correlate), null when it was and for the reference"}}
    elif name == "join":
        extra = {"mode": {"enum": ["video", "audio", "copy"], "description": "copy: --copy --transition none wrote a stream copy"}, "clips": {"type": "integer"}, "transition": {"type": "string", "description": "none (the default: end to end) or the transition asked for"},
                 "expected_duration": {"type": ["number", "null"], "description": "clip lengths minus the transitions; null under --dry-run while an input is pending (its length is unknown)"},
                 "frame_rate": {"type": "string", "description": "video mode only: the join's frame rate as an exact fraction (\"30000/1001\"), the rate every clip length and xfade offset is counted in"},
                 "clip_frames": {"type": "array", "items": {"type": "integer"}, "description": "video mode only: per clip, the whole frames of frame_rate it holds in the join (its picture's, or the frames that cover a sound running more than a frame past it); its sound is cut to the samples those frames last. A pending --dry-run input counts 0"},
                 "transition_frames": {"type": "integer", "description": "video mode only: the frames each xfade/acrossfade overlaps (--duration rounded to whole frames, at least 1; 0 for --transition none)"},
                 "sample_rate": {"type": "integer", "description": "audio mode only"}, "channels": {"type": "integer", "description": "audio mode only"},
                 "video": {"type": "boolean", "description": "false in audio mode: the output has no video stream"},
                 "skipped": {"type": "array", "description": "inputs --on-missing skip left out: [{index, path, reason}] ([] when none were)"},
                 "silent": {"type": "array", "description": "inputs whose audio peak is at or below --silence-threshold (default -50 dBFS) and that --on-silent warn (default) joined anyway, plus every --allow-silent input that was silent: [{index, path, peak_db, at, end, intended?}]; at/end are the input's start and end in output seconds (a transition overlaps neighbours), intended: true marks an --allow-silent input (joined whatever --on-silent says, no warning). [] otherwise; fail refuses unallowed ones under problems, skip lists them under skipped; an input with no audio stream is never silent"},
                 "short_segments": {"type": "array", "description": "warning, never a refusal: measured inputs shorter than 2 frames at the join's fps (audio-only join: shorter than 0.05 s), [{index, path, duration}] ([] when none), each also in notes; a pending --dry-run input is not measured"},
                 "duplicates": {"type": "array", "description": "warning, never a refusal (a repeat can be intended): a path (compared resolved) listed more than once and joined each time, [{path, indices}] with 0-based list positions ([] when none), also in notes"},
                 "pending": {"type": "array", "description": "--dry-run: inputs that do not exist yet, planned on as an earlier step's output and never also under skipped: [{index, path}] ([] otherwise)"},
                 "notes": {"type": "array", "items": {"type": "string"}, "description": "--on-silent warn: which silent inputs were joined anyway; short_segments / duplicates: which inputs and why; --dry-run with pending inputs: which ones, what a real run does if one is still missing (including a skip that leaves fewer than two inputs), whether the mode came from the extensions, and which planned numbers are the unmeasured stub's placeholders (a pending first clip's frame and rate, xfade offsets after a pending clip)"}}
    elif name == "audio":
        extra = {"video": {"type": "boolean", "description": "true when the input's video stream was copied; false for an audio output extension (extraction)"},
                 "audio_stream": {"type": "integer", "description": "which input audio stream was processed (--audio-stream)"},
                 "dynamics": {"type": "array", "items": {"enum": ["agate", "acompressor", "alimiter"]}, "description": "typed dynamics filters applied, in graph order"},
                 "gain_envelope": {"type": "object", "description": "--gain-envelope / --gain-point only (#808): {points (how many), interpolation (linear_db, linear_amplitude or step), target (main, music or effects), first_t, last_t (seconds; before the first point and after the last the end values hold), measured (true in a real run of the main track whose level the envelope alone changes; false for a bed, for a run that also changes the level some other way, and for --dry-run)}. The envelope is applied per sample (aeval), so a point lands on its sample. A bed target without a start keeps #808's output-length bound; with a start, t is the bed's own time from where its sound begins and points are bounded by how far the bed is heard (one pass unless music loops, and never past the output's end). Verification, when measured: a gain_envelope step {tolerance: 0.5, windows: [{start, end, expected_db, measured_db, ok}], ok}, the written level against the source's in up to six windows, one in the middle of each stretch of the envelope (--gain's dB added); `reason: not_measured`, ok false, when no window could be read"},
                 "eq": {"type": "array", "description": "--eq / --eq-file only (#804): the bands applied, in order: [{type (peak, lowshelf, highshelf, highpass, lowpass), freq_hz, gain_db (null for a pass band), q (null for a pass band of order 1), order (pass bands: 1 or 2 poles), target_db (a curve file: the gain asked at that centre; gain_db is the one solved so that the cascade's response, band-averaged, is target_db)}]; [] when a curve asks for no change. A dry run lists the plan. With a boost, a real run adds the eq_peak verification step"},
                 "eq_curve": {"type": "object", "description": "--eq-file with a {grid, gains_db} curve only (#804): {grid, q (the bands' Q), max_fit_error_db (the largest difference left, in dB, between the requested band levels and the modelled response: computed from the biquads' formula, not measured)}"},
                 "pan": {"type": "object", "description": "--pan, --music-pan, --effects-pan only (#809): one entry per panned source, keyed by the flag, {position (-1 left .. +1 right), law (dB at the centre: -3, -4.5, -6 or 0), mode (place: a mono source written as stereo; balance: a stereo source, each side kept in its own channel and the far side lowered), gains_db: {left, right} (null for a side the pan silences)}"},
                 "limiter": {"type": "object", "description": "--limit-mode true-peak only (#806; absent in the default sample mode): {mode: \"true-peak\", ceiling_dbtp (--limit-ceiling, 0 by default), oversample (4: the limiter ran at 4x the sample rate); the true_peak verification step (a real run) holds the written audio's measured true peak, ok within 0.1 dB of the ceiling"},
                 "tracks": {"type": "array", "description": "--track, or --track-name / --track-lang alone (#420, #807): one entry per audio stream of the written file, in order, the input's own sound first: [{index, file (the source), title, language, channels, duration}], the last four as ffprobe and the decoder read the written file (null where it holds none or could not be measured; a dry run lists the names and languages asked, with channels and duration null). A track_tags step checks the names and languages asked against the file; the streams step checks the count; a track_duration step with reason not_measured says a length could not be counted"},
                 "silent": {"type": "array", "description": "--on-silent warn (default), only when a track was silent: [{flag, path, peak_db}] for each --music/--replace/--effects file, or under --duck the voice (flag \"input\"), whose whole-file peak is at or below --silence-threshold (default -50 dBFS); it was mixed anyway. --on-silent fail refuses instead, reason \"silent (peak X dBFS)\" in problems"},
                 "notes": {"type": "array", "items": {"type": "string"}, "description": "present with `silent`: which tracks were silent and how to refuse them"},
                 "timing": {"type": "object", "description": "#486: {tempo, atempo, length_samples, sample_rate}: the --tempo factor (null without it), the atempo stages (each 0.5..2.0, [] at tempo 1) whose product it is, --length-samples (null without it) and the sample rate that count is in (null when not measured yet); with --length-samples a length_samples verification step counts the written track's decoded samples (exact for PCM/FLAC/ALAC, within tolerance_samples, one codec frame, for a lossy codec)"},
                 "audio": {"type": "object", "description": "what the mix was built from: voice (null | light | medium | strong), stereo_widen, channel (--channel N, the 0-based channel kept, else null), sample_rate (--sample-rate, else null; both are read back from the output as the channels / sample_rate verification steps), effects/effects_volume/effects_start, and with --music the music_volume/music_start plus duck (null when --duck was not given, else the threshold in dB and linear, the sidechain gate's ratio, attack_ms, release_ms, and amount_db, the depth in dB the bed is lowered under speech)"}}
    if name in ("silence", "verify"):
        extra["cut_plan"] = {"type": "object", "description": "pacing-cut-plan@1, source frame and audio sample spans, times in milliseconds"}
    if name == "silence":
        from _common.pacing import profile_schema
        extra["profile"] = profile_schema()
    if name == "verify":
        extra.update(checks={"type": "object"}, max_frame_pts_error_ms={"type": "number"},
                     boundary_sample_deltas={"type": "array"}, output_pauses_ms={"type": "array"})
    for key, prop in EMITTED_KEYS.get(name, {}).items():
        extra.setdefault(key, prop)
    if name in ("overlay", "graphics", "caption", "grid"):
        extra["font_used"] = FONT_USED_SCHEMA
    if name in ALPHA_LINE_TOOLS:
        extra.update(alpha_result_schema(name))
    if name in NON_AV_STREAM_TOOLS and "dropped_non_av_streams" not in extra:
        extra["dropped_non_av_streams"] = {"type": "boolean", "description": "true when the source's subtitle or data streams are not in the output: either the run leaves them out by design (a path whose output they would no longer match, such as speedramp.py's, join.py's or freeze.py's), or the container refused them and the encode ran again without them (a non_av_streams_dropped fallback says which and why; a refused data stream is retried away alone first, so it does not cost the subtitles, and for a source with both a subtitle and a data stream this is then false when the MP4/MOV muxer writes the timecode track itself; a source with a data stream and no subtitle reports true after its retry whatever the muxer wrote); export.py's non_av_streams lists them"}
    if name == "cropdetect":
        extra.update({"windows": {"type": "integer", "description": "sampled windows (--samples)"},
                      "windows_failed": {"type": "integer", "description": "windows ffmpeg could not decode and that were skipped (a cropdetect_windows_failed warning when > 0); every window failing is a kind ffmpeg failure"}})
    props = dict(base)
    props.update(extra)
    notes = props.get("notes")
    if hw:
        # emit() adds the VideoToolbox quality line to `notes` on every tool that takes --hw, so every
        # such tool publishes `notes`, and a tool-specific condition (loop's "--boomerang ... the audio
        # was dropped", export's own lines) is not the only one it can carry
        gpu = "a line that its quality is not CRF-equivalent (on a VideoToolbox/NVENC encode: --hw / $FFMPEG_SKILL_HW; see hw)"
        if isinstance(notes, dict) and notes.get("description"):
            props["notes"] = dict(notes, description=notes["description"] + "; also " + gpu)
        else:
            props["notes"] = dict(notes or {"type": "array", "items": {"type": "string"}}, description=gpu[0].upper() + gpu[1:])
    required = ["status", "output", "dry_run", "commands"]
    return {"type": "object", "properties": props, "required": required, "additionalProperties": True}

@functools.lru_cache(maxsize=1)
def _unverified_table() -> Dict[str, List[str]]:
    """emit()'s per-tool unverified range, read where the results are made so the two cannot differ."""
    sys.path.insert(0, str(ROOT / "scripts"))
    from _common.emit import UNVERIFIED
    return UNVERIFIED


def skill_examples() -> Dict[str, List[Dict[str, Any]]]:
    """1.20.0: per-tool `examples`, parsed from SKILL.md's "User says" / "Do" table -- the
    same facts that table already states, machine-readable instead of prose-only. A row
    naming more than one tool (e.g. metadata.py's --auto-chapters row also names render.py)
    attaches to each; a row naming none (prose only, no backtick command) attaches to none.
    `prompts` is a list because a row often gives several phrasings ("cut from 1:20 to 2:05",
    "trim the first 10 s") for the one `command`; `command` has the markdown backticks
    stripped but otherwise keeps the row's own text (including "or"/"then" alternatives).
    #687: SKILL.md keeps only the rows whose command is not the obvious one, so a tool its table
    does not name takes its rows from references/requests.md, the table every request is in.
    """
    examples: Dict[str, List[Dict[str, Any]]] = {}
    esc_pipe = "\x00"  # a markdown-escaped "\|" (a literal pipe inside a cell, e.g. broll's --audio b\|mix) is not a column separator
    for doc in ("SKILL.md", "references/requests.md"):
        if not (ROOT / doc).is_file():
            continue
        lines = (ROOT / doc).read_text(encoding="utf-8").splitlines()
        found: Dict[str, List[Dict[str, Any]]] = {}
        in_table = False
        for line in lines:
            if not in_table:
                in_table = line.startswith("| User says")
                continue
            if not line.startswith("|"):
                break
            cells = line.strip().strip("|").replace("\\|", esc_pipe).split("|")
            if len(cells) != 2 or line.startswith("|---"):
                continue
            prompt_cell, do = (c.replace(esc_pipe, "|").strip() for c in cells)
            prompts = re.findall(r'"([^"]+)"', prompt_cell) or [prompt_cell.strip('"')]
            command = re.sub(r"`([^`]*)`", r"\1", do)
            for tool in dict.fromkeys(re.findall(r"`([a-z][a-z0-9_]*)\.py", do)):
                found.setdefault(tool, []).append({"prompts": prompts, "command": command})
        for tool, rows in found.items():
            examples.setdefault(tool, rows)
    return examples


# ----------------------------------------------------------------------------- environment
def skill_version() -> str:
    for candidate in (ROOT / "package.json",):
        try:
            return str(json.loads(candidate.read_text(encoding="utf-8"))["version"])
        except (OSError, ValueError, KeyError):
            continue
    return "unknown"


def skill_description() -> str:
    try:
        text = (ROOT / "SKILL.md").read_text(encoding="utf-8")
        m = re.search(r"^description:\s*(.+)$", text, re.M)
        value = m.group(1).strip() if m else ""
        # The scalar is single-quoted in SKILL.md: unquoted, the ": " inside the text ("...
        # requests: cut, trim ...") is a new mapping key to a strict YAML parser and the whole
        # frontmatter fails to load (GitHub's renderer reported it; npx skills add and Claude
        # Code's loader parse it strictly). '' is the only escape inside a YAML single-quoted scalar.
        if len(value) >= 2 and value[0] == value[-1] == "'":
            value = value[1:-1].replace("''", "'")
        return value
    except OSError:
        return ""


def public_tools() -> List[str]:
    return sorted(p.stem for p in HERE.glob("*.py") if not p.name.startswith("_"))


# `ffmpeg -filters` rows: FFmpeg <= 7 prints three flag characters (`..C acompressor A->A ...`),
# FFmpeg 8 prints two (`T. acompressor A->A ...`). The row is recognised by its io-spec token
# (`A->A`, `|->V`, `N->N`, ...) so the flag width does not matter; a legend line never carries `->`.
_FILTER_ROW = re.compile(r"^\s*(?:[A-Z.]{1,6}\s+)?([A-Za-z0-9_]+)\s+(\S*->\S*)(?:\s|$)")
# `ffmpeg -encoders` rows follow a ` ------` separator: flags (six characters today; any width of
# letters and dots is accepted) then the encoder name. A legend line has `=` where the name would be.
_ENCODER_ROW = re.compile(r"^\s*[A-Z.]{2,10}\s+([A-Za-z0-9_-]+)(?:\s|$)")
_LIST_SEPARATOR = re.compile(r"^\s*-{3,}\s*$")


def _parse_ff_list(flag: str, text: str) -> List[str]:
    """Names in the stdout of `ffmpeg <flag>`; empty when no row was recognised."""
    names: List[str] = []
    if flag == "-filters":
        for line in text.splitlines():
            m = _FILTER_ROW.match(line)
            if m:
                names.append(m.group(1))
    elif flag in ("-encoders", "-decoders"):
        lines = text.splitlines()
        sep = next((i for i, l in enumerate(lines) if _LIST_SEPARATOR.match(l)), None)
        rows = lines[sep + 1:] if sep is not None else lines
        for line in rows:
            m = _ENCODER_ROW.match(line)
            if m and m.group(1) != "=":
                names.append(m.group(1))
    elif flag == "-bsfs":
        for line in text.splitlines():
            parts = line.split()
            if len(parts) == 1 and not parts[0].endswith(":"):
                names.append(parts[0])
    return names


def _exe(binary: str) -> str:
    """The ffmpeg/ffprobe the tools run (PATH, or Homebrew's keg-only ffmpeg-full over a lean one:
    _common.runner.ffmpeg_exe), so doctor reports the build the tools will use, not the one PATH names."""
    from _common.runner import ffmpeg_exe
    return ffmpeg_exe(binary)[0]


def _ff_listing(binary: str, flag: str) -> Dict[str, Any]:
    """`{"names": [...], "status": parsed | unparsed | failed | missing, "detail": str}` for `ffmpeg <flag>`.

    `parsed`: rows recognised. `unparsed`: ffmpeg ran but no row matched, so the capabilities it
    covers are unknown, not absent. `failed`: ffmpeg exited non-zero. `missing`: no binary on PATH.
    """
    exe = _exe(binary)
    if not exe:
        return {"names": [], "status": "missing", "detail": f"{binary} not on PATH"}
    try:
        proc = subprocess.run([exe, "-hide_banner", flag], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace", timeout=_DETECT_TIMEOUT)
    except subprocess.TimeoutExpired:
        return {"names": [], "status": "failed", "detail": f"{binary} {flag} did not exit within {_DETECT_TIMEOUT}s"}
    except OSError as e:
        return {"names": [], "status": "failed", "detail": f"{binary} {flag}: {e}"}
    if proc.returncode != 0:
        tail = " ".join(proc.stderr.strip().splitlines()[-2:])
        return {"names": [], "status": "failed", "detail": f"{binary} {flag} exited {proc.returncode}: {tail}"}
    names = _parse_ff_list(flag, proc.stdout)
    if not names:
        return {"names": [], "status": "unparsed", "detail": f"no row recognised in `{binary} {flag}` output ({len(proc.stdout.splitlines())} lines)"}
    return {"names": names, "status": "parsed", "detail": f"{len(names)} entries"}


# GPU-backed encoders are named `<codec>_<backend>` by every ffmpeg build (h264_nvenc,
# hevc_videotoolbox, av1_qsv, h264_vaapi, hevc_amf, ...); recognised by the backend suffix so a
# new codec in a future ffmpeg build needs no change here.
_GPU_ENCODER_SUFFIXES = ("_nvenc", "_videotoolbox", "_qsv", "_vaapi", "_amf")


def _gpu_encoders(encoders_listing: Dict[str, Any]) -> Dict[str, Any]:
    """GPU-backed encoders this ffmpeg BUILD was compiled with, read from `-encoders` alone.

    This proves the build carries e.g. h264_nvenc; it does NOT prove the GPU/driver on this
    machine will accept a job -- that would require actually running an encode, which doctor's
    introspection deliberately never does beyond listing/-version (see doctor()'s own docstring).
    A caller that needs to know "will a GPU encode actually work here" has to try one; this only
    answers "did this ffmpeg build even ship the capability."
    """
    status = encoders_listing["status"]
    if status != "parsed":
        return {"status": status, "detail": encoders_listing["detail"], "present": []}
    present = sorted(n for n in encoders_listing["names"] if n.endswith(_GPU_ENCODER_SUFFIXES))
    return {"status": "parsed", "present": present}


# What the tools do about a build without libx264 / libx265 (_common.decision._vt_in_place_of)
_VIDEOTOOLBOX_FOR = {"encoder:libx264": "encoder:h264_videotoolbox", "encoder:libx265": "encoder:hevc_videotoolbox"}


def _covered_by_videotoolbox(encoders_listing: Dict[str, Any]) -> Dict[str, str]:
    """`{"encoder:libx264": "encoder:h264_videotoolbox", ...}` for each CPU encoder the (read) listing
    lacks while the matching VideoToolbox encoder is listed and this machine can run it: the tools
    encode with the latter there without --hw, so the former does not block anything. Empty
    otherwise -- an unread listing proves nothing, and a build that has the CPU encoder needs no cover."""
    if encoders_listing["status"] != "parsed":
        return {}
    from _common.runner import hw_platform_reason
    if hw_platform_reason() is not None:
        return {}
    have = set(encoders_listing["names"])
    return {cap: alt for cap, alt in _VIDEOTOOLBOX_FOR.items() if cap[8:] not in have and alt[8:] in have}


def _version_line(binary: str) -> Optional[str]:
    exe = _exe(binary)
    if not exe:
        return None
    try:
        proc = subprocess.run([exe, "-version"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace", timeout=_DETECT_TIMEOUT)
    except subprocess.TimeoutExpired:
        return None
    first = (proc.stdout or proc.stderr).splitlines()[:1]
    m = re.match(rf"{binary} version (\S+)", first[0]) if first else None
    return m.group(1) if m else (first[0] if first else "unknown")


def _ffmpeg_license(exe: Optional[str]) -> Optional[str]:
    """Read the selected executable's upstream -L notice without guessing from its version."""
    if not exe:
        return None
    try:
        proc = subprocess.run([exe, "-hide_banner", "-L"], capture_output=True, encoding="utf-8",
                              errors="replace", timeout=_DETECT_TIMEOUT)
    except (OSError, subprocess.TimeoutExpired):
        return None
    if proc.returncode:
        return None
    notice = " ".join((proc.stdout + "\n" + proc.stderr).split())
    if "has nonfree parts compiled in." in notice:
        return "nonfree"
    match = re.search(r"GNU (Lesser )?General Public License as published by the Free Software Foundation; "
                      r"either version (2\.1|2|3) of the License, or \(at your option\) any later version", notice)
    if not match:
        return None
    family = "LGPL" if match[1] else "GPL"
    version = match[2] if "." in match[2] else match[2] + ".0"
    return f"{family}-{version}-or-later"


# ----------------------------------------------------------------------------- FFmpeg security advisories
# doctor's `ffmpeg_security`: a small, dated, hand-maintained table of high-severity FFmpeg CVEs and
# the first upstream point release on each branch that carries the fix. ffmpeg-skill does not ship
# FFmpeg, so a user stays exposed to a decoder bug until they upgrade; doctor says so. It reads the
# table and the local `-version` line only -- no network call, ever (execution.network: false).
#
# Source: https://ffmpeg.org/security.html (each release section lists the CVEs it fixes), checked
# on FFMPEG_ADVISORIES_CHECKED. A branch absent from `fixed_in` had no release listed with the fix
# on that date. Only CVEs that page lists go in: AISLE's batch (CVE-2026-64830..64835) was not on it
# on 2026-10-22, so it has no row yet -- add one, with its releases, when the page lists them.
# When editing: update FFMPEG_ADVISORIES_CHECKED, docs/contract.md and the CHANGELOG together.
FFMPEG_ADVISORY_SOURCE = "https://ffmpeg.org/security.html"
FFMPEG_ADVISORIES_CHECKED = "2026-10-22"
FFMPEG_ADVISORIES: List[Dict[str, Any]] = [
    {"cve": "CVE-2026-8461", "name": "PixelSmash", "component": "MagicYUV decoder",
     "kind": "heap out-of-bounds write", "cvss": 8.8,
     # security.html lists the fix under 9.0, 8.1.2 and 8.0.3; no 7.1.x/7.0.x/6.1.x release carries it
     "fixed_in": {"8.0": "8.0.3", "8.1": "8.1.2", "9.0": "9.0"}},
]


def _parse_ffmpeg_version(text: Optional[str]) -> Optional[tuple]:
    """(major, minor, patch) from an `ffmpeg -version` token: `6.1.1`, `8.0`, `n7.1.2`, and distro
    builds that append to the upstream number (`8.0.1-3ubuntu2`, `7.1.2-0+deb13u1`,
    `8.1.2-full_build-www.gyan.dev`). None for anything else -- a git snapshot (`N-12345-g...`,
    `2026-10-01-git-...`) has no release number to compare, and a guess would be a false alarm."""
    if not text:
        return None
    m = re.match(r"n?(\d+)\.(\d+)(?:\.(\d+))?(?![\d.])", text.strip())
    if not m:
        return None
    return (int(m.group(1)), int(m.group(2)), int(m.group(3) or 0))


def _vstr(v: tuple) -> str:
    return ".".join(str(x) for x in (v if v[2] else v[:2]))


def _advisory_hits(version: Optional[str]) -> Optional[List[Dict[str, Any]]]:
    """The table's rows this version is older than (None: the version could not be parsed). A
    version on a branch the table lists is compared with that branch's fixing release; one on an
    older branch with no fixing release is compared with the oldest release that has the fix."""
    v = _parse_ffmpeg_version(version)
    if v is None:
        return None
    hits = []
    branch = f"{v[0]}.{v[1]}"
    for adv in FFMPEG_ADVISORIES:
        fixes = {k: _parse_ffmpeg_version(f) for k, f in adv["fixed_in"].items()}
        if branch in fixes:
            first, on_branch = fixes[branch], True
        else:
            first, on_branch = min(fixes.values()), False
        if v < first:
            hits.append({"cve": adv["cve"], "name": adv["name"], "component": adv["component"], "kind": adv["kind"],
                         "cvss": adv["cvss"], "first_fix": _vstr(first), "fix_on_branch": on_branch, "branch": branch})
    return hits


def _update_hint(version: str, source: Optional[str]) -> str:
    """How to update the FFmpeg this version string came from, as one short phrase."""
    low = version.lower()
    if "ubuntu" in low or "+deb" in low or "debian" in low:
        return "sudo apt update && sudo apt install --only-upgrade ffmpeg"
    system = platform.system()
    if system == "Darwin":
        return "brew upgrade ffmpeg-full" if source == "homebrew-ffmpeg-full" else "brew upgrade ffmpeg, or the package manager it came from"
    if system == "Windows":
        return "winget upgrade Gyan.FFmpeg, or a newer build from https://ffmpeg.org/download.html"
    if system == "Linux":
        return "your distribution's package update, e.g. sudo apt install --only-upgrade ffmpeg or sudo dnf upgrade ffmpeg"
    return "a newer build from https://ffmpeg.org/download.html"


def _advisory_warning(binary: str, version: str, hits: List[Dict[str, Any]], source: Optional[str]) -> str:
    """One stderr/`warnings` line. It never says the build IS vulnerable: a distro package
    (Ubuntu `8.0.1-3ubuntu2`, Debian `+deb13u1`) backports fixes without changing the upstream
    number, and only the upstream number is visible here."""
    parts = []
    for h in hits:
        where = (f"first fixed on the {h['branch']} branch in {h['first_fix']}" if h["fix_on_branch"]
                 else f"no {h['branch']} release is listed with the fix; the oldest that has it is {h['first_fix']}")
        parts.append(f"{h['cve']} ({h['component']} {h['kind']}, CVSS {h['cvss']:g}; {where})")
    return (f"warning: {binary} {version} is older than the first upstream FFmpeg release that fixes "
            f"{'; '.join(parts)}. A distribution package may have backported the fix without changing the "
            f"upstream version, so this is not proof the build is vulnerable: update it "
            f"({_update_hint(version, source)}). Source: {FFMPEG_ADVISORY_SOURCE}, checked {FFMPEG_ADVISORIES_CHECKED}.")


def ffmpeg_security(versions: Dict[str, Optional[str]], sources: Optional[Dict[str, Optional[str]]] = None) -> Dict[str, Any]:
    """doctor's `ffmpeg_security`: per binary {version, status, advisories}, and `warnings`, one line
    per distinct version that is older than a fix. `status`: `older_than_fix`, `not_older`, or
    `unknown` (no binary, or a version this table cannot compare -- which produces no warning).
    Informational like `fonts`/`gpu_encoders`: it never moves `ok`, a tool's `usable` or the exit code."""
    sources = sources or {}
    out: Dict[str, Any] = {"source": FFMPEG_ADVISORY_SOURCE, "checked": FFMPEG_ADVISORIES_CHECKED, "warnings": []}
    warned = set()
    for binary in ("ffmpeg", "ffprobe"):
        version = versions.get(binary)
        hits = _advisory_hits(version)
        status = "unknown" if hits is None else ("older_than_fix" if hits else "not_older")
        out[binary] = {"version": version, "status": status, "advisories": hits or []}
        if hits and version not in warned:
            warned.add(version)
            out["warnings"].append(_advisory_warning(binary, str(version), hits, sources.get(binary)))
    return out


# 3.0.0 removed Python 3.9 (deprecated in 2.10.9) and FFmpeg 5.x (deprecated in 2.14.0): REMOVED
# below. doctor reports a floor it is below in `unsupported` and as `ok: false`; bin/install.js
# refuses Python below 3.10 and prints the same FFmpeg line (a test keeps the lines equal); every
# tool refuses an FFmpeg it can read as older than 6.1 (runner.require_tool).
MIN_PYTHON = (3, 10)
MIN_FFMPEG = (6, 1)
PYTHON_UNSUPPORTED = "error: Python {v} is not supported by ffmpeg-skill: use Python 3.10+."
FFMPEG_UNSUPPORTED = ("error: FFmpeg {v} is not supported since ffmpeg-skill 3.0.0 (5.x was deprecated in 2.14.0): "
                      "use FFmpeg 6.1+.")
# 4.38.0 deprecates Python 3.10 (#838): a stderr line from doctor and the npx installer, nothing else
PYTHON_DEPRECATED = ("warning: Python {v} is deprecated since ffmpeg-skill 4.38.0 and 5.0.0 removes it "
                     "(upstream CPython support for 3.10 ended in October 2026): use Python 3.11+.")


def python_unsupported(version_info: Optional[tuple] = None) -> Optional[str]:
    """The unsupported-interpreter line for this Python, or None when it is 3.10 or later."""
    vi = tuple(version_info if version_info is not None else sys.version_info)[:2]
    return PYTHON_UNSUPPORTED.format(v=f"{vi[0]}.{vi[1]}") if vi < MIN_PYTHON else None


def python_deprecated(version_info: Optional[tuple] = None) -> Optional[str]:
    """The deprecation line for a Python 3.10 interpreter, else None."""
    vi = tuple(version_info if version_info is not None else sys.version_info)[:2]
    return PYTHON_DEPRECATED.format(v="3.10") if vi == (3, 10) else None


def ffmpeg_unsupported(version: Optional[str]) -> Optional[str]:
    """The unsupported-FFmpeg line for this version token, or None (6.1 or later, or not a release
    number: a git snapshot is not refused, as with the security advisory)."""
    v = _parse_ffmpeg_version(version)
    return FFMPEG_UNSUPPORTED.format(v=f"{v[0]}.{v[1]}") if v and tuple(v[:2]) < MIN_FFMPEG else None


def _ffmpeg_tested() -> Dict[str, Any]:
    """doctor's `ffmpeg_tested` (#556): the build the tools run against the majors the suite covers,
    as the tools' own `ffmpeg_version_untested` warning reads it (ffprobe's version)."""
    from _common import runner
    found = runner.ffmpeg_version()
    build, why = runner.tested_build(found, runner._FFMPEG_VERSION_IS_RELEASE)
    lo, hi = runner.TESTED_FFMPEG_MAJORS
    return {"tested": f"{lo}.x-{hi}.x", "build": build, "covered": why is None, **({"why": why} if why else {})}


def _exe_report() -> Dict[str, Any]:
    """`ffmpeg_path` / `ffmpeg_source` / `ffprobe_path` / `ffprobe_source`: which binary the tools run
    and why ("path": what PATH resolves; "homebrew-ffmpeg-full": macOS, a lean Homebrew ffmpeg on
    PATH replaced by the keg-only ffmpeg-full of the same prefix, #317). None when not on PATH."""
    from _common.runner import ffmpeg_exe
    out: Dict[str, Any] = {}
    for name in ("ffmpeg", "ffprobe"):
        path, source = ffmpeg_exe(name)
        out[f"{name}_path"] = path or None
        out[f"{name}_source"] = source or None
    return out


def _speech_startup_error(command: List[str]) -> Optional[str]:
    from _common.emit import shown

    try:
        proc = subprocess.run(command, cwd=HERE, capture_output=True, encoding="utf-8",
                              errors="replace", timeout=_DETECT_TIMEOUT)
    except subprocess.TimeoutExpired:
        return f"startup check timed out after {_DETECT_TIMEOUT} seconds"
    except OSError as exc:
        return f"startup check failed: {shown(exc)}"
    if proc.returncode == 0:
        return None
    lines = (proc.stderr.strip() or proc.stdout.strip()).splitlines()
    return shown(lines[-1][:300]) if lines else f"startup check exited {proc.returncode}"


def _speech_package_version(name: str) -> Optional[str]:
    try:
        return importlib.metadata.version(name)
    except (importlib.metadata.PackageNotFoundError, KeyError, OSError, UnicodeError):
        return None


def _whisper_engines() -> Dict[str, Dict[str, Any]]:
    """Check the entry points transcription uses, without opening media or loading models."""
    from _common.asr import _whisper_cpp_cli
    from _common.runner import SafeShutil, safe_which

    engines: Dict[str, Dict[str, Any]] = {}
    cpp = _whisper_cpp_cli(SafeShutil(shutil))
    if cpp:
        error = _speech_startup_error([str(Path(cpp).absolute()), "--help"])
        engines["whisper.cpp"] = {"usable": error is None, "checked": "cli_startup"}
        if error:
            engines["whisper.cpp"].update(
                detail=error, hint="Check the installation and shared libraries of the whisper.cpp command.",
            )
    if importlib.util.find_spec("faster_whisper") is not None:
        error = _speech_startup_error([sys.executable, "-c", "from faster_whisper import WhisperModel"])
        engines["faster-whisper"] = {"usable": error is None, "checked": "import",
                                    "av_version": _speech_package_version("av")}
        if error:
            engines["faster-whisper"].update(
                detail=error,
                hint="Check that faster-whisper and PyAV are compatible in the Python environment running doctor.",
            )
    whisper = safe_which("whisper")
    if whisper:
        # The startup check changes cwd. Resolve a relative PATH entry against the caller's cwd.
        error = _speech_startup_error([str(Path(whisper).absolute()), "--help"])
        engines["openai-whisper"] = {"usable": error is None, "checked": "cli_startup"}
        if error:
            engines["openai-whisper"].update(
                detail=error, hint="Check the openai-whisper installation in the environment that provides the whisper command.",
            )
    elif _speech_package_version("openai-whisper") is not None:
        engines["openai-whisper"] = {
            "usable": False, "detail": "whisper command not found on PATH",
            "hint": "Make the openai-whisper command available on PATH.",
        }
    return engines


def _parakeet_available() -> bool:
    """parakeet-mlx on PATH, or parakeet-cli with a model it can find (PARAKEET_CPP_MODEL or a
    .gguf in ~/.cache/parakeet.cpp) -- the same test the speech bridge applies before running it."""
    from _common.asr import _parakeet_available as runtime_check  # the bridge's own test, not a copy of it
    from _common.runner import SafeShutil
    return any(runtime_check(e, SafeShutil(shutil)) for e in ("parakeet-mlx", "parakeet.cpp"))


def _hw_default(encoders: Optional[List[str]] = None) -> Dict[str, Any]:
    """--hw's machine facts, normalised (never the raw environment value): whether its GPU line can be
    chosen here (Apple Silicon hardware, also under a Rosetta Python; off macOS h264_nvenc/hevc_nvenc
    in the build's `encoders`, #694, listed and not proven usable), and whether $FFMPEG_SKILL_HW makes it the default."""
    from _common.runner import env_hw, hw_platform_reason
    nvenc = platform.system() != "Darwin" and bool({"h264_nvenc", "hevc_nvenc"} & set(encoders or ()))
    return {"platform_ok": hw_platform_reason() is None or nvenc, "default_on": env_hw()}


def _default_font() -> str:
    from _common import BRAND_DEFAULTS
    return str(BRAND_DEFAULTS["font"])


def _drawtext_probe() -> Dict[str, Any]:
    """Actually render one frame through drawtext, rather than trusting `-filters` alone.

    `-filters` only reports whether this ffmpeg build was compiled with the filter; it never
    proves drawtext can actually execute. On some real Windows ffmpeg builds (winget's gyan.dev
    9.x), drawtext crashes with an access violation whenever it has to resolve a font through
    fontconfig -- with or without a valid fonts.conf -- so `-filters` correctly reports drawtext
    present and doctor used to report the capability `available` anyway; every tool that actually
    used it (look, scenes --sheet, overlay --text, graphics) then crashed on first real use (#100).

    This runs the cheapest real drawtext render there is: a one-frame synthetic clip, with the
    fontfile= the tools themselves pass by default (_common.fonts.default_font_file), or no font
    at all where none resolves. A clean exit means drawtext genuinely works for the tools here.
    Anything that could not prove either way (no ffmpeg, timeout, an ordinary nonzero exit with a
    real ffmpeg error) is `unknown`, same "unknown is not missing" principle as every other
    capability here. A crash specifically -- killed by signal on POSIX, or an unhandled access
    violation surfacing as a huge unsigned exit code on Windows -- folds into `missing`. When the
    fontfile= render works but a bare one crashes, drawtext stays available and the result
    carries a `note`: only a fontconfig lookup (`--font <family>` with no file) would crash.
    """
    exe = _exe("ffmpeg")
    if not exe:
        return {"status": "unknown", "detail": "ffmpeg not on PATH"}
    # Probe the way the tools call drawtext: with the fontfile= they pick by default (#298). On a
    # build whose fontconfig lookup crashes (#100) the tools still render, because they never ask
    # fontconfig; probing only the bare `drawtext=text=x` reported such a machine as missing
    # drawtext altogether. The bare render still runs, and its crash is reported as a note: it is
    # the path `--font <family>` without a file would take.
    from _common.fonts import default_font_file
    from _common.decision import escape_filter_path
    font_file = default_font_file(_default_font())
    result = _drawtext_render(exe, f"drawtext=fontfile={escape_filter_path(font_file)}:text=x" if font_file else "drawtext=text=x")
    if font_file and result["status"] == "available":
        bare = _drawtext_render(exe, "drawtext=text=x")
        if bare["status"] == "missing":
            result["note"] = ("drawtext renders with fontfile= (what every drawtext tool passes by default) but crashes "
                              "when it has to resolve a font through fontconfig: pass --font-file, not a bare --font "
                              "<family>, on this machine (https://github.com/kajisho5/ffmpeg-skill/issues/100)")
    return result


def _drawtext_render(exe: str, vf: str) -> Dict[str, Any]:
    try:
        proc = subprocess.run(
            [exe, "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=c=black:s=64x64:d=1",
             "-vf", vf, "-frames:v", "1", "-f", "null", "-"],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace", timeout=_DETECT_TIMEOUT,
        )
    except subprocess.TimeoutExpired:
        return {"status": "unknown", "detail": f"drawtext probe did not exit within {_DETECT_TIMEOUT}s"}
    except OSError as e:
        return {"status": "unknown", "detail": f"drawtext probe: {e}"}
    if proc.returncode == 0:
        return {"status": "available", "detail": "one-frame drawtext render succeeded"}
    if proc.returncode < 0 or proc.returncode >= 0x80000000:
        return {"status": "missing",
                "detail": f"drawtext render crashed (exit {proc.returncode}) instead of failing cleanly -- "
                           "the filter is present in this build but cannot render even with the fontfile= the "
                           "tools pass (see https://github.com/kajisho5/ffmpeg-skill/issues/100)"}
    tail = " ".join(proc.stderr.strip().splitlines()[-2:])
    return {"status": "unknown", "detail": f"drawtext probe exited {proc.returncode}: {tail}"}


def _font_available(font_name: str) -> Dict[str, Any]:
    """Whether `font_name` (a fontconfig family name, as passed to drawtext's `font=`) is actually
    installed, distinct from silently resolving to a substitute.

    This cannot be answered by running drawtext and checking its exit code: fontconfig substitutes
    the closest match for ANY name, known or not, so `ffmpeg -vf drawtext=font='<garbage>'` still
    exits 0 (verified against this repo's own sandbox ffmpeg -- a deliberately bogus family name
    produces the same success exit code as "DejaVu Sans"). That is exactly the "false success" this
    capability exists to catch (see issue #66): a missing font never fails the encode, it just
    silently renders with a different typeface. `fc-match` is queried instead, since it reports the
    family fontconfig actually resolved to; that only equals the request when the font is installed.
    """
    from _common.runner import safe_which
    exe = safe_which("fc-match")
    if not exe:
        return {"status": "unknown", "detail": "fc-match not on PATH; drawtext succeeding proves nothing (fontconfig substitutes silently), so availability cannot be verified"}
    try:
        proc = subprocess.run([exe, "--format=%{family}\n", font_name], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace", timeout=_DETECT_TIMEOUT)
    except subprocess.TimeoutExpired:
        return {"status": "unknown", "detail": f"fc-match did not exit within {_DETECT_TIMEOUT}s"}
    except OSError as e:
        return {"status": "unknown", "detail": f"fc-match: {e}"}
    if proc.returncode != 0:
        tail = " ".join(proc.stderr.strip().splitlines()[-2:])
        return {"status": "unknown", "detail": f"fc-match exited {proc.returncode}: {tail}"}
    lines = [l for l in proc.stdout.splitlines() if l.strip()]
    resolved = lines[0].strip() if lines else ""
    if not resolved:
        return {"status": "unknown", "detail": "fc-match produced no output"}
    if resolved.lower() == font_name.lower():
        return {"status": "available", "detail": f"fc-match resolves '{font_name}' to itself"}
    return {"status": "missing", "detail": f"fc-match substitutes '{resolved}' for '{font_name}' -- '{font_name}' is not installed"}


def required_capabilities() -> Dict[str, List[str]]:
    req: set = set()
    opt: set = set()
    for meta in TOOL_META.values():
        req.update(meta["required"])
        opt.update(o["capability"] for o in meta["optional"] if o["capability"] != "delegated")
    opt.update(o["capability"] for o in CODEC_CAPS)
    opt.update(o["capability"] for o in ALPHA_LINE_OPTIONAL)
    opt -= req
    return {"required": sorted(req), "optional": sorted(opt)}


def doctor() -> Dict[str, Any]:
    """Detect which declared capabilities this machine has. No secrets, no environment variables.

    `version` is this INSTALLED COPY's own version (read from its local package.json, same value
    `contract --json`'s `skill.version` reports) -- never fetched from the network or compared
    against the latest published release. A copy installed with `npx ffmpeg-skill` is not updated
    automatically; re-run the installer to refresh it, then `doctor` again to confirm the version
    changed. This exists so a stale installed copy is visible locally, not to check for updates.

    Three states per capability: available, missing, unknown. `unknown` means the ffmpeg listing
    that would prove it could not be read (unparsed output, ffmpeg failure); it is never folded into
    `missing` (a filter that exists is not reported absent) nor into `available` (a failed detection
    is not a pass). `ok` is true only when nothing required is missing or unknown.

    One exception to "missing blocks": `encoder:libx264` / `encoder:libx265` absent from the build
    while the matching VideoToolbox encoder is present and this machine can run it (Apple Silicon).
    The tools use VideoToolbox there without --hw (#314), so the capability is neither `available`
    (it is not in the build) nor `missing` (nothing is blocked): it is left out of both lists, named
    in `covered_by`, and a tool that needs it stays usable. A build that has libx264 reports exactly
    what it did before.

    `gpu_encoders` is a separate, honest answer to a question none of the required/optional
    capabilities above ask: which GPU-backed encoders (nvenc, videotoolbox, qsv, vaapi, amf) this
    ffmpeg BUILD carries, from `-encoders` alone. No tool requires one -- every tool runs on CPU
    x264/x265 unless `--hw` / FFMPEG_SKILL_HW=1 puts it on VideoToolbox (Apple Silicon) or NVENC (off macOS) -- so
    `gpu_encoders` never affects `ok` or any tool's `usable` (`covered_by` is the one place a
    VideoToolbox encoder counts: for a libx264/libx265 the build lacks, see above). It
    only proves the build shipped the capability, never that the GPU/driver on this machine will
    actually accept a job (that needs a real encode, which this introspection never runs).

    `fonts` is the same kind of informational answer for the default drawtext font (caption.py's
    --animate/--karaoke, graphics.py's templates -- see issue #66): available/missing/unknown for
    whether BRAND_DEFAULTS["font"] ("DejaVu Sans") is actually installed, not silently substituted
    by fontconfig. It never affects `ok` or a tool's `usable` -- a missing font is not a broken
    tool, drawtext still runs and still writes an artifact, it may just render with a different
    typeface than requested (which is why this exists: that substitution is otherwise invisible).
    """
    listings = {
        "encoders": _ff_listing("ffmpeg", "-encoders"),
        "filters": _ff_listing("ffmpeg", "-filters"),
        "bsfs": _ff_listing("ffmpeg", "-bsfs"),
        "decoders": _ff_listing("ffmpeg", "-decoders"),
    }
    sets = {k: set(v["names"]) for k, v in listings.items()}
    state: Dict[str, str] = {}  # capability -> available | missing | unknown
    wanted = required_capabilities()
    covered = _covered_by_videotoolbox(listings["encoders"])
    drawtext_probe: Optional[Dict[str, Any]] = None
    drawtext_crashed = False  # listed but crashed (#100), as opposed to absent from the build
    speech_engines = _whisper_engines()

    def _from(kind: str, name: str) -> str:
        lst = listings[kind]
        if lst["status"] == "parsed":
            return "available" if name in sets[kind] else "missing"
        if lst["status"] == "missing":
            return "missing"  # no ffmpeg at all: nothing it provides is available
        return "unknown"

    for cap in wanted["required"] + wanted["optional"]:
        if cap == "ffmpeg":
            state[cap] = "available" if _exe("ffmpeg") else "missing"
        elif cap == "ffprobe":
            state[cap] = "available" if _exe("ffprobe") else "missing"
        elif cap.startswith("encoder:"):
            state[cap] = _from("encoders", cap[8:])
        elif cap.startswith("decoder:"):
            state[cap] = _from("decoders", cap[8:])
        elif cap == "filter:drawtext":
            listing_state = _from("filters", "drawtext")
            if listing_state == "available":
                # Only escalate an "available" listing to "missing" on an unambiguous crash --
                # an ordinary nonzero exit (a real ffmpeg's own -h/-filters-only build variance, or
                # in tests a fake ffmpeg shim that only implements -filters/-encoders/-bsfs/-version)
                # proves nothing either way, so it leaves the listing-based result standing rather
                # than downgrading it; see _drawtext_probe()'s own docstring for why a crash alone
                # is the one case this exists to catch.
                probe = _drawtext_probe()
                if probe.get("note"):
                    drawtext_probe = probe
                if probe["status"] == "missing":
                    drawtext_probe = probe
                    drawtext_crashed = True
                    state[cap] = "missing"
                else:
                    state[cap] = "available"
            else:
                state[cap] = listing_state
        elif cap.startswith("filter:"):
            state[cap] = _from("filters", cap[7:])
        elif cap.startswith("bsf:"):
            state[cap] = _from("bsfs", cap[4:])
        elif cap == "external:whisper":
            state[cap] = "available" if any(engine["usable"] for engine in speech_engines.values()) else "missing"
        elif cap == "external:parakeet":
            state[cap] = "available" if _parakeet_available() else "missing"
        else:
            state[cap] = "missing"
    available = sorted(c for c, st in state.items() if st == "available")
    missing_required = sorted(c for c in wanted["required"] if state[c] == "missing" and c not in covered)
    missing_optional = sorted(c for c in wanted["optional"] if state[c] == "missing" and c not in covered)
    unknown = sorted(c for c, st in state.items() if st == "unknown")
    unknown_required = [c for c in unknown if c in wanted["required"]]
    errors = [f"{k}: {v['detail']}" for k, v in listings.items() if v["status"] in ("unparsed", "failed")]
    if drawtext_probe is not None and drawtext_probe["status"] != "available":
        errors.append(f"filter:drawtext: {drawtext_probe['detail']}")
    notes = [f"filter:drawtext: {drawtext_probe['note']}"] if drawtext_probe and drawtext_probe.get("note") else []
    notes += [f"{cap}: not in this ffmpeg build; the tools that need it encode with {alt[8:]} (VideoToolbox) instead, so their output is "
              "not CRF-equivalent (the result's `encoder`/`hw` say so)" for cap, alt in sorted(covered.items())]
    versions = {"ffmpeg": _version_line("ffmpeg"), "ffprobe": _version_line("ffprobe")}
    exes = _exe_report()
    # 3.0.0: below the requirements floor is a broken install, not an advisory
    unsupported = [line for line in (python_unsupported(), ffmpeg_unsupported(versions["ffmpeg"])) if line]
    probe_line = ffmpeg_unsupported(versions["ffprobe"])
    if probe_line:
        probe_line = probe_line.replace("error: FFmpeg ", "error: ffprobe ", 1)
        if probe_line not in unsupported:
            unsupported.append(probe_line)
    return {
        "version": skill_version(),
        "python": ".".join(str(x) for x in sys.version_info[:3]),
        "ffmpeg": versions["ffmpeg"],
        "ffprobe": versions["ffprobe"],
        **exes,
        "ffmpeg_license": _ffmpeg_license(exes.get("ffmpeg_path")),
        # non-fatal: never part of `ok`, `usable` or the exit code
        "ffmpeg_security": ffmpeg_security(versions, {b: exes.get(f"{b}_source") for b in versions}),
        "ffmpeg_tested": _ffmpeg_tested(),
        "available": available,
        "missing": missing_required,
        "missing_optional": missing_optional,
        "unknown": unknown,
        "detection": {k: {"status": v["status"], "count": len(v["names"]), "detail": v["detail"]} for k, v in listings.items()},
        "errors": errors,
        **({"notes": notes} if notes else {}),
        "unsupported": unsupported,
        "ok": not missing_required and not unknown_required and not unsupported,
        "tools": _tool_usability(state, drawtext_crashed, covered, unsupported),
        "covered_by": covered,
        "gpu_encoders": _gpu_encoders(listings["encoders"]),
        "hw": _hw_default(listings["encoders"]["names"]),
        "fonts": _fonts_capability(probe=True),
        "speech_engines": speech_engines,
    }


def _fonts_capability(probe: bool = True) -> Dict[str, Any]:
    """The default drawtext family (issue #66) plus, since 1.12, one entry per script the tools
    can detect: which languages this machine can actually RENDER, not just which filters exist.

    Per script: available (a font file covers it, path in `file`), missing (fontconfig knows none),
    unknown (no fontconfig to ask -- the same "unknown is not missing" rule every other capability
    here follows). Informational like the default font and gpu_encoders: a machine with no Thai
    font is not a broken install, it is a machine that must not be asked to burn Thai captions.
    """
    from _common import SCRIPTS, font_for_script, script_font_status, emoji_support

    font = _default_font()
    result = _font_available(font)
    scripts: Dict[str, Any] = {}
    for script in SCRIPTS:
        if script == "latin":
            continue
        # script_font_status() is the one place that tells "fontconfig answered, nothing covers
        # this" (missing) apart from "there is no working fontconfig to ask" (unknown) -- the same
        # distinction the tools refuse or continue on.
        status = script_font_status(script)
        scripts[script] = {"status": status, "file": font_for_script(script) if status == "available" else None}
    # 1.15: emoji are a separate question from the writing system, and the only honest answer is a
    # render (an installed colour emoji font proves nothing -- libass on this build may still draw
    # it monochrome). `probe=False` -- `contract --json --static`, and every static/JSON-only path -- skips
    # that render, exactly as it skips the rest of the environment detection.
    return {"default_font": font, "status": result["status"], "detail": result["detail"],
            "scripts": scripts, "emoji": emoji_support(probe=probe)}


def _fonts_summary_line(fonts: Dict[str, Any]) -> str:
    """One line for the plain-text doctor: which scripts render here, which do not."""
    scripts = fonts.get("scripts") or {}
    by_state: Dict[str, List[str]] = {"available": [], "missing": [], "unknown": []}
    for name, entry in scripts.items():
        by_state.setdefault(entry["status"], []).append(name)
    # the default font's `detail` (which family fontconfig substituted, or why it is unknown) is
    # the actionable half of a non-available status, and the line has room for it
    head = f"fonts: '{fonts['default_font']}' {fonts['status']}"
    detail = fonts.get("detail") or ""
    # The substituted family is the actionable half of a non-available status, so it goes on the
    # plain line -- but only while it stays short enough to keep doctor's one-line-per-capability
    # shape (the longest other line is ~85 chars). A long explanation is --json only.
    if detail and fonts["status"] != "available" and len(detail) <= 60:
        head += f" ({detail})"
    parts = [head]
    if by_state["available"]:
        parts.append("renders " + " ".join(by_state["available"]))
    if by_state["missing"]:
        parts.append("no font for " + " ".join(by_state["missing"]))
    if by_state["unknown"]:
        parts.append("unknown (no fontconfig) " + " ".join(by_state["unknown"]))
    emoji = fonts.get("emoji") or {}
    mode = emoji.get("mode")
    if mode == "color":
        parts.append("emoji colour")
    elif mode == "png":
        parts.append("emoji colour (assets)")
    elif mode == "mono":
        parts.append("emoji monochrome -- --emoji-assets DIR for colour")
    elif mode:
        parts.append("emoji none")
    return "; ".join(parts)


def _capability_fix_hint(cap: str, drawtext_crashed: bool = False) -> str:
    """One-line, plain-language remedy for a single missing/unknown capability."""
    if cap in ("ffmpeg", "ffprobe"):
        from _common import INSTALL_HINTS
        hint = INSTALL_HINTS.get(platform.system(), "see https://ffmpeg.org/download.html").strip().splitlines()[0].strip()
        # a hint's "# why" is a shell comment so the printed line pastes; joined into a fix string
        # with "; " it would swallow what follows, so show it in parentheses here instead
        cmd, _, why = hint.partition("#")
        return f"install ffmpeg: {cmd.strip()} ({why.strip()})" if why else f"install ffmpeg: {hint}"
    system = platform.system()
    if system == "Darwin":
        full_hint = ("on macOS, brew install ffmpeg-full; export PATH=\"$(brew --prefix ffmpeg-full)/bin:$PATH\" "
                     "(ffmpeg-full is keg-only, so installing it does not replace the ffmpeg already found: keep the "
                     "export in your shell profile; the plain formula lacks subtitles/drawtext/zscale)")
    elif system == "Windows":
        full_hint = "on Windows, winget install Gyan.FFmpeg (the gyan.dev full build carries subtitles/drawtext/zscale; a plain choco ffmpeg package can lack them)"
    else:
        full_hint = "install/build ffmpeg with it enabled"
    if cap.startswith("encoder:"):
        return f"this ffmpeg build has no {cap[8:]} encoder; {full_hint}"
    if cap.startswith("decoder:"):
        return f"this ffmpeg build has no {cap[8:]} decoder; {full_hint}"
    if cap == "filter:drawtext" and not drawtext_crashed:
        return f"this ffmpeg build has no drawtext filter (no freetype); {full_hint}"
    if cap == "filter:drawtext":
        return ("drawtext crashed instead of rendering a frame (see errors[] for the exit detail) -- "
                 "every drawtext tool already resolves a concrete font file automatically when one can "
                 "be found; if it still crashes, use --no-timecode with look.py or scenes.py "
                 "--sheet to skip drawtext entirely, or pass --font-file explicitly to overlay.py/"
                 "graphics.py (the two that accept it) rather than relying on font= resolution")
    if cap.startswith("filter:"):
        return f"this ffmpeg build has no {cap[7:]} filter; {full_hint}"
    if cap.startswith("bsf:"):
        return f"this ffmpeg build has no {cap[4:]} bitstream filter; {full_hint}"
    if cap.startswith("font:"):
        from _common import LANGUAGE_NAMES, FONT_INSTALL_HINT
        script = cap[5:]
        return (f"no installed font covers {LANGUAGE_NAMES.get(script, script)} text on this machine; "
                f"{FONT_INSTALL_HINT} (doctor --json .fonts.scripts lists every script)")
    if cap == "external:whisper":
        return ("install a local whisper (whisper-cli, whisper-cpp, faster-whisper or openai-whisper) for --transcribe; "
                "faster-whisper and openai-whisper download their model on first use, and every engine transcribes "
                "on this machine (the audio is never uploaded)")
    if cap == "external:parakeet":
        from _common.asr import PARAKEET_MLX_DEFAULT_MODEL
        return ("for English --transcribe, install parakeet-mlx (uv tool install parakeet-mlx; its first run downloads "
                f"{PARAKEET_MLX_DEFAULT_MODEL} from Hugging Face, then it transcribes on this machine and the audio is "
                "never uploaded) or parakeet-cli with a tdt-0.6b-v2 .gguf in ~/.cache/parakeet.cpp; a local whisper "
                "covers every language")
    return f"'{cap}' is not available; see docs/contract.md"


def _tool_usability(state: Dict[str, str], drawtext_crashed: bool = False, covered: Optional[Dict[str, str]] = None,
                    unsupported: Optional[List[str]] = None) -> Dict[str, Dict[str, Any]]:
    """Per-tool usable/missing/unknown, folded from the same capability `state` doctor already
    computed. Answers "can I run this tool on this machine today", not just "what capabilities
    exist" -- a caller reading only `available`/`missing` still has to cross-reference each tool's
    own required-capability list by hand to answer that. A required capability in `covered`
    (libx264 replaced by VideoToolbox on this machine) blocks nothing; the tool lists it in `covered_by`.
    A Python or FFmpeg below the 3.0.0 floor (`unsupported`) makes every tool unusable: each one
    refuses to start on it."""
    covered = covered or {}
    tools: Dict[str, Dict[str, Any]] = {}
    for name, meta in TOOL_META.items():
        required = list(meta["required"])
        missing = [c for c in required if state.get(c) == "missing" and c not in covered]
        unknown = [c for c in required if state.get(c) == "unknown"]
        entry: Dict[str, Any] = {"usable": "no" if missing or unsupported else ("unknown" if unknown else "yes")}
        fixes = []
        if missing:
            entry["missing"] = missing
            fixes += [_capability_fix_hint(c, drawtext_crashed) for c in missing]
        if unsupported:
            entry["unsupported"] = list(unsupported)
            fixes.append("install Python 3.10+ and FFmpeg 6.1+ (ffmpeg and ffprobe from one build)")
        if fixes:
            entry["fix"] = "; ".join(dict.fromkeys(fixes))
        if unknown:
            entry["unknown"] = unknown
        via = {c: covered[c] for c in required if c in covered}
        if via:
            entry["covered_by"] = via
        tools[name] = entry
    return tools


# Cross-repository Capability ids (kajisho5/AI-video-production-OS docs/SPEC.md
# `CapabilityContract.provides`), matching the ids already assigned to these 21 tools in
# that project's own docs/CAPABILITY_MATRIX.md section 9: "ffmpeg-skill's 21 raw tools ...
# are Capabilities in their own right, independent of the higher-level Skills that
# delegate to them". Each tool's own id is `ffmpeg-skill/<tool>` (a slash, matching every
# ToolSpec.id here); the Capability id uses a dot - `ffmpeg-skill.<tool>` - the same
# `<domain>.<verb>`-shaped convention every other Skill's Capability ids use elsewhere in
# that project (`video.trim`, `audio.gain`, ...), with "ffmpeg-skill" as the domain.
def capability_provides() -> List[Dict[str, str]]:
    return [{"id": f"{SKILL_ID}.{name}", "lifecycle": "EXPERIMENTAL", "tool_id": f"{SKILL_ID}/{name}"} for name in public_tools()]


# Abstract, domain-shaped capability ids (`<domain>.<verb>`, matching the convention `provides`
# already documents for cross-repo Capability ids) that a planning agent can resolve without
# already knowing this skill's tool names. Unlike `provides` (one entry per tool, id derived
# from the tool name), this is a hand-authored, many-to-one table: several of these ids name a
# tool PLUS the fixed parameters that pin it to that specific behaviour (`video.reframe` is
# `fit.py` with `fit=crop` fixed, not bare `fit.py`, which also speed-ramps and pads). This is
# still purely descriptive -- a caller still builds and runs the named tool's own CLI/MCP call
# from its `input_schema`; nothing here executes or chooses on the caller's behalf. Deliberately
# excludes any capability that would require judgment to resolve (e.g. no `video.highlight`:
# `scenes.py --highlights` ranks by a measured proxy, never by understood content -- see
# SKILL.md "What this skill does and does not decide" -- so it is not offered as a capability
# a planner can blindly delegate to). `media.proxy` (a low-bitrate, fast-decode proxy, distinct
# from `export.py`'s delivery presets, which target visual quality over size/speed) resolves to
# `proxy.py` -- itself a purely mechanical resize+re-encode with no opinion on which asset should
# be proxied or what for.
CAPABILITY_MAP: List[Dict[str, Any]] = [
    {"capability": "video.trim", "tool_id": f"{SKILL_ID}/cut", "params": {}},
    {"capability": "video.reframe", "tool_id": f"{SKILL_ID}/fit", "params": {"fit": "crop"}},
    {"capability": "audio.loudness", "tool_id": f"{SKILL_ID}/loudness", "params": {}},
    {"capability": "subtitle.burn", "tool_id": f"{SKILL_ID}/caption", "params": {}},
    {"capability": "media.stream.inspect", "tool_id": f"{SKILL_ID}/probe", "params": {}},
    {"capability": "media.frames.extract", "tool_id": f"{SKILL_ID}/look", "params": {}},
    {"capability": "media.proxy", "tool_id": f"{SKILL_ID}/proxy", "params": {}},
]


def capability_map(tools: List[Dict[str, Any]]) -> List[Dict[str, Any]]:
    """Validate CAPABILITY_MAP against the live tool specs before returning it. A fixed param
    that isn't a real input_schema property is drift, not a typo to ship silently (same "fail
    loudly" posture as tool_spec()'s missing-TOOL_META check). A tool_id that no longer exists
    is not drift in that sense -- a tool can legitimately be removed -- so that capability is
    dropped from the map rather than crashing the whole contract build."""
    by_id = {t["id"]: t for t in tools}
    result = []
    for entry in CAPABILITY_MAP:
        spec = by_id.get(entry["tool_id"])
        if spec is None:
            continue
        props = spec["input_schema"]["properties"]
        for key in entry["params"]:
            if key not in props:
                raise RuntimeError(f"capability {entry['capability']!r} sets param {key!r} which is not in {entry['tool_id']}'s input_schema")
        result.append(dict(entry))
    return result


# ----------------------------------------------------------------------------- contract
def _merge_optional(base: List[Dict[str, Any]], extra: List[Dict[str, Any]]) -> List[Dict[str, Any]]:
    """Optional capabilities de-duplicated by name: a tool that already lists encoder:libx265 for
    HDR sources gets its `when` extended by the --codec condition instead of a second entry."""
    out: List[Dict[str, Any]] = [dict(o) for o in base]
    for o in extra:
        hit = next((b for b in out if b["capability"] == o["capability"]), None)
        if hit is None:
            out.append(dict(o))
        elif o["when"] not in hit["when"]:
            hit["when"] = f"{hit['when']}; {o['when']}"
    return out


_SENTENCE_END = re.compile(r"(?<!\be\.g)(?<!\bi\.e)(?<!\betc)[.!?](?=\s|$)")


def summary_sentence(docstring: str) -> str:
    """The docstring's first sentence, its wrapped lines joined (#466 A195: the first physical line
    cut 16 descriptions mid-phrase). A first paragraph with no full stop is taken whole."""
    para = re.split(r"\n\s*\n", docstring.strip(), maxsplit=1)[0]
    joined = " ".join(line.strip() for line in para.splitlines())
    end = _SENTENCE_END.search(joined)
    return joined[:end.end()] if end else joined


def tool_spec(name: str, version: str) -> Dict[str, Any]:
    if name not in TOOL_META:
        # a public script without metadata is drift: fail loudly instead of guessing its role or capabilities
        raise RuntimeError(f"scripts/{name}.py is public but has no TOOL_META entry in scripts/_contract.py; add one (or prefix the file with '_')")
    meta = TOOL_META[name]
    parser = _capture_parser(HERE / f"{name}.py")
    schema = input_schema(parser)
    # structured key -> CLI flag where key.replace("_", "-") is not the long option (MCP uses the same table)
    exceptions: Dict[str, str] = {}
    for dest, prop in schema["properties"].items():
        if prop["cli"] == "positional":
            continue
        longs = [f for f in prop["cli"] if f.startswith("--")]
        if dest == "output":
            exceptions[dest] = "-o"
        elif name == "loudness" and dest == "lufs":
            exceptions[dest] = "-I"
        elif "--" + dest.replace("_", "-") not in longs:
            exceptions[dest] = longs[0] if longs else prop["cli"][0]
    supports_dry_run = "dry_run" in schema["properties"] and name != "verify"
    return {
        "id": f"{SKILL_ID}/{name}",
        "name": name,
        "version": version,
        "description": summary_sentence(parser.description or ""),
        "executable": f"scripts/{name}.py",
        # 1.20.0: SKILL.md's own request-table rows for this tool, machine-readable
        "examples": skill_examples().get(name, []),
        "role": meta["role"],
        **({"alias_of": ALIASES[name]} if name in ALIASES else {}),
        # 4.0.0: what the 4.x promise covers for this tool (docs/contract.md, Stability guarantee (4.x))
        "stability": "stable" if name in STABLE_TOOLS else "beta",
        "capabilities": {"required": list(meta["required"]), "optional": _merge_optional(meta["optional"], (CODEC_CAPS if "codec" in schema["properties"] else [])
                                                                                       + (ALPHA_LINE_OPTIONAL if name in ALPHA_LINE_TOOLS else []))},
        "inputs": list(meta["inputs"]),
        "outputs": list(meta["outputs"]),
        "input_schema": schema,
        "output_schema": output_schema(name, meta, hw="hw" in schema["properties"]),
        "supports_dry_run": supports_dry_run,
        "dry_run": {"supported": supports_dry_run,
                    "ffmpeg_execution": "full" if not supports_dry_run else "analysis_only" if name in DRY_RUN_ANALYSIS else "none",
                    "semantics": "prints the ffmpeg command lines that would run; no output file is written",
                    **({"note": DRY_RUN_ANALYSIS.get(name) or DRY_RUN_NOTES[name]} if name in DRY_RUN_ANALYSIS or name in DRY_RUN_NOTES else {})},
        "supports_json": "json" in schema["properties"],
        # additive mirror of supports_json (1.11.0): --json-brief is the same document trimmed
        "supports_json_brief": "json_brief" in schema["properties"],
        "mutates_input": False,
        "produces_artifact": meta["produces_artifact"],
        "verification": {"required": bool(meta["verify"]), "tools": [f"{SKILL_ID}/{t}" for t in meta["verify"]]},
        # a tool with no declared entry reports "conditional" rather than guessing "always" or
        # "never" -- same "unknown is not missing" principle as doctor's capability detection
        "reencodes_video": REENCODE_META.get(name, {}).get("video", "conditional"),
        "reencodes_audio": REENCODE_META.get(name, {}).get("audio", "conditional"),
        **({"reencode_note": REENCODE_META[name]["note"]} if REENCODE_META.get(name, {}).get("note") else {}),
        "requires_visual_verification": meta["visual"],
        # 2.18: what `verified` does not cover for this tool (the result's `unverified`)
        "unverified_properties": list(_unverified_table().get(name, [])),
        "audio_only": meta["audio_only"],
        "video_required": meta["video_required"],
        "deterministic_inputs": meta["deterministic"],
        "idempotency_hint": meta["idempotency"],
        "mcp": {"tool": name, "positional": schema["positional"], "argument_exceptions": exceptions},
    }


# ----------------------------------------------------------------------------- MCP derivation
# tools that print JSON without --json (probe) or whose primary output is a file path (look): the transport
# does not append --json for them (stated in invocation.structured.argument_mapping.json)
# ----------------------------------------------------------------------------- deprecations
# What the next major removes, announced here per docs/contract.md's three-step deprecation policy:
# step 1 (this list, --help text and the CHANGELOG) in a minor, step 2 keeps it working, step 3
# removes it in the major. `where` says which surface a caller sees it on. Empty at 2.0.0 and at
# 3.0.0: every deprecation announced in 1.x and 2.x was settled by its major (REMOVED below).
# A beta tool's argument goes in the minor release after the one that lists it (4.x's beta rule).
DEPRECATED: List[Dict[str, str]] = [  # overlay.py's three emoji options (#749) went in 4.22.3, the beta rule
    {"what": "running on Python 3.10 (the requirements.python floor)", "since": "4.38.0", "removed_in": "5.0.0", "where": "behaviour",
     "replacement": "Python 3.11 or later; until 5.0 a 3.10 interpreter works, and doctor and the npx installer print one warning line (#838)"}]

# What each major removed or changed, with the version that deprecated each: the "Removed" half of
# the policy's step 3, kept in the contract so a caller migrating can diff it instead of reading a
# CHANGELOG. docs/contract.md's example entry is one of them.
REMOVED: List[Dict[str, str]] = [
    {"what": "--crf as an alias of --quality on every re-encoding tool that takes --quality (export.py keeps --crf: its preset chooses the encoder)",
     "since": "1.10.0", "removed_in": "2.0.0", "where": "cli",
     "replacement": "--quality N (the same CRF scale, codec-neutral; each tool's old --crf default is its --quality default)"},
    {"what": "json and progress in the MCP inputSchema (they are CLI transport flags, not tool arguments)",
     "since": "1.10.0", "removed_in": "2.0.0", "where": "mcp",
     "replacement": "nothing: the MCP transport sets them itself; a client that still sends them is not refused"},
    {"what": "probe's hdr meaning BT.2020 primaries or a PQ/HLG transfer",
     "since": "1.10.0", "removed_in": "2.0.0", "where": "json",
     "replacement": "hdr is now true only for PQ / HLG / Dolby Vision (as hdr_signal, which stays); bt2020_or_hdr carries the 1.x meaning"},
    {"what": "overwriting an existing output without --overwrite (1.x warned)",
     "since": "1.10.0", "removed_in": "2.0.0", "where": "behaviour",
     "replacement": "--overwrite as explicit consent; without it an existing output is refused (kind: input) before anything runs"},
    {"what": "the result_v2 preview key and FFMPEG_SKILL_RESULT_V2 (the v1 top-level keys it was to replace were un-deprecated: they are the 2.0 shape)",
     "since": "1.10.0", "removed_in": "2.0.0", "where": "json",
     "replacement": "the top-level keys, unchanged from 1.x; --json-brief for a short document"},
    {"what": "running on Python 3.9 (the requirements.python floor)",
     "since": "2.10.9", "removed_in": "3.0.0", "where": "behaviour",
     "replacement": "Python 3.10 or later; the npx installer skips an older interpreter and doctor reports it as unsupported (ok: false)"},
    {"what": "running on FFmpeg 5.x (the requirements.ffmpeg floor)",
     "since": "2.14.0", "removed_in": "3.0.0", "where": "behaviour",
     "replacement": "FFmpeg 6.1 or later; every tool refuses an older one it can read (kind: missing_tool), and doctor reports it as unsupported"},
] + [
    # 4.x's beta rule: a beta tool's argument goes in a minor once one whole minor has listed it (#749)
    {"what": f"overlay.py {flag}", "since": "4.20.2", "removed_in": "4.22.3", "where": "cli",
     "replacement": "none: it never had an effect (overlay.py draws text with drawtext); caption.py and graphics.py keep it"}
    for flag in ("--emoji-assets", "--emoji-scale", "--emoji-max")]


MCP_JSON_EXEMPT = ("look", "probe")
# json/progress are CLI transport flags the MCP server sets itself, not tool arguments: 2.0 leaves
# them out of every inputSchema (1.10.0-1.x kept them unless FFMPEG_SKILL_MCP_LEAN=1). A client
# that still sends them is not refused -- build_argv() maps them like any other key.
MCP_TRANSPORT_FLAGS = ("json", "progress")
# what a read-only tool's (mcp_read_only: probe, check, cropdetect) MCP inputSchema says of the two
# keys that would write a file: `plan` is refused over MCP and `overwrite` only governed that plan.
# The names stay (3.x never removes an inputSchema property); the CLI keeps both working (every
# tool gets --plan, docs/design-decisions.md).
MCP_READ_ONLY_REFUSED = {
    "plan": "refused over MCP (read-only tool; error.reason read_only_plan_refused): this tool writes no file here; run it from the CLI to write a plan",
    "overwrite": "no effect over MCP: this read-only tool writes no file (it governed --plan, which is refused here)",
}
# set by mcp/server.py in the environment of a read-only tool's process: --plan is refused
# (kind input, error.reason read_only_plan_refused), however the raw argv spells it
READ_ONLY_ENV = "FFMPEG_SKILL_READ_ONLY"
# default MCP tools/list surface (roadmap P1-7, shipped 1.18.3): the 42-tool schema dump costs
# every MCP session context whether it needs it or not. These 12 are the tools eval iterations
# 17-20's ground-truth `expect` lists actually name most often across the 118 agent prompts in
# evals/agent_prompts*.json (render/look/caption/export/check each >=10 hits; fit/cut/audio/
# loudness/graphics/silence/probe each >=6) -- not a hand-picked "starter" set. `tools/list`
# returns only these unless FFMPEG_SKILL_MCP_FULL=1 (anything but "" or "0") asks for all 41; the
# other 29 stay reachable by name through tools/call either way, and `contract --json` always
# describes all 41 and the aliases.
MCP_CORE_TOOLS = ("render", "look", "caption", "export", "check", "fit", "cut", "audio", "loudness", "graphics", "silence", "probe")
# 4.19 (#683): a tool folded into another keeps its script, MCP name and schema (callable by name, the 1.x
# snapshot) and leaves what is advertised: the tool count, SKILL.md's table and tools/list, full or not
ALIASES = {"crop": "fit"}
# 4.0.0: the tools whose surface 4.x promises not to break; the other 29 are "beta" (docs/contract.md).
STABLE_TOOLS = MCP_CORE_TOOLS
MCP_STRUCTURED_NOTE = ("Structured arguments: keys are the input_schema property names (argparse dests), positionals "
                       "are passed by name, output -> -o. Or argv: the raw CLI list (non-canonical; all other keys are then ignored). "
                       "Media paths must be absolute.")

# roadmap 1.20.0 "agent ergonomics": a `prompts` capability with the five workflows an agent asks
# for most often (per the SKILL.md request table these are built from -- see skill_examples()'s
# own source, not a separate hand-picked list). Each `template` is filled with `{name}` -> the
# matching argument's value; a missing optional argument's `{name}` is dropped along with the
# surrounding text named in `optional` (so "no chapters file" doesn't leave a dangling clause).
# The five are recipes, not new tool calls -- every command line named is one this skill already
# runs; `prompts/get` hands back the same facts SKILL.md's own table states, just addressed by
# workflow instead of by request phrasing.
MCP_PROMPTS: List[Dict[str, Any]] = [
    {
        "name": "reel", "description": "Turn a clip into a captioned vertical delivery (TikTok/Reels/Shorts) and verify it.",
        "arguments": [{"name": "input", "description": "path to the source video", "required": True},
                      {"name": "platform", "description": "tiktok | reels | shorts | youtube-shorts (default reels)", "required": False, "default": "reels"},
                      {"name": "cues", "description": "path to a captions cue file, if the clip needs captions", "required": False}],
        "optional": {"cues": " with cues from {cues}"},
        "template": ("Turn {input} into a {platform} deliverable: run `render.py --template {platform} {input}`{cues}, "
                     "which handles frame, captions, loudness and export in one command. Then verify with "
                     "`check.py <output> --platform {platform}` before calling it done -- format rows (codec, pixel "
                     "format, size, true peak, colour tags, VFR) are safe to fix; judgement rows (duration, aspect, "
                     "fps, loudness) change content, so fix them only when the request implies the answer, otherwise "
                     "state the choice and its cost. Mention WARNs; do not chase them. A duration or file size WARN with "
                     "basis guidance is the table's upload limit, which platforms change: report it, the uploader "
                     "checks the current one."),
    },
    {
        "name": "podcast", "description": "Turn an audio recording into a loudness-normalised podcast episode with chapters.",
        "arguments": [{"name": "input", "description": "path to the source audio", "required": True},
                      {"name": "chapters", "description": "path to a chapters timing file", "required": False}],
        "optional": {"chapters": " with chapters from `metadata.py <output> --chapters {chapters}`"},
        "template": ("Turn {input} into a podcast episode: normalise loudness with `loudness.py {input} -I -16 --tp -1.5`"
                     "{chapters}, then verify with `check.py <output> --platform podcast` (its chapters and channels rows)."),
    },
    {
        "name": "multicam", "description": "Cut between several camera angles of the same scene.",
        "arguments": [{"name": "inputs", "description": "the camera files, space-separated", "required": True}],
        "optional": {},
        "template": ("Cut between the cameras in {inputs}: `multicam.py {inputs} --switch energy` auto-cuts to the "
                     "loudest camera at each moment (`--min-shot` sets the shortest allowed shot); a manual spec "
                     "looks like `--switch \"0-20:0,20-40:1,40-60:2\"`. Check the reported sync confidence per camera "
                     "-- under 0.3 (or a large offset) is suspect and needs a manual look; these align audio, never lip sync."),
    },
    {
        "name": "delivery_check", "description": "Verify a finished file is ready to upload to a platform.",
        "arguments": [{"name": "input", "description": "path to the file to check", "required": True},
                      {"name": "platform", "description": "youtube | reels | tiktok | shorts | x | linkedin | facebook | podcast", "required": True}],
        "optional": {},
        "template": ("Verify {input} is ready for {platform}: run `check.py {input} --platform {platform}`. Format "
                     "rows (codec, pixel format, size, true peak, colour tags, VFR) are safe to fix automatically. "
                     "Judgement rows (duration, aspect, fps, loudness) change content -- fix only when the request "
                     "implies the answer, otherwise state the choice and its cost. Mention WARNs; do not chase them."),
    },
    {
        "name": "hdr", "description": "Bring an HDR or Dolby Vision clip down to SDR (or strip only the DV layer).",
        "arguments": [{"name": "input", "description": "path to the HDR/Dolby Vision source", "required": True},
                      {"name": "strip_dovi", "description": "true to keep HDR and drop only the Dolby Vision layer, instead of converting to SDR", "required": False}],
        "optional": {},
        "template": ("Bring {input} from HDR/Dolby Vision down to SDR: `color.py {input} --to-sdr` (or `--strip-dovi` "
                     "to keep HDR and only drop the Dolby Vision layer, when strip_dovi is asked for). A flat, washed-out "
                     "look after a re-encode usually means HDR metadata was lost upstream; `probe` shows `hdr: true` "
                     "only for a real PQ/HLG/Dolby Vision signal, and `bt2020_or_hdr: true` also for BT.2020 SDR."),
        # A23 (#465): strip_dovi was taken and changed nothing; true now asks for the other recipe
        "flags": {"strip_dovi": (
            "Keep {input} HDR and drop only its Dolby Vision layer: `color.py {input} --strip-dovi`, a stream copy "
            "(HEVC only) that removes the Dolby Vision RPU so players use the HLG/HDR10 base layer. A source with no "
            "Dolby Vision metadata gets a `dovi_not_detected` warning.")},
    },
]


def mcp_prompt_list() -> List[Dict[str, Any]]:
    """`prompts/list`: name, description and arguments for each of MCP_PROMPTS -- everything but
    the template, which `prompts/get` fills."""
    return [{"name": p["name"], "description": p["description"], "arguments": p["arguments"]} for p in MCP_PROMPTS]


def mcp_prompt_get(name: str, arguments: Dict[str, Any]) -> Dict[str, Any]:
    """`prompts/get`: the filled template as a single user-role text message. Raises KeyError for
    an unknown prompt name (mirrors call_tool's own unknown-tool handling) and ValueError naming
    the missing argument when a required one is absent -- both are caller mistakes, not server
    failures, so the transport turns them into a JSON-RPC error rather than a crash."""
    by_name = {p["name"]: p for p in MCP_PROMPTS}
    if name not in by_name:
        raise KeyError(name)
    prompt = by_name[name]
    missing = [a["name"] for a in prompt["arguments"] if a["required"] and not (arguments or {}).get(a["name"])]
    if missing:
        raise ValueError(f"prompt {name!r} needs {', '.join(missing)}")
    fields: Dict[str, str] = {a["name"]: str((arguments or {}).get(a["name"]) or a.get("default", "")) for a in prompt["arguments"]}
    for opt_name, clause in prompt["optional"].items():
        fields[opt_name] = clause.format(**fields) if fields.get(opt_name) else ""
    template = prompt["template"]
    for flag, flag_template in (prompt.get("flags") or {}).items():
        # a yes/no argument picks the recipe; every prompt argument arrives as a string, so
        # "false" is no, and a value that is neither is a caller mistake (ValueError, as above)
        value = (arguments or {}).get(flag)
        word = str(value).strip().lower() if value is not None else ""
        if word in ("true", "1", "yes"):
            template = flag_template
        elif word not in ("", "false", "0", "no"):
            raise ValueError(f"prompt {name!r}: {flag} must be true or false, got {value!r}")
    text = template.format(**fields)
    return {"description": prompt["description"], "messages": [{"role": "user", "content": {"type": "text", "text": text}}]}


def mcp_input_schema(spec: Dict[str, Any]) -> Dict[str, Any]:
    """Translate a ToolSpec.input_schema into the JSON Schema an MCP tools/list entry carries.

    Deterministic and lossless where JSON Schema can express argparse semantics:
      - properties keep type / enum / default / description / items; the ffmpeg-skill-only keys
        (`cli`, `common`) are dropped, positionals get a "(positional N)" prefix in the description;
      - required fields, mutually exclusive groups (`not required [a, b]` per pair) and required
        groups (`anyOf required`) apply to the structured branch;
      - the raw-argv compatibility branch (`argv` present) lifts those constraints, which JSON Schema
        expresses as a top-level anyOf of the two branches.
    Not expressible and therefore documented rather than encoded: which keys the tool ignores when
    `argv` is given (all of them), and argparse's `%(default)s` help interpolation (already applied).
    """
    src = spec["input_schema"]
    props: Dict[str, Any] = {}
    positional = list(src.get("positional", []))
    for dest in sorted(src["properties"]):
        p = src["properties"][dest]
        out: Dict[str, Any] = {"type": p["type"]}
        if p["type"] == "array":
            out["items"] = dict(p.get("items", {"type": "string"}))
        desc = p.get("description", "")
        if dest in positional:
            desc = f"(positional {positional.index(dest) + 1}) {desc}".strip()
        if desc:
            out["description"] = desc
        for key in ("enum", "default"):
            if key in p:
                out[key] = p[key]
        props[dest] = out
    props["argv"] = {"type": "array", "items": {"type": "string"}, "description": "raw CLI arguments; when present every other key is ignored"}
    structured: Dict[str, Any] = {}
    if src.get("required"):
        structured["required"] = list(src["required"])
    all_of: List[Dict[str, Any]] = []
    for group in src.get("mutually_exclusive", []):
        for i, a in enumerate(group):
            for b in group[i + 1:]:
                all_of.append({"not": {"required": [a, b]}})
    if all_of:
        structured["allOf"] = all_of
    one_of = [[{"required": [d]} for d in group] for group in src.get("one_of_required", [])]
    if one_of:
        structured["anyOf"] = one_of[0] if len(one_of) == 1 else [{"allOf": [{"anyOf": g} for g in one_of]}]
    for dest in MCP_TRANSPORT_FLAGS:
        props.pop(dest, None)
    if mcp_read_only(spec):
        # a tool that writes no artifact is annotated readOnlyHint; --plan is the one file it could
        # still write (and --overwrite only governs that file). mcp/server.py runs the tool with
        # FFMPEG_SKILL_READ_ONLY=1, which refuses --plan however it is spelled; the descriptions say so
        for dest, text in MCP_READ_ONLY_REFUSED.items():
            if dest in props:
                props[dest]["description"] = text
    if structured.get("required"):
        structured["required"] = [d for d in structured["required"] if d not in MCP_TRANSPORT_FLAGS]
        if not structured["required"]:
            del structured["required"]
    schema: Dict[str, Any] = {"type": "object", "properties": props, "additionalProperties": False}
    if structured:
        schema["anyOf"] = [{"required": ["argv"]}, structured]
    return schema


def mcp_tool(spec: Dict[str, Any]) -> Dict[str, Any]:
    """The MCP tools/list entry for a ToolSpec: name, one-line description and the derived
    inputSchema. 1.20.0: MCP_STRUCTURED_NOTE used to be appended to every one of the 42
    descriptions verbatim (the same ~250 characters repeated 42 times in every tools/list dump);
    it now goes once into the server's `initialize` response (`instructions`) instead, so a tool's
    own description stays its own one-line sentence."""
    return {"name": spec["name"], "description": spec["description"], "inputSchema": mcp_input_schema(spec),
            "annotations": mcp_annotations(spec)}


def mcp_read_only(spec: Dict[str, Any]) -> bool:
    """A tool that writes no artifact and does not touch its input: over MCP it writes nothing at
    all (mcp/server.py refuses its `plan`, see mcp_input_schema), so it is annotated readOnlyHint."""
    return not (bool(spec.get("produces_artifact")) or bool(spec.get("mutates_input")))


def mcp_annotations(spec: Dict[str, Any]) -> Dict[str, Any]:
    """MCP ToolAnnotations (spec 2025-06-18) derived from the ToolSpec flags. Hints only: clients
    must not treat them as a security boundary. Every tool runs locally (no open world). A tool
    that writes nothing is read-only (mcp_read_only: the server runs it with
    FFMPEG_SKILL_READ_ONLY=1, which refuses `--plan` however it is spelled). Every other tool is
    destructive: none edits its input in place, but with `overwrite` it replaces an existing file at its output or plan path, which is not an
    additive update."""
    writes = not mcp_read_only(spec)
    return {"title": spec["name"],
            "readOnlyHint": not writes,
            "destructiveHint": writes,
            "idempotentHint": spec.get("idempotency_hint") in ("bit_exact", "content_equivalent", "cached"),
            "openWorldHint": False}


def mcp_tools(detect: bool = False) -> List[Dict[str, Any]]:
    return [mcp_tool(spec) for spec in build(detect=detect)["tools"]]


def build(detect: bool = True) -> Dict[str, Any]:
    version = skill_version()
    tools = [tool_spec(n, version) for n in public_tools()]
    wanted = required_capabilities()
    caps: Dict[str, Any] = {"required": wanted["required"], "optional": wanted["optional"], "naming": "ffmpeg | ffprobe | encoder:<name> | decoder:<name> | filter:<name> | bsf:<name> | external:whisper | external:parakeet"}
    if detect:
        d = doctor()
        caps.update({"available": d["available"], "missing": d["missing"], "missing_optional": d["missing_optional"],
                     "unknown": d["unknown"], "detection": d["detection"], "detected_by": "doctor"})
    return {
        "contract_version": CONTRACT_VERSION,
        "deprecated": [dict(d) for d in DEPRECATED],
        "removed": [dict(d) for d in REMOVED],
        "skill": {
            "id": SKILL_ID,
            "version": version,
            "description": skill_description(),
            "execution_mode": "local",
            "kind": "execution",
            "entrypoints": {
                "cli": "python3 scripts/<tool>.py [args] [--json] [--dry-run]",
                "mcp": "python3 mcp/server.py (stdio JSON-RPC; tools/list == this tool list)",
                "contract": "python3 scripts/_contract.py --json  |  ffmpeg-skill contract --json",
                "doctor": "python3 scripts/_contract.py doctor --json  |  ffmpeg-skill doctor --json",
            },
            "not_provided": ["AI reasoning", "decisions", "production plans", "project IR", "approvals", "network access", "transcription engine"],
        },
        "requirements": {"python": ">=3.10 (standard library only)", "ffmpeg": ">=6.1", "ffprobe": ">=6.1", "node": ">=16 (npx installer only)"},
        "execution": {
            "shell": False,
            "arbitrary_executables": False,
            "subprocess": "argv list only: [python3, scripts/<tool>.py, ...] and [ffmpeg|ffprobe, ...] resolved from PATH; "
                          "with --transcribe, a local speech engine's CLI (whisper.cpp's whisper-cli / whisper-cpp / main, "
                          "openai-whisper's whisper, parakeet-mlx, parakeet-cli) resolved from PATH",
            "network": False,
            # `network` is about the skill's own code. A speech engine may fetch its model weights the
            # first time it runs; faster-whisper is a library, so its fetch is made from the skill's own
            # process. A caller that sandboxes the network must know that before a first --transcribe.
            "model_downloads": {
                "when": "first use of a speech engine (--transcribe; silence.py --transcribe, with --filler or a sentence flag, runs it under --dry-run too, caption.py --transcribe does not) whose model is not cached yet; media is never uploaded",
                "in_process": {"faster-whisper": "Hugging Face (Systran/faster-whisper-<model>)"},
                "child_process": {"parakeet-mlx": "Hugging Face (mlx-community/parakeet-*)",
                                  "openai-whisper": "OpenAI (its model checkpoint)"},
                "none": ["whisper.cpp", "parakeet.cpp"],
                "offline": "HF_HUB_OFFLINE=1 keeps faster-whisper and parakeet-mlx on the cached copy",
            },
            "input_mutation": False,
            "usage_record": {
                "enabled_by": "FFMPEG_SKILL_USAGE_LOG: unset, empty or 0 = off (the default; nothing is written anywhere); 1 = ffmpeg-skill/usage.jsonl under $XDG_STATE_HOME (default ~/.local/state; %LOCALAPPDATA% on Windows); an absolute path = that file",
                "format": "one JSON line appended per tool run, dry runs and refusals included: {tool, version, status (completed | failed), kind (error.kind; usage for a command line argparse refused; internal for a traceback), reason (error.reason), flags (the option names given, sorted, as the tool defines them), seconds, ffmpeg_major}",
                "never": "an option's value, a positional, a path, a file name, a message or any text the caller gave; nothing leaves the machine",
                "refused": "a log path that is not absolute, is outside FFMPEG_SKILL_ROOTS (when set), is a path the command line names, or is not a regular file: judged before the run, a diagnostics.warnings entry (usage_record_refused) and no record; an append that fails at exit, or a log that turns out to be a file the run read or wrote, is one stderr line starting 'usage record:', since the document is already printed; never a change to the run's result or exit code",
                "read": "python3 scripts/_contract.py doctor --usage (counts, JSON)",
            },
        },
        "invocation": {
            "structured": {
                "canonical": True,
                "transports": ["cli", "mcp"],
                "argument_mapping": {
                    "positional": "listed in input_schema.positional, in order; array values expand to several arguments; when any of them starts with '-', all of them follow '--' after every option, so none is read as an option",
                    "options": "key -> --key with '_' replaced by '-'; booleans are flags; arrays repeat the flag; input_schema.properties[key].cli lists the accepted spellings; a value starting with '-' is one token, --long-flag=value (\"-50%\" is text, not an option)",
                    "exceptions": "per tool in mcp.argument_exceptions (key -> flag), e.g. output -> -o, loudness.lufs -> -I, graphics.count_from -> --from",
                    "json": "--json is appended for every tool except look and probe (probe prints JSON by default)",
                },
            },
            "raw_argv": {"canonical": False, "transports": ["mcp"], "note": "MCP tools also accept {\"argv\": [...]} for CLI compatibility; it is still bound to the named script, never a shell"},
        },
        "roles": ROLES,
        "stability_levels": STABILITY,
        "idempotency_hints": IDEMPOTENCY,
        "verification_policy": {
            "probe_first": "run ffmpeg-skill/probe on every input before planning",
            "verify_last": "run the tools named in each ToolSpec.verification after it wrote an artifact",
            "visual": "when requires_visual_verification is true, run ffmpeg-skill/look on the output and inspect the PNG",
            "audio_only": "audio-only inputs and audio-only tools never need ffmpeg-skill/look",
            "check_rows": "ffmpeg-skill/check rows carry kind=format (fix) or kind=judgement (decide with the user), and basis=requirement (can FAIL) or basis=guidance (the platform table's upload length/size limit: WARN at most, the uploader checks the current limit)",
        },
        "json_output": {
            "success": {"status": "completed", "exit_code": 0, "stdout": "one JSON document (output_schema)"},
            "failure": {"status": "failed", "exit_code": "non-zero (127 when ffmpeg/ffprobe is missing)", "stdout": "{\"status\": \"failed\", \"exit_code\": N, \"error\": {\"kind\": ..., \"message\": ..., \"code\": ..., \"retryable\": false}, \"commands\": [...]} when --json was given; a refusal adds error.reason (error_reasons) and error.details (the facts the message is written from), and a run that recorded warnings, fallbacks or skipped steps before failing carries diagnostics", "stderr": "human-readable message",
                        "error": {"kind": "error_kinds", "message": "the reason in prose", "code": "a static relabelling of kind", "retryable": "always false",
                                  "hint": "optional: the flag change that would make a retry meaningful",
                                  "reason": "optional, on refusals: a stable code from error_reasons",
                                  "details": "optional, with reason: an object of the facts behind the refusal (paths, expected and actual values)"},
                        "diagnostics": DIAGNOSTICS_SCHEMA["description"]},
            "error_reasons": ERROR_REASONS,
            "diagnostic_codes": {code: {"bucket": bucket, "meaning": meaning} for code, (bucket, meaning) in DIAGNOSTIC_CODES.items()},
            "audit_log": {"format": "JSON lines, appended: {ts, tool, event, pid, plan_sha256 (plan events), details}",
                          "events": {"plan_rejected": "render.py refused a plan (details: the refusal's error.details plus reason)",
                                     "lock_takeover": "a stale output lock was taken over (details: lock, output, pid, pid_alive, deadline, why)",
                                     "output_unlocked": "no output lock could be created and the run went on without one",
                                     "output_is_input_refused": "the output-is-input refusal (only when an audit log was named)",
                                     "cache_entry_damaged": "render.py --cache: a damaged entry (details: stage, reason, key, sidecar or artifact, sizes)",
                                     "batch_cache_reset": "batch.py: .ffskill_cache.json did not parse and was started empty (details: path, size, error)"},
                          "location": "render.py --audit-log FILE when given; otherwise a refused plan's <plan>.audit.jsonl, a lock event's "
                                      "hidden .<output>.ffskill-audit.jsonl beside the output, and a cache event's .ffskill-audit.jsonl in the "
                                      "cache directory (render.py --cache DIR) or the batch's output_dir. Never written under --dry-run; a write that "
                                      "fails is a diagnostics.warnings entry (audit_log_unwritable), never a failure"},
            "error_kinds": {"input": "missing or unsuitable input, bad arguments", "ffmpeg": "ffmpeg/ffprobe returned an error (message carries the last stderr lines)", "output": "ffmpeg exited 0 but the artifact is missing, empty or unreadable (an empty file is removed)", "missing_tool": "something the run needs is not installed: ffmpeg or ffprobe not on PATH, or older than the supported 6.1 (error.reason ffmpeg_unsupported) (both exit 127); an encoder this build lacks for --codec, an export.py preset or an alpha line (encoder_missing); the libvpx-vp9 decoder for a VP9 source with an alpha layer (decoder_missing); no local speech-to-text engine for --transcribe (asr_engine_missing), or a named --engine that is not installed (these exit 1)","timeout": "one ffmpeg/ffprobe run exceeded --timeout (default 1800 s, FFMPEG_SKILL_TIMEOUT; verify.py's --timeout is per step, default 600 s) and was killed; partial output removed; exit 124", "verification": "the tool ran but its result failed the requested check: check.py platform rows (checks attached), render.py's check stage (output written, check attached), a render.py --template social pack with a destination that failed (pack rows attached; a destination that timed out or was interrupted gives that kind instead), batch.py items (results attached), verify.py steps (files attached), color.py --retag (output written, but ffprobe does not read the requested colour tags on it), loudness.py (output written, its true peak still above --tp after the re-encodes; result attached), audio.py --limit-mode true-peak (output written, its true peak still above --limit-ceiling after three runs; verification attached), join.py --copy (the stream-copied join does not hold the clips it was given; it is not moved to the output path, verification attached), export.py since 4.0.0 (a single-file video delivery other than GIF missed a required property: steps streams, codec (for an editing master also its profile and pixel format), frame_size, frame_rate, duration or file_size; output kept, verification attached); exit 1", "interrupted": "the tool received SIGINT or SIGTERM: the running ffmpeg (or sibling script) was stopped and its partial output removed; exit 130 or 143", "internal": "a defect in the tool: an exception it did not catch (the message names it, the traceback is on stderr, and the files the run wrote and left on disk are named); exit 1"},
            "success_criterion": "exit 0 AND the output exists AND is non-empty AND ffprobe reads a stream from it; only then is status completed printed and the output probe attached",
        },
        "capabilities": caps,
        "tools": tools,
        "provides": capability_provides(),
        "capability_map": capability_map(tools),
    }


def usage_summary() -> Dict[str, Any]:
    """doctor --usage (#689): the local usage record, counted, for a user to paste into an issue. It reads the file
    FFMPEG_SKILL_USAGE_LOG names and nothing else; the path goes to stderr only, so the document holds no directory."""
    from _common.emit import USAGE_ENV, usage_log_path
    path, bump = usage_log_path(), lambda d, k: d.__setitem__(k, d.get(k, 0) + 1)  # noqa: E731
    out: Dict[str, Any] = {"enabled": bool(path), "records": 0, "unreadable": 0, "runs": {}, "failures": {}, "flags": {}, "versions": {}, "ffmpeg_major": {}}
    if not path:
        out["how"] = f"off: set {USAGE_ENV}=1 (or an absolute file) to record each run; PRIVACY.md lists what a line holds"
    try:
        lines = Path(path).read_text(encoding="utf-8").splitlines() if path else []
    except (OSError, ValueError):
        lines = []
    for line in lines:
        try:
            r = json.loads(line)
            tool, status = str(r["tool"]), str(r.get("status"))
        except (ValueError, KeyError, TypeError):
            out["unreadable"] += 1
            continue
        out["records"] += 1
        bump(out["runs"].setdefault(tool, {}), status)
        counted = [("versions", str(r.get("version"))), ("ffmpeg_major", str(r.get("ffmpeg_major") or "unknown"))]
        counted += [("flags", f"{tool} {f}") for f in r.get("flags") or []]
        if status != "completed":
            counted.append(("failures", f"{tool} {r.get('kind') or '-'} {r.get('reason') or '-'}"))
        for key, value in counted:
            bump(out[key], value)
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("command", nargs="?", choices=["contract", "doctor"], default="contract")
    ap.add_argument("--json", action="store_true", help="JSON on stdout (the contract is always JSON)")
    ap.add_argument("--static", action="store_true", help="omit environment detection (available / missing capabilities)")
    ap.add_argument("--usage", action="store_true",
                    help="doctor only: counts from the local usage record FFMPEG_SKILL_USAGE_LOG turns on, as JSON")
    ap.add_argument("--tool", action="append", metavar="NAME",
                    help="only this tool's entry under `tools` (repeatable; `cut` or `cut.py`); every other key is "
                         "unchanged. The whole contract is over 1 MB; with one tool, about a tenth of that")
    args = ap.parse_args()
    wanted: List[str] = []
    for name in args.tool or []:
        name = name[:-3] if name.endswith(".py") else name
        if name not in public_tools():
            ap.error(f"--tool {name}: no such tool (one of: {', '.join(public_tools())})")
        if name not in wanted:
            wanted.append(name)
    if wanted and args.command == "doctor":
        ap.error("--tool selects from the contract; doctor --json lists every tool under `tools`")
    from _common.emit import json_text as _json_text
    if args.usage and args.command != "doctor":
        ap.error("--usage is a doctor option: doctor --usage")
    if args.usage:
        from _common.emit import usage_log_path
        if usage_log_path():
            print(f"usage record: {usage_log_path()} (delete the file to remove it)", file=sys.stderr)
        print(_json_text(usage_summary(), indent=2, sort_keys=True))
        return 0
    if args.command == "doctor":
        d = doctor()
        # On stderr in both modes, so `doctor --json`'s stdout stays one JSON document: an
        # unsupported Python or FFmpeg (also in the document as `unsupported`, and part of `ok`)
        # and the FFmpeg security advisories (`ffmpeg_security.warnings`, never part of `ok`).
        tested = d.get("ffmpeg_tested") or {"covered": True}
        untested = [] if tested["covered"] else [f"warning: FFmpeg on PATH: {tested['why']}; the tools run, but their results are not covered by the test suite on this build"]
        for line in d["unsupported"] + d["ffmpeg_security"]["warnings"] + untested + [python_deprecated()]:
            if line:
                print(line, file=sys.stderr)
        if args.json:
            print(_json_text(d, indent=2, sort_keys=True))
        else:
            print(f"ffmpeg-skill {d['version']} (this installed copy; re-run `npx ffmpeg-skill` to refresh it -- copies are not updated automatically)")
            print(f"python {d['python']}; ffmpeg {d['ffmpeg'] or 'MISSING'}; ffprobe {d['ffprobe'] or 'MISSING'}")
            print(f"FFmpeg build license {d['ffmpeg_license'] or 'unknown'}")
            for name in ("ffmpeg", "ffprobe"):
                if d[f"{name}_source"] == "homebrew-ffmpeg-full":
                    print(f"{name} runs from {d[f'{name}_path']}: Homebrew's keg-only ffmpeg-full, used because the {name} on PATH is the lean formula (no drawtext/subtitles)")
            # counts, not the full capability list: the names of the ~60 available capabilities
            # answer no question a caller has (they are in `doctor --json .available` when one
            # does), while what is MISSING is the whole reason to run doctor (1.11.0 token diet).
            head = (f"{'ok' if d['ok'] else 'NOT ok'}: {len(d['available'])} capabilities available, "
                    f"{len(d['missing'])} required missing, {len(d['missing_optional'])} optional missing")
            if d["unknown"]:
                head += f", {len(d['unknown'])} unknown"
            print(head)
            print(f"missing required: {', '.join(d['missing']) or 'none'}")
            print(f"missing optional: {', '.join(d['missing_optional']) or 'none'}")
            for name, engine in d["speech_engines"].items():
                if not engine["usable"]:
                    av = f" (PyAV {engine['av_version']})" if engine.get("av_version") else ""
                    print(f"{name}{av}: {engine['detail']}. {engine['hint']}", file=sys.stderr)
            if d["unknown"]:
                print(f"unknown (detection failed, not proven missing): {', '.join(d['unknown'])}")
            for cap, alt in sorted(d["covered_by"].items()):
                print(f"{cap} is not in this build; VideoToolbox ({alt[8:]}) encodes in its place (not CRF-equivalent)")
            not_usable = sorted(name for name, t in d["tools"].items() if t["usable"] != "yes")
            if not_usable and d["ok"]:
                print(f"note: overall 'ok' means nothing REQUIRED BY EVERY TOOL is missing -- {len(not_usable)} tool(s) still can't run today: {', '.join(not_usable)} (see doctor --json .tools for why)")
            gpu = d["gpu_encoders"]
            if gpu["status"] == "parsed":
                print(f"GPU-backed encoders in this build: {len(gpu['present'])} (only --hw / FFMPEG_SKILL_HW=1 use one: VideoToolbox on Apple Silicon, h264_nvenc/hevc_nvenc off macOS; names in doctor --json)")
            print(_fonts_summary_line(d["fonts"]))
            print("full detail: doctor --json (capability lists, per-tool `usable`, fix hints)")
            for err in d["errors"]:
                print(f"detection error: {err}", file=sys.stderr)
        if d["ok"]:
            return 0
        # 1: something required is missing; 2: nothing proven missing but a required capability is unknown
        # an unsupported Python/FFmpeg is a known failure, like a missing capability (not "unknown")
        return 1 if d["missing"] or d.get("unsupported") else 2
    doc = build(detect=not args.static)
    if wanted:
        # in the order asked; `provides` and `capability_map` stay whole (a few KB): they map ids
        # to tools across the skill, which one tool's entry does not change (#467 A220)
        doc["tools"] = sorted((t for t in doc["tools"] if t["name"] in wanted), key=lambda t: wanted.index(t["name"]))
    print(_json_text(doc, indent=2, sort_keys=True))
    return 0


def _main_to_a_pipe() -> int:
    """main(), ending quietly when the reader of stdout has gone (#558): `contract --json | head -40`,
    README's quick start, closes the pipe after 40 of the document's lines, and print() of the
    rest raised BrokenPipeError: a traceback and exit 1 for a command that had done its job.
    stdout is pointed at the null device so the interpreter's own flush at exit finds nothing to
    report; a reader that left has what it asked for, so the exit code is 0. `doctor` is a check
    whose exit code is its verdict: a reader that left early does not turn a failed check into a
    pass, so it is run again with its output discarded and keeps that exit code (review of #636)."""
    try:
        code = main()
        sys.stdout.flush()
        return code
    except BrokenPipeError:
        try:
            os.dup2(os.open(os.devnull, os.O_WRONLY), sys.stdout.fileno())
        except (OSError, ValueError):
            pass
        if "doctor" in sys.argv[1:]:
            try:
                return main()
            except BrokenPipeError:
                return 1
        return 0


if __name__ == "__main__":
    sys.exit(_main_to_a_pipe())
