//! 设置窗口「AI 聊天」页：控件构建、回填、采集、服务商切换与测试连接。
use super::*;

impl Dlg {
    pub(super) fn build_ai_page(&mut self) {
        let p = 1;
        self.title(p, "AI 聊天");
        self.label(p, "服务商", [X0, 52.0, LW, 26.0]);
        let prov = self.combo(p, ID_PROVIDER, false, [FX, 52.0, FW, 0.0]);
        combo_fill(prov, &PRESETS.iter().map(|x| x.name).collect::<Vec<_>>());
        // 服务商说明（灰字，3 行以内）
        self.add(p, w!("STATIC"), "", 0, 0, ID_NOTE, [FX, 82.0, FW, 58.0]);
        self.label(p, "API Key", [X0, 144.0, LW, 26.0]);
        let key = self.edit(p, ID_KEY, ES_PASSWORD, [FX, 144.0, FW - 64.0, 26.0]);
        send(key, EM_LIMITTEXT, 300, 0);
        self.button(p, ID_KEY_SHOW, "显示", BS_AUTOCHECKBOX, [FX + FW - 56.0, 144.0, 58.0, 26.0]);
        self.add(p, w!("STATIC"), "如何获取 API Key？（点这里打开官网）", SS_NOTIFY, 0, ID_KEY_LINK, [FX, 174.0, FW, 22.0]);
        self.label(p, "模型", [X0, 202.0, LW, 26.0]);
        self.combo(p, ID_MODEL, true, [FX, 202.0, FW, 0.0]);
        self.label(p, "接口地址", [X0, 238.0, LW, 26.0]);
        let base = self.edit(p, ID_BASE, 0, [FX, 238.0, FW, 26.0]);
        cue(base, "留空 = 用官方地址");
        self.label(p, "代理", [X0, 274.0, LW, 26.0]);
        let proxy = self.edit(p, ID_PROXY, 0, [FX, 274.0, FW, 26.0]);
        cue(proxy, "留空 = 跟随系统代理");
        self.label(p, "怎么称呼你", [X0, 310.0, LW, 26.0]);
        let user = self.edit(p, ID_USER, 0, [FX, 310.0, FW, 26.0]);
        cue(user, "留空就叫「你」");
        self.button(p, ID_TEST, "测试连接", 0, [FX, 352.0, 110.0, 30.0]);
        self.hint(p, "不用先保存，直接试", [FX + 118.0, 352.0, FW - 118.0, 30.0]);
        self.add(p, w!("STATIC"), "", 0, 0, ID_TEST_RESULT, [FX, 390.0, FW, 64.0]);
        // 每日粮食上限（云端聊天 token + MiMo 语音字数），旁边显示今天用了多少
        self.label(p, "每日上限", [X0, 462.0, LW, 26.0]);
        let cap = self.edit(p, ID_FOOD_CAP, 0, [FX, 462.0, 90.0, 26.0]);
        cue(cap, "不限");
        self.add(p, w!("STATIC"), "", SS_CENTERIMAGE, 0, ID_USAGE, [FX + 98.0, 462.0, FW - 98.0, 26.0]);
    }

    pub(super) fn fill_ai_page(&mut self, c: &Config) {
        self.preset = detect_preset(&c.provider, &c.base_url);
        combo_set(self.c(ID_PROVIDER), self.preset);
        set_text(self.c(ID_KEY), &c.api_key);
        set_text(self.c(ID_BASE), &c.base_url);
        set_text(self.c(ID_PROXY), &c.proxy);
        set_text(self.c(ID_USER), &c.user_name);
        set_text(self.c(ID_FOOD_CAP), &cap_text(c.daily_food_cap));
        set_text(self.c(ID_USAGE), &crate::core::usage::summary(&crate::core::usage::today()));
        self.models_for_preset(&c.model);
        self.update_ai_hints();
    }

    pub(super) fn collect_ai_page(&self, c: &mut Config) -> Result<(), (u8, String)> {
        let p = &PRESETS[self.preset];
        c.provider = p.provider.into();
        c.api_key = get_text(self.c(ID_KEY)).trim().to_string();
        c.base_url = get_text(self.c(ID_BASE)).trim().to_string();
        c.model = get_text(self.c(ID_MODEL)).trim().to_string();
        c.proxy = get_text(self.c(ID_PROXY)).trim().to_string();
        c.user_name = get_text(self.c(ID_USER)).trim().to_string();
        if let Some(e) = validate_ai(self.preset, &c.base_url, &c.model) {
            return Err((0, e));
        }
        c.daily_food_cap = parse_cap(&get_text(self.c(ID_FOOD_CAP)))
            .ok_or((0, "「每日上限」填数字就行，比如 200000 或 20万；空着 = 不限".to_string()))?;
        Ok(())
    }

