//! 新互动台词表、纯逻辑（`WheelPet` / `Slot` / `gaze` / `Game`）与 `Play` 状态结构。
use crate::render::anim;
use crate::types::{PerchKind, ToyKind, Weather, WeatherKind};

// ---------------------------------------------------------------- 台词
pub const WHEEL: &[&str] = &["呼噜呼噜……撸得好舒服喵～", "从头顶撸到尾巴尖，嘿嘿", "再撸两下嘛，哈基米不走了", "呼噜噜……要化掉了喵"];
pub const WHEEL_PURR: &[&str] = &["呼噜……", "呼噜噜～", "咕噜咕噜……"];
pub const WHEEL_MAD: &[&str] = &["撸、撸太多了！毛都要起静电了喵！", "够啦够啦！哈基米要秃了！", "哈——！手法太粗暴了喵！"];
pub const FOOD_SEE: &[&str] = &["小鱼干！哈基米来啦——", "闻到香味了喵！", "是给哈基米的吗？！"];
pub const FOOD_GRAB: &[&str] = &["给我给我！喵喵喵！", "拿过来嘛～哈基米张嘴了", "放到哈基米嘴边就好啦～"];
pub const FOOD_DROP: &[&str] = &["掉地上啦，哈基米去捡～", "别跑！小鱼干是哈基米的！"];
pub const FOOD_EAT: &[&str] = &["嗷呜！抓到小鱼干了喵～", "咔嚓咔嚓……好香！", "罐头！今天是什么好日子喵！"];
pub const FOOD_BUSY: &[&str] = &["上一条还没吃到呢喵！", "先让哈基米把这个吃了嘛"];
pub const FOOD_GIVEUP: &[&str] = &["够不着……小鱼干跑掉了喵", "呜，小鱼干不见了"];
pub const PERCH_WIN: &[&str] = &["爬上来啦！这里视野好好喵～", "哈基米占领了这个窗口！", "坐在高处看你干活喵～"];
pub const PERCH_SIDE: &[&str] = &["探头——偷偷看你喵", "屏幕边边好凉快～", "（扒着屏幕边）在干嘛呀？"];
pub const PERCH_SIT: &[&str] = &["这个窗口好暖和喵", "腿晃来晃去～", "不许把哈基米坐的窗口关掉哦"];
pub const PERCH_DOWN: &[&str] = &["跳下去啦——喵！", "看哈基米的完美落地！"];
pub const PERCH_LOST: &[&str] = &["诶诶诶——窗户跑了喵！", "哇啊！谁把窗口拿走了！", "喵——！地板塌了！"];
pub const PERCH_NONE: &[&str] = &["这里没有能爬的窗口喵……", "找不到落脚的地方，哈基米爬不上去"];
pub const LAND_SAFE: &[&str] = &["安全着陆喵！", "十分！哈基米给自己打十分～"];
pub const MORNING: &[&str] = &["早上好喵！今天也要元气满满～", "早安！吃早饭了没有呀？", "太阳晒屁股啦，早上好喵～"];
pub const LUNCH: &[&str] = &["饭点到啦！先去吃午饭喵～", "中午了！干饭干饭，哈基米也要小鱼干", "肚子咕咕叫了吧？去吃午饭喵"];
pub const DINNER: &[&str] = &["晚饭时间到喵！吃点好的犒劳自己～", "天黑啦，记得吃晚饭喵"];
pub const LATE: &[&str] = &["都这么晚了，快去睡觉喵！熬夜会变熊猫眼的", "哈基米都困了……你也早点睡嘛", "深夜了喵，明天再弄吧，身体最重要"];
pub const WEATHER_RAIN: &[&str] = &["外面在下雨喵，出门记得带伞！", "下雨啦～哈基米最讨厌被淋湿了", "滴答滴答……带伞带伞喵！"];
pub const WEATHER_THUNDER: &[&str] = &["打、打雷了喵！哈基米要躲起来", "雷雨天，出门一定带伞喵！"];
pub const WEATHER_SNOW: &[&str] = &["下雪啦！哈基米想去踩雪喵～", "外面在下雪，穿暖和点喵！"];
pub const WEATHER_HOT: &[&str] = &["好热喵……哈基米要化成一摊了", "热热热！记得多喝水，别中暑喵"];
pub const WEATHER_COLD: &[&str] = &["降温了，多穿点衣服喵～"];
pub const WEATHER_NICE: &[&str] = &["今天天气真好喵，想出去晒太阳～", "好天气！适合摸鱼……啊不是，适合干活喵"];
pub const REPORT_WAIT: &[&str] = &["哈基米去窗边看看天气喵……", "等一下，哈基米看看外面～"];
pub const REPORT_FAIL: &[&str] = &["看不到天气……网络好像不通喵"];
pub const CHECKIN_DONE: &[&str] = &["今天已经签过到啦～", "签过啦签过啦，哈基米记着呢"];
pub const GAME_START: &[&str] = &["逗猫棒！哈基米要抓住它喵！", "来呀来呀～看哈基米的猫猫拳！"];
pub const GAME_CATCH: &[&str] = &["抓到啦！", "嘿！到手！", "喵呜！"];
pub const GAME_MISS: &[&str] = &["差一点喵！", "跑得好快！", "再来！"];
pub const GAME_BUSY: &[&str] = &["先把小鱼干吃了再玩喵～"];
pub const GOOD_GAZE: &[&str] = &["盯——（眼睛跟着你的鼠标转）", "你的鼠标在动哦喵", "（偷偷看你）"];

