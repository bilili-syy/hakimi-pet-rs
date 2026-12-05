//! 主循环定时器调度（`rearm` / `hrtimer` / 唤醒源计算）、`tick`、物理运动、爬窗口与小道具步进。
use super::*;

/// 隐藏 / 全屏 / 锁屏 / 睡眠时停掉帧定时器（首次显示前除外，确保首帧能正常绘制并展示窗口）
pub(super) fn frames_paused(s: &Plat, visible_override: Option<bool>) -> bool {
    if !s.shown_once {
        return false;
    }
    let visible = visible_override.unwrap_or_else(|| s.is_visible());
    let fs = FS_HIDDEN.with(|c| c.get()) || power::is_fullscreen_cached();
    let locked = power::is_locked_cached();
    let suspended = SUSPENDED.with(|c| c.get());
    power::should_pause_frames(visible, fs, locked, suspended)
}

/// 纯函数：计算「帧定时器暂停」时最早的唤醒时刻（只留提醒 / 番茄钟 / 备忘 / 全屏或锁屏恢复探测）
pub(super) fn paused_wakeup_due(
    now: u64,
    reminder_due: Option<u64>,
    pomo_due: Option<u64>,
    memo_due: Option<u64>,
    watch_due: Option<u64>,
    need_recovery_probe: bool,
) -> Option<u64> {
    let mut due: Option<u64> = None;
    let mut fold = |t: u64| {
        due = Some(match due {
            Some(cur) => cur.min(t),
            None => t,
        });
    };
    if let Some(t) = reminder_due { fold(t); }
    if let Some(t) = pomo_due { fold(t); }
    if let Some(t) = memo_due { fold(t); }
    if let Some(t) = watch_due { fold(t); }
    if need_recovery_probe { fold(now + 2000); }
    due
}

/// 重排唯一的定时器到最早的到期时间
pub(super) fn rearm() {
    rearm_with(None);
}

pub(super) fn rearm_with(visible_override: Option<bool>) {
    with(|s| {
        if s.quitting {
            return;
        }
        let now = now_ms();
        let paused = frames_paused(s, visible_override);
        let reminder_due = s.reminders.next_deadline();
        let pomo_due = s.pomodoro.as_ref().map(|p| {
            // 番茄钟期间至少每 15 秒醒一次，保证隐藏态下托盘 Tooltip 剩余分钟数也能准时刷新
            now + p.end.saturating_sub(pomo_now_ms()).min(15_000)
        });
        let memo_due = crate::core::memo::ms_until_next(crate::core::memo::Now::get()).map(|ms| now + ms.min(MEMO_RECHECK));
        let due = if paused {
            let suspended = SUSPENDED.with(|c| c.get());
            let locked = power::is_locked_cached();
            let fs = FS_HIDDEN.with(|c| c.get()) || power::is_fullscreen_cached();
            // 仅在「全屏自动隐藏 / 锁屏」且未进入睡眠时保留 2 秒恢复探测；手动藏起来或睡眠时完全不醒帧循环
            let need_probe = !suspended && (fs || locked);
            let watch_due = if !suspended && !locked { s.watch_next } else { None };
            paused_wakeup_due(now, reminder_due, pomo_due, memo_due, watch_due, need_probe)
        } else {
            let mut due = s.next_frame;
            if s.phys_active() {
                due = due.min(s.phys_last + PHYS_STEP);
            }
            if let Some(p) = &s.perch {
                due = due.min(p.next);
            }
            if s.cursor_poll > 0 {
                due = due.min(s.cursor_next);
            }
            if let Some(t) = s.watch_next {
                due = due.min(t);
            }
            if let Some(t) = reminder_due {
                due = due.min(t);
            }
            if let Some(t) = pomo_due {
                due = due.min(t);
            }
            if let Some(t) = memo_due {
                due = due.min(t);
            }
            Some(due)
        };
        match due {
            Some(target) => {
                let ms = target.saturating_sub(now).clamp(1, 0x7fff_ffff) as u32;
                unsafe {
                    SetTimer(Some(s.hwnd), TIMER_ID, ms, None);
                }
                hrtimer::arm(ms);
            }
            None => {
                unsafe {
                    let _ = KillTimer(Some(s.hwnd), TIMER_ID);
                }
                hrtimer::cancel();
            }
        }
    });
}

