//! 设置窗口「备忘录」页：列表、表单、增删改（直接写 memo.json）
use super::*;

impl Dlg {
    pub(super) fn memo_build(&mut self) {
        let p = 4;
        self.title(p, "备忘录");
        self.hint(p, "改动马上生效（双击条目=完成，按 Del=删除）。聊天里说「提醒我…」也能加。", [X0, 44.0, W - X0 - 16.0, 20.0]);
        let mw = W - X0 - 16.0;
        let list = self.add(p, w!("LISTBOX"), "", WS_TABSTOP | WS_VSCROLL | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT, 0, ID_MEMO_LIST, [X0 + 6.0, 72.0, mw - 10.0, 164.0]);
        self.frames.push(([X0, 68.0, mw, 172.0], list, p));
        self.label(p, "内容", [X0, 252.0, LW, 26.0]);
        let t = self.edit(p, ID_MEMO_TEXT, 0, [FX, 252.0, FW, 26.0]);
        send(t, EM_LIMITTEXT, 200, 0);
        cue(t, "比如：喝水、开会、给妈妈打电话");
        self.label(p, "日期", [X0, 288.0, LW, 26.0]);
        let d = self.edit(p, ID_MEMO_DATE, 0, [FX, 288.0, 120.0, 26.0]);
        cue(d, "今天 / 11-21");
        self.label(p, "时间", [FX + 132.0, 288.0, 40.0, 26.0]);
        let tm = self.edit(p, ID_MEMO_TIME, 0, [FX + 172.0, 288.0, FW - 172.0, 26.0]);
        cue(tm, "18:00");
        self.label(p, "重复", [X0, 324.0, LW, 26.0]);
        let rp = self.combo(p, ID_MEMO_REPEAT, false, [FX, 324.0, 120.0, 0.0]);
        combo_fill(rp, &REPEATS.map(|x| x.1));
        combo_set(rp, 0);
        self.hint(p, "时间空着 = 不提醒", [FX + 132.0, 328.0, FW - 132.0, 22.0]);
        let bw = (mw - 30.0) / 4.0;
        for (i, (id, s)) in [(ID_MEMO_NEW, "新建"), (ID_MEMO_SAVE, "添加这条"), (ID_MEMO_DONE, "完成"), (ID_MEMO_DEL, "删除")].into_iter().enumerate() {
            self.button(p, id, s, 0, [X0 + i as f32 * (bw + 10.0), 366.0, bw, 30.0]);
        }
        self.button(p, ID_MEMO_CLEAR, "清空已完成", 0, [X0, 406.0, 110.0, 30.0]);
        self.add(p, w!("STATIC"), "", 0, 0, ID_MEMO_MSG, [X0 + 118.0, 408.0, mw - 118.0, 42.0]);
    }

    pub(super) fn memo_refresh(&mut self) {
        use crate::core::memo as store;
        self.memo_ver = store::version();
        let today = store::Now::get().dt;
        let ringing = store::ringing();
        let items = store::pending();
        let list = self.c(ID_MEMO_LIST);
        send(list, LB_RESETCONTENT, 0, 0);
        self.memo_ids.clear();
        for it in &items {
            let bell = if ringing.contains(&it.id) { "⏰ " } else { "" };
            let w = wide(&format!("{bell}{}　　{}", it.when_label(today), it.text));
            send(list, LB_ADDSTRING, 0, w.as_ptr() as isize);
            self.memo_ids.push(it.id);
        }
        if items.is_empty() {
            let w = wide("（还没有待办：在下面写一条，点「添加这条」）");
            send(list, LB_ADDSTRING, 0, w.as_ptr() as isize);
        }
        match self.memo_sel.and_then(|id| self.memo_ids.iter().position(|x| *x == id)) {
            Some(i) => {
                send(list, LB_SETCURSEL, i, 0);
            }
            None => {
                self.memo_sel = None;
                send(list, LB_SETCURSEL, usize::MAX, 0);
            }
        }
        self.memo_buttons();
    }

    pub(super) fn memo_buttons(&self) {
        let sel = self.memo_sel.is_some();
        enable(self.c(ID_MEMO_DONE), sel);
        enable(self.c(ID_MEMO_DEL), sel);
        set_text(self.c(ID_MEMO_SAVE), if sel { "保存修改" } else { "添加这条" });
        repaint(self.c(ID_MEMO_SAVE));
    }

    pub(super) fn memo_msg(&self, s: &str) {
        MEMO_MSG_ERR.with(|c| c.set(s.starts_with("⚠️")));
        set_text(self.c(ID_MEMO_MSG), s);
        repaint(self.c(ID_MEMO_MSG));
    }

