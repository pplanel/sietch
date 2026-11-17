#!/usr/bin/env python3
# Designs Liet's voice again in the project of the current GEMINI_API_KEY, from the exact prompt
# the original voice (voice_01c5h9b02757) was designed with, and saves the sample it returns.
#
# Plain REST against the Gemini API: the SDK's `client.voices` targets Vertex and 404s here.
# Run it with the new project's key: `direnv exec . python3 design_voice.py`.

import base64
import json
import os
import urllib.error
import urllib.request

PROMPT = (
    "A Brazilian woman around thirty from Minas Gerais, with a soft mineira accent. "
    "Warm, slightly low voice, curious and a little playful, a scientist who loves explaining "
    "things. She speaks casually and close, like talking to a dear friend late at night, with a "
    "hidden smile."
)

body = {
    "store": True,
    "voice": {
        "model": "gemini-3.8-flash-tts",
        "type": "prompted",
        "display_name": "Liet",
        "gender": "female",
        "language_code": "pt-BR",
        "prompted": {"input": PROMPT},
    },
}

request = urllib.request.Request(
    "https://generativelanguage.googleapis.com/v1beta/voices",
    data=json.dumps(body).encode(),
    headers={
        "Content-Type": "application/json",
        "x-goog-api-key": os.environ["GEMINI_API_KEY"],
    },
    method="POST",
)
try:
    with urllib.request.urlopen(request, timeout=120) as response:
        voice = json.load(response)
except urllib.error.HTTPError as error:
    raise SystemExit(f"HTTP {error.code}: {error.read().decode(errors='replace')}") from error

voice_id = voice.get("id") or voice.get("name", "").rsplit("/", 1)[-1]
print(f"Created voice ID: {voice_id}")

sample = voice.get("sample_audio") or voice.get("sampleAudio")
if not sample:
    print("No sample came back. Keys in the response:", sorted(voice))
else:
    mime = sample.get("mime_type") or sample.get("mimeType", "")
    data = base64.b64decode(sample["data"])
    print(f"Sample: {mime}, {len(data)} bytes")
    if mime.startswith("audio/l16"):
        import wave

        with wave.open(f"{voice_id}.wav", "wb") as out:
            out.setnchannels(1)
            out.setsampwidth(2)
            out.setframerate(24000)
            out.writeframes(data)
    else:
        with open(f"{voice_id}.wav", "wb") as out:
            out.write(data)
    print(f"Saved {voice_id}.wav")
