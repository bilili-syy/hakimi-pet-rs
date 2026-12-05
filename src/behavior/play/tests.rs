use super::*;

#[test]
fn wheel_pets_with_cooldown() {
    let mut w = WheelPet::default();
    assert_eq!(w.on(0, 120), WheelOut::None);
    assert_eq!(w.on(100, -120), WheelOut::None);
    assert_eq!(w.on(200, 120), WheelOut::Pet);
    // 冷却中只呼噜
    for t in [300, 400] {
        assert_eq!(w.on(t, 120), WheelOut::None);
    }
    assert_eq!(w.on(500, 120), WheelOut::Purr);
    // 冷却过了又能撸
    for t in [6000, 6100] {
        assert_eq!(w.on(t, 120), WheelOut::None);
    }
    assert_eq!(w.on(6200, 120), WheelOut::Pet);
    // 精确滚轮的小 delta 也算一格
    let mut w = WheelPet::default();
    for t in 0..2 {
        w.on(t * 10, 30);
    }
    assert_eq!(w.on(30, 30), WheelOut::Pet);
}

#[test]
fn wheel_too_much_annoys_then_sulks() {
    let mut w = WheelPet::default();
    let mut outs = Vec::new();
    for i in 0..30 {
        outs.push(w.on(i * 100, 120));
    }
    assert_eq!(*outs.last().unwrap(), WheelOut::Annoyed);
    assert_eq!(outs.iter().filter(|o| **o == WheelOut::Annoyed).count(), 1);
    // 生气 8 秒内不理
    assert_eq!(w.on(3000, 120 * 5), WheelOut::None);
    assert_eq!(w.on(2900 + WheelPet::SULK + 200, 360), WheelOut::Pet);
}

#[test]
fn slots() {
    assert_eq!(greeting_slot(7, 0), Some(Slot::Morning));
    assert_eq!(greeting_slot(6, 29), None);
    assert_eq!(greeting_slot(12, 0), Some(Slot::Lunch));
    assert_eq!(greeting_slot(13, 0), None);
    assert_eq!(greeting_slot(18, 30), Some(Slot::Dinner));
    assert_eq!(greeting_slot(23, 30), Some(Slot::Late));
    assert_eq!(greeting_slot(1, 59), Some(Slot::Late));
    assert_eq!(greeting_slot(2, 0), None);
}

#[test]
fn feed_drop_zone() {
    assert!(is_feed_drop(0.0, 0.0));
    assert!(is_feed_drop(40.0, 60.0));
    assert!(is_feed_drop(-70.0, 120.0));
    assert!(!is_feed_drop(200.0, 0.0));
    assert!(!is_feed_drop(0.0, -150.0));
}

#[test]
fn gaze_limits() {
    assert_eq!(gaze(500.0, 0.0), (0.0, 0.0));
    assert_eq!(gaze(10.0, 10.0), (0.0, 0.0));
    let (l, t) = gaze(200.0, -50.0);
    assert!(l > 0.0 && l <= 14.0 && t > 0.0 && t <= 4.0);
    let (l, _) = gaze(-390.0, 0.0);
    assert_eq!(l, -14.0);
}

#[test]
fn game_jumps_and_scores() {
    let mut g = Game::new(0);
    // 远处：走过去
    assert!(matches!(g.on_cursor(1500, 500.0, 100.0, 0.0), GameAct::Walk { dir: 1, .. }));
    // 慢慢靠近头顶：扑，roll 小 → 抓到
    g.speed = 0.0;
    g.last = None;
    assert_eq!(g.on_cursor(2000, 130.0, 50.0, 0.1), GameAct::Jump { caught: true });
    // 间隔太短不扑
    assert_eq!(g.on_cursor(2100, 131.0, 50.0, 0.1), GameAct::None);
    // 晃得飞快：大概率扑空
    assert_eq!(g.on_cursor(3000, 60.0, 20.0, 0.1), GameAct::Jump { caught: true });
    g.on_cursor(3050, 200.0, 20.0, 0.9);
    let r = g.on_cursor(4000, 40.0, 20.0, 0.7);
    assert_eq!(r, GameAct::Jump { caught: false });
    assert_eq!(g.score, 2);
    assert_eq!(g.jumps, 3);
    // 结束后不再动
    assert_eq!(g.on_cursor(Game::DURATION + 1, 120.0, 50.0, 0.0), GameAct::None);
    assert_eq!(g.reward().0, 2.0);
}

