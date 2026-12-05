//! 设置窗口「语音」页：控件构建、回填、采集、音量联动与试听。
use super::*;

impl Dlg {
    pub(super) fn build_voice_page(&mut self) {
        let p = 2;
        self.title(p, "语音");
        self.button(p, ID_TTS_ON, "让哈基米出声", BS_AUTOCHECKBOX, [X0, 50.0, 360.0, 24.0]);
        self.button(p, ID_CHAT_VOICE, "语音回答：聊天回复等声音准备好，再和文字一起出来", BS_AUTOCHECKBOX, [X0, 76.0, 380.0, 24.0]);
        self.label(p, "念哪些话", [X0, 106.0, LW, 26.0]);
        let speak = self.combo(p, ID_SPEAK, false, [FX, 106.0, FW, 0.0]);
        combo_fill(speak, &SPEAK.map(|x| x.1));
        self.label(p, "MiMo Key", [X0, 142.0, LW, 26.0]);
        let tkey = self.edit(p, ID_TTS_KEY, ES_PASSWORD, [FX, 142.0, FW - 64.0, 26.0]);
        send(tkey, EM_LIMITTEXT, 300, 0);
        self.button(p, ID_TTS_KEY_SHOW, "显示", BS_AUTOCHECKBOX, [FX + FW - 56.0, 142.0, 58.0, 26.0]);
        self.add(p, w!("STATIC"), "如何获取 MiMo API Key？（国内直连）", SS_NOTIFY, 0, ID_TTS_LINK, [FX, 172.0, FW, 22.0]);
        self.label(p, "声线", [X0, 200.0, LW, 26.0]);
        let mode = self.combo(p, ID_MODE, false, [FX, 200.0, FW, 0.0]);
        combo_fill(mode, &MODES.map(|x| x.1));
        self.add(p, w!("STATIC"), "预置音色", SS_CENTERIMAGE, 0, ID_VOICE_LABEL, [X0, 236.0, LW, 26.0]);
        let voice = self.combo(p, ID_VOICE, true, [FX, 236.0, FW, 0.0]);
        combo_fill(voice, &VOICES);
        // 本机 GPT-SoVITS 地址：和预置音色同一格，按声线切换显示
        let surl = self.edit(p, ID_SOVITS_URL, 0, [FX, 236.0, FW, 26.0]);
        cue(surl, "http://127.0.0.1:9880");
        self.label(p, "声音描述", [X0, 272.0, LW, 26.0]);
        // 三行高：不带滚动条，写长了用滚轮/方向键翻
        self.edit(p, ID_STYLE, ES_MULTILINE | ES_AUTOVSCROLL, [FX, 272.0, FW, 78.0]);
        self.label(p, "语音音量", [X0, 356.0, LW, 28.0]);
        let vol = self.add(p, w!("msctls_trackbar32"), "", WS_TABSTOP | TBS_NOTICKS, 0, ID_VOLUME, [FX - 6.0, 356.0, FW - 54.0, 28.0]);
        send(vol, TBM_SETRANGE, 1, (100 << 16) as isize);
        self.add(p, w!("STATIC"), "90%", SS_CENTERIMAGE, 0, ID_VOLUME_LABEL, [FX + FW - 52.0, 356.0, 52.0, 28.0]);
        self.label(p, "伴奏音量", [X0, 388.0, LW, 28.0]);
        let mvol = self.add(p, w!("msctls_trackbar32"), "", WS_TABSTOP | TBS_NOTICKS, 0, ID_MUSIC_VOLUME, [FX - 6.0, 388.0, FW - 54.0, 28.0]);
        send(mvol, TBM_SETRANGE, 1, (100 << 16) as isize);
        self.add(p, w!("STATIC"), "80%", SS_CENTERIMAGE, 0, ID_MUSIC_VOLUME_LABEL, [FX + FW - 52.0, 388.0, 52.0, 28.0]);
        self.button(p, ID_MUTE, "桌宠总静音（语音和伴奏同时静音，也可右键「🔊 音量」或 Ctrl+滚轮快调）", BS_AUTOCHECKBOX, [X0, 420.0, W - X0 - 18.0, 24.0]);
        self.button(p, ID_PLAY, "试听", 0, [FX, 452.0, 110.0, 30.0]);
        self.add(p, w!("STATIC"), "", 0, 0, ID_PLAY_RESULT, [FX + 118.0, 452.0, FW - 118.0, 40.0]);
        self.hint(p, "没填 Key 时只能念内置的固定台词；AI 聊天回复要有 Key 才能出声。", [X0, 498.0, W - X0 - 16.0, 36.0]);
    }

