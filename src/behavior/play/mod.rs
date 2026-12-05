//! 新互动（不在原版里）：眼睛跟光标、滚轮撸猫、扔小鱼干、爬窗口、时间/天气反应、签到、逗猫棒小游戏。
//! 纯逻辑（WheelPet / Game / greeting_slot / is_feed_drop）放在 `logic.rs`，方便单测；
//! 和状态机打交道的部分是 `impl Behavior`，由 mod.rs 里的几个钩子调用。
mod logic;
#[cfg(test)]
mod tests;

#[allow(unused_imports)]
pub use logic::*;

use super::fx::FxKind;
use super::{Behavior, Shot, St, StateAct, pick, rand};
use crate::core::stats::{Act, ActResult, MoodLevel};
use crate::types::{PerchKind, ToyCmd, ToyEv, ToyKind, Weather, WeatherKind, WinCmd};

// ---------------------------------------------------------------- 状态机钩子
impl Behavior {
    fn today(&self) -> String { self.play.fake_today.clone().unwrap_or_else(today_string) }
    fn hm(&self) -> (u16, u16) { self.play.fake_hm.unwrap_or_else(local_hm) }

    /// 能不能被小事打扰（打招呼/天气）
    fn free_for_chatter(&self) -> bool {
        !self.chatting && !self.waiting && self.play.game.is_none() && !self.memo_ringing()
            && matches!(self.state, St::Idle | St::Sit | St::Walk)
    }

    /// 能不能看光标
    fn gaze_ok(&self) -> bool {
        !self.dragging && matches!(
            self.state,
            St::Idle | St::Sit | St::Hungry | St::Stare | St::Happy | St::Shy | St::Love | St::Think
            | St::Wink | St::Drool | St::Sweat | St::Cheer | St::Sleepy
        )
    }

    /// 每次事件/帧之后：光标轮询开关、眼神跟随
    pub(super) fn sync_play(&mut self) {
        let now = self.now;
        let want = if self.play.game.is_some() {
            33
        } else if self.gaze_ok() {
            match self.play.cursor {
                Some((x, y, _)) if ((x - 120.0).powi(2) + (y - 150.0).powi(2)).sqrt() < 600.0 => 100,
                _ => 250,
            }
        } else {
            0
        };
        if want != self.play.poll_sent {
            self.play.poll_sent = want;
            self.cmds.push(WinCmd::CursorPoll(want));
        }
        let target = match self.play.cursor {
            Some((x, y, _)) if self.gaze_ok() && self.play.game.is_none() => gaze(x - 120.0, y - 150.0),
            _ => (0.0, 0.0),
        };
        self.play.set_lean(target, now);
    }

    pub(super) fn play_animating(&self) -> bool {
        self.play.lean_moving(self.now) || self.play.game.is_some()
    }

    /// 光标位置（平台轮询 or 鼠标在她身上移动）
    pub(super) fn on_cursor(&mut self, x: f32, y: f32) {
        let now = self.now;
        let moved = self.play.cursor.is_none_or(|(lx, ly, _)| (lx - x).abs() > 3.0 || (ly - y).abs() > 3.0);
        if moved { self.play.cursor_moved = now; }
        self.play.cursor = Some((x, y, now));
        if self.down.is_none() {
            self.bubble_hover = self.zone(x, y) == super::Zone::Bubble;
        }
        if self.play.game.is_some() { return self.game_cursor(x, y); }
        // 偶尔偷看：光标停在附近 2.5 秒以上
        let near = ((x - 120.0).powi(2) + (y - 150.0).powi(2)).sqrt() < 260.0;
        if near
            && self.state == St::Idle
            && self.face == crate::types::Face::Idle
            && now.saturating_sub(self.play.cursor_moved) > 2500
            && now >= self.play.next_glance
            && self.play.glance_until.is_none()
        {
            self.show(crate::types::Face::Stare);
            self.play.glance_until = Some(now + 1600);
            self.play.next_glance = now + rand(15_000.0, 40_000.0) as u64;
            if fastrand::f64() < 0.3 && !self.bubble_fade.on {
                self.say_opts(&pick(GOOD_GAZE), 1800, false, crate::types::SpeakKind::Line);
            }
        }
    }

