//! TTS 阶段延迟追踪（`HAKIMI_TRACE=1`）与错误信息脱敏。
use std::sync::Mutex;
use std::time::Instant;

/// 每句（按行为层 token）从 speak() 开始计时，HAKIMI_TRACE=1 时各阶段写一行 trace：
/// `tts lat #12 +3ms cache miss` … `tts lat #12 +1840ms first sound`。平时也计时（很便宜），只是不写
pub(super) mod lat {
    use super::*;
    static T0: Mutex<Vec<(u64, Instant)>> = Mutex::new(Vec::new());

    pub fn begin(token: u64) {
        let mut v = T0.lock().unwrap_or_else(|e| e.into_inner());
        v.retain(|(_, t)| t.elapsed().as_secs() < 120);
        v.retain(|(k, _)| *k != token);
        if v.len() >= 64 {
            v.remove(0);
        }
        v.push((token, Instant::now()));
    }

    /// 从 speak() 到现在多少毫秒（不认识的 token = None）
    pub fn since(token: u64) -> Option<u128> {
        let v = T0.lock().unwrap_or_else(|e| e.into_inner());
        v.iter().find(|(k, _)| *k == token).map(|(_, t)| t.elapsed().as_millis())
    }

    pub fn mark(token: u64, what: &str) {
        if let Some(ms) = since(token) {
            crate::core::log::trace(&format!("tts lat #{token} +{ms}ms {what}"));
        }
    }

    pub fn link(from: u64, to: u64) {
        let mut v = T0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = v.iter_mut().find(|(k, _)| *k == from) {
            e.0 = to;
        }
    }

    /// 首音：记一行并结束这句的计时
    pub fn end(token: u64) {
        let mut v = T0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = v.iter().position(|(k, _)| *k == token) {
            let (_, t) = v.remove(i);
            drop(v);
            crate::core::log::trace(&format!("tts lat #{token} +{}ms first sound", t.elapsed().as_millis()));
        }
    }
}

/// 行为层换了 token 去播（语音回答：合成用一个 token，播放用另一个）：把计时挪过去
pub fn lat_link(from: u64, to: u64) {
    lat::link(from, to);
}

/// audio 线程开始出声时调（语音声道）
pub fn lat_sound(token: u64) {
    lat::end(token);
}

/// 错误信息里万一带了 Key（服务端回显请求头之类），换成 ***
pub(super) fn redact(msg: &str, key: &str) -> String {
    let k = key.trim();
    if k.len() >= 6 { msg.replace(k, "***") } else { msg.to_string() }
}
