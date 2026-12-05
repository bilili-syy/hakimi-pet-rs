//! 设置窗口「常规」页：控件构建、回填、采集、看屏吐槽、编码助手接入、旧版残留清理与检查更新。
use super::*;

pub(super) const ROAST_ON: &str = "看屏吐槽（先确认不存盘）";
const ROAST_CONFLICT: &str = "看屏吐槽（⚠️ 热键被占用，请换键）";
const ROAST_NO: &str = "看屏吐槽（当前模型不能看图）";

/// 查到过新版本（按钮变成「去下载」）
pub(super) static UPDATE_FOUND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl Dlg {
    pub(super) fn build_general_page(&mut self) {
        let p = 3;
        self.title(p, "常规");
        self.button(p, ID_AUTOSTART, "开机自动启动", BS_AUTOCHECKBOX, [X0, 50.0, 130.0, 24.0]);
        self.button(p, ID_FS_HIDE, "全屏（游戏/视频）时自动隐藏", BS_AUTOCHECKBOX, [X0 + 140.0, 50.0, W - (X0 + 140.0) - 18.0, 24.0]);
        self.label(p, "哈基米大小", [X0, 82.0, LW, 26.0]);
        let sc = self.combo(p, ID_SCALE, false, [FX, 82.0, 170.0, 0.0]);
        combo_fill(sc, &SCALES.map(|x| x.1));
        self.label(p, "帧率", [FX + 184.0, 82.0, 36.0, 26.0]);
        let fps = self.combo(p, ID_FPS, false, [FX + 222.0, 82.0, FW - 222.0, 0.0]);
        combo_fill(fps, &FPS.map(|x| x.1));
        self.label(p, "天气城市", [X0, 118.0, LW, 26.0]);
        let city = self.edit(p, ID_CITY, 0, [FX, 118.0, 170.0, 26.0]);
        cue(city, "留空 = 自动定位");
        self.label(p, "主人生日", [FX + 184.0, 118.0, 64.0, 26.0]);
        let bd = self.edit(p, ID_BIRTHDAY, 0, [FX + 250.0, 118.0, FW - 250.0, 26.0]);
        cue(bd, "如 4-3");
        self.button(p, ID_MOYU, "摸鱼监督（看视频/刷社交太久会来催你）", BS_AUTOCHECKBOX, [X0, 156.0, 360.0, 24.0]);
        self.label(p, "连续摸鱼", [X0 + 18.0, 186.0, 70.0, 26.0]);
        self.edit(p, ID_MOYU_MIN, ES_NUMBER, [X0 + 88.0, 186.0, 46.0, 26.0]);
        self.label(p, "分钟就催，番茄钟里", [X0 + 140.0, 186.0, 132.0, 26.0]);
        self.edit(p, ID_MOYU_POMO, ES_NUMBER, [X0 + 274.0, 186.0, 46.0, 26.0]);
        self.label(p, "分钟", [X0 + 326.0, 186.0, 40.0, 26.0]);
        self.label(p, "喝水提醒：每", [X0, 226.0, 88.0, 26.0]);
        self.edit(p, ID_WATER, ES_NUMBER, [X0 + 88.0, 226.0, 46.0, 26.0]);
        self.label(p, "分钟　起身提醒：每", [X0 + 140.0, 226.0, 132.0, 26.0]);
        self.edit(p, ID_STAND, ES_NUMBER, [X0 + 274.0, 226.0, 46.0, 26.0]);
        self.label(p, "分钟", [X0 + 326.0, 226.0, 40.0, 26.0]);
        self.label(p, "下班提醒", [X0, 262.0, 88.0, 26.0]);
        let off = self.edit(p, ID_OFFWORK, 0, [X0 + 88.0, 262.0, 70.0, 26.0]);
        cue(off, "18:00");
        self.hint(p, "填 0 或留空 = 不提醒。番茄钟在右键「🧰 工具」里开。", [X0 + 166.0, 262.0, W - X0 - 182.0, 40.0]);
        self.button(p, ID_DATADIR, "打开数据文件夹", 0, [X0, 318.0, 122.0, 30.0]);
        self.button(p, ID_FORGET, "清空聊天记录", 0, [X0 + 130.0, 318.0, 122.0, 30.0]);
        self.button(p, ID_CLEAN_LEGACY, "清理旧版残留", 0, [X0 + 260.0, 318.0, 124.0, 30.0]);
        self.button(p, ID_RAWFILE, "编辑设置文件（高级）", 0, [X0, 356.0, 186.0, 30.0]);
        self.button(p, ID_RELOAD, "重新读取设置文件", 0, [X0 + 198.0, 356.0, 186.0, 30.0]);
        self.hint(p, "高级：摸鱼关键词、进程名等在设置文件里改，改完点「重新读取设置文件」。", [X0, 394.0, W - X0 - 16.0, 40.0]);
        self.button(p, ID_UPDATE, "检查更新", 0, [X0, 438.0, 170.0, 30.0]);
        self.add(p, w!("STATIC"), &format!("当前版本 v{}", crate::services::update::CURRENT), SS_CENTERIMAGE, 0, ID_UPDATE_RESULT, [X0 + 182.0, 438.0, W - X0 - 198.0, 30.0]);
        // 看屏吐槽（默认关）：模型不能看图时灰掉；右侧可改全局热键或设为关闭
        self.button(p, ID_ROAST, ROAST_ON, BS_AUTOCHECKBOX, [X0, 474.0, 206.0, 24.0]);
        self.label(p, "热键", [X0 + 210.0, 474.0, 32.0, 24.0]);
        let rhk = self.combo(p, ID_ROAST_HOTKEY, true, [X0 + 244.0, 474.0, W - (X0 + 244.0) - 16.0, 0.0]);
        combo_fill(rhk, &super::super::roast::HOTKEY_PRESETS.map(|x| x.1));
        // 一键接入编码助手（Claude Code / Codex 通知回调，立即写配置并备份，随时可撤销）
        self.button(p, ID_CODING_HOOK, "接入编码助手", 0, [X0, 504.0, 146.0, 30.0]);
        self.add(p, w!("STATIC"), "", 0, 0, ID_CODING_STATUS, [X0 + 156.0, 504.0, W - X0 - 172.0, 32.0]);
        self.button(
            p,
            ID_STREAM_PRIVACY,
            "录屏/直播隐私保护（检测到 OBS / 直播姬时暂缓主动提起私人记忆与生日）",
            BS_AUTOCHECKBOX,
            [X0, 538.0, W - X0 - 16.0, 24.0],
        );
    }

    pub(super) fn fill_general_page(&self, c: &Config, autostart: bool) {
        set_checked(self.c(ID_AUTOSTART), autostart);
        set_checked(self.c(ID_FS_HIDE), c.fullscreen_hide);
        set_checked(self.c(ID_ROAST), c.screen_roast);
        let hk_box = self.c(ID_ROAST_HOTKEY);
        let norm_hk = super::super::roast::normalize_hotkey(&c.roast_hotkey)
            .unwrap_or_else(|| c.roast_hotkey.trim().to_string());
        match super::super::roast::HOTKEY_PRESETS.iter().position(|x| x.0 == norm_hk) {
            Some(i) => combo_set(hk_box, i),
            None => set_text(hk_box, &norm_hk),
        }
        set_checked(self.c(ID_STREAM_PRIVACY), c.stream_privacy);
        self.update_roast();
        self.update_coding_hooks(None);
        if let Some(info) = crate::services::update::cached_newer() {
            UPDATE_FOUND.store(true, Ordering::Relaxed);
            set_text(self.c(ID_UPDATE), "去下载新版本");
            set_text(self.c(ID_UPDATE_RESULT), &format!("有新版本 {}！点按钮去下载", info.tag));
        } else {
            UPDATE_FOUND.store(false, Ordering::Relaxed);
            set_text(self.c(ID_UPDATE), "检查更新");
            set_text(self.c(ID_UPDATE_RESULT), &format!("当前版本 v{}", crate::services::update::CURRENT));
        }
        combo_set(self.c(ID_SCALE), nearest_scale(c.scale));
        combo_set(self.c(ID_FPS), FPS.iter().position(|x| x.0 == crate::core::config::clamp_fps(c.fps)).unwrap_or(1));
        set_text(self.c(ID_CITY), &c.weather_city);
        set_text(self.c(ID_BIRTHDAY), &c.birthday);
        set_checked(self.c(ID_MOYU), c.moyu.enabled);
        set_text(self.c(ID_MOYU_MIN), &c.moyu.minutes.to_string());
        set_text(self.c(ID_MOYU_POMO), &c.moyu.pomodoro_minutes.to_string());
        set_text(self.c(ID_WATER), &c.reminders.water.to_string());
        set_text(self.c(ID_STAND), &c.reminders.stand_up.to_string());
        set_text(self.c(ID_OFFWORK), &c.reminders.off_work);
        self.update_moyu_enable();
    }

    pub(super) fn collect_general_page(&self, c: &mut Config) -> Result<bool, (u8, String)> {
        let autostart = checked(self.c(ID_AUTOSTART));
        c.fullscreen_hide = checked(self.c(ID_FS_HIDE));
        c.screen_roast = checked(self.c(ID_ROAST));
        c.roast_hotkey = super::super::roast::normalize_hotkey(&get_text(self.c(ID_ROAST_HOTKEY)))
            .ok_or((2, "「看屏吐槽热键」格式不对，请选预设或填如 Ctrl+Alt+R（留空 = 关闭热键）".to_string()))?;
        c.stream_privacy = checked(self.c(ID_STREAM_PRIVACY));
        c.scale = SCALES[combo_sel(self.c(ID_SCALE)).min(SCALES.len() - 1)].0;
        c.fps = FPS[combo_sel(self.c(ID_FPS)).min(FPS.len() - 1)].0;
        c.weather_city = get_text(self.c(ID_CITY)).trim().to_string();
        let bd = get_text(self.c(ID_BIRTHDAY));
        c.birthday = crate::behavior::norm_birthday(&bd).unwrap_or_default();
        c.moyu.enabled = checked(self.c(ID_MOYU));
        let num = |id: i32, name: &str, max: u32| -> Result<u32, (u8, String)> {
            parse_minutes(&get_text(self.c(id)), max).ok_or((2, format!("「{name}」要填 0~{max} 的整数")))
        };
        c.moyu.minutes = num(ID_MOYU_MIN, "连续摸鱼分钟", 600)?.max(1);
        c.moyu.pomodoro_minutes = num(ID_MOYU_POMO, "番茄钟里催的分钟", 600)?.max(1);
        c.reminders.water = num(ID_WATER, "喝水提醒", 1440)?;
        c.reminders.stand_up = num(ID_STAND, "起身提醒", 1440)?;
        c.reminders.off_work = parse_clock(&get_text(self.c(ID_OFFWORK)))
            .ok_or((2, "「下班提醒」要填 18:00 这样的时间，留空 = 不提醒".to_string()))?;
        Ok(autostart)
    }

    /// 看屏吐槽勾选框：不再按模型名白名单硬禁（新模型如 deepseek-v4 或中转别名都能看图）；只排除明确的语音/向量专用模型
    pub(super) fn update_roast(&self) {
        let model = get_text(self.c(ID_MODEL));
        let ok = model.trim().is_empty() || crate::services::ai::vision_ok(PRESETS[self.preset].provider, model.trim());
        let h = self.c(ID_ROAST);
        let hk_h = self.c(ID_ROAST_HOTKEY);
        enable(h, ok);
        enable(hk_h, ok && checked(h));
        let text = if !ok {
            ROAST_NO
        } else if checked(h) && super::super::roast::hotkey_conflict() {
            ROAST_CONFLICT
        } else {
            ROAST_ON
        };
        set_text(h, text);
    }

    pub(super) fn update_coding_hooks(&self, err: Option<&str>) {
        let st = crate::services::coding_hooks::status();
        let installed = st.any_installed();
        set_text(self.c(ID_CODING_HOOK), if installed { "撤销编码助手接入" } else { "接入编码助手" });
        match err {
            Some(e) => {
                CODING_STATUS_COLOR.with(|c| c.set(-1));
                set_text(self.c(ID_CODING_STATUS), &format!("⚠️ {e}"));
            }
            None => {
                CODING_STATUS_COLOR.with(|c| c.set(if installed { 1 } else { 0 }));
                set_text(self.c(ID_CODING_STATUS), &st.summary_text());
            }
        }
        repaint(self.c(ID_CODING_HOOK));
        repaint(self.c(ID_CODING_STATUS));
    }

    pub(super) fn update_moyu_enable(&self) {
        let on = checked(self.c(ID_MOYU));
        enable(self.c(ID_MOYU_MIN), on);
        enable(self.c(ID_MOYU_POMO), on);
        repaint(self.hwnd);
    }
}