    pub(super) fn on_play_timer(&mut self) {
        let now = self.now;
        if self.play.glance_until.is_some_and(|t| t <= now) {
            self.play.glance_until = None;
            if self.face == crate::types::Face::Stare && self.state == St::Idle { self.show(crate::types::Face::Idle); }
        }
        if self.play.checkin_at.is_some_and(|t| t <= now) {
            self.play.checkin_at = None;
            self.do_checkin(false);
        }
        if self.play.game.as_ref().is_some_and(|g| g.end <= now) { self.end_game(); }
        if self.play.food.as_ref().is_some_and(|f| f.expire <= now) {
            let held = self.play.food.as_ref().is_some_and(|f| f.phase == FoodPhase::Held);
            if held {
                if let Some(f) = &mut self.play.food { f.expire = now + 30_000; }
            } else {
                self.play.food = None;
                self.cmds.push(WinCmd::Toy(ToyCmd::Remove));
                if self.state == St::Walk { self.set_state(St::Idle, Some((4000.0, 8000.0))); }
            }
        }
        if self.play.report_pending.is_some_and(|(_, t)| now.saturating_sub(t) >= 30_000) {
            // 等了 30 秒天气还没回来：手动点的说一声，自动的下次再试
            let (manual, _) = self.play.report_pending.take().unwrap_or((false, 0));
            if manual { self.say(&pick(REPORT_FAIL), 2400); }
        }
        if self.play.climbing.is_some_and(|t| t <= now) {
            // 平台一直没回话：当没爬成
            self.play.climbing = None;
        }
        if self.play.next_weather <= now {
            self.play.next_weather = now + 90 * 60_000;
            self.call("weather".into());
            if self.io { crate::services::weather::refresh(&self.tx); }
        }
    }

    // ------------------------------------------------------------ 滚轮
    pub(super) fn on_wheel(&mut self, delta: i32) {
        if self.chat_busy() || matches!(self.state, St::Drag | St::Fall) || self.play.game.is_some() { return; }
        self.yield_chat();
        match self.play.wheel.on(self.now, delta) {
            WheelOut::None => {}
            WheelOut::Purr => {
                self.fx(FxKind::Heart, 1);
                if self.bubble.is_none() || !self.bubble_fade.on {
                    self.say_opts(&pick(WHEEL_PURR), 1200, false, crate::types::SpeakKind::Line);
                }
            }
            WheelOut::Pet => {
                self.act(Act::Pat);
                if self.state == St::Sleep {
                    self.say(super::lines::PAT_SLEEPING, 2600);
                    self.fx(FxKind::Heart, 3);
                    return;
                }
                let st = if self.stats.mood() == MoodLevel::Great && fastrand::bool() { St::Love } else { St::Shy };
                self.react(st, 2200, Some(pick(WHEEL)));
                self.fx(FxKind::Heart, 4);
            }
            WheelOut::Annoyed => {
                self.act(Act::Angry);
                self.play(Shot::Shake);
                self.set_state(St::Hiss, None);
                self.say(&pick(WHEEL_MAD), 2600);
                self.fx(FxKind::Anger, 1);
                self.hold_timer(2200, StateAct::Set(St::Idle, Some((5000.0, 10000.0))));
            }
        }
    }

    // ------------------------------------------------------------ 喂食
    /// 菜单「喂小鱼干」：在她旁边扔一条，她会去追；也可以拖到她嘴边
    pub(super) fn toss_food(&mut self) {
        if self.play.game.is_some() { return; }
        self.yield_chat();
        if self.play.food.is_some() {
            self.say(&pick(FOOD_BUSY), 2000);
            return;
        }
        if self.state == St::Sleep {
            self.act(Act::Wake);
            self.say(&pick(super::lines::WAKE), 2000);
        }
        let kind = if fastrand::f64() < 0.25 { ToyKind::Can } else { ToyKind::Fish };
        let side = if fastrand::bool() { -1 } else { 1 };
        self.play.food = Some(Food { kind, phase: FoodPhase::Falling, tries: 0, expire: self.now + 60_000 });
        self.cmds.push(WinCmd::Toy(ToyCmd::Spawn { kind, side, offset: rand(150.0, 260.0) as f32 }));
        self.play(Shot::Bounce);
        self.set_state(St::Hungry, None);
        self.say(&pick(FOOD_SEE), 2200);
        self.fx(FxKind::Exclaim, 1);
    }

