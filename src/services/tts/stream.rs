//! MiMo SSE 流式 pcm16 合成（preset / design）：首块即播，收完封装 wav 落盘缓存。
use super::*;

struct StreamOutcome {
    pcm: Vec<u8>,
    had_sink: bool,
    chunks: u32,
    err: Option<String>,
    retryable_err: bool,
    superseded: bool,
}

/// 逐行消费 SSE 音频流；每行前检查 `is_superseded()`，被新台词顶掉立即停止读取并调用 `sink.finish()`
fn drain_sse_stream<R: BufRead>(
    reader: R,
    mut is_superseded: impl FnMut() -> bool,
    mut still_pending: impl FnMut() -> bool,
    mut on_first: impl FnMut(Vec<u8>, usize),
) -> StreamOutcome {
    let mut pcm: Vec<u8> = Vec::new();
    let mut sink: Option<std::sync::Arc<crate::services::audio::PcmStream>> = None;
    let mut chunks = 0u32;
    let mut err: Option<String> = None;
    let mut retryable_err = false;
    let mut superseded = false;
    for line in reader.lines() {
        // 已被新台词顶掉：立刻退出循环丢弃 reader 断开连接，不阻塞单 worker
        if is_superseded() {
            superseded = true;
            break;
        }
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                err = Some(e.to_string());
                retryable_err = true;
                break;
            }
        };
        match sse_line(&line) {
            Sse::Audio(b) => {
                chunks += 1;
                if sink.is_none() {
                    // 首块之前已经被新台词顶掉：断开连接，不要了
                    if !still_pending() {
                        superseded = true;
                        break;
                    }
                    let (handle, w) = crate::services::audio::stream_open(STREAM_RATE);
                    let len = b.len();
                    w.push_pcm16(&b);
                    sink = Some(w);
                    on_first(handle.0, len);
                } else if let Some(w) = &sink {
                    w.push_pcm16(&b);
                }
                pcm.extend_from_slice(&b);
            }
            Sse::Done => break,
            Sse::Error(m) => {
                err = Some(m);
                break;
            }
            Sse::Other => {}
        }
    }
    if let Some(w) = &sink {
        w.finish();
    }
    StreamOutcome { pcm, had_sink: sink.is_some(), chunks, err, retryable_err, superseded }
}

/// 流式合成一句（preset/design）：收到第一块音频就回复行为层（句柄），之后边收边往缓冲里写；
/// 收完存 wav 缓存。首块之前被顶掉就直接断开连接（真的掐断，不像一次性请求只能等它跑完）
pub(super) fn request_stream(job: &Job, attempt: u32) -> Result<Option<Vec<u8>>, Fail> {
    let t = &job.t;
    let key = t.api_key.trim();
    let mut body = build_body(t, &job.text, job.mood);
    body["audio"]["format"] = json!("pcm16");
    body["stream"] = json!(true);
    let (status, reader) = crate::services::net::post_json_stream(API, &[("api-key", key)], &body, STREAM_TIMEOUT).map_err(|e| Fail {
        retry: true,
        msg: if matches!(e, ureq::Error::Timeout(_)) { "timeout".into() } else { e.to_string() },
    })?;
    lat::mark(job.token, &format!("headers (HTTP {status})"));
    if status == 429 {
        let secs = record_429();
        return Err(Fail { retry: false, msg: format!("HTTP 429（限流，冷却 {secs} 秒）") });
    }
    if !(200..300).contains(&status) {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut std::io::Read::take(reader, 4096), &mut text);
        let snippet = crate::core::log::sanitize_error(&text, &[key], crate::core::log::ERROR_MAX_CHARS);
        return Err(Fail { retry: status >= 500, msg: format!("HTTP {status}: {snippet}") });
    }
    clear_429_streak();
    let out = drain_sse_stream(
        std::io::BufReader::new(reader),
        || state().abort_seq >= job.seq,
        || is_pending(job.seq),
        |handle, len| {
            lat::mark(job.token, &format!("first audio chunk ({len} B)"));
            answer(job.seq, Some(handle));
        },
    );
    if out.superseded {
        return if out.had_sink { Ok(None) } else { Err(Fail { retry: false, msg: "superseded".into() }) };
    }
    let (pcm, chunks) = (out.pcm, out.chunks);
    match (out.had_sink, out.err) {
        (true, None) => {
            lat::mark(job.token, &format!("stream done ({chunks} chunks, {} B pcm)", pcm.len()));
            let wav = pcm16_wav(STREAM_RATE, &pcm);
            write_cache(t, &job.text, job.mood, &wav);
            crate::core::usage::add_tts_chars(job.text.chars().count() as u64);
            Ok(None)
        }
        // 播到一半断了：已经收到的照样放完，不进缓存
        (true, Some(e)) => {
            crate::core::usage::add_tts_chars(job.text.chars().count() as u64);
            crate::core::log::log_error_dedup(&format!("tts stream cut off ({chunks} chunks)"), &e, &[&t.api_key]);
            Ok(None)
        }
        (false, e) => Err(Fail { retry: attempt == 0 && out.retryable_err, msg: e.unwrap_or_else(|| "no audio in stream".into()) }),
    }
}

