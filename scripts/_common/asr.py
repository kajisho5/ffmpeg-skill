"""The optional local speech-to-text bridge, and the SRT the rest of the skill reads and writes.

No speech engine is ever required. Nothing here runs unless a caller asked for a transcript:
`caption.py --transcribe` and `silence.py --filler --transcribe` share this one engine probe, so
the "no engine found" message, its install lines and its exit code are stated once rather than
copied per tool. What a call used (engine, model, routing, words, notes) comes back in its
Transcription, never in module state. This module is neither ffprobe nor a decision, which is
why it is its own file.
"""
from __future__ import annotations

import math
import os
import re
import unicodedata
from pathlib import Path
from typing import Any, Dict, List, NamedTuple, Optional, Tuple

from _common.decision import _unspaced_script, fmt_srt_time, parse_time
from _common.emit import die, info, note
from _common.runner import parse_json, read_json, read_text_or_die, write_sidecar

# The engines this skill knows how to drive, and how to install each -- one string, so every
# tool that needs a transcript refuses in the same words. The two Parakeet engines are
# English-first (the default v2 model is English-only): under `--engine auto` they run only for
# English speech and the Whisper engines take every other language.
PARAKEET_ENGINES = ("parakeet-mlx", "parakeet.cpp")
WHISPER_ENGINES = ("whisper.cpp", "faster-whisper", "openai-whisper")
ASR_ENGINES = PARAKEET_ENGINES + WHISPER_ENGINES
ENGINE_CHOICES = ("auto",) + ASR_ENGINES
ASR_ENGINE_ENV = "FFMPEG_SKILL_ASR_ENGINE"
# This machine's default --model (#328); --model wins, and without either the model is "base".
ASR_MODEL_ENV = "FFMPEG_SKILL_ASR_MODEL"
DEFAULT_WHISPER_MODEL = "base"
# whisper.cpp conditions every window on the text before it, and once a hallucinated line is in that
# context it can repeat it to the end of the file (#318: one sentence ~300 times, ~7 minutes of speech
# lost). -mc / --max-context 0 keeps no previous text. Given to the commands that write a transcript,
# not to language detection (-dl), which writes none.
WHISPER_CPP_NO_CONTEXT = ["-mc", "0"]
PARAKEET_MLX_DEFAULT_MODEL = "mlx-community/parakeet-tdt-0.6b-v2"
# Every engine transcribes on this machine: the audio is never uploaded. Three of them fetch
# their model weights the first time they run, which the hint says, so "offline" is never
# promised for a first run that is not. The skill's own code opens no connection, but
# faster-whisper is a library run inside this process, so its first-run fetch is made from here.
ASR_INSTALL_HINT = (
    "Install one (each transcribes on this machine; the audio never leaves it):\n"
    "  parakeet-mlx:   uv tool install parakeet-mlx   (Apple Silicon; English; the first run\n"
    "                  downloads the model from Hugging Face, " + PARAKEET_MLX_DEFAULT_MODEL + ")\n"
    "  parakeet.cpp:   parakeet-cli from github.com/mudler/parakeet.cpp releases, plus a\n"
    "                  tdt-0.6b-v2 .gguf in ~/.cache/parakeet.cpp/ (English)\n"
    "  whisper.cpp:    brew install whisper-cpp   (then download a model: ggml-base.bin)\n"
    "  faster-whisper: pip install faster-whisper   (the first run downloads its model)\n"
    "  openai-whisper: pip install openai-whisper   (the first run downloads its model)")


class Transcription:
    """What one transcription produced, and what produced it.

    transcribe_result() and transcribe_words_result() return one instead of leaving it in module
    state, so two transcriptions in one process (mcp/server.py, batch.py, a test) can never read
    each other's engine, words or routing.

      cues    [(start, end, text)]: what transcribe_result() wrote to the SRT (a Parakeet word
              run fills them too; a whisper word run leaves them [])
      words   [{word, start, end}]: transcribe_words_result()'s word timings; from
              transcribe_result(), a Parakeet engine's, and a Whisper engine's when they were
              asked for (want_words: --karaoke). whisper_word_timings() reads a STEM.json or
              STEM.words.json that the caller put beside the SRT
      engine  the engine that produced them, or None
      facts   the result document's `transcription` block, in its key order:
              {routing, detected_language?, engine, model, language}
    """

    def __init__(self, cues: Optional[List[Tuple[float, float, str]]] = None,
                 words: "Optional[List[Dict[str, Any]]]" = None, engine: Optional[str] = None,
                 facts: Optional[Dict[str, Any]] = None) -> None:
        self.cues: List[Tuple[float, float, str]] = list(cues or [])
        self.words: "List[Dict[str, Any]]" = [dict(w) for w in (words or [])]
        self.engine = engine
        self.facts: Dict[str, Any] = dict(facts or {})

    def __repr__(self) -> str:
        return (f"Transcription(engine={self.engine!r}, cues={len(self.cues)}, words={len(self.words)}, "
                f"facts={self.facts!r})")


# A line that starts a cue even with no blank line before it: a clock time, "-->", a clock time,
# then nothing or whitespace (ffmpeg's position fields, X1:.. Y1:..). ffmpeg's SRT demuxer starts
# an event at every such line; the first line of a block holding "-->" is a timing line whatever
# its shape. ASCII digits only: ffmpeg's reader takes 0-9, where Python's \d also takes full-width
# and other digits (#765); _SRT_CUE_ANY_DIGITS finds such a line to refuse it.
_SRT_CUE_SHAPE = r"^\s*\d+:\d+[\d:.,]*\s*-->\s*\d+:\d+[\d:.,]*(\s|$)"
_SRT_CUE_START = re.compile(_SRT_CUE_SHAPE, re.ASCII)
_SRT_CUE_ANY_DIGITS = re.compile(_SRT_CUE_SHAPE)


def srt_blocks(text: str) -> List[Tuple[str, List[str]]]:
    """(timing line, text lines) of every cue in SRT text whose line ends are already `\\n`.

    A blank (or whitespace-only) line ends a cue, and the first line holding "-->" in a run of
    lines is its timing line; the lines before it (the index) are not text. Inside a run, a later
    line shaped like a timing line (_SRT_CUE_START) starts the next cue, and a bare number just
    before it is that cue's index, so an SRT written without blank lines between cues reads as
    ffmpeg reads it rather than as one cue. A later line that merely contains "-->" is text."""
    out: List[Tuple[str, List[str]]] = []
    for run in re.split(r"\n\s*\n", text):
        lines = [ln for ln in run.split("\n") if ln.strip()]
        first = next((i for i, ln in enumerate(lines) if "-->" in ln), None)
        if first is None:
            continue
        timing, body = lines[first], []
        for ln in lines[first + 1:]:
            if _SRT_CUE_START.match(ln):
                if body and re.fullmatch(r"[0-9]+", body[-1].strip()):
                    body.pop()
                out.append((timing, body))
                timing, body = ln, []
            else:
                body.append(ln)
        out.append((timing, body))
    return out


def srt_file_blocks(path: str) -> Tuple[str, List[Tuple[str, List[str]]]]:
    """The text and srt_blocks() of the SRT at `path`, refused (kind input) when a timing line is
    written in digits other than 0-9: ffmpeg refuses such a file or burns that line as text (#765)."""
    source = read_text_or_die(path, "--srt")
    blocks = srt_blocks(source)
    for times, body in blocks:
        bad = times if any(c.isdigit() and not c.isascii() for c in "".join(srt_timing_times(times))) else next(
            (ln for ln in body if _SRT_CUE_ANY_DIGITS.match(ln)), None)
        if bad is not None:
            die(f"{path}: the timing line {bad.strip()!r} is not written in the digits 0-9, the only ones "
                "ffmpeg's SRT reader takes", kind="input", hint="write the times in ASCII digits: 00:00:01,000 --> 00:00:02,000")
    return source, blocks


def srt_timing_times(line: str) -> Tuple[str, str]:
    """The start and end tokens of an SRT timing line: what is before the first "-->", and the
    first word after it. ffmpeg reads the two times and ignores the rest (position fields
    `X1:.. X2:.. Y1:.. Y2:..`, or a stray second "-->")."""
    a, _sep, b = line.partition("-->")
    words = b.split()
    return a.strip(), words[0] if words else ""