    /// 改日期/时间/重复下拉框时：底下即时预告什么时候会叫你
    pub(super) fn memo_preview_when(&self) {
        use crate::core::memo as store;
        let d = get_text(self.c(ID_MEMO_DATE));
        let t = get_text(self.c(ID_MEMO_TIME));
        let repeat = REPEATS[combo_sel(self.c(ID_MEMO_REPEAT)).min(REPEATS.len() - 1)].0;
        if d.trim().is_empty() && t.trim().is_empty() && repeat == Repeat::None {
            if !get_text(self.c(ID_MEMO_TEXT)).trim().is_empty() {
                self.memo_msg("📝 时间留空 = 随手记（不会响铃）");
            } else {
                self.memo_msg("");
            }
            return;
        }
        let now = store::Now::get().dt;
        match parse_when(&d, &t, repeat, now) {
            Ok(Some(dt)) => {
                let sample = store::Item {
                    id: 0,
                    text: String::new(),
                    time: Some(dt.fmt()),
                    repeat,
                    done: false,
                    created: String::new(),
                    snooze: None,
                    fired: false,
                    extra: Default::default(),
                };
                self.memo_msg(&format!("⏰ 将在 {} 提醒你", sample.when_label(now)));
            }
            Ok(None) => self.memo_msg("📝 时间留空 = 随手记（不会响铃）"),
            Err(e) => self.memo_msg(&format!("⚠️ {e}")),
        }
    }

    /// 点列表里一条：填进下面的表单（列表为空时点占位提示行不清空用户正在填的草稿）
    pub(super) fn memo_pick(&mut self) {
        if self.memo_ids.is_empty() {
            send(self.c(ID_MEMO_LIST), LB_SETCURSEL, usize::MAX, 0);
            return;
        }
        let i = send(self.c(ID_MEMO_LIST), LB_GETCURSEL, 0, 0);
        let Some(&id) = usize::try_from(i).ok().and_then(|i| self.memo_ids.get(i)) else { return self.memo_clear_form() };
        let Some(it) = crate::core::memo::get(id) else { return };
        self.memo_sel = Some(id);
        set_text(self.c(ID_MEMO_TEXT), &it.text);
        let (d, t) = match it.time_dt() {
            Some(t) => (format!("{:04}-{:02}-{:02}", t.y, t.mo, t.d), format!("{:02}:{:02}", t.h, t.mi)),
            None => (String::new(), String::new()),
        };
        set_text(self.c(ID_MEMO_DATE), &d);
        set_text(self.c(ID_MEMO_TIME), &t);
        combo_set(self.c(ID_MEMO_REPEAT), REPEATS.iter().position(|r| r.0 == it.repeat).unwrap_or(0));
        self.memo_msg("");
        self.memo_buttons();
    }

    pub(super) fn memo_clear_form(&mut self) {
        self.memo_sel = None;
        send(self.c(ID_MEMO_LIST), LB_SETCURSEL, usize::MAX, 0);
        for id in [ID_MEMO_TEXT, ID_MEMO_DATE, ID_MEMO_TIME] {
            set_text(self.c(id), "");
        }
        combo_set(self.c(ID_MEMO_REPEAT), 0);
        self.memo_buttons();
    }

    /// 「添加这条」/「保存修改」
    pub(super) fn memo_save(&mut self) -> Result<(), String> {
        use crate::core::memo as store;
        let text = get_text(self.c(ID_MEMO_TEXT)).trim().to_string();
        if text.is_empty() {
            return Err("先写上要提醒什么喵".into());
        }
        let repeat = REPEATS[combo_sel(self.c(ID_MEMO_REPEAT)).min(REPEATS.len() - 1)].0;
        let now = store::Now::get().dt;
        let when = parse_when(&get_text(self.c(ID_MEMO_DATE)), &get_text(self.c(ID_MEMO_TIME)), repeat, now)?;
        let (id, verb) = match self.memo_sel {
            Some(id) if store::update(id, &text, when, repeat) => (id, "改好了"),
            _ => (store::add(&text, when, repeat).id, "记下啦"),
        };
        let label = store::get(id).map(|i| i.when_label(now)).unwrap_or_default();
        if verb == "记下啦" {
            self.memo_clear_form();
        }
        self.memo_refresh();
        self.memo_msg(&if when.is_some() { format!("✔ {verb}，{label} 叫你") } else { format!("✔ {verb}（随手记，不提醒）") });
        Ok(())
    }

}

pub(super) fn memo_save_ui(hwnd: HWND) {
    if let Some(Err(e)) = with(|d| d.memo_save()) {
        msgbox(hwnd, &e, MB_OK | MB_ICONWARNING);
    }
}

pub(super) fn memo_done_selected(hwnd: HWND) {
    if let Some(Some(id)) = with(|d| d.memo_sel) {
        // 走菜单同一条路：她会说一句「划掉啦」；50ms 后立刻刷新列表免得等 1 秒
        menu(&format!("memo:done:{id}"));
        with(|d| {
            d.memo_clear_form();
            d.memo_msg("✔ 划掉啦");
        });
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(hwnd), 2, 50, None);
        }
    }
}

pub(super) fn memo_del_selected(hwnd: HWND) {
    if let Some(Some(id)) = with(|d| d.memo_sel)
        && msgbox(hwnd, "删掉这条备忘吗？", MB_YESNO | MB_ICONQUESTION) == IDYES.0
    {
        menu(&format!("memo:del:{id}"));
        with(|d| {
            d.memo_clear_form();
            d.memo_msg("已删除");
        });
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(hwnd), 2, 50, None);
        }
    }
}