/// SSE 的一行
#[derive(Debug, PartialEq)]
enum Sse {
    Audio(Vec<u8>),
    Done,
    Error(String),
    Other,
}

fn sse_line(line: &str) -> Sse {
    let Some(p) = line.trim().strip_prefix("data:") else { return Sse::Other };
    let p = p.trim();
    if p == "[DONE]" {
        return Sse::Done;
    }
    let Ok(v) = serde_json::from_str::<Value>(p) else { return Sse::Other };
    if let Some(e) = v.get("error") {
        let m = e.get("message").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| e.to_string());
        return Sse::Error(m.chars().take(200).collect());
    }
    let data = v.pointer("/choices/0/delta/audio/data").and_then(Value::as_str).unwrap_or("");
    if data.is_empty() {
        return Sse::Other;
    }
    match base64::engine::general_purpose::STANDARD.decode(data.trim()) {
        Ok(b) if !b.is_empty() => Sse::Audio(b),
        Ok(_) => Sse::Other,
        Err(e) => Sse::Error(format!("bad base64: {e}")),
    }
}

/// 16 位单声道 PCM → wav 文件字节
pub fn pcm16_wav(rate: u32, pcm: &[u8]) -> Vec<u8> {
    let n = (pcm.len() & !1) as u32;
    let mut v = Vec::with_capacity(44 + n as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + n).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&n.to_le_bytes());
    v.extend_from_slice(&pcm[..n as usize]);
    v
}

#[cfg(test)]
mod stream_tests {
    use super::*;