# WebVTT's inline word timestamps and its class, voice and language spans (YouTube's automatic
# captions: `hello<00:00:01.500><c> world</c>`); <i>, <b> and <u> are SRT's too and stay
_VTT_INLINE = re.compile(r"<\d{1,2}:\d{2}(?::\d{2})?\.\d{3}>|</?(?:c|v|lang)(?:[.\s][^>]*)?>")


def parse_srt(path: str) -> List[Tuple[float, float, str]]:
    cues: List[Tuple[float, float, str]] = []
    source, blocks = srt_file_blocks(path)
    # only in a file that says it is WebVTT: ffmpeg's own WebVTT reader drops these tags, and the
    # cues this function returns were burned with them in the text (#404)
    vtt = source.lstrip().upper().startswith("WEBVTT")
    for times, body in blocks:
        a, b = srt_timing_times(times)
        text = "\n".join(body).strip()
        if vtt:
            text = _VTT_INLINE.sub("", text).strip()
        try:
            cues.append((parse_time(a, bounded=False), parse_time(b, bounded=False), text))  # read as FFmpeg reads an .srt (#846)
        except ValueError as e:  # includes MissingFpsError: SRT timings are hh:mm:ss,ms, never frames
            die(f"{path}: cannot read the timing line {times.strip()!r}: {e}", kind="input")
    if not cues:
        die(f"no cues found in {path}", kind="input")
    return cues


NO_SPEECH_REASON = "no_speech"


def die_no_speech(engine: str, video: str) -> None:
    """An engine ran and heard nothing: kind input, `reason: "no_speech"`, naming the engine and
    the input -- not the "no engine found" refusal (one was found) and not "no cues found in"
    the engine's own temporary SRT (a path the caller never gave and that is already deleted)."""
    # the reason is error.reason as every refusal's is (#414), and stays top-level where 2.x put it
    die(f"{engine} found no speech in {video}", kind="input", reason=NO_SPEECH_REASON, engine=engine,
        error_extra={"reason": NO_SPEECH_REASON, "details": {"engine": engine}},
        hint="check that the input (and --audio-stream) carries the speech, or write the cues by hand with --text")


ENGINE_FAILED_REASON = "engine_failed"
ENGLISH_ONLY_REASON = "english_only"


def die_engine_failed(engine: str, video: str, tried: "List[Dict[str, str]]", installed: bool) -> None:
    """A named --engine that did not transcribe. kind missing_tool only when it is not installed;
    one that is installed and failed is kind input, `reason: "engine_failed"`, with the engine's
    own last line in `detail` -- a JSON caller never sees the log line above it."""
    if not installed:
        die(f"--engine {engine} is not installed" + (
            " (parakeet-cli and a .gguf model it can find: --model, PARAKEET_CPP_MODEL or ~/.cache/parakeet.cpp/)"
            if engine == "parakeet.cpp" else ""),
            kind="missing_tool", hint="install it (see --help), or use --engine auto to use whichever engine is installed")
    detail = next((t["detail"] for t in tried if t["engine"] == engine), "failed")
    die(f"--engine {engine} could not transcribe {video}: {engine} {detail}", kind="input",
        reason=ENGINE_FAILED_REASON, engine=engine, detail=detail,
        error_extra={"reason": ENGINE_FAILED_REASON, "details": {"engine": engine, "detail": detail}},
        hint="fix the engine (its own message is in detail), or use --engine auto to fall back to another installed engine")


def die_engines_failed(tried: "List[Dict[str, str]]", video: str, flag: str, alternative: str) -> None:
    """--engine auto found engines and none transcribed: name each and why. Not die_no_engine():
    its install lines would tell the caller to install what is installed. kind input;
    `reason` is "english_only" when the only engines found were Parakeet engines auto passed over
    for a language that is not English, else "engine_failed"; `engines` lists them all."""
    failed = [t for t in tried if t["reason"] != ENGLISH_ONLY_REASON]
    hints = ["fix the engine that failed (its own message is in engines[].detail)"] if failed else []
    if len(failed) < len(tried):
        hints.append("name the spoken language when it is not known (engines[].detail says with which flag), install a Whisper "
                     "engine for this language (see --help), or name a Parakeet engine with --engine and give it a multilingual (v3) model")
    hint = "; or ".join(hints)
    die(f"no installed speech-to-text engine could transcribe {video} for {flag}:\n"
        + "\n".join(f"  {t['engine']} {t['detail']}" for t in tried) + "\n" + alternative,
        kind="input", reason=ENGINE_FAILED_REASON if failed else ENGLISH_ONLY_REASON,
        engine=(failed or tried)[0]["engine"], engines=[dict(t) for t in tried], hint=hint,
        error_extra={"reason": ENGINE_FAILED_REASON if failed else ENGLISH_ONLY_REASON,
                     "details": {"engine": (failed or tried)[0]["engine"], "engines": [dict(t) for t in tried]}})


def _failed(engine: str, detail: str) -> "Dict[str, str]":
    return {"engine": engine, "reason": ENGINE_FAILED_REASON, "detail": detail}


def _failure_line(proc: Any, errors_on_stdout: bool = False) -> str:
    """The line that says why an engine run failed, for the log and the failure document.

    Its last stderr line, else its last stdout line. parakeet-mlx (`errors_on_stdout`) prints its
    errors to stdout through rich -- "Error loading model ...", wrapped onto continuation lines --
    while stderr may hold only a download's progress bars, so its last error line comes first."""
    if errors_on_stdout:
        lines = [ln.strip() for ln in (proc.stdout or "").splitlines()]
        for i in range(len(lines) - 1, -1, -1):
            if "error" in lines[i].lower():
                end = i + 1
                while end < len(lines) and lines[end]:
                    end += 1
                return " ".join(lines[i:end])[:200]
    for text in (proc.stderr, proc.stdout):
        lines = [ln.strip() for ln in (text or "").splitlines() if ln.strip()]
        if lines:
            return lines[-1][:200]
    return "?"


def _engine_cues(srt: str, engine: str, video: str) -> List[Tuple[float, float, str]]:
    """The cues of an SRT an engine wrote; an SRT with no cue in it is die_no_speech()."""
    try:
        text = Path(srt).read_text(encoding="utf-8", errors="replace")
    except OSError:
        text = ""
    if "-->" not in text:
        die_no_speech(engine, video)
    return parse_srt(srt)


def write_srt(cues: List[Tuple[float, float, str]], path: str) -> None:
    blocks = []
    for i, (s, e, t) in enumerate(cues, 1):
        # A blank line is SRT's own block separator (index/timecode/text, blank, next block).
        # Cue text can contain one -- parse_text_cues() turns a bare "|" into "\n", so a source
        # line with two adjacent pipes ("a||b") becomes "a\n\nb" -- and writing that blank line
        # raw would split one cue into two malformed half-blocks (the second missing its own
        # index/timecode). Collapse any run of blank lines within the cue text to a single
        # newline so the cue's own text can never fake the format's block boundary. A line of
        # only spaces or tabs is blank to every SRT reader too, so it goes the same way.
        t = "\n".join(ln for ln in t.split("\n") if ln.strip())
        blocks.append(f"{i}\n{fmt_srt_time(s)} --> {fmt_srt_time(e)}\n{t}\n\n")
    # rechecked as an output is (#696); under batch.py, this SRT as written is the run's own
    write_sidecar(path, "".join(blocks))


def transcribe_result(video: str, out_srt: str, language: Optional[str], model: Optional[str], audio_stream: int = 0,
                      engine: Optional[str] = None, want_words: bool = False) -> Transcription:
    """Optional local ASR bridge: the SRT written to `out_srt`, and a Transcription saying what
    produced it. `model` (else $FFMPEG_SKILL_ASR_MODEL, else base: requested_model()) is the
    model; `engine` (else $FFMPEG_SKILL_ASR_ENGINE, else auto) picks the engine; auto tries
    Parakeet (parakeet-mlx, parakeet.cpp) for English speech, then whisper-cli / main
    (whisper.cpp), faster-whisper (python), whisper (openai-whisper CLI). `want_words` asks a Whisper
    engine for word timings beside the cues; one that gives none still gives the cues. No engine
    installed -> clear error with install hints; the skill never depends on one."""
    import shutil
    import subprocess
    import tempfile
    from _common import require_tool
    ffmpeg = require_tool("ffmpeg")
    wanted = requested_engine(engine)
    model, parakeet_model = requested_model(model)
    tmpdir = tempfile.mkdtemp(prefix="ffskill_asr_")
    try:
        # the engines' own CLIs are looked up and launched by full path, never from the working directory
        from _common.runner import SafeShutil
        return _transcribe_in(tmpdir, video, out_srt, language, model, audio_stream, ffmpeg, SafeShutil(shutil), subprocess, wanted,
                              parakeet_model=parakeet_model, want_words=want_words)
    finally:
        shutil.rmtree(tmpdir, ignore_errors=True)


