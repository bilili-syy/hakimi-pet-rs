//! 设置窗口的 Win32 控件常量、配色常量与轻量控件读写封装。
use super::super::sys::wide;
use crate::core::memo::Repeat;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GetDlgItem, GetWindowTextLengthW, GetWindowTextW, MESSAGEBOX_STYLE, MessageBoxW, SendMessageW, SetWindowTextW,
};
use windows::core::{PCWSTR, w};

pub(super) const CLASS: PCWSTR = w!("HakimiPetRsSettings");
/// 客户区逻辑尺寸（96 DPI 下的像素）
pub(super) const W: f32 = 540.0;
pub(super) const H: f32 = 626.0;
/// 后台结果回窗口
pub(super) const WM_RESULT: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 20;
/// 试听用的音频 token（行为层不认识它，AudioDone 会被忽略）
pub(super) const TEST_TOKEN: u64 = u64::MAX - 7;

// ---- 原始 Win32 常量（windows crate 里类型五花八门，这里统一成 u32）
pub(super) const WS_TABSTOP: u32 = 0x0001_0000;
pub(super) const WS_VSCROLL: u32 = 0x0020_0000;
pub(super) const ES_MULTILINE: u32 = 0x4;
pub(super) const ES_PASSWORD: u32 = 0x20;
pub(super) const ES_AUTOVSCROLL: u32 = 0x40;
pub(super) const ES_AUTOHSCROLL: u32 = 0x80;
pub(super) const ES_NUMBER: u32 = 0x2000;
pub(super) const BS_DEFPUSHBUTTON: u32 = 0x1;
pub(super) const BS_OWNERDRAW: u32 = 0xB;
pub(super) const LBS_OWNERDRAWFIXED: u32 = 0x10;
pub(super) const LBS_HASSTRINGS: u32 = 0x40;
pub(super) const WM_CTLCOLOREDIT: u32 = 0x133;
pub(super) const WM_CTLCOLORLISTBOX: u32 = 0x134;
pub(super) const WM_DRAWITEM: u32 = 0x2B;
pub(super) const WM_ERASEBKGND: u32 = 0x14;
pub(super) const EN_SETFOCUS: u32 = 0x100;
pub(super) const EN_KILLFOCUS: u32 = 0x200;
pub(super) const ODS_SELECTED: u32 = 0x1;
pub(super) const ODS_DISABLED: u32 = 0x4;
pub(super) const ODT_LISTBOX: u32 = 2;
pub(super) const ODT_BUTTON: u32 = 4;
pub(super) const BS_AUTOCHECKBOX: u32 = 0x3;
pub(super) const CBS_DROPDOWN: u32 = 0x2;
pub(super) const CBS_DROPDOWNLIST: u32 = 0x3;
pub(super) const CBS_AUTOHSCROLL: u32 = 0x40;
pub(super) const CBS_HASSTRINGS: u32 = 0x200;
pub(super) const SS_NOTIFY: u32 = 0x100;
pub(super) const SS_CENTERIMAGE: u32 = 0x200;
pub(super) const LBS_NOTIFY: u32 = 0x1;
pub(super) const LBS_NOINTEGRALHEIGHT: u32 = 0x100;
pub(super) const TBS_NOTICKS: u32 = 0x10;
pub(super) const CB_ADDSTRING: u32 = 0x143;
pub(super) const CB_GETCURSEL: u32 = 0x147;
pub(super) const CB_RESETCONTENT: u32 = 0x14B;
pub(super) const CB_SETCURSEL: u32 = 0x14E;
pub(super) const CBN_SELCHANGE: u32 = 1;
pub(super) const LB_ADDSTRING: u32 = 0x180;
pub(super) const LB_RESETCONTENT: u32 = 0x184;
pub(super) const WM_TIMER: u32 = 0x113;
pub(super) const LB_SETCURSEL: u32 = 0x186;
pub(super) const LB_GETCURSEL: u32 = 0x188;
pub(super) const LB_SETITEMHEIGHT: u32 = 0x1A0;
pub(super) const LBN_SELCHANGE: u32 = 1;
pub(super) const LBN_DBLCLK: u32 = 2;
pub(super) const EN_CHANGE: u32 = 0x300;
pub(super) const BM_GETCHECK: u32 = 0xF0;
pub(super) const BM_SETCHECK: u32 = 0xF1;
pub(super) const EM_SETPASSWORDCHAR: u32 = 0xCC;
/// 密码框的遮挡字符（U+2022 •）
pub(super) const PASSWORD_DOT: usize = 0x2022;
pub(super) const EM_LIMITTEXT: u32 = 0xC5;
pub(super) const EM_SETCUEBANNER: u32 = 0x1501;
pub(super) const TBM_GETPOS: u32 = 0x400;
pub(super) const TBM_SETPOS: u32 = 0x405;
pub(super) const TBM_SETRANGE: u32 = 0x406;
pub(super) const WM_HSCROLL: u32 = 0x114;
pub(super) const WM_CTLCOLORSTATIC: u32 = 0x138;
pub(super) const WM_CTLCOLORBTN: u32 = 0x135;
pub(super) const WM_SETCURSOR: u32 = 0x20;
pub(super) const WM_DPICHANGED: u32 = 0x2E0;
pub(super) const IDOK: i32 = 1;
pub(super) const IDCANCEL: i32 = 2;