/// 两小时内要响的备忘提醒，先把语音合成进缓存（数据变了或每 10 分钟看一次）
pub(super) fn memo_prewarm() {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
    let now = crate::core::memo::Now::get().dt;
    let key = (crate::core::memo::version() << 32) | ((now.to_min() / 10) as u64 & 0xffff_ffff);
    if LAST.swap(key, Ordering::Relaxed) == key {
        return;
    }
    let soon = now.add_min(120);
    let items: Vec<_> = crate::core::memo::pending()
        .into_iter()
        .filter(|i| i.due().is_some_and(|d| d <= soon))
        .flat_map(|i| crate::behavior::memo_voices(&i.text))
        .collect();
    if !items.is_empty() {
        crate::services::tts::prewarm_now(items);
    }
}

pub(super) fn tick() {
    // 正在 pump() 里重入（如模态弹窗）：不要 1ms 重排空转，pump 结束时会统一 rearm()
    if PUMPING.with(|p| p.get()) {
        return;
    }
    let now = now_ms();
    let mut evs = Vec::new();
    let pomo_done = with(|s| {
        s.physics(now, &mut evs);
        s.check_perch(now, &mut evs);
        s.poll_cursor(now, &mut evs);
        s.timers(now, &mut evs)
    })
    .unwrap_or(false);
    if pomo_done {
        menu::refresh();
    }
    // 备忘录到点（最多每秒核对一次，避免 60~120Hz 每帧锁表；睡眠醒来/改时间会重置 MEMO_NEXT）
    if now >= MEMO_NEXT.with(|m| m.get()) {
        MEMO_NEXT.with(|m| m.set(now + 1000));
        let hits = crate::core::memo::poll(crate::core::memo::Now::get());
        if !hits.is_empty() {
            evs.push(AppEvent::Memo(crate::types::MemoEv::Due(hits)));
            menu::refresh();
        }
        memo_prewarm();
    }
    // 省电探测（藏起来/全屏程序/锁屏/电池 → 灵动效果降帧），每 2 秒一次；放在 sense 前让 sense 复用全屏探测结果
    if let Some(h) = with(|s| s.hwnd) {
        power::maybe_probe(now, h);
    }
    // 场景感知：走开/回来、打字、晃鼠标、全屏、音乐
    if let Some(h) = with(|s| s.hwnd) {
        sense::maybe_poll(now, h, &mut evs);
    }
    for e in &evs {
        if let AppEvent::Sense(crate::types::SenseEv::Fullscreen(fs)) = e {
            apply_fs_autohide(*fs);
        }
    }
    for e in evs {
        emit(e);
    }
    pump();
    // 帧（隐藏、全屏、锁屏、睡眠时跳过帧推进与绘制，省掉全部渲染与 blit 开销）
    let due = with(|s| !s.quitting && !frames_paused(s, None) && now >= s.next_frame).unwrap_or(false);
    if due {
        let mut out = Vec::new();
        let delay = with_handler(|h| h.frame(now, &mut out)).unwrap_or(200);
        apply(out);
        let scale = current_scale();
        with_handler(|h| {
            if let Some(f) = h.render(scale) {
                with(|s| s.blit(f));
            }
        });
        with(|s| {
            s.last_frame = now;
            s.next_frame = now + delay.max(1) as u64;
        });
        pump(); // apply 可能产生了事件
    }
    rearm();
}

impl Plat {
    pub(super) fn start_walk(&mut self, dir: i32, distance: f32, speed: f32) {
        let wa = self.work_area();
        let m = 20.0 * self.scale;
        let min_x = wa.left as f32 - m;
        let max_x = ((wa.right - self.w) as f32 + m).max(min_x);
        self.walk = Some(Walk { chase: false, dir: dir.signum(), speed, distance, moved: 0.0, xf: self.x as f32, min_x, max_x });
        self.perch = None;
        self.hop = None;
        self.phys_last = now_ms();
        self.phys_acc = 0;
    }

    /// 松手：带重力掉到任务栏上方
    pub(super) fn start_fall(&mut self) {
        let wa = self.work_area();
        let floor = (wa.bottom - self.h) as f32;
        let lo = wa.left as f32 - self.w as f32 / 3.0;
        let hi = (wa.right as f32 - self.w as f32 * 2.0 / 3.0).max(lo);
        let xf = (self.x as f32).clamp(lo, hi);
        self.fall = Some(Fall { vy: 0.0, xf, yf: self.y as f32, floor });
        self.phys_last = now_ms();
        self.phys_acc = 0;
    }

