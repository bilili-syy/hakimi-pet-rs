//! 小米 MiMo TTS 请求体构造与一次性 HTTP 合成调用（clone / preset / design）。
use super::*;

pub(super) fn ref_voice() -> Option<String> {
    // 参考音频：7.4 秒 64kbps mp3（约 58KB，原来是 345KB 的 wav，请求体 ~460KB → ~77KB）。
    // 只在发 clone 请求时临时转 base64，用完即丢
    crate::assets::get("voice/hakimi-voice.mp3")
        .map(|b| format!("data:audio/mpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(b)))
}

fn ref_voice_for(t: &TtsConfig) -> Option<String> {
    if !t.clone_ref.trim().is_empty() {
        let p = std::path::Path::new(t.clone_ref.trim());
        if let Ok(bytes) = std::fs::read(p)
            && !bytes.is_empty()
            && bytes.len() as u64 <= crate::core::skin::MAX_VOICE_BYTES
        {
            let mime = match p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
                "wav" => "audio/wav",
                "ogg" => "audio/ogg",
                "flac" => "audio/flac",
                _ => "audio/mpeg",
            };
            return Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)));
        }
    }
    ref_voice()
}

pub fn build_body(t: &TtsConfig, text: &str, mood: Option<VoiceMood>) -> Value {
    build_body_with(t, text, mood, || ref_voice_for(t))
}

pub(super) fn build_body_with(t: &TtsConfig, text: &str, mood: Option<VoiceMood>, refv: impl FnOnce() -> Option<String>) -> Value {
    let content = match mood {
        Some(m) if !text.starts_with(['（', '(', '[']) => format!("({}){text}", mood_tag(m)),
        _ => text.to_string(),
    };
    match t.mode.as_str() {
        "preset" => preset_body(t, &content),
        "design" => json!({
            "model": "mimo-v2.5-tts-voicedesign",
            "messages": [{ "role": "user", "content": t.style }, { "role": "assistant", "content": content }],
            "audio": { "format": AUDIO_FORMAT },
        }),
        _ => match refv() {
            Some(r) => json!({
                "model": "mimo-v2.5-tts-voiceclone",
                "messages": [{ "role": "user", "content": "" }, { "role": "assistant", "content": content }],
                "audio": { "format": AUDIO_FORMAT, "voice": r },
            }),
            // 参考音频丢了就退回预置音色
            None => preset_body(t, &content),
        },
    }
}

fn preset_body(t: &TtsConfig, content: &str) -> Value {
    let voice = if t.voice.is_empty() { "冰糖" } else { t.voice.as_str() };
    json!({
        "model": "mimo-v2.5-tts",
        "messages": [{ "role": "user", "content": t.style }, { "role": "assistant", "content": content }],
        "audio": { "format": AUDIO_FORMAT, "voice": voice },
    })
}

pub(super) fn request_once_lat(t: &TtsConfig, text: &str, mood: Option<VoiceMood>, timeout_secs: u64, token: u64) -> Result<Option<Vec<u8>>, Fail> {
    let r = request_once_at(t, text, mood, timeout_secs, Some(token));
    r.map(Some)
}

/// 发一次合成请求；成功写缓存并返回音频字节（mp3）
pub(super) fn request_once(t: &TtsConfig, text: &str, mood: Option<VoiceMood>, timeout_secs: u64) -> Result<Vec<u8>, Fail> {
    request_once_at(t, text, mood, timeout_secs, None)
}

fn request_once_at(t: &TtsConfig, text: &str, mood: Option<VoiceMood>, timeout_secs: u64, token: Option<u64>) -> Result<Vec<u8>, Fail> {
    if t.mode == "sovits" {
        let wav = sovits_request(t, text, timeout_secs)?;
        if let Some(tok) = token {
            lat::mark(tok, &format!("sovits ({} B)", wav.len()));
        }
        write_cache(t, text, mood, &wav);
        return Ok(wav);
    }
    let body = build_body(t, text, mood);
    let r = crate::services::net::post_json(API, &[("api-key", t.api_key.trim())], &body, timeout_secs);
    drop(body);
    if let Some(tok) = token {
        lat::mark(tok, "response read");
    }
    let (status, text_body) = r.map_err(|e| Fail {
        retry: true,
        msg: if matches!(e, ureq::Error::Timeout(_)) { "timeout".into() } else { e.to_string() },
    })?;
    if status == 429 {
        let secs = record_429();
        return Err(Fail { retry: false, msg: format!("HTTP 429（限流，冷却 {secs} 秒）") });
    }
    if !(200..300).contains(&status) {
        let snippet = crate::core::log::sanitize_error(&text_body, &[t.api_key.trim()], crate::core::log::ERROR_MAX_CHARS);
        return Err(Fail { retry: status >= 500, msg: format!("HTTP {status}: {snippet}") });
    }
    clear_429_streak();
    let json: Value = serde_json::from_str(&text_body).map_err(|e| Fail { retry: true, msg: e.to_string() })?;
    drop(text_body);
    let b64 = json
        .pointer("/choices/0/message/audio/data")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Fail { retry: false, msg: "no audio in response".into() })?;
    let wav = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .map_err(|e| Fail { retry: false, msg: format!("bad base64: {e}") })?;
    if let Some(tok) = token {
        lat::mark(tok, &format!("decoded ({} B)", wav.len()));
    }
    write_cache(t, text, mood, &wav);
    crate::core::usage::add_tts_chars(text.chars().count() as u64);
    Ok(wav)
}