def transcribe(video: str, out_srt: str, language: Optional[str], model: Optional[str], audio_stream: int = 0,
               engine: Optional[str] = None) -> List[Tuple[float, float, str]]:
    """transcribe_result()'s cues alone: the call shape caption.transcribe has always had. A caller
    that reports which engine ran (caption.py does) calls transcribe_result() instead."""
    return transcribe_result(video, out_srt, language, model, audio_stream, engine).cues


def _asr_run(cmd: List[str], subprocess, name: str, env: "Optional[Dict[str, str]]" = None) -> "subprocess.CompletedProcess":
    """Run a speech-to-text engine under the same wall-clock limit as an ffmpeg call."""
    from _common import STATE, die
    limit = STATE.timeout or None
    try:
        return subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace",
                              timeout=limit, **({"env": env} if env is not None else {}))
    except subprocess.TimeoutExpired:
        die(f"{name} exceeded the {limit:.0f} s time limit and was killed; raise --timeout for a long recording",
            code=124, kind="timeout")
    return None  # unreachable


def _parakeet_attempt(engines: "List[str]", facts: Dict[str, Any], wanted: str, language: Optional[str],
                      wav: str, tmpdir: str, model: Optional[str], shutil, subprocess, video: str,
                      language_flag: str, need_words: bool = False,
                      tried: "Optional[List[Dict[str, str]]]" = None) -> Optional[Tuple[Transcription, str]]:
    """(Transcription, the model's file name) from the first of `engines` that transcribes, or None.

    Under --engine auto with no language named or detected, an English-only model does not run:
    it would write English words for whatever was said, and a note in the result is read after the
    captions are burned (4.0.0). It is added to `tried` as english_only, with the flag that names
    the language, and the caller's refusal lists it. A multilingual (v3) model assumes nothing and
    runs; its routing says so. `need_words`: an engine whose cues read but whose word times do not is passed over
    (silence.py --filler can cut nothing on cues), unless it was asked for by name. An engine that
    ran and did not transcribe is added to `tried`."""
    unknown = wanted == "auto" and not language and not facts.get("detected_language")
    for eng in engines:
        if unknown and _parakeet_available(eng, shutil, model) and not _parakeet_multilingual(_parakeet_model_for(eng, model, None)):
            info(f"{eng} not run: its model is English-only and the spoken language is not known")
            if tried is not None:
                tried.append({"engine": eng, "reason": ENGLISH_ONLY_REASON,
                              "detail": "is installed, but its model is English-only and the spoken language is not known here: "
                                        f"name it with {language_flag} (en when the speech is English)"})
            continue
        got = run_parakeet(eng, wav, tmpdir, model, language, shutil, subprocess, video, tried)
        if got and need_words and not got[1] and wanted not in PARAKEET_ENGINES:
            # cues read but no word times (a caption could use them; this caller cannot); a
            # named engine keeps its own "no word-level timings" refusal instead
            info(f"{eng} gave cues but no readable word timings; trying the next engine")
            if tried is not None:
                tried.append(_failed(eng, "gave cues but no readable word timings"))
            got = None
        if not got:
            continue
        cues, words, chosen = got
        run = Transcription(cues=cues, words=words, engine=eng,
                            facts=dict(facts, engine=eng, model=chosen, language=language or facts.get("detected_language")))
        if unknown:
            run.facts["routing"] += ROUTING_MULTILINGUAL
        return run, os.path.basename(chosen)
    return None


def _skipped_parakeet(route: "Route", language: Optional[str], language_flag: str) -> "List[Dict[str, str]]":
    """The installed Parakeet engines --engine auto passed over for a language that is not English."""
    what = f"{language_flag} {language}" if language else f"the detected language {route.facts.get('detected_language')}"
    return [{"engine": e, "reason": ENGLISH_ONLY_REASON,
             "detail": f"is installed, but --engine auto runs Parakeet only for English speech, and {what} is not English"}
            for e in route.skipped]


def _transcribe_in(tmpdir: str, video: str, out_srt: str, language: Optional[str], model: str, audio_stream: int,
                   ffmpeg: str, shutil, subprocess, wanted: str = "auto",
                   parakeet_model: Optional[str] = None, want_words: bool = False) -> Transcription:
    """`model` is what the Whisper engines run; the Parakeet engines are offered `parakeet_model`
    (default `model`), which differs only for a Parakeet model from $FFMPEG_SKILL_ASR_MODEL."""
    from _common import STATE
    pmodel = model if parakeet_model is None else parakeet_model
    language = engine_language(language)
    wav = os.path.join(tmpdir, "audio.wav")
    engine_wav(ffmpeg, video, audio_stream, wav)
    # every engine found that did not transcribe, and why: the refusal names them rather than
    # telling the caller to install what is installed
    tried: "List[Dict[str, str]]" = []

    def parakeet(engines: "List[str]", facts: Dict[str, Any]) -> Optional[Transcription]:
        done = _parakeet_attempt(engines, facts, wanted, language, wav, tmpdir, pmodel, shutil, subprocess, video, "--language",
                                 tried=tried)
        if not done:
            return None
        run, model_name = done
        info(f"transcribed with {run.engine} (model {model_name})")
        write_srt(run.cues, out_srt)
        return run

    # 0. Parakeet (English), when auto-routing picks it or it was asked for by name
    route = parakeet_route(wanted, language, wav, shutil, subprocess, pmodel, whisper_model=model)
    done = parakeet(route.first, route.facts)
    if done:
        return done
    tried.extend(_skipped_parakeet(route, language, "--language"))
    if wanted in PARAKEET_ENGINES:
        die_engine_failed(wanted, video, tried, _parakeet_available(wanted, shutil, pmodel))
    facts = route.facts
    if route.first:
        # auto chose Parakeet and no Parakeet engine transcribed it: the routing says why Whisper ran
        facts = dict(facts, routing=facts["routing"] + ROUTING_PARAKEET_FAILED)
    # the language each Whisper engine is told: the named one, else the one auto's detector named
    lang = language or facts.get("detected_language")
    # 1. whisper.cpp
    cli = _whisper_cpp_cli(shutil) if wanted in ("auto", "whisper.cpp") else None
    if cli:
        model_path = _whisper_cpp_model(model)
        base = os.path.join(tmpdir, "out")
        # whisper.cpp's own default is -l en: without "auto" it decodes any speech as English
        cmd = [cli, "-m", model_path, "-f", wav, "-osrt", "-of", base, "-l", lang or "auto", *WHISPER_CPP_NO_CONTEXT]
        for extra in (["--output-json-full"], []) if want_words else ([],):  # a build without the option still gives the cues
            proc = _asr_run(cmd + extra, subprocess, "whisper.cpp")
            if proc.returncode == 0 and os.path.exists(base + ".srt"):
                break
        if proc.returncode == 0 and os.path.exists(base + ".srt"):
            info(f"transcribed with whisper.cpp ({os.path.basename(cli)}, model {os.path.basename(model_path)})")
            cues = _engine_cues(base + ".srt", "whisper.cpp", video)
            write_srt(cues, out_srt)
            return Transcription(cues=cues, words=_words_from_whisper_cpp_json(base + ".json"), engine="whisper.cpp",
                                 facts=dict(facts, engine="whisper.cpp", model=model_path, language=lang))
        line = _failure_line(proc)
        info("whisper.cpp found but failed: " + line)
        tried.append(_failed("whisper.cpp", "found but failed: " + line))
    # 2. faster-whisper (python package)
    try:
        if wanted not in ("auto", "faster-whisper"):
            raise ImportError
        from faster_whisper import WhisperModel  # type: ignore
        import threading
        result: list = []
        timed: list = []
        crashed: list = []
        heard: list = []  # the language faster-whisper decoded, when it names one

        def work() -> None:
            try:
                m = WhisperModel(model, device="cpu", compute_type="int8")
                segments, decoded = m.transcribe(wav, language=lang, word_timestamps=want_words)
                for seg in segments:
                    if seg.text.strip():
                        result.append((seg.start, seg.end, seg.text.strip()))
                        timed.extend({"word": str(w.word).strip(), "start": float(w.start), "end": float(w.end)}
                                     for w in (getattr(seg, "words", None) or []) if str(w.word).strip())
                heard.append(getattr(decoded, "language", None))
            except Exception as exc:  # noqa: BLE001 -- a model that would not load or run: a failed engine
                crashed.append(exc)

        # An in-process engine gets the same wall-clock limit as the CLI engines and ffmpeg.
        t = threading.Thread(target=work, daemon=True)
        t.start()
        t.join(STATE.timeout or None)
        if t.is_alive():
            die(f"faster-whisper exceeded the {STATE.timeout:.0f} s time limit; raise --timeout for a long recording", code=124, kind="timeout")
        if crashed:
            # it failed (a model it could not fetch or load), which is not "found no speech":
            # move on to the next engine, as a failed whisper.cpp does
            line = str(crashed[0])[:200] or type(crashed[0]).__name__
            info("faster-whisper found but failed: " + line)
            tried.append(_failed("faster-whisper", "found but failed: " + line))
        else:
            cues = list(result)
            if not cues:
                die_no_speech("faster-whisper", video)
            info("transcribed with faster-whisper")
            write_srt(cues, out_srt)
            return Transcription(cues=cues, words=timed, engine="faster-whisper",
                                 facts=dict(facts, engine="faster-whisper", model=model,
                                            language=lang or _heard_language(heard)))
    except ImportError:
        pass
    # 3. openai-whisper CLI
    whisper_exe = shutil.which("whisper") if wanted in ("auto", "openai-whisper") else None
    if whisper_exe:
        srt = os.path.join(tmpdir, "audio.srt")
        for asked in (["all", "--word_timestamps", "True"], ["srt"]) if want_words else (["srt"],):
            cmd = [whisper_exe, wav, "--model", model, "--output_dir", tmpdir, "--output_format", *asked]
            proc = _asr_run(cmd + (["--language", lang] if lang else []), subprocess, "openai-whisper")
            if proc.returncode == 0 and os.path.exists(srt):
                break
        if proc.returncode == 0 and os.path.exists(srt):
            info("transcribed with openai-whisper")
            cues = _engine_cues(srt, "openai-whisper", video)
            write_srt(cues, out_srt)
            return Transcription(cues=cues, words=_words_from_openai_whisper_json(os.path.join(tmpdir, "audio.json")), engine="openai-whisper",
                                 facts=dict(facts, engine="openai-whisper", model=model, language=lang))
        line = _failure_line(proc)
        info("openai-whisper found but failed: " + line)
        tried.append(_failed("openai-whisper", "found but failed: " + line))
    # 4. Parakeet after all, when the language was never known and every Whisper engine failed
    if route.last:
        info("no Whisper engine transcribed it; a multilingual Parakeet model may")
        done = parakeet(list(route.last), {"routing": ROUTING_LAST_RESORT})
        if done:
            return done
    if wanted != "auto":
        die_engine_failed(wanted, video, tried, any(t["engine"] == wanted for t in tried))
    if tried:
        die_engines_failed(tried, video, "--transcribe", "Or write the cues by hand with --text cues.txt (see format above).")
    die_no_engine("Or write the cues by hand with --text cues.txt (see format above).")
    return Transcription()