    fn chase_food(&mut self) {
        let Some(f) = &mut self.play.food else { return };
        f.phase = FoodPhase::Chasing;
        if self.play.perch == Some(PerchKind::WindowTop) {
            // 先跳下来，落地后再追
            if let Some(f) = &mut self.play.food { f.phase = FoodPhase::Ground; }
            return self.jump_down();
        }
        self.set_state(St::Walk, None);
        self.cmds.push(WinCmd::Toy(ToyCmd::Chase { speed: 3.2 * self.scale }));
    }

    fn eat_food(&mut self) {
        let Some(f) = self.play.food.take() else { return };
        self.cmds.push(WinCmd::Toy(ToyCmd::Remove));
        if self.state == St::Walk { self.set_state(St::Idle, None); }
        let was_starving = self.stats.data.hunger < 15.0;
        if self.act(Act::Feed) == ActResult::Full {
            self.play(Shot::Shake);
            self.say(&pick(super::lines::FULL), 2600);
            return self.set_state(St::Idle, Some((4000.0, 8000.0)));
        }
        if was_starving {
            self.react(St::Love, 2800, Some(pick(super::lines::FEED_STARVING)));
            self.fx(FxKind::Heart, 6);
        } else {
            let line = if f.kind == ToyKind::Can { FOOD_EAT[2].to_string() } else { pick(&FOOD_EAT[..2]) };
            self.react(St::Eat, 2600, Some(line));
            self.fx(FxKind::Heart, 3);
        }
    }

    pub(super) fn on_toy(&mut self, ev: ToyEv) {
        if self.play.game.is_some() { return; }
        if self.play.food.is_none() {
            // 道具已经不归我们管了（吃掉/超时），收掉
            if matches!(ev, ToyEv::Landed { .. } | ToyEv::Dropped { .. }) { self.cmds.push(WinCmd::Toy(ToyCmd::Remove)); }
            return;
        }
        match ev {
            ToyEv::Grabbed => {
                if let Some(f) = &mut self.play.food { f.phase = FoodPhase::Held; f.expire = self.now + 60_000; }
                if matches!(self.state, St::Drag | St::Fall) { return; }
                self.set_state(St::Drool, None);
                self.fx(FxKind::Spark, 3);
                self.play(Shot::Bounce);
                self.say(&pick(FOOD_GRAB), 2200);
            }
            ToyEv::Dropped { dx, dy } => {
                if is_feed_drop(dx, dy) && !matches!(self.state, St::Drag | St::Fall) {
                    self.eat_food();
                } else {
                    if let Some(f) = &mut self.play.food { f.phase = FoodPhase::Falling; }
                    self.cmds.push(WinCmd::Toy(ToyCmd::Fall));
                    if !matches!(self.state, St::Drag | St::Fall) { self.say(&pick(FOOD_DROP), 1800); }
                }
            }
            ToyEv::Landed { .. } => {
                if let Some(f) = &mut self.play.food { f.phase = FoodPhase::Ground; }
                if matches!(self.state, St::Drag | St::Fall) || self.chatting { return; }
                self.chase_food();
            }
            ToyEv::Reached { ok } => {
                if ok { return self.eat_food(); }
                let tries = self.play.food.as_mut().map(|f| { f.tries += 1; f.tries }).unwrap_or(9);
                if tries < 3 {
                    self.chase_food();
                } else {
                    self.play.food = None;
                    self.cmds.push(WinCmd::Toy(ToyCmd::Remove));
                    self.react(St::Cry, 2200, Some(pick(FOOD_GIVEUP)));
                }
            }
        }
    }