    pub(super) fn phys_active(&self) -> bool {
        self.walk.is_some()
            || self.fall.is_some()
            || self.hop.is_some()
            || self.toy.as_ref().is_some_and(|t| t.falling || t.kind == ToyKind::Teaser)
    }

    pub(super) fn physics(&mut self, now: u64, evs: &mut Vec<AppEvent>) {
        self.hop_step(now, evs);
        if !self.phys_active() {
            self.phys_last = now;
            self.phys_acc = 0;
            return;
        }
        self.phys_acc += now.saturating_sub(self.phys_last);
        self.phys_last = now;
        let steps = self.phys_acc / PHYS_STEP;
        self.phys_acc %= PHYS_STEP;
        // 卡太久（比如拖着菜单）不追帧，最多补 8 步
        for _ in 0..steps.min(8) {
            self.phys_step(evs);
        }
    }

    fn phys_step(&mut self, evs: &mut Vec<AppEvent>) {
        let s = self.scale;
        if let Some(f) = &mut self.fall {
            f.vy += 2.2 * s;
            f.yf += f.vy;
            let mut landed = None;
            if f.yf >= f.floor {
                f.yf = f.floor;
                landed = Some(f.vy > 25.0 * s);
            }
            let (x, y) = (f.xf.round() as i32, f.yf.round() as i32);
            if let Some(big) = landed {
                self.fall = None;
                evs.push(AppEvent::Landed { big });
            }
            self.move_to(x, y);
        }
        if let Some(w) = &mut self.walk {
            w.xf += w.dir as f32 * w.speed;
            w.moved += w.speed;
            let hit_edge = w.xf <= w.min_x || w.xf >= w.max_x;
            w.xf = w.xf.clamp(w.min_x, w.max_x);
            let x = w.xf.round() as i32;
            let done = hit_edge || w.moved >= w.distance;
            if done {
                let chase = w.chase;
                self.walk = None;
                if chase {
                    let ok = self.toy_dx().is_some_and(|dx| dx.abs() as f32 <= 60.0 * s);
                    evs.push(AppEvent::Toy(ToyEv::Reached { ok }));
                } else {
                    evs.push(AppEvent::WalkDone { hit_edge });
                }
            }
            let y = self.y;
            self.move_to(x, y);
        }
        self.toy_step(evs);
    }

    /// 提醒 / 番茄钟 / 摸鱼采样。返回番茄钟状态或剩余分钟是否变化（要刷新菜单与托盘提示）
    pub(super) fn timers(&mut self, now: u64, evs: &mut Vec<AppEvent>) -> bool {
        let mut pomo_changed = false;
        if let Some(p) = self.pomodoro
            && pomo_now_ms() >= p.end
        {
            self.pomodoro = None;
            self.last_pomo_left = None;
            POMO_END.store(0, Ordering::Relaxed);
            evs.push(AppEvent::Pomodoro(PomodoroEv::Done { minutes: p.minutes }));
            pomo_changed = true;
        } else {
            let cur_left = pomodoro_left();
            if cur_left != self.last_pomo_left {
                self.last_pomo_left = cur_left;
                pomo_changed = true;
            }
        }
        let rem_due = self.reminders.next_deadline().is_some_and(|t| now >= t);
        let watch_due = self.watch_next.is_some_and(|t| now >= t);
        if rem_due || watch_due {
            let lt = LocalTime::now();
            if rem_due {
                for k in self.reminders.poll(now, lt) {
                    evs.push(AppEvent::Remind(k));
                }
            }
            if watch_due {
                self.watch_next = Some(now + watch::STEP as u64 * 1000);
                let full = crate::core::config::get();
                let cfg = &full.moyu;
                if cfg.enabled {
                    let sample = watch::sample();
                    if let Some(ev) = self.sup.on_sample(&sample, cfg, self.pomodoro.is_some(), lt.day_key()) {
                        let (kind, level, minutes) = match &ev {
                            crate::types::MoyuEv::Nag { level, minutes, .. } => ("nag", *level, *minutes),
                            crate::types::MoyuEv::Back { minutes } => ("back", 0, *minutes),
                        };
                        crate::core::log::log(&format!(
                            "moyu {{\"type\":\"{kind}\",\"level\":{level},\"minutes\":{minutes}}}"
                        ));
                        evs.push(AppEvent::Moyu(ev));
                    }
                    MOYU_TODAY_SEC.store(self.sup.today_sec(), Ordering::Relaxed);
                }
            }
        }
        pomo_changed
    }