// ---- 控件 id
pub(super) const ID_LIST: i32 = 100;
pub(super) const ID_PROVIDER: i32 = 110;
pub(super) const ID_KEY: i32 = 111;
pub(super) const ID_KEY_SHOW: i32 = 112;
pub(super) const ID_KEY_LINK: i32 = 113;
pub(super) const ID_MODEL: i32 = 114;
pub(super) const ID_BASE: i32 = 115;
pub(super) const ID_PROXY: i32 = 116;
pub(super) const ID_USER: i32 = 117;
pub(super) const ID_TEST: i32 = 118;
pub(super) const ID_TEST_RESULT: i32 = 119;
pub(super) const ID_NOTE: i32 = 120;
pub(super) const ID_TTS_ON: i32 = 130;
pub(super) const ID_CHAT_VOICE: i32 = 131;
pub(super) const ID_SPEAK: i32 = 132;
pub(super) const ID_TTS_KEY: i32 = 133;
pub(super) const ID_TTS_KEY_SHOW: i32 = 134;
pub(super) const ID_TTS_LINK: i32 = 135;
pub(super) const ID_MODE: i32 = 136;
pub(super) const ID_VOICE: i32 = 137;
pub(super) const ID_STYLE: i32 = 138;
pub(super) const ID_VOLUME: i32 = 139;
pub(super) const ID_VOLUME_LABEL: i32 = 140;
pub(super) const ID_PLAY: i32 = 141;
pub(super) const ID_PLAY_RESULT: i32 = 142;
pub(super) const ID_VOICE_LABEL: i32 = 143;
pub(super) const ID_MUSIC_VOLUME: i32 = 144;
pub(super) const ID_MUSIC_VOLUME_LABEL: i32 = 145;
pub(super) const ID_MUTE: i32 = 146;
pub(super) const ID_SOVITS_URL: i32 = 167;
pub(super) const ID_FOOD_CAP: i32 = 168;
pub(super) const ID_USAGE: i32 = 169;
pub(super) const ID_AUTOSTART: i32 = 150;
pub(super) const ID_FS_HIDE: i32 = 166;
pub(super) const ID_ROAST: i32 = 173;
pub(super) const ID_ROAST_HOTKEY: i32 = 177;
pub(super) const ID_CLEAN_LEGACY: i32 = 178;
pub(super) const ID_CODING_HOOK: i32 = 174;
pub(super) const ID_CODING_STATUS: i32 = 175;
pub(super) const ID_STREAM_PRIVACY: i32 = 176;
pub(super) const ID_SCALE: i32 = 151;
pub(super) const ID_FPS: i32 = 164;
pub(super) const ID_BIRTHDAY: i32 = 165;
pub(super) const ID_CITY: i32 = 152;
pub(super) const ID_MOYU: i32 = 153;
pub(super) const ID_MOYU_MIN: i32 = 154;
pub(super) const ID_MOYU_POMO: i32 = 155;
pub(super) const ID_WATER: i32 = 156;
pub(super) const ID_STAND: i32 = 157;
pub(super) const ID_OFFWORK: i32 = 158;
pub(super) const ID_DATADIR: i32 = 160;
pub(super) const ID_FORGET: i32 = 161;
pub(super) const ID_RAWFILE: i32 = 162;
pub(super) const ID_RELOAD: i32 = 163;
pub(super) const ID_DEFAULTS: i32 = 170;
pub(super) const ID_UPDATE: i32 = 171;
pub(super) const ID_UPDATE_RESULT: i32 = 172;
pub(super) const ID_MEMO_LIST: i32 = 180;
pub(super) const ID_MEMO_TEXT: i32 = 181;
pub(super) const ID_MEMO_DATE: i32 = 182;
pub(super) const ID_MEMO_TIME: i32 = 183;
pub(super) const ID_MEMO_REPEAT: i32 = 184;
pub(super) const ID_MEMO_NEW: i32 = 185;
pub(super) const ID_MEMO_SAVE: i32 = 186;
pub(super) const ID_MEMO_DONE: i32 = 187;
pub(super) const ID_MEMO_DEL: i32 = 188;
pub(super) const ID_MEMO_CLEAR: i32 = 189;
pub(super) const ID_MEMO_MSG: i32 = 190;
pub(super) const ID_REPORT_INFO: i32 = 191;
pub(super) const ID_REPORT_MAKE: i32 = 192;
pub(super) const ID_REPORT_OPEN: i32 = 193;
pub(super) const ID_REPORT_MSG: i32 = 194;
/// 周报页记忆勾选框 700..706
pub(super) const ID_REPORT_MEM0: i32 = 700;
/// 灰色说明文字
pub(super) const ID_HINT0: i32 = 200;
/// 粗体标题
pub(super) const ID_TITLE0: i32 = 300;
/// 普通标签
pub(super) const ID_LABEL0: i32 = 400;