pub(super) fn on_clean_legacy(hwnd: HWND) {
    let scan = crate::core::legacy_cleanup::scan();
    if scan.items.is_empty() {
        msgbox(hwnd, "数据文件夹里没有检测到旧版 Electron 残留，已经很干净啦！", MB_OK);
        return;
    }
    let mb = scan.total_bytes as f64 / (1024.0 * 1024.0);
    let prompt = format!(
        "检测到 {} 项旧版 Electron 浏览器残留（约 {:.2} MB）：\n{}\n\n仅清理上述白名单缓存，绝不会触碰设置、存档、聊天记录、备忘录、记忆、语音缓存和角色包。\n确定清理吗？",
        scan.items.len(),
        mb,
        scan.items.join("、")
    );
    if msgbox(hwnd, &prompt, MB_YESNO | MB_ICONQUESTION) == IDYES.0 {
        let res = crate::core::legacy_cleanup::clean();
        let freed_mb = res.freed_bytes as f64 / (1024.0 * 1024.0);
        let done = if res.failed.is_empty() {
            format!("已清理 {} 项旧版残留，释放约 {:.2} MB 空间～", res.removed, freed_mb)
        } else {
            format!(
                "已清理 {} 项（约 {:.2} MB），另有 {} 项被占用暂未删除：{}",
                res.removed,
                freed_mb,
                res.failed.len(),
                res.failed.join("、")
            )
        };
        msgbox(hwnd, &done, MB_OK);
    }
}