    // ------------------------------------------------------------ 爬窗口
    /// think() 开头调用；返回 true = 已经决定了下一步
    pub(super) fn think_play(&mut self) -> bool {
        if self.play.game.is_some() { return true; }
        if let Some(f) = &self.play.food {
            if f.phase == FoodPhase::Ground || f.phase == FoodPhase::Chasing {
                self.chase_food();
            }
            // 小鱼干下落中或被主人捏在手里时也别走开/睡着
            return true;
        }
        let r = fastrand::f64();
        match self.play.perch {
            Some(PerchKind::WindowTop) => {
                if r < 0.3 {
                    self.jump_down();
                } else {
                    if fastrand::f64() < 0.3 { self.say(&pick(PERCH_SIT), 2400); }
                    self.set_state(St::Sit, Some((12000.0, 25000.0)));
                }
                true
            }
            Some(PerchKind::ScreenSide) => {
                self.play.perch = None;
                false
            }
            None => {
                if self.state != St::Idle || self.play.climbing.is_some() || self.play.food.is_some() { return false; }
                let kind = if r < 0.10 { PerchKind::WindowTop } else if r < 0.14 { PerchKind::ScreenSide } else { return false };
                self.start_climb(kind, false);
                true
            }
        }
    }

    pub(super) fn start_climb(&mut self, kind: PerchKind, manual: bool) {
        if matches!(self.state, St::Drag | St::Fall) || self.play.game.is_some() { return; }
        if self.state == St::Walk { self.set_state(St::Idle, None); }
        self.play.climbing = Some(self.now + 5000);
        self.play.climb_manual = manual;
        self.cmds.push(WinCmd::Climb(kind));
        self.play(Shot::Bounce);
        self.show(crate::types::Face::Happy);
        // 平台没回话的兜底：5 秒后照常思考
        self.hold_timer(5000, StateAct::Think);
    }

    pub(super) fn jump_down(&mut self) {
        self.cancel_routine();
        self.set_flip(false);
        self.sleep_since = None;
        self.play.perch = None;
        self.play.jumping_down = true;
        self.cmds.push(WinCmd::Unperch);
        self.state = St::Fall;
        self.state_timer = None;
        self.show(crate::types::Face::Happy);
        self.play(Shot::Bounce);
        self.say(&pick(PERCH_DOWN), 1800);
    }

    pub(super) fn on_perched(&mut self, kind: PerchKind) {
        self.play.climbing = None;
        self.play.perch = Some(kind);
        self.play(Shot::Squash);
        match kind {
            PerchKind::WindowTop => {
                self.set_state(St::Sit, Some((12000.0, 25000.0)));
                if !self.memo_ringing() {
                    self.say(&pick(PERCH_WIN), 2400);
                }
            }
            PerchKind::ScreenSide => {
                self.set_state(St::Stare, Some((6000.0, 12000.0)));
                if !self.memo_ringing() {
                    self.say(&pick(PERCH_SIDE), 2400);
                }
            }
        }
    }

    pub(super) fn on_climb_failed(&mut self) {
        self.play.climbing = None;
        if std::mem::take(&mut self.play.climb_manual) {
            self.play(Shot::Shake);
            self.fx(FxKind::Sweat, 1);
            self.say(&pick(PERCH_NONE), 2400);
        }
        self.set_state(St::Idle, Some((4000.0, 9000.0)));
    }

    pub(super) fn on_perch_lost(&mut self) {
        self.cancel_routine();
        self.set_flip(false);
        self.sleep_since = None;
        self.play.perch = None;
        self.play.jumping_down = false;
        self.dragging_cls = false;
        self.land_shaken = false;
        self.state = St::Fall;
        self.state_timer = None;
        self.show(crate::types::Face::Surprised);
        self.play(Shot::Shake);
        self.fx(FxKind::Exclaim, 1);
        self.say(&pick(PERCH_LOST), 2400);
    }