/// 解锁台词：亲密度等级下标 → 偶尔说（2 朋友 / 3 好朋友 / 4 形影不离 / 5 家人）
pub fn affinity_lines(level: usize) -> &'static [&'static str] {
    match level {
        0 | 1 => &[],
        2 => &["和你在一起，时间过得好快喵", "哈基米记住你的样子啦～"],
        3 => &["哈基米把最喜欢的小鱼干分你一半～", "只给你摸肚子哦，别人不行喵"],
        4 => &["你去哪哈基米就去哪！", "今天也想一直待在你旁边喵"],
        _ => &["我们是一家人喵，永远都是！", "有你在，哈基米什么都不怕～"],
    }
}

pub(super) fn checkin_line(streak: u32, bonus: f64) -> String {
    let b = bonus as u32;
    match streak {
        1 => format!("签到成功！今天也来看哈基米啦，好感 +{b} 喵～"),
        3 => format!("连续签到 3 天！哈基米开始期待每天见到你了，好感 +{b}"),
        7 => format!("连续 7 天！一整个星期都在喵！好感 +{b}"),
        30 => format!("连续 30 天！！哈基米要给你颁个奖喵！好感 +{b}"),
        n if n % 100 == 0 => format!("连续 {n} 天……哈基米感动得要哭了喵！好感 +{b}"),
        n => format!("签到成功！连续 {n} 天喵～好感 +{b}"),
    }
}

pub(super) fn game_end_line(score: u32, best: bool) -> String {
    let s = match score {
        0 => "逗猫棒太狡猾了喵……一次都没抓到".to_string(),
        1..=3 => format!("抓到 {score} 次！再来一局嘛喵～"),
        4..=7 => format!("抓到 {score} 次！哈基米的猫猫拳厉害吧～"),
        _ => format!("{score} 次！哈基米是逗猫棒冠军喵！"),
    };
    if best && score > 0 { format!("{s}（新纪录！）") } else { s }
}

// ---------------------------------------------------------------- 纯逻辑
/// 滚轮撸猫的结果
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelOut {
    None,
    /// 在冷却里：小呼噜，不加数值
    Purr,
    /// 撸到了：等同摸头
    Pet,
    /// 撸太多：炸毛
    Annoyed,
}

/// 滚轮撸猫：每滚 3 格算撸一次，撸一次后 3 秒冷却（期间只呼噜）；5 秒里滚了 30 格以上就炸毛，8 秒内不理
#[derive(Default, Debug)]
pub struct WheelPet {
    recent: Vec<(u64, u32)>,
    acc: u32,
    cool_until: u64,
    annoyed_until: u64,
}

impl WheelPet {
    pub const PET_NOTCHES: u32 = 3;
    pub const COOLDOWN: u64 = 3000;
    pub const WINDOW: u64 = 5000;
    pub const TOO_MUCH: u32 = 30;
    pub const SULK: u64 = 8000;

    pub fn on(&mut self, now: u64, delta: i32) -> WheelOut {
        if now < self.annoyed_until {
            return WheelOut::None;
        }
        // 精确滚轮可能一次只给几十：按 120 = 1 格折算，至少算 1
        let notches = (delta.unsigned_abs() / 120).max(1);
        self.recent.retain(|(t, _)| now.saturating_sub(*t) < Self::WINDOW);
        self.recent.push((now, notches));
        let total: u32 = self.recent.iter().map(|(_, n)| n).sum();
        if total >= Self::TOO_MUCH {
            self.recent.clear();
            self.acc = 0;
            self.annoyed_until = now + Self::SULK;
            return WheelOut::Annoyed;
        }
        self.acc += notches;
        if self.acc < Self::PET_NOTCHES {
            return WheelOut::None;
        }
        self.acc = 0;
        if now >= self.cool_until {
            self.cool_until = now + Self::COOLDOWN;
            WheelOut::Pet
        } else {
            WheelOut::Purr
        }
    }
}