def die_no_engine(alternative: str, flag: str = "--transcribe") -> None:
    """The one "no local speech-to-text engine" refusal, in the one set of words.

    kind missing_tool (3.1.0; it was kind input, which read as a bad argument), `reason:
    "asr_engine_missing"`, exit 1, and the three install lines -- caption.py and silence.py both
    land here rather than each spelling out its own version of the same missing dependency.
    """
    die(f"no local speech-to-text engine found for {flag}.\n" + ASR_INSTALL_HINT + "\n" + alternative,
        kind="missing_tool", error_extra={"reason": "asr_engine_missing", "details": {}},
        hint="install one of the engines above; `python3 scripts/_contract.py doctor` shows which are found")


def whisper_word_timings(srt_path: Optional[str]) -> List[Tuple[float, float, str]]:
    """Word timings from a whisper JSON transcript sitting next to the SRT, if there is one.

    whisper (and faster-whisper, and whisper.cpp's --output-json) can emit per-word start/end
    times; when they are there, --karaoke should follow the real speech instead of splitting the
    cue evenly. Looked for as <stem>.json and <stem>.words.json next to the SRT, in the shapes a
    --words file has (words._words_from_words_file). A file there that gives no words is a note.
    """
    from _common.words import _words_from_words_file  # words imports this module
    if not srt_path:
        return []
    stem = os.path.splitext(srt_path)[0]
    for cand in (stem + ".words.json", stem + ".json"):
        if not os.path.exists(cand):
            continue
        try:
            data = read_json(cand)
        except (OSError, ValueError):
            data = None
        # NaN / Infinity are valid to json.loads and place no word anywhere
        words = [(w["start"], w["end"], w["word"].strip()) for w in (_words_from_words_file(cand, data)[0] if isinstance(data, dict) else [])
                 if w["word"].strip() and math.isfinite(w["start"]) and math.isfinite(w["end"])]
        if words:
            info(f"karaoke: word timings from {os.path.basename(cand)} ({len(words)} words)")
            return sorted(words)
        note(f"karaoke: {os.path.basename(cand)}, beside the SRT, holds no word timings")
    return []


# ------------------------------------------------------- word-level timings (1.17)
#
# transcribe() above produces an SRT, which is all --transcribe on caption.py ever needed: a cue
# has a start and an end and that is what gets burnt in. silence.py --filler needs something
# stricter -- a start and an end PER WORD -- and no amount of reading an SRT back produces one.
# Each engine has its own flag for it, and each writes a different shape, so each is driven and
# parsed here rather than in the tool.


def _words_from_whisper_cpp_json(path: str) -> "List[Dict[str, Any]]":
    """whisper.cpp --output-json-full: transcription[].tokens[] with offsets in MILLISECONDS.

    Token text carries leading spaces and the model's special tokens ([_BEG_], [_TT_123]); those
    are dropped, and a token that is a word continuation (no leading space) is glued onto the
    previous word so "un" + "believable" is one word with one span, not two. Chinese, Japanese
    and Thai have no spaces, so there every token would continue the one before and a whole
    segment became one "word": between two whole characters of such a script the tokens stay
    apart, as openai-whisper and faster-whisper split them (filler_spans() finds the word
    boundaries). A token that is part of a character (U+FFFD) is still glued.
    """
    try:
        doc = read_json(path)
    except (OSError, ValueError):
        return []
    out: "List[Dict[str, Any]]" = []
    for seg in _dicts(doc.get("transcription")) if isinstance(doc, dict) else []:
        for tok in _dicts(seg.get("tokens")):
            text = str(tok.get("text") or "")
            if not text.strip() or text.strip().startswith("[_"):
                continue
            offsets = tok.get("offsets") or {}
            try:
                start, end = float(offsets["from"]) / 1000.0, float(offsets["to"]) / 1000.0
            except (KeyError, TypeError, ValueError):
                continue
            prev = out[-1]["word"] if out else ""
            # "嗯" + "，" + "呃": the comma stays with the word before it and ends that word
            core = prev
            while core and unicodedata.category(core[-1]).startswith("P"):
                core = core[:-1]
            unspaced = (core and _unspaced_script(core[-1]) and _unspaced_script(text.lstrip()[:1] or " ")
                        and "\ufffd" not in prev[-1:] + text)
            if out and not text.startswith(" ") and not unspaced:
                out[-1]["word"] += text
                out[-1]["end"] = end
            else:
                out.append({"word": text.strip(), "start": start, "end": end})
    return [w for w in out if w["word"].strip()]