    /// 落地时：主动跳下来的不喊疼。返回 true = 已处理
    pub(super) fn landed_play(&mut self) -> bool {
        self.play.perch = None;
        let pounce = std::mem::take(&mut self.sense.pounce_after_land);
        if !std::mem::take(&mut self.play.jumping_down) { return false; }
        self.play(Shot::Squash);
        if pounce {
            self.pounce_cursor();
            return true;
        }
        if fastrand::f64() < 0.5 { self.say(&pick(LAND_SAFE), 1800); }
        self.set_state(St::Idle, Some((3000.0, 6000.0)));
        if self.play.food.as_ref().is_some_and(|f| f.phase == FoodPhase::Ground) { self.chase_food(); }
        true
    }

    /// 开始被拖：从窗口上被拎下来了
    pub(super) fn drag_started_play(&mut self) {
        self.play.perch = None;
        self.play.jumping_down = false;
        self.sense.pounce_after_land = false;
        if let Some(f) = &mut self.play.food && f.phase == FoodPhase::Chasing { f.phase = FoodPhase::Ground; }
    }

    // ------------------------------------------------------------ 时间 & 天气
    /// 每 20 秒（on_tick）：到了饭点/早上/深夜就说一句（每个时段每天一次）
    pub(super) fn tick_play(&mut self) {
        if !self.io && self.play.fake_hm.is_none() { return; }
        let (h, m) = self.hm();
        // 每天 7 点后第一次活动：早间天气播报（存档记日期，一天一次）
        if h >= 7 && self.play.report_pending.is_none() && self.free_for_chatter() && self.stats.data.weather_report_last != self.today() {
            return self.weather_report(false);
        }
        let Some(slot) = greeting_slot(h, m) else { return };
        let today = self.today();
        if self.play.greeted.0 != today { self.play.greeted = (today, 0); }
        if self.play.greeted.1 & slot.bit() != 0 || !self.free_for_chatter() { return; }
        self.play.greeted.1 |= slot.bit();
        self.time_greet(slot);
    }

    /// 启动打招呼时如果正好在某个时段，用时段台词，并记下今天这个时段已经说过
    pub(super) fn greet_slot_line(&mut self) -> Option<String> {
        if !self.io && self.play.fake_hm.is_none() { return None; }
        let (h, m) = self.hm();
        let slot = greeting_slot(h, m)?;
        let today = self.today();
        if self.play.greeted.0 != today { self.play.greeted = (today, 0); }
        self.play.greeted.1 |= slot.bit();
        Some(pick(slot.lines()))
    }

    fn time_greet(&mut self, slot: Slot) {
        let line = pick(slot.lines());
        match slot {
            Slot::Late => {
                self.say(&line, 3000);
                self.react(St::Sleepy, 2400, None);
            }
            Slot::Lunch | Slot::Dinner => {
                self.play(Shot::Bounce);
                self.fx(FxKind::Spark, 4);
                self.react(St::Drool, 2600, Some(line));
            }
            Slot::Morning => self.react(St::Cheer, 2200, Some(line)),
        }
    }

    /// 天气播报：有新鲜天气就直接说，没有就去拉，回来再说
    pub(super) fn weather_report(&mut self, manual: bool) {
        let fresh = self.play.weather.is_some() && self.now.saturating_sub(self.play.weather_at) < 3_600_000;
        // 后台缓存里可能有更新的（别的地方刚拉过）
        let w = if fresh { self.play.weather.clone() } else if self.io { crate::services::weather::latest() } else { None };
        let Some(w) = w else {
            if self.play.report_pending.is_none() {
                self.play.report_pending = Some((manual, self.now));
                self.call("weather".into());
                if self.io { crate::services::weather::refresh(&self.tx); }
            }
            if manual { self.react(St::Think, 2000, Some(pick(REPORT_WAIT))); }
            return;
        };
        if !manual {
            self.stats.data.weather_report_last = self.today();
            self.save();
        }
        let line = crate::services::weather::report_line(&w);
        let ms = (3000 + line.encode_utf16().count() as u64 * 120).min(12_000);
        self.play(Shot::Bounce);
        self.set_state(St::Happy, None);
        self.say(&line, ms);
        self.hold_timer(ms.min(6000), StateAct::Set(St::Idle, Some((5000.0, 10000.0))));
        match w.kind {
            WeatherKind::Rain | WeatherKind::Thunder => self.fx(FxKind::Rain, 8),
            WeatherKind::Snow => self.fx(FxKind::Snow, 8),
            WeatherKind::Clear => self.fx(FxKind::Spark, 6),
            _ => {}
        }
    }