pub(super) fn start_update(hwnd: HWND) {
    // 已经查到新版本：再点一次就打开下载页
    if UPDATE_FOUND.load(Ordering::Relaxed) {
        let url = crate::services::update::cached_newer()
            .map(|r| r.url)
            .unwrap_or_else(|| crate::services::update::RELEASES_URL.to_string());
        super::super::sys::open_url(&url);
        return;
    }
    let Some(tag) = with(|d| {
        d.update_gen = GEN.fetch_add(1, Ordering::Relaxed);
        set_text(d.c(ID_UPDATE_RESULT), "正在检查…");
        enable(d.c(ID_UPDATE), false);
        d.update_gen
    }) else {
        return;
    };
    let h = hwnd.0 as isize;
    let spawned = std::thread::Builder::new().name("hakimi-update".into()).spawn(move || {
        let cur = crate::services::update::CURRENT;
        let (ok, text) = match crate::services::update::check_info() {
            Ok(chk) if chk.newer => {
                UPDATE_FOUND.store(true, Ordering::Relaxed);
                (true, format!("有新版本 {}！再点一次去下载", chk.info.tag))
            }
            Ok(_) => (true, format!("v{cur} 已经是最新版")),
            Err(e) => (false, format!("✘ {e}")),
        };
        post_result(h, ID_UPDATE_RESULT, tag, ok, text);
    });
    if spawned.is_err() {
        post_result(h, ID_UPDATE_RESULT, tag, false, "✘ 开不了后台线程".into());
    }
}