    pub(super) fn fill_voice_page(&self, c: &Config) {
        set_checked(self.c(ID_TTS_ON), c.tts.enabled);
        set_checked(self.c(ID_CHAT_VOICE), c.tts.chat_voice_reply);
        combo_set(self.c(ID_SPEAK), SPEAK.iter().position(|x| x.0 == c.tts.speak).unwrap_or(0));
        set_text(self.c(ID_TTS_KEY), &c.tts.api_key);
        combo_set(self.c(ID_MODE), MODES.iter().position(|x| x.0 == c.tts.mode).unwrap_or(0));
        set_text(self.c(ID_VOICE), &c.tts.voice);
        set_text(self.c(ID_SOVITS_URL), &c.tts.sovits_url);
        set_text(self.c(ID_STYLE), &c.tts.style);
        let v = (c.tts.volume.clamp(0.0, 1.0) * 100.0).round() as isize;
        send(self.c(ID_VOLUME), TBM_SETPOS, 1, v);
        let mv = (c.tts.music_volume.clamp(0.0, 1.0) * 100.0).round() as isize;
        send(self.c(ID_MUSIC_VOLUME), TBM_SETPOS, 1, mv);
        set_checked(self.c(ID_MUTE), c.tts.muted);
        self.update_volume_label();
        self.update_tts_enable();
    }

    pub(super) fn collect_voice_page(&self, c: &mut Config) {
        c.tts.enabled = checked(self.c(ID_TTS_ON));
        c.tts.chat_voice_reply = checked(self.c(ID_CHAT_VOICE));
        c.tts.speak = SPEAK[combo_sel(self.c(ID_SPEAK)).min(2)].0.into();
        c.tts.api_key = get_text(self.c(ID_TTS_KEY)).trim().to_string();
        c.tts.mode = mode_at(combo_sel(self.c(ID_MODE))).into();
        let surl = get_text(self.c(ID_SOVITS_URL)).trim().to_string();
        c.tts.sovits_url = if surl.is_empty() { "http://127.0.0.1:9880".into() } else { surl };
        let voice = get_text(self.c(ID_VOICE)).trim().to_string();
        c.tts.voice = if voice.is_empty() { "冰糖".into() } else { voice };
        let style = get_text(self.c(ID_STYLE)).trim().to_string();
        if !style.is_empty() {
            c.tts.style = style;
        }
        c.tts.volume = send(self.c(ID_VOLUME), TBM_GETPOS, 0, 0).clamp(0, 100) as f32 / 100.0;
        c.tts.music_volume = send(self.c(ID_MUSIC_VOLUME), TBM_GETPOS, 0, 0).clamp(0, 100) as f32 / 100.0;
        c.tts.muted = checked(self.c(ID_MUTE));
    }

    pub(super) fn update_volume_label(&self) {
        let v = send(self.c(ID_VOLUME), TBM_GETPOS, 0, 0);
        set_text(self.c(ID_VOLUME_LABEL), &format!("{v}%"));
        let mv = send(self.c(ID_MUSIC_VOLUME), TBM_GETPOS, 0, 0);
        set_text(self.c(ID_MUSIC_VOLUME_LABEL), &format!("{mv}%"));
    }

    pub(super) fn preview_live_volume(&self) {
        let muted = checked(self.c(ID_MUTE));
        let v = if muted { 0.0 } else { send(self.c(ID_VOLUME), TBM_GETPOS, 0, 0).clamp(0, 100) as f32 / 100.0 };
        let mv = if muted { 0.0 } else { send(self.c(ID_MUSIC_VOLUME), TBM_GETPOS, 0, 0).clamp(0, 100) as f32 / 100.0 };
        crate::services::audio::set_volumes(v, mv);
    }