    pub(super) fn on_weather(&mut self, w: Weather) {
        let now = self.now;
        self.play.weather_at = now;
        if let Some((manual, _)) = self.play.report_pending.take() {
            self.play.weather = Some(w);
            if manual {
                self.sense_touch();
                return self.weather_report(true);
            }
            if self.free_for_chatter() { return self.weather_report(false); }
            return;
        }
        let hot = w.temp_c >= 30.0;
        let cold = w.temp_c <= 5.0;
        let bucket = if hot { 1 } else if cold { -1 } else { 0 };
        self.play.weather = Some(w.clone());
        // 同一种天气 3 小时内不重复念叨
        let notable = matches!(w.kind, WeatherKind::Rain | WeatherKind::Thunder | WeatherKind::Snow) || hot || cold
            || (w.kind == WeatherKind::Clear && (18.0..=26.0).contains(&w.temp_c));
        let repeat = self.play.weather_said.is_some_and(|(k, b, t)| k == w.kind && b == bucket && now.saturating_sub(t) < 3 * 3_600_000)
            || (self.play.weather_said.is_some() && w.kind == WeatherKind::Clear && !hot && !cold);
        if !notable || repeat || !self.free_for_chatter() { return; }
        self.play.weather_said = Some((w.kind, bucket, now));
        match w.kind {
            WeatherKind::Rain => { self.react(St::Stare, 2600, Some(pick(WEATHER_RAIN))); self.fx(FxKind::Rain, 8); }
            WeatherKind::Thunder => { self.play(Shot::Shake); self.react(St::Surprised, 2600, Some(pick(WEATHER_THUNDER))); self.fx(FxKind::Rain, 8); }
            WeatherKind::Snow => { self.react(St::Happy, 2600, Some(pick(WEATHER_SNOW))); self.fx(FxKind::Snow, 8); }
            _ if hot => { self.react(St::Dizzy, 2600, Some(pick(WEATHER_HOT))); self.fx(FxKind::Sweat, 1); }
            _ if cold => { self.react(St::Shy, 2600, Some(pick(WEATHER_COLD))); }
            _ => { self.react(St::Happy, 2200, Some(pick(WEATHER_NICE))); self.fx(FxKind::Spark, 6); }
        }
    }

    pub(super) fn weather_text(&self) -> Option<String> {
        let w = self.play.weather.as_ref()?;
        let desc = if w.desc.is_empty() {
            match w.kind {
                WeatherKind::Clear => "晴", WeatherKind::Cloudy => "多云", WeatherKind::Fog => "雾",
                WeatherKind::Rain => "雨", WeatherKind::Snow => "雪", WeatherKind::Thunder => "雷雨",
            }.to_string()
        } else {
            w.desc.chars().take(8).collect()
        };
        Some(format!("{desc} {}°C", w.temp_c.round() as i32))
    }

    // ------------------------------------------------------------ 签到 & 好感
    /// act() 里调用：今天第一次互动 → 稍后签到（等这次的反应说完）
    pub(super) fn maybe_checkin(&mut self, kind: Act) {
        if !matches!(kind, Act::Feed | Act::Pat | Act::Poke | Act::Chat) || self.play.checkin_at.is_some() { return; }
        // 单元测试不碰真实日期（除非测试自己给了「今天」）
        if !self.io && self.play.fake_today.is_none() { return; }
        if self.stats.checked_in(&self.today()) { return; }
        self.play.checkin_at = Some(self.now + 2900);
    }

