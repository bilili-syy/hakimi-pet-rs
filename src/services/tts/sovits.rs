//! 本机 GPT-SoVITS（api_v2：`POST /tts`，直接返回 wav）。
use super::*;

/// 本机合成慢（CPU 上一句可能十几秒），超时给宽一点
pub(super) const SOVITS_TIMEOUT: u64 = 60;

/// 参考音频路径：用户填了就用；没填就把内置的哈基米录音导出到数据目录（只导一次）
fn sovits_ref_path(t: &TtsConfig) -> Option<String> {
    let r = t.sovits_ref.trim();
    if !r.is_empty() {
        return Some(r.to_string());
    }
    let path = crate::core::paths::data_dir().join("sovits-ref.mp3");
    let want = crate::assets::get("voice/hakimi-voice.mp3")?;
    let same = std::fs::metadata(&path).map(|m| m.len() == want.len() as u64).unwrap_or(false);
    if !same && std::fs::write(&path, want).is_err() {
        return None;
    }
    Some(path.to_string_lossy().into_owned())
}

/// 内置参考音频（assets/voice/hakimi-voice.mp3）对应的准确台词：GPT-SoVITS v3/v4 要求非空 prompt_text
const SOVITS_DEFAULT_PROMPT: &str = "主人，你回来啦！哈基米等你好久了喵，今天也要好好吃饭哦！";

/// 请求体（不带心情标签：GPT-SoVITS 会把「(开心)」当字念出来）
pub fn sovits_body(t: &TtsConfig, text: &str, ref_path: &str) -> Value {
    let prompt = t.sovits_prompt.trim();
    let prompt_text = if prompt.is_empty() && t.sovits_ref.trim().is_empty() { SOVITS_DEFAULT_PROMPT } else { prompt };
    json!({
        "text": text,
        "text_lang": "zh",
        "ref_audio_path": ref_path,
        "prompt_text": prompt_text,
        "prompt_lang": "zh",
        "media_type": "wav",
        "streaming_mode": false,
        "text_split_method": "cut5",
    })
}

pub(super) fn sovits_url(t: &TtsConfig) -> String {
    let base = t.sovits_url.trim().trim_end_matches('/');
    let base = if base.is_empty() {
        "http://127.0.0.1:9880".to_string()
    } else if base.contains("://") {
        base.to_string()
    } else {
        format!("http://{base}")
    };
    if base.ends_with("/tts") { base } else { format!("{base}/tts") }
}

pub(super) fn sovits_request(t: &TtsConfig, text: &str, timeout_secs: u64) -> Result<Vec<u8>, Fail> {
    let refp = sovits_ref_path(t).ok_or_else(|| Fail { retry: false, msg: "sovits: no reference audio".into() })?;
    let body = sovits_body(t, text, &refp);
    let (status, bytes) = crate::services::net::post_json_bytes(&sovits_url(t), &body, timeout_secs).map_err(|e| Fail {
        retry: false,
        msg: if matches!(e, ureq::Error::Timeout(_)) { "timeout".into() } else { format!("sovits: {e}") },
    })?;
    if !(200..300).contains(&status) {
        let raw = String::from_utf8_lossy(&bytes);
        let snippet = crate::core::log::sanitize_error(&raw, &[], crate::core::log::ERROR_MAX_CHARS);
        return Err(Fail { retry: false, msg: format!("HTTP {status}: {snippet}") });
    }
    if bytes.len() < 64 || !crate::services::audio::can_decode(&bytes) {
        return Err(Fail { retry: false, msg: "sovits: response is not audio".into() });
    }
    Ok(bytes)
}