/// 一天里的几个打招呼时段
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Morning,
    Lunch,
    Dinner,
    Late,
}

impl Slot {
    pub(super) fn bit(self) -> u8 {
        1 << self as u8
    }
    pub(super) fn lines(self) -> &'static [&'static str] {
        match self {
            Slot::Morning => MORNING,
            Slot::Lunch => LUNCH,
            Slot::Dinner => DINNER,
            Slot::Late => LATE,
        }
    }
}

/// 当前时刻落在哪个时段（早上 6:30–9:59、午饭 11:30–12:59、晚饭 17:30–18:59、深夜 23:00–1:59）
pub fn greeting_slot(hour: u16, minute: u16) -> Option<Slot> {
    let m = hour as u32 * 60 + minute as u32;
    match m {
        390..=599 => Some(Slot::Morning),
        690..=779 => Some(Slot::Lunch),
        1050..=1139 => Some(Slot::Dinner),
        1380.. | 0..=119 => Some(Slot::Late),
        _ => None,
    }
}

/// 松手时小鱼干在不在她嘴边（dx/dy：道具中心相对嘴巴的逻辑像素）
pub fn is_feed_drop(dx: f32, dy: f32) -> bool {
    (dx * dx + dy * dy).sqrt() < 80.0 || (dx.abs() < 85.0 && dy > -60.0 && dy < 150.0)
}

/// 光标 → (身子错切像素, 歪头角度)。光标相对头部中心 (dx, dy)，400 像素外或就在头上时不看
pub fn gaze(dx: f32, dy: f32) -> (f32, f32) {
    let d = (dx * dx + dy * dy).sqrt();
    if !(40.0..=400.0).contains(&d) {
        return (0.0, 0.0);
    }
    // 越近歪得越明显，但有上限
    let k = (dx / 400.0).clamp(-1.0, 1.0);
    let lean = (k * 30.0).clamp(-14.0, 14.0);
    let tilt = (k * 9.0).clamp(-4.0, 4.0);
    (lean, tilt)
}

/// 逗猫棒小游戏要她做的事
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GameAct {
    None,
    Jump { caught: bool },
    Walk { dir: i32, dist: f32 },
}

/// 逗猫棒：光标就是毛球。毛球进到她头顶附近就扑一下，晃得慢容易被抓到
#[derive(Debug)]
pub struct Game {
    pub end: u64,
    pub score: u32,
    pub jumps: u32,
    pub(super) last_jump: u64,
    pub(super) last_walk: u64,
    pub(super) last: Option<(f32, f32, u64)>,
    /// 毛球速度（逻辑像素/秒，平滑过）
    pub speed: f32,
}

impl Game {
    pub const DURATION: u64 = 25_000;
    pub const JUMP_GAP: u64 = 900;
    /// 她头顶中心（窗口逻辑坐标）
    pub const HEAD: (f32, f32) = (120.0, 100.0);

    pub fn new(now: u64) -> Self {
        Self { end: now + Self::DURATION, score: 0, jumps: 0, last_jump: 0, last_walk: 0, last: None, speed: 0.0 }
    }

    pub fn in_reach(x: f32, y: f32) -> bool {
        let dx = x - Self::HEAD.0;
        dx.abs() < 100.0 && y > -60.0 && y < 230.0
    }

    /// 毛球移动到 (x, y)（窗口逻辑坐标）；roll ∈ [0,1) 决定抓没抓到
    pub fn on_cursor(&mut self, now: u64, x: f32, y: f32, roll: f64) -> GameAct {
        if let Some((lx, ly, lt)) = self.last {
            let dt = now.saturating_sub(lt).max(1) as f32 / 1000.0;
            let v = ((x - lx).powi(2) + (y - ly).powi(2)).sqrt() / dt;
            self.speed = self.speed * 0.5 + v.min(5000.0) * 0.5;
        }
        self.last = Some((x, y, now));
        if now >= self.end {
            return GameAct::None;
        }
        if Self::in_reach(x, y) {
            if now.saturating_sub(self.last_jump) < Self::JUMP_GAP {
                return GameAct::None;
            }
            self.last_jump = now;
            self.jumps += 1;
            let chance = if self.speed < 300.0 {
                0.9
            } else if self.speed < 900.0 {
                0.6
            } else if self.speed < 1800.0 {
                0.3
            } else {
                0.1
            };
            let caught = roll < chance;
            if caught {
                self.score += 1;
            }
            return GameAct::Jump { caught };
        }
        let dx = x - Self::HEAD.0;
        if dx.abs() > 110.0 && dx.abs() < 900.0 && y > -300.0 && now.saturating_sub(self.last_walk) > 1200 {
            self.last_walk = now;
            return GameAct::Walk { dir: dx.signum() as i32, dist: (dx.abs() - 60.0).min(220.0) };
        }
        GameAct::None
    }