    pub(super) fn do_checkin(&mut self, manual: bool) {
        // 自动签到别打断正在追小鱼干/玩游戏/被拎着/备忘响铃：过几秒再来
        let busy = self.play.game.is_some()
            || self.play.food.is_some()
            || self.chatting
            || self.memo_ringing()
            || matches!(self.state, St::Walk | St::Drag | St::Fall | St::Eat);
        if !manual && busy {
            self.play.checkin_at = Some(self.now + 4000);
            return;
        }
        let today = self.today();
        let before = self.stats.level().0;
        let Some(c) = self.stats.checkin(&today) else {
            if manual {
                let n = self.stats.data.checkin_streak;
                self.say(&format!("{}连续 {n} 天喵～", pick(CHECKIN_DONE)), 2600);
                self.show_status();
            }
            return;
        };
        self.save();
        if self.chatting || self.waiting {
            self.fx(FxKind::Spark, 6);
        } else {
            self.react(St::Love, 2600, Some(checkin_line(c.streak, c.bonus)));
            self.fx(FxKind::Spark, 8);
            self.fx(FxKind::Heart, 3);
        }
        let (idx, name) = self.stats.level();
        if idx > before { self.later(2900, super::Later::LevelUp(name)); }
        if manual { self.show_status(); }
    }

    /// 戳她时偶尔说的解锁台词（亲密度够了才有）
    pub(super) fn affinity_line(&self) -> Option<String> {
        let l = affinity_lines(self.stats.level().0);
        (!l.is_empty() && fastrand::f64() < 0.25).then(|| pick(l))
    }

    // ------------------------------------------------------------ 逗猫棒
    pub(super) fn start_game(&mut self) {
        if self.play.game.is_some() || self.chat_busy() || self.waiting { return; }
        self.yield_chat();
        if self.play.food.is_some() {
            self.say(&pick(GAME_BUSY), 2200);
            return;
        }
        if self.state == St::Sleep { self.act(Act::Wake); }
        if self.play.perch == Some(PerchKind::WindowTop) { self.jump_down(); }
        self.play.game = Some(Game::new(self.now));
        self.cmds.push(WinCmd::Toy(ToyCmd::Spawn { kind: ToyKind::Teaser, side: 1, offset: 0.0 }));
        if self.state != St::Fall { self.set_state(St::Happy, None); }
        self.play(Shot::Bounce);
        self.say(&pick(GAME_START), 2400);
        self.sync_play();
    }

    fn game_cursor(&mut self, x: f32, y: f32) {
        if matches!(self.state, St::Drag | St::Fall) { return; }
        let roll = fastrand::f64();
        let Some(g) = &mut self.play.game else { return };
        match g.on_cursor(self.now, x, y, roll) {
            GameAct::None => {}
            GameAct::Jump { caught } => {
                if self.state == St::Walk { self.set_state(St::Happy, None); }
                self.play(Shot::Jump);
                if caught {
                    self.set_state(St::Happy, None);
                    self.fx(FxKind::Heart, 2);
                    self.say_bubble(&pick(GAME_CATCH), 900);
                } else {
                    self.set_state(St::Surprised, None);
                    if fastrand::f64() < 0.5 { self.say_bubble(&pick(GAME_MISS), 900); }
                }
            }
            GameAct::Walk { dir, dist } => {
                if self.play.perch.is_some() || self.state == St::Walk { return; }
                self.walk_dir = dir;
                self.set_state(St::Walk, None);
                self.cmds.push(WinCmd::Walk { dir, distance: dist * self.scale, speed: 4.0 * self.scale });
            }
        }
    }

    fn end_game(&mut self) {
        let Some(g) = self.play.game.take() else { return };
        self.cmds.push(WinCmd::Toy(ToyCmd::Remove));
        let best = g.score > self.stats.data.game_best;
        if best { self.stats.data.game_best = g.score; }
        let before = self.stats.level().0;
        let (aff, mood) = g.reward();
        self.stats.reward(aff, mood);
        self.save();
        let (idx, name) = self.stats.level();
        if idx > before { self.later(3200, super::Later::LevelUp(name)); }
        if matches!(self.state, St::Drag | St::Fall) { return; }
        let st = if g.score == 0 { St::Cry } else if g.score >= 4 { St::Love } else { St::Happy };
        self.react(st, 3000, Some(game_end_line(g.score, best)));
        if g.score > 0 { self.fx(FxKind::Heart, g.score.min(6) as usize); }
        self.sync_play();
    }
}