    pub(super) fn set_watch(&mut self, on: bool, now: u64) {
        self.watch_next = on.then_some(self.watch_next.unwrap_or(now + watch::STEP as u64 * 1000));
    }

    pub(super) fn poll_cursor(&mut self, now: u64, evs: &mut Vec<AppEvent>) {
        if self.cursor_poll == 0 || now < self.cursor_next {
            return;
        }
        self.cursor_next = now + self.cursor_poll as u64;
        if !self.is_visible() {
            return;
        }
        let mut p = POINT::default();
        if unsafe { GetCursorPos(&mut p) }.is_err() {
            return;
        }
        let rel = (p.x - self.x, p.y - self.y);
        if rel == self.last_cursor {
            return;
        }
        self.last_cursor = rel;
        evs.push(AppEvent::Cursor { x: rel.0 as f32 / self.scale, y: rel.1 as f32 / self.scale });
    }

    /// 开始跳上窗口/屏幕边；不行返回 ClimbFailed
    pub(super) fn climb(&mut self, kind: PerchKind) -> Option<AppEvent> {
        if self.fall.is_some() || self.hop.is_some() || !self.is_visible() {
            return Some(AppEvent::ClimbFailed);
        }
        let cx = self.x + self.w / 2;
        let (target, to) = match kind {
            PerchKind::WindowTop => {
                let own: Vec<HWND> = std::iter::once(self.hwnd).chain(self.toy.as_ref().map(|t| t.hwnd)).collect();
                let Some((h, r)) = perch::foreground(&own) else { return Some(AppEvent::ClimbFailed) };
                // 直接按目标窗口所在显示器取工作区，兼容副屏在主屏上方（负 Y 坐标）的情况
                let work: perch::R = work_area_of(h).into();
                let Some(to) = perch::window_perch(r, work, cx, self.w, self.h, self.scale) else {
                    return Some(AppEvent::ClimbFailed);
                };
                (Some((h, r)), to)
            }
            PerchKind::ScreenSide => (None, perch::side_perch(self.work_area().into(), cx, self.w, self.h)),
        };
        self.walk = None;
        self.perch = None;
        let (x0, y0) = (self.x as f32, self.y as f32);
        let (x1, y1) = (to.0 as f32, to.1 as f32);
        let dist = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt() / self.scale;
        let dur = (450.0 + dist * 0.6).clamp(450.0, 1300.0) as u64;
        let arc = 50.0 * self.scale + (y0 - y1).max(0.0) * 0.15;
        self.hop = Some(Hop { x0, y0, x1, y1, t0: now_ms(), dur, arc, kind, target });
        self.phys_last = now_ms();
        self.phys_acc = 0;
        None
    }

    fn hop_step(&mut self, now: u64, evs: &mut Vec<AppEvent>) {
        let Some(h) = &self.hop else { return };
        let p = (now.saturating_sub(h.t0) as f32 / h.dur as f32).min(1.0);
        let x = h.x0 + (h.x1 - h.x0) * p;
        let y = h.y0 + (h.y1 - h.y0) * p - h.arc * 4.0 * p * (1.0 - p);
        let (kind, target) = (h.kind, h.target);
        self.move_to(x.round() as i32, y.round() as i32);
        if p >= 1.0 {
            self.hop = None;
            if let Some((hwnd, rect)) = target {
                // 跳的途中窗口没了/挪了：直接掉下去
                if !perch::usable(hwnd) || perch::frame_rect(hwnd).is_none_or(|r| perch::moved(r, rect)) {
                    self.start_fall();
                    evs.push(AppEvent::PerchLost);
                    return;
                }
                self.perch = Some(Perch { hwnd, rect, next: now + PERCH_CHECK });
            }
            evs.push(AppEvent::Perched(kind));
        }
    }

