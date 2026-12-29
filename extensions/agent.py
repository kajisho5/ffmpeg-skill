"""Opt-in bridge for a Python host using video-production-agent's existing adapters.

Use a trusted absolute engine path, a private job workspace, and the process-wide
FFMPEG_SKILL_EXTENSIONS setting. Construction checks contracts, never renders.
"""
import json
import os
from pathlib import Path
import subprocess
import sys

from video_agent import service
from video_agent.tools.audio_production.locate import AudioProductionSkill
from video_agent.tools.discovery import safe_which, child_env
from video_agent.tools.hyperframes.locate import HyperframesSkill
from video_agent.tools.media_analysis.locate import MediaAnalysisSkill
from video_agent.tools.remotion.locate import RemotionSkill
from video_agent.tools.skill_process import CliSkill
from video_agent.tools.transcription.locate import TranscriptionSkill
from video_agent.tools.video_editing.locate import VideoEditingSkill


def router(engine, workspace, allowed_inputs, *, only=None, offline=True):
    """Build a ToolRouter for explicit injection into Service(adapter=...).

    The caller keeps the same environment, workspace and roots for the job.
    A missing or incompatible requested provider aborts registration.
    """
    engine = Path(engine)
    if not engine.is_absolute():
        raise ValueError("supply an absolute engine path")
    engine = engine.resolve(strict=True)
    bundle = Path(os.environ["FFMPEG_SKILL_EXTENSIONS"])
    if not bundle.is_absolute():
        raise ValueError("supply an absolute provider directory")
    catalog = json.loads(subprocess.check_output(
        [engine, "contract", "--json"], timeout=30, env=child_env()))["providers"]
    selected = set(only) if only is not None else {k for k, v in catalog.items() if v["located"]}
    if not selected:
        raise ValueError("no providers located")
    for name in selected:
        if not catalog.get(name, {}).get("located"):
            raise ValueError(f"{name}: {catalog.get(name, {}).get('reason', 'unknown provider')}")

    workspace = str(Path(workspace).resolve(strict=True))
    roots = [str(Path(p).resolve(strict=True)) for p in allowed_inputs]
    policy = service.PathPolicy(roots, workspace)
    job = dict(workspace=workspace, allowed_inputs=roots, path_policy=policy)
    media = dict(job, ffmpeg_skill_dir=str(engine.parent))
    analysis = dict(workspace=workspace, allowed_inputs=roots + [workspace])
    frames = dict(analysis, ffmpeg_skill_dir=str(engine.parent))

    class Remotion(RemotionSkill):
        def script(self, name):
            return [str(engine), "provider/remotion-ffmpeg", "contract" if name == "_contract" else name]

    class Hyperframes(HyperframesSkill):
        def command(self, tool):
            return [str(engine), "provider/hyperframes", tool]

    bindings = {
        "video-editing": (VideoEditingSkill, service.VideoEditingAdapter, media),
        "audio-production": (AudioProductionSkill, service.AudioProductionAdapter, media),
        "color-grading": (CliSkill, service.ColorGradingAdapter, media),
        "motion-graphics": (CliSkill, service.MotionGraphicsAdapter, media),
        "subtitle": (CliSkill, service.SubtitleAdapter, media),
        "thumbnail": (CliSkill, service.ThumbnailAdapter, dict(media, qc_skill_dir=str(bundle / "qc") if "qc" in selected else None)),
        "nle-bridge": (CliSkill, service.NleBridgeAdapter, dict(workspace=workspace, ffmpeg_skill_dir=str(engine.parent))),
        "slide-sync": (CliSkill, service.SlideSyncAdapter, frames),
        "media-analysis": (MediaAnalysisSkill, service.MediaAnalysisAdapter, dict(analysis, cache_dir=str(Path(workspace) / "cache" / "media-analysis"))),
        "qc": (CliSkill, service.QcAdapter, job),
        "transcription": (TranscriptionSkill, service.TranscriptionAdapter, dict(analysis, workspace=str(Path(workspace) / "cache" / "transcription"), offline=offline)),
        "ingest": (CliSkill, service.IngestAdapter, {}),
        "voice-enhance": (CliSkill, service.VoiceEnhanceAdapter, media),
        "detection": (CliSkill, service.DetectionAdapter, frames),
        "diarization": (CliSkill, service.DiarizationAdapter, analysis),
        "dubbing": (CliSkill, service.DubbingAdapter, media),
        "sound-design": (CliSkill, service.SoundDesignAdapter, media),
        "remotion-ffmpeg": (Remotion, service.RemotionAdapter, job),
        "hyperframes": (Hyperframes, service.HyperframesAdapter, media),
    }
    result = service.ToolRouter()
    for name in sorted(selected):
        skill_type, adapter, args = bindings[name]
        command = [str(engine), "provider/" + name]
        if skill_type is Remotion:
            skill = Remotion(bundle / name, sys.executable)
        elif skill_type is Hyperframes:
            skill = Hyperframes(bundle / name, safe_which("node") or "")
        elif skill_type is CliSkill:
            skill = CliSkill(name, command, None, {})
        else:
            skill = skill_type(command, None, {})
        instance = adapter(skill, **args)
        drift = getattr(instance, "breaking_drift", None)
        if drift and drift():
            raise ValueError(f"{name}: incompatible operation contract")
        result.register(instance)
    return result