pub(super) const PAGES: [&str; 5] = ["AI 聊天", "语音", "常规", "备忘录", "周报"];
pub(super) const REPEATS: [(Repeat, &str); 4] = [
    (Repeat::None, "不重复"),
    (Repeat::Daily, "每天"),
    (Repeat::Workday, "工作日"),
    (Repeat::Weekly, "每周"),
];
pub(super) const SPEAK: [(&str, &str); 3] = [("all", "所有气泡都念"), ("chat", "只念聊天回复"), ("off", "都不念")];
pub(super) const MODES: [(&str, &str); 4] = [
    ("clone", "哈基米本人的声音（推荐）"),
    ("preset", "MiMo 预置音色"),
    ("design", "按下面的文字描述现设计"),
    ("sovits", "本机 GPT-SoVITS（不要 Key，用她的录音）"),
];
pub(super) fn mode_at(i: usize) -> &'static str {
    MODES[i.min(MODES.len() - 1)].0
}
pub(super) const VOICES: [&str; 2] = ["冰糖", "茉莉"];
pub(super) const SCALES: [(f32, &str); 5] = [
    (0.7, "小（70%）"),
    (0.85, "偏小（85%）"),
    (1.0, "标准（100%）"),
    (1.2, "偏大（120%）"),
    (1.5, "大（150%）"),
];
pub(super) const FPS: [(u32, &str); 3] = [(30, "30"), (60, "60"), (120, "120")];
/// MiMo 开放平台 API Keys 页（curl 200）
pub const MIMO_KEY_URL: &str = "https://platform.xiaomimimo.com/#/console/api-keys";

// 配色和桌宠气泡一套：奶油底、深棕字、橙色强调
pub(super) const TEXT: COLORREF = rgb(0x3a, 0x24, 0x16);
pub(super) const GREY: COLORREF = rgb(0x9a, 0x85, 0x73);
pub(super) const LINK: COLORREF = rgb(0xd9, 0x82, 0x2b);
pub(super) const OK_GREEN: COLORREF = rgb(0x2e, 0x8b, 0x4a);
pub(super) const ERR_RED: COLORREF = rgb(0xd0, 0x3b, 0x2f);
/// 右侧内容区底色
pub(super) const BG: COLORREF = rgb(0xff, 0xfb, 0xf4);
/// 左侧导航栏底色
pub(super) const SIDE: COLORREF = rgb(0xfb, 0xee, 0xdc);
/// 输入框底色
pub(super) const FIELD: COLORREF = rgb(0xff, 0xff, 0xff);
/// 输入框/分隔线描边
pub(super) const LINE: COLORREF = rgb(0xea, 0xd9, 0xc3);
/// 强调色（选中的导航、主按钮、聚焦的输入框）
pub(super) const ACCENT: COLORREF = rgb(0xf5, 0xa6, 0x23);
pub(super) const ACCENT_DOWN: COLORREF = rgb(0xdc, 0x8c, 0x10);
/// 次按钮
pub(super) const BTN: COLORREF = rgb(0xff, 0xf1, 0xdc);
pub(super) const BTN_DOWN: COLORREF = rgb(0xf6, 0xe0, 0xc2);
/// 左侧导航栏宽度（逻辑像素）
pub(super) const SIDE_W: f32 = 128.0;
/// 底部按钮区上面那条分隔线
pub(super) const FOOT_Y: f32 = H - 62.0;