def _whisper_json_language(path: str) -> Optional[str]:
    """The language a Whisper engine's JSON says it decoded: whisper.cpp's `result.language`, or
    openai-whisper's top-level `language`. None when the file has neither."""
    try:
        doc = read_json(path) or {}
        lang = str(((doc.get("result") or {}).get("language")) or doc.get("language") or "").strip().lower()
    except (OSError, ValueError, AttributeError):
        return None
    return lang or None


def _heard_language(heard: list) -> Optional[str]:
    """The language an in-process engine decoded (faster-whisper's info.language), lower-cased, or None."""
    lang = next((str(h).strip().lower() for h in heard if h), "")
    return lang or None


def _words_from_openai_whisper_json(path: str) -> "List[Dict[str, Any]]":
    """openai-whisper --word_timestamps True --output_format json: segments[].words[]."""
    try:
        doc = read_json(path)
    except (OSError, ValueError):
        return []
    out: "List[Dict[str, Any]]" = []
    for seg in _dicts(doc.get("segments")) if isinstance(doc, dict) else []:
        for w in _dicts(seg.get("words")):
            try:
                out.append({"word": str(w.get("word") or w.get("text") or "").strip(),
                            "start": float(w["start"]), "end": float(w["end"])})
            except (KeyError, TypeError, ValueError):
                continue
    return [w for w in out if w["word"]]


# ------------------------------------------------------- Parakeet engines and routing


def _words_from_parakeet_mlx_json(path: str) -> "List[Dict[str, Any]]":
    """parakeet-mlx --output-format json: sentences[].tokens[] of SUB-word pieces, times in seconds.

    A piece with a leading space starts a word; a bare " " piece is a separator, so the piece
    after it starts a word too (" m" "is" "ter" " " "Q" "u" "il" "ter" -> "mister", "Quilter").
    """
    try:
        doc = read_json(path)
    except (OSError, ValueError):
        return []
    out: "List[Dict[str, Any]]" = []
    for sent in _dicts(doc.get("sentences")) if isinstance(doc, dict) else []:
        brk = True  # every sentence starts a new word
        for tok in _dicts(sent.get("tokens")):
            text = str(tok.get("text") or "")
            try:
                start, end = float(tok["start"]), float(tok["end"])
            except (KeyError, TypeError, ValueError):
                continue
            if not text.strip():
                brk = True
                continue
            if brk or text.startswith(" ") or not out:
                out.append({"word": text.strip(), "start": start, "end": end})
            else:
                out[-1]["word"] += text
                out[-1]["end"] = end
            brk = False
    return [w for w in out if w["word"]]


def _cues_from_parakeet_mlx_json(path: str) -> List[Tuple[float, float, str]]:
    """parakeet-mlx's own sentence segmentation, as cues."""
    try:
        doc = read_json(path)
    except (OSError, ValueError):
        return []
    cues: List[Tuple[float, float, str]] = []
    for sent in _dicts(doc.get("sentences")) if isinstance(doc, dict) else []:
        try:
            text = str(sent.get("text") or "").strip()
            if text:
                cues.append((float(sent["start"]), float(sent["end"]), text))
        except (KeyError, TypeError, ValueError):
            continue
    return cues


def _dicts(value: Any) -> "List[Dict[str, Any]]":
    """The dict items of a JSON list; anything else (a number, a string, null) is no items. The
    engines' JSON is parsed defensively: a wrong shape yields no words, never a traceback."""
    return [v for v in value if isinstance(v, dict)] if isinstance(value, list) else []


def _words_from_parakeet_cpp_json(text: str) -> "List[Dict[str, Any]]":
    """parakeet-cli transcribe --json: {"words": [{"w", "start", "end", "conf"}]}, times in seconds."""
    try:
        doc = parse_json(text)
    except ValueError:
        return []
    out: "List[Dict[str, Any]]" = []
    for w in _dicts(doc.get("words")) if isinstance(doc, dict) else []:
        try:
            word = str(w.get("w") or w.get("word") or "").strip()
            if word:
                out.append({"word": word, "start": float(w["start"]), "end": float(w["end"])})
        except (AttributeError, KeyError, TypeError, ValueError):
            continue
    return out


# Cue boundaries for an engine that gives words but no sentences (parakeet.cpp): the same limits
# parakeet-mlx's own segmentation is run with, so both Parakeet engines cut cues alike.
CUE_MAX_SECONDS = 7.0
CUE_MAX_CHARS = 84
CUE_GAP_SECONDS = 0.8


def cues_from_words(words: "List[Dict[str, Any]]") -> List[Tuple[float, float, str]]:
    """Group timed words into cues: a cue ends after sentence-final punctuation, before a pause of
    CUE_GAP_SECONDS or more, or before it would pass CUE_MAX_SECONDS / CUE_MAX_CHARS."""
    cues: List[Tuple[float, float, str]] = []
    cur: "List[Dict[str, Any]]" = []

    def flush() -> None:
        if cur:
            cues.append((cur[0]["start"], cur[-1]["end"], " ".join(w["word"] for w in cur)))
            cur.clear()

    for w in words:
        if cur:
            text_len = len(" ".join(x["word"] for x in cur)) + 1 + len(w["word"])
            if (w["start"] - cur[-1]["end"] >= CUE_GAP_SECONDS or w["end"] - cur[0]["start"] > CUE_MAX_SECONDS
                    or text_len > CUE_MAX_CHARS):
                flush()
        cur.append(w)
        if w["word"][-1:] in ".?!":
            flush()
    flush()
    return cues


def requested_engine(engine: Optional[str]) -> str:
    """--engine, else $FFMPEG_SKILL_ASR_ENGINE, else "auto"; an unknown env value is refused."""
    name = engine or os.environ.get(ASR_ENGINE_ENV, "").strip() or "auto"
    if name not in ENGINE_CHOICES:
        die(f"{ASR_ENGINE_ENV}={name!r} is not a speech engine this skill drives (one of {', '.join(ENGINE_CHOICES)})",
            kind="input", hint=f"unset {ASR_ENGINE_ENV} or set it to one of {', '.join(ENGINE_CHOICES)}")
    return name


def requested_model(model: Optional[str]) -> Tuple[str, str]:
    """(the model the Whisper engines run, the model the Parakeet engines are offered): --model,
    else $FFMPEG_SKILL_ASR_MODEL, else base.

    --model is one call's choice and goes to whichever engine runs, as it always has. The
    variable is this machine's default for every call, so it never hands an engine a model that
    engine cannot load: a Parakeet model there (an mlx-community/parakeet-* repo or a .gguf) goes
    to the Parakeet engines only, and the Whisper engines keep base. A Whisper name reaches the
    Parakeet engines too, which pass over it for their own model, as they do for --model."""
    if model:
        return model, model
    name = os.environ.get(ASR_MODEL_ENV, "").strip()
    if not name:
        return DEFAULT_WHISPER_MODEL, DEFAULT_WHISPER_MODEL
    if _names_parakeet_model(name):
        return DEFAULT_WHISPER_MODEL, name
    return name, name


def _is_english(language: Optional[str]) -> bool:
    # "eng" too: caption.py's --language is also the mux track tag, where ISO 639-2 is natural
    return (language or "").lower().split("-")[0].split("_")[0] in ("en", "eng", "english")


def engine_language(language: Optional[str]) -> Optional[str]:
    """`--language` as the engines take it. "auto" (caption.py's documented default, spelled out)
    is no language: None, the undetected route. Every spelling of English (en-US, eng, English)
    is "en", which Parakeet accepts as English and Whisper accepts as a language code; any other
    value is its two-letter primary language (ja-JP -> ja)."""
    named = (language or "").strip()
    if not named or named.lower() == "auto":
        return None
    if _is_english(named):
        return "en"
    # Whisper takes the two-letter code: a regional or script subtag (ja-JP, pt-BR, zh-Hant) names the
    # same language to it, and an ISO 639-2 code (jpn) is passed as given
    primary = named.replace("_", "-").split("-")[0].lower()
    return primary if len(primary) == 2 else named


def _whisper_cpp_cli(shutil) -> Optional[str]:
    cli = shutil.which("whisper-cli") or shutil.which("whisper-cpp")
    if not cli:
        # older whisper.cpp builds ship the binary as plain `main`; accept it only when it lives
        # in a directory that names whisper, so an unrelated /usr/bin/main is never run
        main_bin = shutil.which("main")
        if main_bin and "whisper" in os.path.dirname(os.path.realpath(main_bin)).lower():
            cli = main_bin
    return cli