    /// 按当前预设填模型下拉；keep 是要保留的模型名（在列表里或是自定义的都留着）
    pub(super) fn models_for_preset(&self, keep: &str) {
        let p = &PRESETS[self.preset];
        let h = self.c(ID_MODEL);
        combo_fill(h, p.models);
        let model = if keep.trim().is_empty() { p.models.first().copied().unwrap_or("") } else { keep };
        match p.models.iter().position(|m| *m == model) {
            Some(i) => combo_set(h, i),
            None => set_text(h, model),
        }
    }

    pub(super) fn update_ai_hints(&self) {
        let p = &PRESETS[self.preset];
        let link = self.c(ID_KEY_LINK);
        unsafe {
            let _ = ShowWindow(link, if !p.key_url.is_empty() && self.page == 1 { SW_SHOW } else { SW_HIDE });
        }
        set_text(self.c(ID_NOTE), p.note);
        let local = preset_is_local(self.preset);
        set_text(link, if local { "还没装 Ollama？（点这里打开下载页）" } else { "如何获取 API Key？（点这里打开官网）" });
        cue(self.c(ID_KEY), if local { "本机模型不用填" } else { "" });
        let base = self.c(ID_BASE);
        cue(base, if p.provider == "gemini" { "留空 = 用官方地址（一般不用改）" } else { "https://…/v1" });
    }
}

pub(super) fn on_provider_changed() {
    with(|d| {
        let old = d.preset;
        let new = combo_sel(d.c(ID_PROVIDER)).min(PRESETS.len() - 1);
        if old == new {
            return;
        }
        d.preset = new;
        let base = get_text(d.c(ID_BASE));
        set_text(d.c(ID_BASE), &switch_base(old, new, &base));
        // 换了服务商：模型换成新服务商的第一个（自定义保留原来填的）
        let keep = if PRESETS[new].models.is_empty() { get_text(d.c(ID_MODEL)) } else { String::new() };
        d.models_for_preset(&keep);
        d.update_ai_hints();
        set_text(d.c(ID_TEST_RESULT), "");
    });
}

pub(super) fn start_test() {
    let Some((hwnd, params, tag)) = with(|d| {
        d.test_gen = GEN.fetch_add(1, Ordering::Relaxed);
        let p = crate::services::ai::TestParams {
            provider: PRESETS[d.preset].provider.into(),
            base_url: get_text(d.c(ID_BASE)),
            api_key: get_text(d.c(ID_KEY)),
            model: get_text(d.c(ID_MODEL)),
            proxy: get_text(d.c(ID_PROXY)),
        };
        set_text(d.c(ID_TEST_RESULT), "正在连接…");
        RESULT_COLOR.with(|c| c.set([0, c.get()[1]]));
        enable(d.c(ID_TEST), false);
        (d.hwnd.0 as isize, p, d.test_gen)
    }) else {
        return;
    };
    let spawned = std::thread::Builder::new().name("hakimi-settings-test".into()).spawn(move || {
        let mut params = params;
        let mut extra = String::new();
        // 本机 / 局域网的服务（Ollama 等）：先列出装了哪些模型；若非 Ollama 本地服务未实现 /models 但已填模型名，则直接测聊天接口
        if params.provider == "openai" && crate::core::config::is_local_url(&params.base_url) {
            match crate::services::ai::list_models(&params) {
                Ok(list) if list.is_empty() && params.model.trim().is_empty() => {
                    return post_result(hwnd, ID_TEST_RESULT, tag, false, "✘ 服务开着，但还没有模型：命令行运行 ollama pull qwen3:8b 再试".into());
                }
                Ok(list) if !list.is_empty() => {
                    let cur = params.model.trim().to_string();
                    let chosen = if list.contains(&cur) { cur } else { list[0].clone() };
                    params.model = chosen.clone();
                    let shown: Vec<&str> = list.iter().take(6).map(String::as_str).collect();
                    extra = format!("\n已装 {} 个：{}{}", list.len(), shown.join("、"), if list.len() > 6 { "…" } else { "" });
                    *FOUND_MODELS.lock().unwrap_or_else(|e| e.into_inner()) = Some((tag, list, chosen));
                }
                Ok(_) => {}
                Err(e) if params.model.trim().is_empty() => return post_result(hwnd, ID_TEST_RESULT, tag, false, format!("✘ {e}")),
                Err(_) => {}
            }
        }
        let (ok, text) = match crate::services::ai::test_connection(&params) {
            Ok((ms, reply)) => (true, format!("✔ 连接成功！用时 {:.1} 秒。她回了：{reply}{extra}", ms as f64 / 1000.0)),
            Err(e) => (false, format!("✘ {e}{extra}")),
        };
        post_result(hwnd, ID_TEST_RESULT, tag, ok, text);
    });
    if spawned.is_err() {
        post_result(hwnd, ID_TEST_RESULT, tag, false, "✘ 开不了后台线程".into());
    }
}
