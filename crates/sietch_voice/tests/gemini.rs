//! `GeminiSpeech` against a local fake of Google's endpoint: no network leaves the machine.

use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use secrecy::SecretString;
use serde_json::{Value, json};
use sietch_model::ModelId;
use sietch_voice::{Audio, GeminiSpeech, SpeechError, SpeechProvider, SpeechRequest, VoiceId};

async fn serve(router: Router) -> anyhow::Result<String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    tokio::spawn(async move { axum::serve(listener, router).await });
    Ok(format!("http://{address}/interactions"))
}

fn speech(endpoint: String) -> anyhow::Result<GeminiSpeech> {
    Ok(GeminiSpeech::new(
        SecretString::from("test-key"),
        ModelId::parse("gemini-3.8-flash-tts")?,
        VoiceId::parse("voice_liet")?,
    )
    .with_endpoint(endpoint))
}

#[tokio::test]
async fn speaks_in_the_saved_voice_with_the_key() -> anyhow::Result<()> {
    let endpoint = serve(Router::new().route(
        "/interactions",
        post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            assert_eq!(headers["x-goog-api-key"], "test-key");
            assert_eq!(
                body["generation_config"]["speech_config"][0]["voice"],
                "voice_liet"
            );
            assert_eq!(body["input"][0]["content"][0]["text"], "Oi, gato.");
            Json(json!({
                "usage": {"total_input_tokens": 4, "total_output_tokens": 30},
                "steps": [{"type": "model_output", "content": [
                    {"type": "audio", "mime_type": "audio/wav", "data": "UklGR"}
                ]}]
            }))
        }),
    ))
    .await?;

    let spoken = speech(endpoint)?
        .speak(SpeechRequest::new("Oi, gato."))
        .await?;

    assert_eq!(spoken.audio, Audio::new("audio/wav", "UklGR"));
    assert_eq!(spoken.usage.input_tokens, 4);
    assert_eq!(spoken.usage.output_tokens, 30);
    Ok(())
}

#[tokio::test]
async fn depleted_credits_are_a_refusal() -> anyhow::Result<()> {
    let endpoint = serve(Router::new().route(
        "/interactions",
        post(|| async {
            (
                StatusCode::PAYMENT_REQUIRED,
                Json(json!({"error": {"code": 402, "message": "prepayment credits depleted"}})),
            )
        }),
    ))
    .await?;

    let got = speech(endpoint)?.speak(SpeechRequest::new("Oi.")).await;

    assert!(
        matches!(got, Err(SpeechError::Refused { message }) if message == "prepayment credits depleted")
    );
    Ok(())
}