def _whisper_cpp_model(model: str) -> str:
    if os.path.exists(model):
        return model
    for cand in (os.path.expanduser(f"~/.cache/whisper.cpp/ggml-{model}.bin"), f"models/ggml-{model}.bin",
                 f"/usr/local/share/whisper/ggml-{model}.bin"):
        if os.path.exists(cand):
            return cand
    return model


def detect_language(wav: str, shutil, subprocess) -> Optional[str]:
    """The spoken language of `wav` from whisper.cpp's detector (-dl), or None when it cannot tell.

    The smallest installed ggml model is used: detection reads the first 30 s once, and a small
    model answers it in well under a second on the GPU.
    """
    cli = _whisper_cpp_cli(shutil)
    if not cli:
        return None
    model = next((p for p in (_whisper_cpp_model(m) for m in ("tiny", "base", "small", "tiny.en"))
                  if os.path.exists(p) and not _english_only_whisper_model(p)), None)
    if not model:
        return None
    proc = _asr_run([cli, "-m", model, "-f", wav, "-dl", "-l", "auto"], subprocess, "whisper.cpp language detection")
    m = re.search(r"auto-detected language:\s*([a-z]{2,3})", (proc.stderr or "") + (proc.stdout or ""))
    return m.group(1) if m else None


ROUTING_ASSUMED_ENGLISH = "auto: language not detectable here and no Whisper engine"
ROUTING_UNDETECTED_WHISPER = "auto: language not detectable here, Whisper first (Parakeet is English-only)"
ROUTING_LAST_RESORT = "auto: language not detectable here and no Whisper engine transcribed it"
ROUTING_PARAKEET_MODEL = "auto: --model names a Parakeet model and the language is not detectable here"
# appended to those three when a Parakeet engine ran: only a multilingual model does, with the language unknown
ROUTING_MULTILINGUAL = "; the Parakeet model is multilingual"
# appended to the routing auto chose Parakeet for, when no Parakeet engine transcribed it and a
# Whisper engine did
ROUTING_PARAKEET_FAILED = ", no Parakeet engine transcribed it"


class Route(NamedTuple):
    """parakeet_route()'s answer: which Parakeet engines run, and when."""
    first: List[str]  # Parakeet engines to try before any Whisper engine
    facts: Dict[str, Any]  # the routing facts for the result document's `transcription`
    last: Tuple[str, ...] = ()  # Parakeet engines to try once every Whisper engine has failed
    skipped: Tuple[str, ...] = ()  # installed Parakeet engines auto passed over: the language is not English


def parakeet_route(engine: str, language: Optional[str], wav: str, shutil, subprocess,
                   model: Optional[str] = None, whisper_model: Optional[str] = None) -> Route:
    """Route(the Parakeet engines to try first, routing facts for the result document, the ones to
    try last, the installed ones passed over).

    `auto` tries Parakeet only for English: an explicit --language, else whisper.cpp's detector.
    When neither can say, the English-only model is not trusted with it: a Whisper engine that
    can run (`whisper_model`, default `model`) goes first and Parakeet only after every Whisper
    engine failed; with no Whisper engine (or a --model that names a Parakeet model, which no
    Whisper engine can load), only a multilingual Parakeet model runs (_parakeet_attempt()): an
    English-only one is refused, naming the flag for the language. A named Parakeet engine always runs; with a non-English --language it
    needs a multilingual (v3) model, which _parakeet_model_for() checks.
    """
    if engine in PARAKEET_ENGINES:
        return Route([engine], {"routing": "requested"})
    if engine != "auto":
        return Route([], {"routing": "requested"})
    installed = tuple(e for e in PARAKEET_ENGINES if _parakeet_available(e, shutil, model))
    if not installed:
        return Route([], {"routing": "auto: no Parakeet engine installed"})
    if language:
        if _is_english(language):
            return Route(list(PARAKEET_ENGINES), {"routing": "auto: --language is English"})
        info(f"{' and '.join(installed)} passed over: --engine auto runs Parakeet only for English speech (--language {language})")
        return Route([], {"routing": f"auto: --language {language} is not English"}, (), installed)
    detected = detect_language(wav, shutil, subprocess)
    if detected is None:
        wmodel = whisper_model if whisper_model is not None else model
        if _names_parakeet_model(wmodel or "base"):
            return Route(list(PARAKEET_ENGINES), {"routing": ROUTING_PARAKEET_MODEL})
        if _whisper_ready(shutil, wmodel):
            info("the spoken language could not be detected here; a Whisper engine takes it (Parakeet's model is English-only)")
            return Route([], {"routing": ROUTING_UNDETECTED_WHISPER}, PARAKEET_ENGINES)
        return Route(list(PARAKEET_ENGINES), {"routing": ROUTING_ASSUMED_ENGLISH})
    if _is_english(detected):
        return Route(list(PARAKEET_ENGINES), {"routing": "auto: detected English", "detected_language": detected})
    info(f"{' and '.join(installed)} passed over: --engine auto runs Parakeet only for English speech (detected {detected})")
    return Route([], {"routing": f"auto: detected {detected}, not English", "detected_language": detected}, (), installed)


def _module_importable(name: str) -> bool:
    """`import name` would find something, without importing it (faster-whisper pulls in ctranslate2)."""
    import importlib.util
    import sys
    try:
        return importlib.util.find_spec(name) is not None
    except (ImportError, ValueError):  # a module already in sys.modules with no __spec__ (a stub)
        return sys.modules.get(name) is not None


def _names_parakeet_model(name: str) -> bool:
    """`name` is a Parakeet model (an mlx-community/parakeet-* repo or a .gguf), which no Whisper engine loads."""
    return "parakeet" in name.lower() or name.lower().endswith(".gguf")


def _english_only_whisper_model(name: str) -> bool:
    """An English-only Whisper model: tiny.en, base.en, ... or a ggml-*.en.bin file, in any
    quantisation (ggml-base.en-q5_1.bin, tiny.en-q8_0) or variant (ggml-small.en-tdrz.bin)."""
    base = os.path.basename(name).lower()
    return re.search(r"\.en(-[a-z0-9_]+)*$", base[:-4] if base.endswith(".bin") else base) is not None


def _whisper_ready(shutil, model: Optional[str]) -> bool:
    """A Whisper engine that --engine auto would run with `model` on speech in any language:
    whisper.cpp with that model on disk, faster-whisper importable, or the openai-whisper CLI. A
    Parakeet model name is no Whisper model, and an English-only one (base.en, ggml-*.en.bin)
    handles English alone, so both answer False."""
    name = (model or "base")
    if _names_parakeet_model(name) or _english_only_whisper_model(name):
        return False
    if _whisper_cpp_cli(shutil):
        path = _whisper_cpp_model(name)
        if os.path.exists(path) and not _english_only_whisper_model(path):
            return True
    return _module_importable("faster_whisper") or bool(shutil.which("whisper"))


def _parakeet_available(engine: str, shutil, model: Optional[str] = None) -> bool:
    if engine == "parakeet-mlx":
        return bool(shutil.which("parakeet-mlx"))
    gguf = _parakeet_cpp_gguf(model)
    return bool(shutil.which("parakeet-cli")) and gguf is not None and os.path.isfile(gguf)


def _parakeet_cpp_gguf(model: Optional[str]) -> Optional[str]:
    """--model when it is a .gguf, else $PARAKEET_CPP_MODEL, else an English tdt-0.6b-v2 .gguf in
    ~/.cache/parakeet.cpp/ (f16 first, then q8_0, then any other quantisation)."""
    if model and model.lower().endswith(".gguf"):
        return os.path.expanduser(model)
    env = os.environ.get("PARAKEET_CPP_MODEL", "").strip()
    if env:
        return os.path.expanduser(env)
    cache = Path(os.path.expanduser("~/.cache/parakeet.cpp"))
    found = sorted(cache.glob("tdt-0.6b-v2-*.gguf")) if cache.is_dir() else []
    for pref in ("-f16.gguf", "-q8_0.gguf"):
        for p in found:
            if p.name.endswith(pref):
                return str(p)
    return str(found[0]) if found else None


