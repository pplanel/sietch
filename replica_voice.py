#!/usr/bin/env -S uv run --script
#
# /// script
# requires-python = ">=3.12"
# dependencies = ["google-genai"]
# ///


import os
from google import genai

RATE_LIMITED_API_KEY = os.environ["GOOGLE_API_KEY"]

client_source = genai.Client(
    api_key=RATE_LIMITED_API_KEY,
)
voice = client_source._voices.get(id="voice_01c5h9b02757")
# voice = client_source.voices.get(id="voices/")
print("Prompt/Description:", voice.prompt or voice.description)
print("Config:", voice)
