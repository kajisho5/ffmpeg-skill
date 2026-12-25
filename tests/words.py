"""How 5.0 says what 4.x said: a tool is `ffmpeg-skill cut`, not a file `cut.py`, and a help text
does not tell which version brought what. compare.py reads the reference's words through this, and
gen_helps.py its help texts."""
import re

TOOLS = ("audio background batch broll caption check color crop cropdetect cut deinterlace denoise export fit freeze "
         "graphics grid insert join look loop loudness metadata multicam overlay pad probe proxy redact render report "
         "reverse scenes sequence silence speedramp sphere stabilize straighten sync verify waveform").split()
_TOOL = "(?:" + "|".join(sorted(TOOLS, key=len, reverse=True)) + ")"
_RULES = [(re.compile(a), b) for a, b in (
    (r"(?:python3 )?scripts/_contract\.py doctor", "ffmpeg-skill doctor"),
    # the corrected line a usage error offers (`try:`) starts with the program, not a path to a script
    (rf"\bpython3 \S*scripts/({_TOOL})\.py\b", r"ffmpeg-skill \1"),
    (rf"^({_TOOL})\.py$", r"\1"),
    (r'\["script\.py", args', '["tool", args'),
    (r"names a script that isn't one of this skill's own tools: (.*) \(must be a bare filename like 'silence\.py', found in scripts/\)",
     r"names no tool of ffmpeg-skill: \1 (a tool's name, like 'silence')"),
    (rf"(step \d+ \({_TOOL})\.py\)", r"\1)"),
    # 5.0 draws emoji in colour without a folder of pictures
    (r"\bcaption\.py/graphics\.py composite colour PNGs with --emoji-assets", "ffmpeg-skill edit --text, caption and graphics draw them in colour"),
    (r"\ba scenes\.py( --beats --json)? document\b", r"a document of ffmpeg-skill scenes\1"),
    # two tools at once
    (rf"\b({_TOOL})\.py/({_TOOL})\.py\b", r"ffmpeg-skill \1 or \2"),
    (rf"→ ({_TOOL})\.py\b", r"→ \1"),
    # the name alone reads better before these
    (rf"(?<![\w/.-])({_TOOL})\.py(?='s\b|:|(?: projects?| preset| call\(s\)| failed| did not finish| exited| started)\b)", r"\1"),
    (rf"(?<![\w/.-])({_TOOL})\.py\b", r"ffmpeg-skill \1"),
)]

# what a help text of 4.x tells about older versions and issue numbers
_HISTORY = (
    (". MCP/JSON callers may still send the 1.12 boolean true, which is the bare flag and so means medium", ""),
    (" (#808)", ""), (" (#805)", ""), (" (#692)", ""),
    (" Default 1, which is 1.16's behaviour exactly.", " Default 1."),
    (" (the default since 3.0.0)", " (the default)"),
    ("; the default since 3.0.0", "; the default"),
    ("(default sampled since 3.0.0:", "(default sampled:"),
    (" (the default since 4.0.0)", " (the default)"),
    (", every 2.x release's default", ""),
    (", as every 2.x release did", ""),
    (" (3.x's default)", ""),
    (" (the phone-editor vertical, 1.14)", " (the phone-editor vertical)"),
    ("'phrase' (default, 1.16)", "'phrase' (default)"),
    ("'measured' is 1.15's width-only wrap", "'measured' breaks by width alone"),
)


def now(text: str) -> str:
    """A sentence of 4.x in 5.0's words."""
    if ".py" in text:
        for a, b in _RULES:
            text = a.sub(b, text)
    return text