    /// 奖励：亲密度（最多 +8）和心情
    pub fn reward(&self) -> (f64, f64) {
        ((self.score.min(8)) as f64, 4.0 + self.score.min(10) as f64 * 2.0)
    }
}

// ---------------------------------------------------------------- 状态
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoodPhase {
    Falling,
    Held,
    Chasing,
    Ground,
}

#[derive(Debug)]
pub struct Food {
    pub kind: ToyKind,
    pub phase: FoodPhase,
    pub tries: u32,
    pub expire: u64,
}

pub struct Play {
    /// 最近一次光标位置（窗口逻辑坐标）和时间
    pub cursor: Option<(f32, f32, u64)>,
    pub(super) cursor_moved: u64,
    lean_from: (f32, f32),
    lean_to: (f32, f32),
    lean_t: u64,
    pub(super) poll_sent: u32,
    pub(super) glance_until: Option<u64>,
    pub(super) next_glance: u64,
    pub wheel: WheelPet,
    pub food: Option<Food>,
    pub perch: Option<PerchKind>,
    pub climbing: Option<u64>,
    pub(super) climb_manual: bool,
    pub jumping_down: bool,
    pub weather: Option<Weather>,
    pub(super) weather_at: u64,
    /// 等天气回来再播报：(是不是手动点的, 开始等的时间)
    pub(super) report_pending: Option<(bool, u64)>,
    pub(super) weather_said: Option<(WeatherKind, i32, u64)>,
    pub(super) next_weather: u64,
    pub(super) greeted: (String, u8),
    pub(super) checkin_at: Option<u64>,
    pub game: Option<Game>,
    /// 测试用：固定「今天」和「现在几点」
    pub fake_today: Option<String>,
    pub fake_hm: Option<(u16, u16)>,
}

impl Default for Play {
    fn default() -> Self {
        Self {
            cursor: None,
            cursor_moved: 0,
            lean_from: (0.0, 0.0),
            lean_to: (0.0, 0.0),
            lean_t: 0,
            poll_sent: 0,
            glance_until: None,
            next_glance: 20_000,
            wheel: WheelPet::default(),
            food: None,
            perch: None,
            climbing: None,
            climb_manual: false,
            jumping_down: false,
            weather: None,
            weather_at: 0,
            report_pending: None,
            weather_said: None,
            next_weather: 15_000,
            greeted: (String::new(), 0),
            checkin_at: None,
            game: None,
            fake_today: None,
            fake_hm: None,
        }
    }
}

const LEAN_MS: u64 = 220;

impl Play {
    pub fn lean_at(&self, now: u64) -> (f32, f32) {
        let p = (now.saturating_sub(self.lean_t) as f32 / LEAN_MS as f32).min(1.0);
        let e = anim::ease(anim::Ease::EaseOut, p);
        (
            self.lean_from.0 + (self.lean_to.0 - self.lean_from.0) * e,
            self.lean_from.1 + (self.lean_to.1 - self.lean_from.1) * e,
        )
    }

    pub fn lean_moving(&self, now: u64) -> bool {
        now < self.lean_t + LEAN_MS && self.lean_from != self.lean_to
    }

    pub(super) fn set_lean(&mut self, to: (f32, f32), now: u64) {
        // 半个像素以内不动，免得光标抖一下就重画
        if (to.0 - self.lean_to.0).abs() < 0.5 && (to.1 - self.lean_to.1).abs() < 0.2 {
            return;
        }
        self.lean_from = self.lean_at(now);
        self.lean_to = to;
        self.lean_t = now;
    }

    /// 下一个要处理的到期时间
    pub fn next_due(&self) -> Option<u64> {
        [
            self.glance_until,
            self.checkin_at,
            self.game.as_ref().map(|g| g.end),
            self.food.as_ref().map(|f| f.expire),
            self.climbing,
            self.report_pending.map(|(_, t)| t + 30_000),
            Some(self.next_weather),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

pub(super) fn today_string() -> String {
    #[cfg(windows)]
    {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
    }
    #[cfg(not(windows))]
    {
        "2026-01-01".to_string()
    }
}

pub(super) fn local_hm() -> (u16, u16) {
    #[cfg(windows)]
    {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        (t.wHour, t.wMinute)
    }
    #[cfg(not(windows))]
    {
        (12, 0)
    }
}
