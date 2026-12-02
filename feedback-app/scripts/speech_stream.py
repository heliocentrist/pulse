"""Microphone -> AssemblyAI v3 -> timestamped NDJSON; raw audio is never saved."""
import asyncio
import contextlib
import json
import math
import sys
import ssl
import threading
import time
from array import array
from urllib.parse import urlencode
import truststore

from review_config import emit, options, setting

RATE = 16000
CHUNK = 1600  # 100ms mono PCM16


def connection_params(config):
    params = {"sample_rate": RATE, "speech_model": config["speech_model"]}
    if config["speech_model"] in {"universal-streaming-english", "universal-streaming-multilingual"}:
        # These models need explicit formatting; Pro always formats its final turns.
        params["format_turns"] = "true"
    else:
        params["mode"] = config["speech_mode"]
    return params


class Turns:
    """Convert provider offsets to the same epoch clock as the screen evidence."""
    def __init__(self, emit_event=emit):
        self.emit = emit_event
        self.base_ms = None
        self.started = None
        self.completed = set()

    def accept(self, message):
        kind = message.get("type")
        if self.base_ms is None:
            return
        if kind == "SpeechStarted":
            if self.started is None:
                self.started = self.base_ms + int(message.get("timestamp", 0))
                self.emit({"type": "speech_started", "started_at_ms": self.started})
            return
        if kind != "Turn" or not message.get("transcript", "").strip():
            return
        order = message.get("turn_order", 0)
        if order in self.completed:
            return
        words = message.get("words", [])
        if self.started is None:
            self.started = self.base_ms + int(words[0]["start"] if words else 0)
            self.emit({"type": "speech_started", "started_at_ms": self.started})
        if not message.get("end_of_turn"):
            self.emit({"type": "partial", "text": message["transcript"], "started_at_ms": self.started})
            return
        # The economy models can send an unformatted final before its formatted revision.
        if not message.get("turn_is_formatted", False):
            return
        self.completed.add(order)
        timed = [{"text": w["text"], "started_at_ms": self.base_ms + int(w["start"]),
                  "ended_at_ms": self.base_ms + int(w["end"]),
                  "confidence": w.get("confidence", 0.)} for w in words]
        end = timed[-1]["ended_at_ms"] if timed else int(time.time() * 1000)
        self.emit({"type": "speech", "text": message["transcript"], "turn_order": order,
                   "started_at_ms": self.started, "ended_at_ms": end, "words": timed,
                   "confidence": sum(w["confidence"] for w in timed) / max(1, len(timed)),
                   "source": "AssemblyAI streaming; verify transcript"})
        self.started = None


async def stream(stop):
    if stop.is_set():
        return
    key = setting("ASSEMBLYAI_API_KEY")
    if not key:
        raise ValueError("Configure ASSEMBLYAI_API_KEY locally, then resume the microphone.")
    import sounddevice as sd
    import websockets
    config = options()
    host = config["speech_host"]
    if host not in {"streaming.assemblyai.com", "streaming.eu.assemblyai.com", "streaming.us.assemblyai.com"}:
        raise ValueError("Unsupported AssemblyAI speech host")
    params = connection_params(config)
    url = f"wss://{host}/v3/ws?{urlencode(params)}"
    turns = Turns()
    loop = asyncio.get_running_loop()
    audio = asyncio.Queue(maxsize=30)
    overflow = threading.Event()

    def enqueue(data, at):
        if audio.full():
            overflow.set()
        else:
            audio.put_nowait((data, at))

    def microphone(data, frames, timing, status):
        if stop.is_set():
            return
        if status:
            overflow.set()
        raw = bytes(data)
        samples = array("h", raw)
        rms = math.sqrt(sum(v * v for v in samples) / max(1, len(samples))) / 32768.
        emit({"type": "audio_level", "level": min(100., rms * 800.)})
        at = int(time.time() * 1000) - round(frames * 1000 / RATE)
        loop.call_soon_threadsafe(enqueue, raw, at)

    emit({"type": "connecting"})
    async with websockets.connect(url, additional_headers={"Authorization": key},
                                  open_timeout=10, close_timeout=3, max_size=2**20,
                                  ssl=truststore.SSLContext(ssl.PROTOCOL_TLS_CLIENT)) as ws:
        first = json.loads(await asyncio.wait_for(ws.recv(), timeout=10))
        if first.get("type") != "Begin":
            raise ValueError("Speech service did not start a session")
        applied = first.get("configuration", {}).get("model")
        if applied and applied != config["speech_model"]:
            await ws.send(json.dumps({"type": "Terminate"}))
            raise ValueError("Speech service returned a different model than requested")
        receiver_done = asyncio.Event()

        async def receive():
            async for raw in ws:
                message = json.loads(raw)
                if message.get("type") == "Termination":
                    emit({"type": "speech_usage", "provider": "AssemblyAI", "model": config["speech_model"],
                          "session_id": first.get("id"),
                          "audio_duration_seconds": message.get("audio_duration_seconds"),
                          "session_duration_seconds": message.get("session_duration_seconds")})
                    receiver_done.set()
                    return
                if message.get("type") == "Error":
                    raise ValueError(f"Speech service error {message.get('error_code', 'unknown')}")
                turns.accept(message)
            if not receiver_done.is_set():
                raise ValueError("Speech connection closed unexpectedly; resume to reconnect.")

        receiver = asyncio.create_task(receive())
        try:
            if stop.is_set():
                return
            with sd.RawInputStream(samplerate=RATE, channels=1, dtype="int16", blocksize=CHUNK,
                                   callback=microphone):
                emit({"type": "ready", "provider": "AssemblyAI", "model": config["speech_model"]})
                while not stop.is_set():
                    if receiver.done():
                        await receiver
                        break
                    if overflow.is_set():
                        raise ValueError("Microphone audio fell behind; resume to start a fresh stream.")
                    try:
                        data, at = await asyncio.wait_for(audio.get(), timeout=0.2)
                    except TimeoutError:
                        continue
                    if turns.base_ms is None:
                        turns.base_ms = at
                    await ws.send(data)
            # Flush audio already captured before pause, then wait for the last final transcript.
            while not audio.empty():
                data, at = audio.get_nowait()
                if turns.base_ms is None:
                    turns.base_ms = at
                await ws.send(data)
        finally:
            with contextlib.suppress(Exception):
                await ws.send(json.dumps({"type": "Terminate"}))
                await asyncio.wait_for(asyncio.shield(receiver), timeout=3)
            if receiver.done() and not receiver.cancelled():
                error = receiver.exception()
                if error is not None:
                    raise error
            else:
                receiver.cancel()
                with contextlib.suppress(asyncio.CancelledError):
                    await receiver


def main():
    stop = threading.Event()

    def commands():
        for line in sys.stdin:
            try:
                if json.loads(line).get("type") == "stop":
                    stop.set()
                    return
            except (ValueError, AttributeError):
                continue
        stop.set()  # Parent exited; close the billed remote session.

    threading.Thread(target=commands, daemon=True).start()
    try:
        asyncio.run(stream(stop))
    except Exception as error:
        # Library exception strings can contain request details. Keep credentials out of UI/logs.
        message = str(error) if isinstance(error, ValueError) else "Could not connect to streaming speech. Check credentials, network and microphone."
        emit({"type": "error", "message": message})
    finally:
        emit({"type": "closed"})


if __name__ == "__main__":
    main()
