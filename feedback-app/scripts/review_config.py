"""Local configuration. Never include credentials in review artifacts or logs."""
import json
import os
import threading
import sys
from pathlib import Path
from dotenv import dotenv_values

ROOT = Path(os.environ.get("PULSE_PROJECT_DIR", Path(__file__).resolve().parents[2])).resolve()
ENV_FILE = Path(__file__).resolve().parents[1] / ".env"
OUTPUT_LOCK = threading.Lock()
if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8", errors="replace", line_buffering=True)


def setting(name, default=""):
    # Reload for each connection so saving keys takes effect without an app rebuild.
    local = dotenv_values(ENV_FILE, encoding="utf-8-sig", interpolate=False) if ENV_FILE.is_file() else {}
    if name in local:
        return local[name] or default
    # Read persistent user settings afresh: a running desktop parent may inherit an old key.
    if os.name == "nt":
        import winreg
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment") as key:
                value, _ = winreg.QueryValueEx(key, name)
                return str(value) or default
        except OSError:
            pass
    return os.environ.get(name) or default


def options():
    path = ROOT / ".pulse" / "review-settings.json"
    config = json.loads(path.read_text(encoding="utf-8")) if path.exists() else {}
    if not isinstance(config, dict):
        raise ValueError("Review settings must be an object")
    cfg = {
        "backend": config.get("backend", "openrouter"),
        "model": setting("PULSE_REVIEW_MODEL", config.get("model", "anthropic/claude-haiku-5.5")),
        "organizer_model": setting("PULSE_ORGANIZER_MODEL", config.get("organizer_model", setting("PULSE_REVIEW_MODEL",config.get("model","anthropic/claude-sonnet-5.5")))),
        "organizer_providers": config.get("organizer_providers",config.get("providers",["google-vertex"])),
        "speech_model": config.get("speech_model", "universal-3-6-pro"),
        "speech_mode": config.get("speech_mode", "balanced"),
        "speech_host": config.get("speech_host", "streaming.assemblyai.com"),
        "providers": config.get("providers", ["google-vertex"]),
        "zdr": config.get("zdr", True),
        "topic_tracker": config.get("topic_tracker", True),
        "topic_model": config.get("topic_model",config.get("organizer_model","anthropic/claude-sonnet-5.5")),
        "topic_providers": config.get("topic_providers",config.get("organizer_providers",["google-vertex"])),
        "dialogue_model": config.get("dialogue_model",config.get("organizer_model","anthropic/claude-sonnet-5.5")),
        "dialogue_providers": config.get("dialogue_providers",config.get("organizer_providers",["google-vertex"])),
        "append_only_organizer": config.get("append_only_organizer", True),
        "visual_pipeline": config.get("visual_pipeline", True),
        "visual_context_strategy": config.get("visual_context_strategy", "baseline"),
        "visual_model": config.get("visual_model", "google/gemini-3.5-flash-lite"),
        "visual_providers": config.get("visual_providers", ["google-vertex"]),
        "model_image_max_edge": config.get("model_image_max_edge", 960),
        "cache_instructions": config.get("cache_instructions", True),
        "single_model_pipeline": config.get("single_model_pipeline",False),
        "scene_pipeline": config.get("scene_pipeline",False),
        "selective_visuals": config.get("selective_visuals",False),
        "semantic_pipeline": config.get("semantic_pipeline", False),
        "semantic_batch_ms": config.get("semantic_batch_ms", 15000),
        "reasoning": config.get("reasoning", {"enabled":False}),
    }
    if cfg['backend']=='codex':
        from codex_routing import configure
        cfg=configure(cfg)
    return cfg


def emit(value):
    with OUTPUT_LOCK:
        print(json.dumps(value, ensure_ascii=False), flush=True)
