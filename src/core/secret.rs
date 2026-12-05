//! 敏感配置（API Key）的 Windows DPAPI 加解密封装（CurrentUser 范围）。
//! 磁盘格式：`dpapi:<standard-base64>`；空字符串不加密；读取旧明文时兼容返回原值。
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;

pub const DPAPI_PREFIX: &str = "dpapi:";

pub fn is_protected(s: &str) -> bool {
    s.starts_with(DPAPI_PREFIX)
}

/// 用当前 Windows 用户凭据（DPAPI CurrentUser）加密敏感字符串，返回 `dpapi:<base64>`。
/// 空串原样返回；已带 `dpapi:` 前缀的值不再二次加密。
pub fn protect(plain: &str) -> Result<String, String> {
    if plain.is_empty() || is_protected(plain) {
        return Ok(plain.to_string());
    }
    let bytes = dpapi_protect(plain.as_bytes())?;
    Ok(format!("{DPAPI_PREFIX}{}", B64.encode(bytes)))
}

/// 解密存储值：带 `dpapi:` 前缀则走 DPAPI 解密；否则视为旧版明文原样返回。
/// 绝不在错误信息里包含任何密文或明文内容。
pub fn unprotect(stored: &str) -> Result<String, String> {
    let Some(b64) = stored.strip_prefix(DPAPI_PREFIX) else {
        return Ok(stored.to_string());
    };
    let cipher = B64.decode(b64.trim()).map_err(|_| "base64 解码失败".to_string())?;
    if cipher.is_empty() {
        return Err("密文为空".to_string());
    }
    let plain = dpapi_unprotect(&cipher)?;
    String::from_utf8(plain).map_err(|_| "解密结果不是有效 UTF-8".to_string())
}

#[cfg(windows)]
fn dpapi_protect(input: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData};

    let mut data = input.to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).map_err(|_| "待加密内容过长".to_string())?,
        pbData: data.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    // SAFETY: in_blob points to valid `data` bytes for the duration of the call;
    // out_blob is initialized by CryptProtectData and freed below with LocalFree on success.
    let res = unsafe {
        CryptProtectData(&in_blob, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out_blob)
    };
    if let Err(e) = res {
        return Err(format!("DPAPI 加密失败 ({:#x})", e.code().0));
    }
    if out_blob.pbData.is_null() {
        return Err("DPAPI 返回空缓冲区".to_string());
    }
    // SAFETY: CryptProtectData succeeded and populated out_blob with cbData readable bytes allocated via LocalAlloc.
    let result = unsafe {
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let v = slice.to_vec();
        let _ = LocalFree(Some(HLOCAL(out_blob.pbData.cast())));
        v
    };
    Ok(result)
}

#[cfg(windows)]
fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData};

    let mut data = cipher.to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).map_err(|_| "密文长度异常".to_string())?,
        pbData: data.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    // SAFETY: in_blob points to valid `data` bytes for the duration of the call;
    // out_blob is allocated by CryptUnprotectData and freed below with LocalFree on success.
    let res = unsafe {
        CryptUnprotectData(&in_blob, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out_blob)
    };
    if let Err(e) = res {
        return Err(format!("DPAPI 解密失败 ({:#x})", e.code().0));
    }
    if out_blob.pbData.is_null() {
        return Err("DPAPI 返回空缓冲区".to_string());
    }
    // SAFETY: CryptUnprotectData succeeded and populated out_blob with cbData readable bytes allocated via LocalAlloc.
    let result = unsafe {
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let v = slice.to_vec();
        let _ = LocalFree(Some(HLOCAL(out_blob.pbData.cast())));
        v
    };
    Ok(result)
}

#[cfg(not(windows))]
fn dpapi_protect(input: &[u8]) -> Result<Vec<u8>, String> {
    Ok(input.to_vec())
}

#[cfg(not(windows))]
fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
    Ok(cipher.to_vec())
}

/// 扫描并加密原始文本（如损坏的 `.bak` 文件）里出现的 `"apiKey": "明文"`，避免备份文件残留明文 Key。
/// 返回 (处理后文本, 是否发生替换)。
pub fn protect_raw_json_api_keys(raw: &str) -> (String, bool) {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    let mut changed = false;
    const NEEDLE: &str = "\"apiKey\"";

    while let Some(pos) = rest.find(NEEDLE) {
        let after_key = pos + NEEDLE.len();
        out.push_str(&rest[..after_key]);
        rest = &rest[after_key..];

        // 跳过空白与冒号
        let ws1 = rest.len() - rest.trim_start().len();
        out.push_str(&rest[..ws1]);
        rest = &rest[ws1..];
        if !rest.starts_with(':') {
            continue;
        }
        out.push(':');
        rest = &rest[1..];
        let ws2 = rest.len() - rest.trim_start().len();
        out.push_str(&rest[..ws2]);
        rest = &rest[ws2..];
        if !rest.starts_with('"') {
            continue;
        }

        // 找到 JSON 字符串字面量结束引号（处理转义字符）
        let bytes = rest.as_bytes();
        let mut i = 1usize;
        let mut escaped = false;
        let mut end = None;
        while i < bytes.len() {
            let b = bytes[i];
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                end = Some(i);
                break;
            }
            i += 1;
        }
        let Some(end_idx) = end else {
            break;
        };
        let literal = &rest[..=end_idx];
        rest = &rest[end_idx + 1..];

        if let Ok(val) = serde_json::from_str::<String>(literal)
            && !val.trim().is_empty()
            && !is_protected(&val)
            && let Ok(enc) = protect(&val)
            && let Ok(enc_lit) = serde_json::to_string(&enc)
        {
            out.push_str(&enc_lit);
            changed = true;
        } else {
            out.push_str(literal);
        }
    }
    out.push_str(rest);
    (out, changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protect_roundtrip_and_empty() {
        assert_eq!(protect("").unwrap(), "");
        assert_eq!(unprotect("").unwrap(), "");
        let enc = protect("sk-test-1234567890-中文").unwrap();
        assert!(enc.starts_with(DPAPI_PREFIX));
        assert!(!enc.contains("sk-test-1234567890"));
        assert_eq!(unprotect(&enc).unwrap(), "sk-test-1234567890-中文");
        // 已加密值不会二次加密
        assert_eq!(protect(&enc).unwrap(), enc);
    }

    #[test]
    fn legacy_plaintext_and_bad_ciphertext() {
        assert_eq!(unprotect("legacy-plain-key").unwrap(), "legacy-plain-key");
        let err = unprotect("dpapi:!!!not-base64!!!").unwrap_err();
        assert!(!err.contains("not-base64"));
        let err2 = unprotect("dpapi:AAAA").unwrap_err();
        assert!(!err2.contains("AAAA"));
    }

    #[test]
    fn raw_bak_key_scrubbing() {
        let broken = "{\n  \"apiKey\": \"sk-secret-raw\",\n  \"tts\": { \"apiKey\": \"mimo-raw\" },\n  broken";
        let (clean, changed) = protect_raw_json_api_keys(broken);
        assert!(changed);
        assert!(!clean.contains("sk-secret-raw"));
        assert!(!clean.contains("mimo-raw"));
        assert!(clean.contains("dpapi:"));
        // 再次扫描不应重复改写
        let (_, changed2) = protect_raw_json_api_keys(&clean);
        assert!(!changed2);
    }
}