// ---- 状态机里的整套流程（io=false）
use crate::core::stats::Stats;
use crate::types::{AppEvent, Button, EventSender, MenuAction, MouseEv};

fn mkb() -> Behavior {
    fastrand::seed(3);
    let (s, _) = Stats::load(None);
    Behavior::with(EventSender::new(|_| {}), s, false, 0.0, String::new(), Vec::new(), false)
}
fn ev(b: &mut Behavior, e: AppEvent, now: u64) -> Vec<WinCmd> {
    let mut out = Vec::new();
    b.event_at(e, now, &mut out);
    out
}
fn frame(b: &mut Behavior, now: u64) -> Vec<WinCmd> {
    let mut out = Vec::new();
    b.frame_at(now, &mut out);
    out
}

#[test]
fn toss_chase_and_eat_food() {
    let mut b = mkb();
    b.stats.data.hunger = 40.0;
    frame(&mut b, 3000);
    let out = ev(&mut b, AppEvent::Menu(MenuAction::Feed), 3000);
    assert!(out.iter().any(|c| matches!(c, WinCmd::Toy(ToyCmd::Spawn { .. }))));
    assert_eq!(b.state, St::Hungry);
    let out = ev(&mut b, AppEvent::Toy(ToyEv::Landed { dx: 200.0 }), 3600);
    assert!(out.iter().any(|c| matches!(c, WinCmd::Toy(ToyCmd::Chase { .. }))));
    assert_eq!(b.state, St::Walk);
    let out = ev(&mut b, AppEvent::Toy(ToyEv::Reached { ok: true }), 5000);
    assert!(out.contains(&WinCmd::Toy(ToyCmd::Remove)));
    assert_eq!(b.state, St::Eat);
    assert_eq!(b.stats.data.total_feeds, 1);
    // 拖到嘴边直接吃
    ev(&mut b, AppEvent::Menu(MenuAction::Feed), 9000);
    ev(&mut b, AppEvent::Toy(ToyEv::Grabbed), 9100);
    let out = ev(&mut b, AppEvent::Toy(ToyEv::Dropped { dx: 10.0, dy: 10.0 }), 9500);
    assert!(out.contains(&WinCmd::Toy(ToyCmd::Remove)));
    assert_eq!(b.stats.data.total_feeds, 2);
    // 老的直接喂还在
    ev(&mut b, AppEvent::Menu(MenuAction::FeedNow), 15000);
    assert_eq!(b.stats.data.total_feeds, 3);
}

#[test]
fn wheel_petting_raises_mood() {
    let mut b = mkb();
    b.stats.data.mood = 50.0;
    frame(&mut b, 3000);
    for i in 0..3 {
        ev(&mut b, AppEvent::Mouse(MouseEv::Wheel { delta: 120, x: 120.0, y: 200.0 }), 3000 + i * 50);
    }
    assert!(matches!(b.state, St::Shy | St::Love));
    assert!(b.stats.data.mood > 50.0);
}

#[test]
fn perch_and_fall() {
    let mut b = mkb();
    frame(&mut b, 3000);
    let out = ev(&mut b, AppEvent::Menu(MenuAction::Climb), 3000);
    assert!(out.contains(&WinCmd::Climb(PerchKind::WindowTop)));
    ev(&mut b, AppEvent::Perched(PerchKind::WindowTop), 3800);
    assert_eq!(b.state, St::Sit);
    // 坐在窗口上被叫去溜达：先跳下来
    let out = ev(&mut b, AppEvent::Menu(MenuAction::Walk), 4000);
    assert!(out.contains(&WinCmd::Unperch));
    ev(&mut b, AppEvent::Landed { big: true }, 4800);
    assert_ne!(b.state, St::Fall);
    // 窗口被关：掉下去
    ev(&mut b, AppEvent::Perched(PerchKind::WindowTop), 9000);
    ev(&mut b, AppEvent::PerchLost, 9500);
    assert_eq!(b.state, St::Fall);
    ev(&mut b, AppEvent::Landed { big: false }, 10000);
    assert_eq!(b.state, St::Idle);
    // 没窗口可爬
    ev(&mut b, AppEvent::Menu(MenuAction::Climb), 20000);
    ev(&mut b, AppEvent::ClimbFailed, 20010);
    assert_eq!(b.state, St::Idle);
}