# what an option means where 5.0 does it another way: it hears for itself and calls no other program
_LISTENS = "ffmpeg-skill hears it by itself; `ffmpeg-skill setup speech` fetches the model once"
_MODEL = "which speech model of this machine listens for --transcribe: small, base, or a folder that holds one (default: the best one there is)"
_ENGINE = "taken so that a call written for 4.x runs, and not used: ffmpeg-skill listens by itself, or the program that FFMPEG_SKILL_LISTENER names does"
_OWN = (
    # caption --transcribe
    ("generate the SRT from the audio with a local speech-to-text engine if one is installed (parakeet-mlx / parakeet.cpp / whisper-cli / whisper / faster-whisper); never required",
     f"write the captions from what is said ({_LISTENS})"),
    # caption --model
    ("speech model for --transcribe: a whisper model name/path (default: $FFMPEG_SKILL_ASR_MODEL, else base), or a Parakeet model (an mlx-community/parakeet-* repo or a .gguf) for the Parakeet engines",
     _MODEL),
    # caption --engine
    ("speech engine for --transcribe (default: $FFMPEG_SKILL_ASR_ENGINE, else auto = Parakeet for English speech when installed, else whisper.cpp / faster-whisper / openai-whisper)",
     _ENGINE),
    # cut --words
    ("whisper JSON with word timings, for --word-segments",
     "a transcript with word timings (whisper JSON), for --word-segments"),
    # scenes --find
    ("when a word or phrase is said, from --words; nothing else runs",
     "when a word or phrase is said, in --words or as ffmpeg-skill hears it; nothing else runs"),
    # scenes --words
    ("--find: whisper JSON with word timings, as ffmpeg-skill cut --words",
     "--find: a transcript with word timings (whisper JSON), as ffmpeg-skill cut --words, instead of listening"),
    # silence --filler
    ("also remove filler words. Needs measured word timings: pass --words or --transcribe. There is no heuristic fallback -- a word is cut only where a speech engine timed it.",
     "also take filler words out: um, uh, えー. Their times come from --words or --transcribe; without either nothing says where one is"),
    # silence --filler-pad
    ("seconds trimmed either side of a filler word (default 0.02)",
     "seconds trimmed either side of a filler word (default 0.02; 0 with --transcribe, whose words end where their sound does)"),
    # silence --words
    ("a whisper JSON with word-level timings, for --filler and the sentence flags",
     "a transcript with word timings (whisper JSON), for --filler and the sentence flags"),
    # silence --transcribe
    ("produce the word timings with a local speech engine, Parakeet or whisper (never required; the same bridge ffmpeg-skill caption uses)",
     f"get the word timings from what is said ({_LISTENS})"),
    # silence --model
    ("speech model for --transcribe, as caption's: a whisper model name/path (default: $FFMPEG_SKILL_ASR_MODEL, else base), or a Parakeet model for the Parakeet engines",
     _MODEL),
    # silence --engine
    ("speech engine for --transcribe (default: $FFMPEG_SKILL_ASR_ENGINE, else auto = Parakeet for English speech when installed, else whisper)",
     _ENGINE),
    # check --platform, --max-duration, --aspect, --lufs, --tp, --max-mb
    ("delivery spec to check against (default: youtube, with judgement rows reported as WARN because no platform was named)",
     "the place it goes to: its shape, length, size and loudness are checked. Without one only what you ask for here is judged, and the rest is shown"),
    ("the caller's own maximum length in seconds: over it FAILs when a --platform is named, WARNs with none (the platform table's limit is guidance, WARN)",
     "your own maximum length: longer FAILs (a place's own limit is guidance, WARN)"),
    ("override allowed aspect (e.g. 9:16 or 16:9,1:1)",
     "the aspect it must have, instead of the place's: 9:16, or any of 16:9,1:1"),
    ("override loudness target, in LUFS (-14 for most platforms)",
     "the loudness it must have, instead of the place's, in LUFS (-14 for most places)"),
    ("override true-peak ceiling, in dBTP (-1 for most platforms)",
     "the highest true peak it may have, instead of the place's, in dBTP (-1 for most places)"),
    ("the caller's own maximum file size in MB: over it FAILs (the platform table's limit is guidance, WARN)",
     "your own maximum file size in MB: bigger FAILs (a place's own limit is guidance, WARN)"),
    # join --allow-silent
    ("input numbers (1-based) whose silence is intended, e.g. a planned pause: always joined,",
     "a clip whose silence is meant, e.g. a planned pause, by its path or its number from 0 (repeatable): always joined,"),
    # export --duration
    ("keep only the first S seconds, > 0 (a preset's own maximum still applies)",
     "keep only this much from the start, > 0. Without it nothing is cut: a video longer than the place takes is said, and left whole"),
    # caption and graphics: colours by name
    ("text colour RRGGBB (default FFFFFF or brand text colour)", "text colour, a name or RRGGBB (default white, or the brand's text colour)"),
    ("outline colour RRGGBB", "outline colour, a name or RRGGBB"),
    ("karaoke fill/active-word colour RRGGBB (default FFD200 or brand primary)", "colour of the word being said, a name or RRGGBB (default FFD200, or the brand's primary)"),
    ("--karaoke-style word: colour RRGGBB for words not yet spoken (default B4B4B4)", "--karaoke-style word: colour of the words not yet said, a name or RRGGBB (default B4B4B4)"),
    ("override brand primary colour RRGGBB", "the main colour, instead of the brand's: a name or RRGGBB"),
    ("override text colour RRGGBB", "the text's colour, instead of the brand's: a name or RRGGBB"),
    # overlay --platform, --logo
    (" (scripts/_platforms.py)", ""),
    ("composite the brand logo from --brand (position/scale/opacity from brand.json)",
     "the brand's logo from --brand, placed as brand.json says; with a picture after it (--logo logo.png), that one"),
)


def help_now(text: str) -> str:
    """A help text of 4.x in 5.0's words, without its history."""
    for a, b in _HISTORY:
        text = text.replace(a, b)
    text = now(text)
    for a, b in _OWN:
        text = text.replace(a, b)
    return text