    /// 坐着的窗口还在不在原地；不在了就掉下去
    pub(super) fn check_perch(&mut self, now: u64, evs: &mut Vec<AppEvent>) {
        let Some(p) = &mut self.perch else { return };
        if now < p.next {
            return;
        }
        p.next = now + PERCH_CHECK;
        let ok = perch::usable(p.hwnd) && perch::frame_rect(p.hwnd).is_some_and(|r| !perch::moved(r, p.rect));
        if !ok {
            self.perch = None;
            self.start_fall();
            evs.push(AppEvent::PerchLost);
        }
    }

    /// 道具中心相对她身体中线（物理像素）
    fn toy_dx(&self) -> Option<i32> {
        let t = self.toy.as_ref()?;
        Some(t.center().0 - (self.x + self.w / 2))
    }

    fn toy_floor(&self, t: &toy::Toy) -> i32 {
        let wa = work_area_at(POINT { x: t.x + t.size / 2, y: t.y + t.size / 2 }, MONITOR_DEFAULTTONEAREST);
        // 小鱼干画在 64 格子中间偏下，底下留了一截透明
        wa.bottom - t.size + (16.0 * self.scale) as i32
    }

    pub(super) fn toy_cmd(&mut self, cmd: ToyCmd) -> Option<AppEvent> {
        match cmd {
            ToyCmd::Spawn { kind, side, offset } => {
                self.toy = None;
                let size = (crate::render::toy::TOY * self.scale).round() as i32;
                let (x, y) = if kind == ToyKind::Teaser {
                    let mut p = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut p);
                    }
                    self.teaser_pos(p.x, p.y)
                } else {
                    let wa = self.work_area();
                    let cx = self.x + self.w / 2;
                    let off = (offset * self.scale) as i32;
                    let mut x = cx + side.signum() * off - size / 2;
                    if x < wa.left || x + size > wa.right {
                        x = cx - side.signum() * off - size / 2;
                    }
                    (x.clamp(wa.left, (wa.right - size).max(wa.left)), (self.y + (67.0 * self.scale) as i32).max(wa.top))
                };
                let mut t = toy::Toy::create(kind, x, y, self.scale)?;
                t.falling = kind != ToyKind::Teaser;
                self.toy = Some(t);
                self.phys_last = now_ms();
                self.phys_acc = 0;
                None
            }
            ToyCmd::Fall => {
                if let Some(t) = &mut self.toy {
                    t.falling = true;
                    t.vy = 0.0;
                    self.phys_last = now_ms();
                }
                None
            }
            ToyCmd::Chase { speed } => {
                let dx = self.toy_dx()?;
                let reach = (40.0 * self.scale) as i32;
                if dx.abs() <= reach {
                    return Some(AppEvent::Toy(ToyEv::Reached { ok: true }));
                }
                self.start_walk(dx.signum(), (dx.abs() - reach / 2) as f32, speed);
                if let Some(w) = &mut self.walk {
                    w.chase = true;
                }
                None
            }
            ToyCmd::Remove => {
                self.toy = None;
                None
            }
        }
    }

    /// 逗猫棒窗口位置：毛球对准光标
    fn teaser_pos(&self, cx: i32, cy: i32) -> (i32, i32) {
        let (tx, ty) = crate::render::toy::TEASER_TIP;
        (cx - (tx * self.scale) as i32, cy - (ty * self.scale) as i32)
    }

    fn toy_step(&mut self, evs: &mut Vec<AppEvent>) {
        let Some(kind) = self.toy.as_ref().map(|t| t.kind) else { return };
        if kind == ToyKind::Teaser {
            let mut p = POINT::default();
            if unsafe { GetCursorPos(&mut p) }.is_ok() {
                let (x, y) = self.teaser_pos(p.x, p.y);
                if let Some(t) = &mut self.toy {
                    t.move_to(x, y);
                }
            }
            return;
        }
        let floor = match &self.toy {
            Some(t) if t.falling && !t.dragging => self.toy_floor(t),
            _ => return,
        };
        let s = self.scale;
        let pet_cx = self.x + self.w / 2;
        let Some(t) = &mut self.toy else { return };
        t.vy += 1.6 * s;
        let mut y = t.y as f32 + t.vy;
        if y >= floor as f32 {
            y = floor as f32;
            t.falling = false;
            t.vy = 0.0;
            evs.push(AppEvent::Toy(ToyEv::Landed { dx: (t.center().0 - pet_cx) as f32 / s }));
        }
        let x = t.x;
        t.move_to(x, y.round() as i32);
    }
}
