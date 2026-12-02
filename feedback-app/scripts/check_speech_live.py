"""Exercise the real speech bridge with a generated WAV instead of a microphone."""
import asyncio
import json
import sys
import threading
import time
import wave
from types import SimpleNamespace

import speech_stream


def main():
    path = sys.argv[1]
    with wave.open(path, "rb") as source:
        assert (source.getnchannels(), source.getsampwidth(), source.getframerate()) == (1, 2, 16000)
        pcm = source.readframes(source.getnframes()) + b"\0\0" * 32000
    stop = threading.Event()
    events = []

    def collect(event):
        events.append(event)
        if event["type"] in {"ready", "speech", "speech_usage"}:
            print(json.dumps(event, ensure_ascii=False), flush=True)

    class FileMicrophone:
        def __init__(self, **kwargs):
            self.callback = kwargs["callback"]
        def __enter__(self):
            def playback():
                try:
                    for offset in range(0, len(pcm), 3200):
                        if stop.is_set():
                            break
                        chunk = pcm[offset:offset + 3200]
                        self.callback(chunk, len(chunk) // 2, None, False)
                        time.sleep(len(chunk) / 32000)
                finally:
                    stop.set()
            self.worker = threading.Thread(target=playback, daemon=True)
            self.worker.start()
            return self
        def __exit__(self, *_):
            stop.set()
            self.worker.join(timeout=1)

    # Only this validation process replaces microphone acquisition; streaming is production code.
    sys.modules["sounddevice"] = SimpleNamespace(RawInputStream=FileMicrophone)
    speech_stream.emit = collect
    original = speech_stream.Turns
    speech_stream.Turns = lambda: original(collect)
    asyncio.run(speech_stream.stream(stop))
    finals = [e for e in events if e["type"] == "speech"]
    assert finals and any(e["words"] for e in finals), "No final transcript with word timing"
    usage = [e for e in events if e["type"] == "speech_usage"]
    assert usage and usage[-1].get("session_duration_seconds") is not None, "No provider duration received"
    transcript = " ".join(e["text"] for e in finals)
    assert "button" in transcript.lower() and "decision" in transcript.lower(), transcript
    print(json.dumps({"check": "streaming speech", "transcript": transcript,
                      "word_count": sum(len(e["words"]) for e in finals),
                      "model": usage[-1]["model"],
                      "session_duration_seconds": usage[-1]["session_duration_seconds"],
                      "microphone_used": False, "termination_completed": True}, ensure_ascii=False))


if __name__ == "__main__":
    main()