pub(super) const X0: f32 = 140.0;
pub(super) const LW: f32 = 84.0;
pub(super) const FX: f32 = 228.0;
pub(super) const FW: f32 = W - FX - 18.0;

pub(super) const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

// ---------------------------------------------------------------- 控件小工具

pub(super) fn ctl(hwnd: HWND, id: i32) -> HWND {
    // SAFETY: `hwnd` 为当前设置父窗口句柄，`GetDlgItem` 仅按控件 ID 查询子控件句柄。
    unsafe { GetDlgItem(Some(hwnd), id).unwrap_or_default() }
}

pub(super) fn get_text(h: HWND) -> String {
    // SAFETY: `buf` 分配 `n + 1` 个 UTF-16 单元以容纳完整文本与 NUL 终止符，`GetWindowTextW` 写入不越界。
    unsafe {
        let n = GetWindowTextLengthW(h).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        let got = GetWindowTextW(h, &mut buf).max(0) as usize;
        String::from_utf16_lossy(&buf[..got.min(n)])
    }
}

pub(super) fn set_text(h: HWND, s: &str) {
    let w = wide(s);
    // SAFETY: `w` 为有效 NUL 结尾 UTF-16 缓冲区，在 `SetWindowTextW` 同步调用期间保持有效。
    unsafe {
        let _ = SetWindowTextW(h, PCWSTR(w.as_ptr()));
    }
}

pub(super) fn send(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: 调用方确保消息参数与任何指向栈上缓冲区的 `lp` 在同步 `SendMessageW` 调用期间有效。
    unsafe { SendMessageW(h, msg, Some(WPARAM(wp)), Some(LPARAM(lp))).0 }
}

pub(super) fn checked(h: HWND) -> bool {
    send(h, BM_GETCHECK, 0, 0) == 1
}

pub(super) fn set_checked(h: HWND, on: bool) {
    send(h, BM_SETCHECK, on as usize, 0);
}

pub(super) fn combo_fill(h: HWND, items: &[&str]) {
    send(h, CB_RESETCONTENT, 0, 0);
    for s in items {
        let w = wide(s);
        send(h, CB_ADDSTRING, 0, w.as_ptr() as isize);
    }
}

pub(super) fn combo_sel(h: HWND) -> usize {
    send(h, CB_GETCURSEL, 0, 0).max(0) as usize
}

pub(super) fn combo_set(h: HWND, i: usize) {
    send(h, CB_SETCURSEL, i, 0);
}

pub(super) fn cue(h: HWND, s: &str) {
    let w = wide(s);
    send(h, EM_SETCUEBANNER, 1, w.as_ptr() as isize);
}

pub(super) fn enable(h: HWND, on: bool) {
    // SAFETY: `EnableWindow` 仅切换控件启用状态，无效句柄由 Win32 安全忽略。
    unsafe {
        let _ = EnableWindow(h, on);
    }
}

pub(super) fn repaint(h: HWND) {
    crate::platform::win::invalidate(h, true);
}

pub(super) fn msgbox(owner: HWND, text: &str, flags: MESSAGEBOX_STYLE) -> i32 {
    let t = wide(text);
    // SAFETY: `t` 与静态标题字面量均为 NUL 结尾 UTF-16 字符串，`owner` 为当前设置窗口句柄。
    unsafe { MessageBoxW(Some(owner), PCWSTR(t.as_ptr()), w!("哈基米设置"), flags).0 }
}