    #[test]
    fn parse_sse_lines() {
        let b64 = base64::engine::general_purpose::STANDARD.encode([1u8, 0, 2, 0]);
        let l = format!(r#"data: {{"choices":[{{"delta":{{"audio":{{"data":"{b64}"}}}}}}]}}"#);
        assert_eq!(sse_line(&l), Sse::Audio(vec![1, 0, 2, 0]));
        assert_eq!(sse_line("data: [DONE]"), Sse::Done);
        assert_eq!(sse_line(""), Sse::Other);
        assert_eq!(sse_line(": keep-alive"), Sse::Other);
        assert_eq!(sse_line(r#"data: {"choices":[{"delta":{"role":"assistant"}}]}"#), Sse::Other);
        assert_eq!(sse_line(r#"data: {"error":{"message":"quota"}}"#), Sse::Error("quota".into()));
        assert!(matches!(sse_line(r#"data: {"choices":[{"delta":{"audio":{"data":"@@@"}}}]}"#), Sse::Error(_)));
    }

    #[test]
    fn wav_from_pcm_decodes() {
        let pcm: Vec<u8> = (0..4800u32).flat_map(|i| (((i % 100) as i16 - 50) * 300).to_le_bytes()).collect();
        let wav = pcm16_wav(STREAM_RATE, &pcm);
        assert_eq!(wav.len(), 44 + pcm.len());
        assert_eq!(audio_ext(&wav), "wav");
        assert!(crate::services::audio::can_decode(&wav));
        // 奇数字节截掉半个样本
        assert_eq!(pcm16_wav(STREAM_RATE, &[1, 2, 3]).len(), 46);
    }

    #[test]
    fn stream_only_for_preset_and_design() {
        let mut t = TtsConfig::default();
        assert!(!streams(&t));
        t.mode = "preset".into();
        assert!(streams(&t));
        t.mode = "design".into();
        assert!(streams(&t));
    }

    #[test]
    fn first_timeout_by_length() {
        assert_eq!(first_timeout("喵～"), 8);
        assert_eq!(first_timeout(&"喵".repeat(30)), 10);
        assert_eq!(first_timeout(&"喵".repeat(65)), 15);
        assert_eq!(first_timeout(&"喵".repeat(300)), 20);
    }

    #[test]
    fn redact_key() {
        assert_eq!(redact("bad key sk-abcdef123 here", "sk-abcdef123"), "bad key *** here");
        assert_eq!(redact("x", ""), "x");
        assert_eq!(cooldown_for_streak(1).as_secs(), 10);
        assert_eq!(cooldown_for_streak(2).as_secs(), 20);
        assert_eq!(cooldown_for_streak(3).as_secs(), 40);
        assert_eq!(cooldown_for_streak(4).as_secs(), 60);
        assert_eq!(cooldown_for_streak(9).as_secs(), 60);
    }

    #[test]
    fn lat_marks() {
        lat::begin(9_000_001);
        assert!(lat::since(9_000_001).is_some());
        lat::link(9_000_001, 9_000_003);
        assert!(lat::since(9_000_001).is_none());
        lat::end(9_000_003);
        assert!(lat::since(9_000_003).is_none());
        lat::begin(9_000_001);
        lat::end(9_000_001);
        assert!(lat::since(9_000_001).is_none());
        assert!(lat::since(9_000_002).is_none());
    }

    #[test]
    fn stream_cancel_stops_reading_and_marks_superseded() {
        let chunk_b64 = base64::engine::general_purpose::STANDARD.encode([0x01u8, 0x02, 0x03, 0x04]);
        let sse = format!(
            "data: {{\"choices\":[{{\"delta\":{{\"audio\":{{\"data\":\"{chunk_b64}\"}}}}}}]}}\n\
             data: {{\"choices\":[{{\"delta\":{{\"audio\":{{\"data\":\"{chunk_b64}\"}}}}}}]}}\n\
             data: {{\"choices\":[{{\"delta\":{{\"audio\":{{\"data\":\"{chunk_b64}\"}}}}}}]}}\n\
             data: [DONE]\n"
        );
        // 1. 首块发出后被新台词顶掉：立刻中止后续块读取，不再消费剩余 SSE 行
        let mut seen_lines = 0usize;
        let mut first_called = 0usize;
        let out = drain_sse_stream(
            std::io::Cursor::new(sse.as_bytes()),
            || {
                seen_lines += 1;
                seen_lines >= 2 // 读完第 1 块后下一行即检测到被顶掉
            },
            || true,
            |_, _| first_called += 1,
        );
        assert!(out.superseded);
        assert!(out.had_sink);
        assert_eq!(out.chunks, 1);
        assert_eq!(first_called, 1);
        assert_eq!(out.pcm.len(), 4);

        // 2. 首块之前已被顶掉：不打开音频流也不回调 on_first
        let mut first_called2 = 0usize;
        let out2 = drain_sse_stream(
            std::io::Cursor::new(sse.as_bytes()),
            || true,
            || false,
            |_, _| first_called2 += 1,
        );
        assert!(out2.superseded);
        assert!(!out2.had_sink);
        assert_eq!(out2.chunks, 0);
        assert_eq!(first_called2, 0);

        // 3. SSE 返回 error 事件：retryable_err 为 false，避免对业务逻辑错误无意义重试
        let err_sse = "data: {\"error\":{\"message\":\"bad voice\"}}\n";
        let out3 = drain_sse_stream(
            std::io::Cursor::new(err_sse.as_bytes()),
            || false,
            || true,
            |_, _| {},
        );
        assert!(!out3.superseded);
        assert!(!out3.retryable_err);
        assert_eq!(out3.err.as_deref(), Some("bad voice"));
    }
}