    pub(super) fn update_tts_enable(&self) {
        let on = checked(self.c(ID_TTS_ON));
        for id in [ID_CHAT_VOICE, ID_SPEAK, ID_MODE, ID_VOICE, ID_STYLE, ID_VOLUME] {
            enable(self.c(id), on);
        }
        let mode = mode_at(combo_sel(self.c(ID_MODE)));
        let sovits = mode == "sovits";
        unsafe {
            if self.page == 2 {
                let _ = ShowWindow(self.c(ID_VOICE), if sovits { SW_HIDE } else { SW_SHOW });
                let _ = ShowWindow(self.c(ID_SOVITS_URL), if sovits { SW_SHOW } else { SW_HIDE });
            }
        }
        set_text(self.c(ID_VOICE_LABEL), if sovits { "本机地址" } else { "预置音色" });
        enable(self.c(ID_SOVITS_URL), on && sovits);
        enable(self.c(ID_VOICE), on && mode == "preset");
        enable(self.c(ID_STYLE), on && (mode == "preset" || mode == "design"));
        repaint(self.hwnd);
    }
}

/// 外部（右键音量菜单、迷你音量浮窗、Ctrl+滚轮、聊天口令）改了音量时，若设置窗口开着则同步刷新其控件与基准
pub fn sync_external_volume() {
    let cfg = config::get();
    let tts = &cfg.tts;
    with(|d| {
        d.orig.tts.volume = tts.volume;
        d.orig.tts.music_volume = tts.music_volume;
        d.orig.tts.muted = tts.muted;
        send(d.c(ID_VOLUME), TBM_SETPOS, 1, tts.voice_pct() as isize);
        send(d.c(ID_MUSIC_VOLUME), TBM_SETPOS, 1, tts.music_pct() as isize);
        set_checked(d.c(ID_MUTE), tts.muted);
        d.update_volume_label();
        repaint(d.hwnd);
    });
}

pub(super) fn start_play() {
    let Some((hwnd, t, tag)) = with(|d| {
        d.play_gen = GEN.fetch_add(1, Ordering::Relaxed);
        let mut t = d.orig.tts.clone();
        t.api_key = get_text(d.c(ID_TTS_KEY)).trim().to_string();
        t.mode = mode_at(combo_sel(d.c(ID_MODE))).into();
        let surl = get_text(d.c(ID_SOVITS_URL)).trim().to_string();
        t.sovits_url = if surl.is_empty() { "http://127.0.0.1:9880".into() } else { surl };
        let v = get_text(d.c(ID_VOICE)).trim().to_string();
        t.voice = if v.is_empty() { "冰糖".into() } else { v };
        let s = get_text(d.c(ID_STYLE)).trim().to_string();
        if !s.is_empty() {
            t.style = s;
        }
        t.volume = send(d.c(ID_VOLUME), TBM_GETPOS, 0, 0).clamp(0, 100) as f32 / 100.0;
        set_text(d.c(ID_PLAY_RESULT), "正在合成…");
        RESULT_COLOR.with(|c| c.set([c.get()[0], 0]));
        enable(d.c(ID_PLAY), false);
        (d.hwnd.0 as isize, t, d.play_gen)
    }) else {
        return;
    };
    use crate::services::tts;
    // 没填 Key：哈基米声线有内置录音，直接放（试试音量）。本机 GPT-SoVITS 不要 Key，真去合成
    if !t.can_synth() {
        let (ok, text) = match tts::bundled(&t, tts::SAMPLE) {
            Some(b) => {
                crate::services::audio::play(TEST_TOKEN, crate::types::Audio(b.to_vec()), t.volume);
                (true, "♪ 放的是内置录音（没填 Key 只能念固定台词）".to_string())
            }
            None => (false, "要先填 MiMo Key 才能试听这个声线".to_string()),
        };
        post_result(hwnd, ID_PLAY_RESULT, tag, ok, text);
        return;
    }
    let spawned = std::thread::Builder::new().name("hakimi-settings-tts".into()).spawn(move || {
        let t0 = std::time::Instant::now();
        let (ok, text) = match tts::synth_test(&t, tts::SAMPLE) {
            Ok(wav) => {
                // 窗口已经关了就不再出声
                if HWND_ATOMIC.load(Ordering::Acquire) == hwnd {
                    crate::services::audio::play(TEST_TOKEN, crate::types::Audio(wav), t.volume);
                }
                (true, format!("♪ 正在播放（合成用了 {:.1} 秒）", t0.elapsed().as_secs_f32()))
            }
            Err(e) => (false, format!("✘ {e}")),
        };
        post_result(hwnd, ID_PLAY_RESULT, tag, ok, text);
    });
    if spawned.is_err() {
        post_result(hwnd, ID_PLAY_RESULT, tag, false, "✘ 开不了后台线程".into());
    }
}