class NativeOperations:
    """Transport for explicitly approved requests in an Agent worker.

    The caller owns the working directory, authorization, path policy and
    approval. Use a dedicated job process. The Agent's existing process group
    handles timeouts and passes through the worker's engine root restrictions.
    No provider registration, discovery of scripts or retry on another engine.
    """

    def __init__(self, engine):
        from video_agent.tools.skill_process import ToolError, invoke, one_json_document

        path = Path(engine)
        if not path.is_absolute() or not path.is_file():
            raise ToolError(f"expected an absolute ffmpeg-skill executable at {engine}")
        self.skill = CliSkill("ffmpeg-skill", [str(path.resolve(strict=True))], None, {})
        status, out, err = invoke(self.skill, ["contract", "--json"], timeout=30)
        if status:
            raise ToolError(f"{path} contract failed ({status}): {err[:300]}")
        doc = one_json_document(out, "ffmpeg-skill contract")
        if doc.get("skill", {}).get("id") != "ffmpeg-skill" or doc.get("status") != "completed":
            raise ToolError(f"unexpected contract at {path}")
        self.native = frozenset(row["name"] for row in doc.get("native", []))
        self.media = doc.get("media", {})
        self.importers = doc.get("single_operation_importers", {})
        self.graphs = doc.get("project_graphs", {})
        self.integrations = doc.get("integrations", {})

    def invoke_approved(self, name, request, timeout=600):
        """Invoke one known operation. A completed measurement can report a failed QC verdict."""
        from video_agent.tools.skill_process import ToolError, invoke, one_json_document

        if (name.startswith("provider/") or name.count("/") != 1 or name.startswith("-")
                or name not in self.native and name not in self.media and name not in self.importers
                and name not in self.graphs and name not in self.integrations):
            raise ToolError(f"{self.skill.describe()} does not offer native operation {name}")
        if not isinstance(request, dict):
            raise ToolError("expected a JSON object")
        payload = json.dumps(request, allow_nan=False, ensure_ascii=True)
        status, out, err = invoke(self.skill, [name, "-", "--json"], stdin=payload, timeout=timeout)
        if not out.strip():
            raise ToolError(f"{name} failed ({status}): {err[:300]}")
        doc = one_json_document(out, name)
        if status or doc.get("status") != "completed" or doc.get("operation") != name or "result" not in doc:
            raise ToolError(f"{name} failed ({status}): {str(doc.get('error', err))[:500]}")
        return doc["result"]