#[test]
fn weather_report_waits_for_data() {
    let mut b = mkb();
    frame(&mut b, 3000);
    b.calls.clear();
    ev(&mut b, AppEvent::Menu(MenuAction::WeatherReport), 3000);
    assert!(b.calls.iter().any(|c| c == "weather"));
    let w = Weather {
        kind: WeatherKind::Rain,
        temp_c: 12.0,
        desc: "小雨".into(),
        city: String::new(),
        high_c: Some(15.0),
        low_c: Some(9.0),
        rain_chance: Some(80),
    };
    ev(&mut b, AppEvent::Weather(w), 4000);
    let text = b.scene.bubble.as_ref().map(|x| x.text.clone()).unwrap_or_default();
    assert!(text.contains("12°C") && text.contains("80%"), "{text}");
    // 有新鲜数据：直接播报，不再请求
    frame(&mut b, 20000); // 定时刷新（第 15 秒那次）先跑掉
    b.calls.clear();
    ev(&mut b, AppEvent::Menu(MenuAction::WeatherReport), 20000);
    assert!(!b.calls.iter().any(|c| c == "weather"));
}

#[test]
fn first_interaction_checks_in() {
    let mut b = mkb();
    b.play.fake_today = Some("2026-11-20".into());
    frame(&mut b, 3000);
    ev(&mut b, AppEvent::Mouse(MouseEv::Down { button: Button::Left, x: 120.0, y: 250.0, sx: 0, sy: 0 }), 3000);
    ev(&mut b, AppEvent::Mouse(MouseEv::Up { button: Button::Left, x: 120.0, y: 250.0, sx: 0, sy: 0 }), 3010);
    frame(&mut b, 6500);
    assert_eq!(b.stats.data.checkin_streak, 1);
    assert_eq!(b.stats.data.checkin_last, "2026-11-20");
}

#[test]
fn teaser_game_runs_and_ends() {
    let mut b = mkb();
    frame(&mut b, 3000);
    let out = ev(&mut b, AppEvent::Menu(MenuAction::Game), 3000);
    assert!(out.contains(&WinCmd::Toy(ToyCmd::Spawn { kind: ToyKind::Teaser, side: 1, offset: 0.0 })));
    assert!(out.contains(&WinCmd::CursorPoll(33)));
    ev(&mut b, AppEvent::Cursor { x: 120.0, y: 60.0 }, 4000);
    assert!(b.shot.is_some_and(|(s, _)| s == Shot::Jump));
    let out = frame(&mut b, 3000 + Game::DURATION + 10);
    assert!(out.contains(&WinCmd::Toy(ToyCmd::Remove)));
    assert!(b.play.game.is_none());
}

#[test]
fn teaser_catch_does_not_cut_opening_line() {
    let mut b = mkb();
    frame(&mut b, 3000);
    ev(&mut b, AppEvent::Menu(MenuAction::Game), 3000);
    let tok = b.voice_req;
    assert!(tok != 0);
    ev(&mut b, AppEvent::Speech { token: tok, audio: Some(crate::types::Audio(vec![1, 2, 3])) }, 3100);
    assert_eq!(b.voice_playing, Some(tok));
    b.calls.clear();
    // 开场白还在念，毛球就进了扑击范围：扑一下、换气泡，但不能把开场白掐掉
    ev(&mut b, AppEvent::Cursor { x: 120.0, y: 60.0 }, 3500);
    assert!(b.shot.is_some_and(|(s, _)| s == Shot::Jump));
    assert!(!b.calls.iter().any(|c| c == "stop"), "{:?}", b.calls);
    assert_eq!(b.voice_playing, Some(tok));
}