def _parakeet_model_for(engine: str, model: Optional[str], language: Optional[str]) -> str:
    """The model the Parakeet engine runs: --model when it names a Parakeet model, else the
    engine's own environment variable, else the English v2 default. A non-English --language on a
    model without "v3" in its name is refused: v2 would transcribe it as English gibberish."""
    if engine == "parakeet-mlx":
        chosen = model if model and "parakeet" in model.lower() and not model.lower().endswith(".gguf") else \
            (os.environ.get("PARAKEET_MODEL", "").strip() or PARAKEET_MLX_DEFAULT_MODEL)
    else:
        chosen = _parakeet_cpp_gguf(model) or ""
    if language and not _is_english(language) and not _parakeet_multilingual(chosen):
        die(f"{engine} with model {os.path.basename(chosen) or '?'} is English-only; --language {language} needs a multilingual (v3) Parakeet model",
            kind="input", hint="pass --model with a parakeet-tdt-0.6b-v3 model, or --engine auto / whisper.cpp for this language")
    return chosen


def _parakeet_multilingual(model: str) -> bool:
    """A multilingual Parakeet model (tdt-0.6b-v3, 25 European languages) rather than the English-only v2."""
    return "v3" in os.path.basename(model or "").lower()


def run_parakeet(engine: str, wav: str, tmpdir: str, model: Optional[str], language: Optional[str], shutil, subprocess,
                 video: str, tried: "Optional[List[Dict[str, str]]]" = None,
                 ) -> Optional[Tuple[List[Tuple[float, float, str]], "List[Dict[str, Any]]", str]]:
    """(cues, words, model) from one Parakeet engine, or None when it is not installed or failed
    (an info line says which, and a failed run is added to `tried`), so the caller moves on to the
    next engine. Output that yields no words is only "no speech" when it is the engine's own empty
    answer; anything else it could not be read, which is a failed run too."""
    if not _parakeet_available(engine, shutil, model):
        info(f"{engine} not available" + (" (no readable .gguf: --model, PARAKEET_CPP_MODEL, or tdt-0.6b-v2 in ~/.cache/parakeet.cpp)"
                                          if engine == "parakeet.cpp" and shutil.which("parakeet-cli") else ""))
        return None
    chosen = _parakeet_model_for(engine, model, language)

    def failed(detail: str) -> None:
        info(f"{engine} {detail}")
        if tried is not None:
            tried.append(_failed(engine, detail))

    if engine == "parakeet-mlx":
        outdir = os.path.join(tmpdir, "pmlx")
        exe = shutil.which("parakeet-mlx")
        if not exe:  # never the bare name: the OS would look for it in the working directory
            failed("not on PATH")
            return None
        cmd = [exe, wav, "--model", chosen, "--output-format", "json", "--output-dir", outdir,
               "--max-duration", f"{CUE_MAX_SECONDS:g}", "--silence-gap", f"{CUE_GAP_SECONDS:g}"]
        # the JSON is looked for as <outdir>/audio.json: a host PARAKEET_OUTPUT_TEMPLATE would name it otherwise
        env = {k: v for k, v in os.environ.items() if k != "PARAKEET_OUTPUT_TEMPLATE"}
        proc = _asr_run(cmd, subprocess, "parakeet-mlx", env=env)
        doc = os.path.join(outdir, os.path.splitext(os.path.basename(wav))[0] + ".json")
        if proc.returncode != 0 or not os.path.exists(doc):
            failed("found but failed: " + _failure_line(proc, errors_on_stdout=True))
            return None
        cues, words = _cues_from_parakeet_mlx_json(doc), _words_from_parakeet_mlx_json(doc)
        try:
            raw, key = Path(doc).read_text(encoding="utf-8", errors="replace"), "sentences"
        except OSError:
            raw, key = "", "sentences"
    else:
        exe = shutil.which("parakeet-cli")
        if not exe:
            failed("not on PATH")
            return None
        cmd = [exe, "transcribe", "--model", chosen, "--input", wav, "--json"]
        proc = _asr_run(cmd, subprocess, "parakeet.cpp")
        if proc.returncode != 0:
            failed("found but failed: " + _failure_line(proc))
            return None
        words = _words_from_parakeet_cpp_json(proc.stdout)
        cues = cues_from_words(words)
        raw, key = proc.stdout or "", "words"
    if not cues:
        if _heard_nothing(raw, key):
            die_no_speech(engine, video)
        failed(f"ran but wrote output this skill cannot read as a transcript ({(raw.strip() or 'nothing')[:80]!r})")
        return None
    return cues, words, chosen


def _heard_nothing(text: str, key: str) -> bool:
    """True when an engine's JSON is its well-formed empty answer, {key: []}: what parakeet-cli
    ("words") and parakeet-mlx ("sentences") both write for silence (measured on 3 s of it).
    Anything else that yields no words -- not JSON, the wrong shape, entries that do not parse --
    is output that could not be read, not a finding that nobody spoke."""
    try:
        doc = parse_json(text)
    except ValueError:
        return False
    return isinstance(doc, dict) and doc.get(key) == []


def _whisper_heard_nothing(path: str, key: str) -> bool:
    """True when a Whisper engine's JSON is well formed and none of its segments (`key`:
    whisper.cpp's "transcription", openai-whisper's "segments") holds any text: the engine heard
    no speech (#414). A document with text and no word timings is a build without them, not
    silence, and stays the "no word-level timings" refusal."""
    try:
        doc = read_json(path)
    except (OSError, ValueError):
        return False
    if not isinstance(doc, dict) or not isinstance(doc.get(key), list):
        return False
    # every segment a dict with a text field, all of them blank: a segment with no `text` at all is
    # output this skill cannot read, not silence (as _heard_nothing() reads Parakeet's)
    return all(isinstance(seg, dict) and isinstance(seg.get("text"), str) and not seg["text"].strip()
               for seg in doc[key])


def engine_wav(ffmpeg: str, video: str, audio_stream: int, wav: str) -> None:
    """The 16 kHz mono WAV an engine transcribes, on the file's clock: a sound that starts after
    the file's start is padded with silence to its place (aresample first_pts=0, as
    decode_pcm_mono() does since #409), so every cue and word time counts from the file's start,
    not from the sound's first sample (#414: a sound 0.276 s late gave cues 0.276 s early).
    A measurement input in our own temp dir, not a deliverable, so not a run() call (no
    --dry-run gate, not recorded); it keeps the time limit and reports an unreadable input as
    kind ffmpeg instead of a CalledProcessError traceback."""
    from _common import run_analysis
    from _common.probe import probe as probe_meta, sound_clock
    # -copyts and the shift: on an MPEG-TS/PS a sound-only decode would count from the sound's own
    # first sample instead of the file's start (#787)
    run_analysis([ffmpeg, "-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-copyts", "-i", video,
                  "-map", f"0:a:{audio_stream}", "-vn", "-af", sound_clock(probe_meta(video, required=False)),
                  "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", wav])


def transcribe_words(video: str, language: "Optional[str]" = None, model: "Optional[str]" = None,
                     audio_stream: int = 0, engine: "Optional[str]" = None) -> "Tuple[List[Dict[str, Any]], Optional[str]]":
    """transcribe_words_result()'s (words, engine) alone: the call shape this function has had
    since 1.17. A caller that reports which engine ran (silence.py does) calls
    transcribe_words_result() instead."""
    run = transcribe_words_result(video, language, model, audio_stream, engine)
    return run.words, run.engine


def transcribe_words_result(video: str, language: "Optional[str]" = None, model: "Optional[str]" = None,
                            audio_stream: int = 0, engine: "Optional[str]" = None,
                            language_flag: str = "--filler-lang", prompt: "Optional[str]" = None) -> Transcription:
    """[{word, start, end}, ...] from a local speech engine, as a Transcription naming the engine.

    `model` (else $FFMPEG_SKILL_ASR_MODEL, else base: requested_model()) is the model and
    `engine` (else $FFMPEG_SKILL_ASR_ENGINE, else auto) picks it; auto tries Parakeet for English
    speech first (parakeet-mlx sub-word tokens merged into words, parakeet.cpp `--json` words),
    then drives whichever whisper is installed with ITS word-timestamp option -- whisper.cpp
    `--output-json-full`, faster-whisper `word_timestamps=True`, openai-whisper
    `--word_timestamps True` -- and returns the words it measured. Words [] with the engine set
    when the engine ran but its build produced no word-level timings, so the caller can refuse
    naming that engine instead of pretending the audio had no words in it. No engine at all
    raises through die_no_engine(), the same refusal caption.py gives. `language_flag` is the
    caller's flag for the language, named in the refusal of an English-only model. `prompt` is passed to a
    Whisper engine as its initial prompt (whisper.cpp --prompt, faster-whisper initial_prompt,
    openai-whisper --initial_prompt): Whisper writes clean text and leaves out "uh"/"um" unless
    the context shows it that they are wanted, so silence.py --filler primes it with its own list.
    """
    import shutil as _shutil
    from _common.runner import SafeShutil
    _shutil = SafeShutil(_shutil)  # look engines up and launch them by full path, never from the working directory
    import subprocess as _subprocess
    import tempfile as _tempfile
    from _common import require_tool, STATE
    ffmpeg = require_tool("ffmpeg")
    wanted = requested_engine(engine)
    language = engine_language(language)
    model, parakeet_model = requested_model(model)
    tmpdir = _tempfile.mkdtemp(prefix="ffskill_asrw_")
    try:
        wav = os.path.join(tmpdir, "audio.wav")
        engine_wav(ffmpeg, video, audio_stream, wav)

        tried: "List[Dict[str, str]]" = []  # engines found that gave no words, and why

        def parakeet(engines: "List[str]", facts: Dict[str, Any]) -> Optional[Transcription]:
            done = _parakeet_attempt(engines, facts, wanted, language, wav, tmpdir, parakeet_model,
                                     _shutil, _subprocess, video, language_flag, need_words=True, tried=tried)
            if not done:
                return None
            run, model_name = done
            info(f"word timings from {run.engine} ({len(run.words)} words, model {model_name})")
            return run

        # 0. Parakeet (English), when auto-routing picks it or it was asked for by name
        route = parakeet_route(wanted, language, wav, _shutil, _subprocess, parakeet_model, whisper_model=model)
        done = parakeet(route.first, route.facts)
        if done:
            return done
        tried.extend(_skipped_parakeet(route, language, language_flag))
        if wanted in PARAKEET_ENGINES:
            die_engine_failed(wanted, video, tried, _parakeet_available(wanted, _shutil, parakeet_model))
        facts = route.facts
        if route.first:
            facts = dict(facts, routing=facts["routing"] + ROUTING_PARAKEET_FAILED)
        lang = language or facts.get("detected_language")
        failed: Optional[str] = None  # the first Whisper engine that ran and wrote no word-timing JSON
        # Undetected speech (Parakeet waits in route.last) was routed to Whisper because some
        # Whisper engine can take it, so each one gets its turn; otherwise the first that ran
        # and failed is the one the caller's refusal names, as before.
        every_whisper = bool(route.last)

        # 1. whisper.cpp
        cli = _whisper_cpp_cli(_shutil) if wanted in ("auto", "whisper.cpp") else None
        if cli:
            model_path = _whisper_cpp_model(model)
            base = os.path.join(tmpdir, "out")
            # whisper.cpp's own default is -l en: without "auto" it decodes any speech as English
            cmd = [cli, "-m", model_path, "-f", wav, "--output-json-full", "-of", base, "-l", lang or "auto",
                   *WHISPER_CPP_NO_CONTEXT] + (["--prompt", prompt] if prompt else [])
            proc = _asr_run(cmd, _subprocess, "whisper.cpp")
            if proc.returncode == 0 and os.path.exists(base + ".json"):
                words = _words_from_whisper_cpp_json(base + ".json")
                if not words and _whisper_heard_nothing(base + ".json", "transcription"):
                    die_no_speech("whisper.cpp", video)
                info(f"word timings from whisper.cpp ({len(words)} words)")
                return Transcription(words=words, engine="whisper.cpp",
                                     facts=dict(facts, engine="whisper.cpp", model=model_path,
                                                language=lang or _whisper_json_language(base + ".json")))
            line = _failure_line(proc)
            info("whisper.cpp found but produced no word-timing JSON: " + line)
            tried.append(_failed("whisper.cpp", "found but produced no word-timing JSON: " + line))
            failed = "whisper.cpp"

        # 2. faster-whisper
        try:
            if (failed and not every_whisper) or wanted not in ("auto", "faster-whisper"):
                raise ImportError
            from faster_whisper import WhisperModel  # type: ignore
            import threading
            collected: list = []
            crashed: list = []
            heard: list = []
            spoke: list = []  # a segment with text: speech was heard, word timings or not

            def work() -> None:
                try:
                    m = WhisperModel(model, device="cpu", compute_type="int8")
                    segments, decoded = m.transcribe(wav, language=lang, word_timestamps=True,
                                                     **({"initial_prompt": prompt} if prompt else {}))
                    heard.append(getattr(decoded, "language", None))
                    for seg in segments:
                        if str(getattr(seg, "text", "") or "").strip():
                            spoke.append(True)
                        for w in (getattr(seg, "words", None) or []):
                            collected.append({"word": str(w.word).strip(),
                                              "start": float(w.start), "end": float(w.end)})
                except Exception as exc:  # noqa: BLE001 -- a model that would not load or run
                    crashed.append(exc)

            t = threading.Thread(target=work, daemon=True)
            t.start()
            t.join(STATE.timeout or None)
            if t.is_alive():
                die(f"faster-whisper exceeded the {STATE.timeout:.0f} s time limit; raise "
                    "--timeout for a long recording", code=124, kind="timeout")
            if crashed:
                line = str(crashed[0])[:200] or type(crashed[0]).__name__
                info("faster-whisper found but failed: " + line)
                tried.append(_failed("faster-whisper", "found but failed: " + line))
                failed = failed or "faster-whisper"
            else:
                if not collected and not spoke:
                    die_no_speech("faster-whisper", video)
                info(f"word timings from faster-whisper ({len(collected)} words)")
                return Transcription(words=[w for w in collected if w["word"]], engine="faster-whisper",
                                     facts=dict(facts, engine="faster-whisper", model=model,
                                                language=lang or _heard_language(heard)))
        except ImportError:
            pass

        # 3. openai-whisper CLI
        whisper_exe = _shutil.which("whisper") if (not failed or every_whisper) and wanted in ("auto", "openai-whisper") else None
        if whisper_exe:
            cmd = [whisper_exe, wav, "--model", model, "--word_timestamps", "True",
                   "--output_format", "json", "--output_dir", tmpdir]
            if lang:
                cmd += ["--language", lang]
            if prompt:
                cmd += ["--initial_prompt", prompt]
            proc = _asr_run(cmd, _subprocess, "openai-whisper")
            doc = os.path.join(tmpdir, "audio.json")
            if proc.returncode == 0 and os.path.exists(doc):
                words = _words_from_openai_whisper_json(doc)
                if not words and _whisper_heard_nothing(doc, "segments"):
                    die_no_speech("openai-whisper", video)
                info(f"word timings from openai-whisper ({len(words)} words)")
                return Transcription(words=words, engine="openai-whisper",
                                     facts=dict(facts, engine="openai-whisper", model=model,
                                                language=lang or _whisper_json_language(doc)))
            line = _failure_line(proc)
            info("openai-whisper found but produced no word-timing JSON: " + line)
            tried.append(_failed("openai-whisper", "found but produced no word-timing JSON: " + line))
            failed = failed or "openai-whisper"

        # 4. Parakeet after all, when the language was never known and no Whisper engine gave words
        if route.last:
            info("no Whisper engine produced word timings; a multilingual Parakeet model may")
            done = parakeet(list(route.last), {"routing": ROUTING_LAST_RESORT})
            if done:
                return done
        if failed and not route.last:
            # it ran: the caller refuses naming it ("no word-level timings"), not "no engine".
            # After a last-resort Parakeet run, the refusal below names every engine tried.
            return Transcription(engine=failed, facts=facts)
        if wanted != "auto":
            die_engine_failed(wanted, video, tried, False)
        if tried:
            die_engines_failed(tried, video, "--filler --transcribe", "or pass --words with a transcript you already have.")
        die_no_engine("or pass --words with a transcript you already have.",
                      flag="--filler --transcribe")
        return Transcription()
    finally:
        _shutil.rmtree(tmpdir, ignore_errors=True)
