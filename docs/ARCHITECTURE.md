# 架构说明

`hakimi-pet-rs` 是纯 Rust + 原生 Win32 + `tiny-skia` 实现的 Windows 桌面宠物，无 WebView / Electron 依赖，零异步运行时（不用 tokio）。

## 线程模型

- **UI 线程（`platform`）**：Win32 消息循环、分层透明主窗口、托盘与右键菜单、快捷操作面板、迷你音量浮窗、聊天输入框、原生设置窗口、小道具窗口与看屏/工具确认框。每帧驱动 `Handler::frame` → `Handler::render` → `UpdateLayeredWindow`。
- **高精度调度（`platform/hrtimer.rs`）**：使用 `CreateWaitableTimerExW(CREATE_WAITABLE_TIMER_HIGH_RESOLUTION)` + `MsgWaitForMultipleObjectsEx` 统一调度帧回调、物理步进、备忘录/提醒/番茄钟与摸鱼监督，避免 `SetTimer` 15.6 ms 抖动与 CPU 空转。
- **工作线程（`services`）**：网络请求（AI 聊天、天气、GitHub 更新检查）、TTS 合成与流式 SSE 接收、音频解码播放与节拍分析、后台缓存维护。结果一律经 `EventSender`（`PostMessageW`）投递回 UI 线程再调 `Handler::event`。

## 目录结构

```text
src/
  main.rs                 程序入口（--event IPC 客户端、panic 日志钩子、配置加载）
  types.rs                跨模块共享类型与 Handler 接口
  assets.rs               include_dir 内嵌立绘、换装与内置语音资源
  app.rs                  Handler 集成：串联 Behavior 与 Renderer，启动后台服务
  core/                   数据模型、持久化与安全
    config.rs             config.json 宽松解析、未知字段保留、Arc<Config> 共享快照
    secret.rs             Windows DPAPI（CurrentUser）API Key 透明加解密与旧明文迁移
    legacy_cleanup.rs     旧版 Electron 残留精确白名单扫描与清理
    paths.rs              %APPDATA%\hakimi-pet 路径与按角色包隔离的数据目录
    log.rs                hakimi.log 轮转、HAKIMI_TRACE 追踪、单行 200 字截断与 1 分钟去重
    save.rs               save.json 原子写盘（.tmp + rename）
    stats.rs              饥饿/心情/精力/亲密度数值与等级
    memo.rs               memo.json 备忘录存储、重复规则与到点轮询
    memory.rs             memory.json 长期记忆（上限 60、去重与墓碑机制）
    costume.rs            内置 8 套整套换装清单与名称归一化
    skin.rs               自定义角色包清单扫描、语音/台词覆盖与切换
    skin_import.rs        .zip 角色包安全校验（防 Zip Slip）与导入
    usage.rs              每日云端 Token / TTS 字数消耗统计与每日上限
    session.rs            单次会话活跃/互动摘要（供周报与状态展示）
  platform/               Win32 窗口、系统集成与原生交互 UI
    mod.rs                主窗口入口、共享状态与消息泵
    win.rs                高频 Win32 调用安全封装（集中收口 unsafe）
    window.rs             主窗口创建、DIB/UpdateLayeredWindow 贴图与多屏 DPI
    timer.rs              rearm/hrtimer/唤醒源调度、物理步进、爬窗与小道具
    input.rs              主窗口 wndproc、鼠标/拖拽/滚轮/拖入角色包/热键/电源消息
    commands.rs           WinCmd 执行、菜单后置动作、更新检查弹窗与角色包导入
    hrtimer.rs            高精度可等待定时器封装
    ipc.rs                单实例互斥锁与 `--event` 命名管道 / 窗口消息转发
    menu.rs               数据驱动右键/托盘菜单表（MENU）与动态状态函数
    quick_panel/          自定义自绘右键快捷面板（mod / paint / events）
    panel_icons.rs        快捷面板矢量图标绘制
    volume.rs             独立迷你音量调节浮窗（语音/伴奏滑块 + 静音）
    chat.rs               自绘聊天输入框（Esc 取消、回车发送、防焦点劫持）
    roast.rs              看屏吐槽（可自定义全局热键、冲突冒泡提示、内存截图与缩略图确认）
    tool_confirm.rs       聊天「打开本机程序」白名单二次确认对话框
    settings/             原生 Win32 设置窗口（comctl32 v6 ActCtx，按需创建/销毁）
      mod.rs              窗口生命周期、布局与保存主控
      controls.rs         Win32 控件常量、配色常量与轻量控件读写封装
      wndproc.rs          消息处理与控件命令分发
      ai_page.rs          AI 聊天页（预设、模型列表与测试连接）
      voice_page.rs       语音页（声线、双滑块音量与试听）
      general_page.rs     常规页（热键、编码助手、旧版残留清理与检查更新）
      logic.rs            服务商预设、模型检测与字段校验纯逻辑
      memo_page.rs        备忘录管理页
      report_page.rs      每周陪伴报告预览与导出页
      paint.rs            奶油主题自绘按钮、圆角框与导航栏
    memo_menu.rs          动态备忘录子菜单
    mind_menu.rs          「她的记忆」子菜单与清空确认
    skin_menu.rs          动态角色包子菜单与文件夹导入
    report.rs             周报汇总生成与导出
    perch.rs              爬前台窗口（资格判断与跟随）
    toy.rs                小鱼干/罐头/逗猫棒分层道具窗口
    watch.rs              摸鱼监督（直接调 Win32 user32 检测前台窗口/进程）
    timers.rs             喝水/起身/下班提醒与番茄钟计时
    power.rs              省电探测（隐藏/全屏/锁屏/电池状态）
    sense.rs              场景感知（键鼠活跃、久坐离开、全屏与媒体播放）
    sys.rs                自启注册表、DPI、打开目录/网址与宽字符辅助
  services/               外部网络、AI、音频与系统集成服务
    net.rs                ureq HTTP 客户端、系统代理探测、环回直连与 Key 脱敏
    ai.rs                 Gemini / OpenAI 兼容聊天、联网搜索、看屏吐槽与测试连接
    actions.rs            聊天中可触发的安全动作解析（提醒、换装、音量、白名单程序）
    emotion.rs            AI 回复情绪标签提取（含流式 TagStream）与关键词兜底
    mind.rs               聊天长期记忆后台提取与每日主动关心
    memo_parse.rs         中文自然语言备忘时间解析（本地规则优先，复杂表达回退 AI）
    tts/                  MiMo（mimo / stream SSE）+ sovits + cache（硬链接去重/旧 WAV 迁移）+ latency
    audio.rs              rodio 混音播放、流式 PCM 播放、实时嘴型 RMS 采样与音乐压低
    livebeat.rs           系统音频回环捕获与实时节拍检测
    songs.rs              songs 文件夹本地音乐扫描与筛选
    weather.rs            wttr.in 天气拉取与播报缓存
    coding_hooks.rs       一键接入/撤销 Claude Code 与 Codex 编码助手通知 Hook
    update.rs             GitHub Releases 最新版本检查与更新摘要解析
  render/                 纯 CPU 软渲染（tiny-skia）
    mod.rs                场景合成、帧脏检测、贴片叠加、气泡与状态卡绘制
    sprites.rs            按需立绘解码与 LRU 缓存（含水手服分层与换装回退）
    live.rs               伪 Live2D 呼吸/微摆网格变形与眼/嘴贴片覆盖
    skin_loader.rs        自定义角色包立绘按需加载、等比缩放与缓存隔离
    anim.rs               缓动函数与待机/弹跳/摇晃变换曲线
    dance.rs              舞谱动作关键帧插值
    shapes.rs             粒子特效与装饰矢量图形
    text.rs               中文自动换行、气泡测量与文字光栅化
    toy.rs                小鱼干/逗猫棒道具绘制
    report.rs             每周陪伴报告长图渲染
    perf.rs               HAKIMI_TRACE=1 每 5 秒输出渲染耗时、帧间隔与进程 CPU 统计
  behavior/               纯状态机与互动逻辑（无 Win32 依赖，可离线单测）
    mod.rs                主状态机、气泡管理、数值结算与自主行为调度
    mouse.rs              点击/拖拽/甩动/摸头/滚轮撸猫/Ctrl+滚轮调音
    menu.rs               右键菜单动作分发与快捷换装
    play.rs               抛小鱼干、逗猫棒小游戏、签到、天气与爬窗口
    chat.rs               聊天流程、流式状态与无 Key 引导
    chatvoice.rs          聊天分段预合成与「音字同步」队列
    emotion.rs            情绪表情保持、长期记忆聊天口令与主动关心调度
    memo.rs               备忘录响铃、点击确认与双击稍后提醒
    dance.rs / beat.rs    舞谱表、节拍对齐与鼓点合成
    routine.rs            固定动作编排
    live.rs               眨眼、嘴型同步与灵动参数推进
    sense.rs              节日/生日/离开回归问候与录屏隐私暂缓
    external.rs           编码助手 Hook 等外部 IPC 事件反应
    skin.rs               角色包切换与台词覆盖
    fx.rs / lines.rs / scene.rs  粒子、内置台词库与场景构建
```

## 核心数据流与约定

### 配置与安全
- 配置文件位于 `%APPDATA%\hakimi-pet\config.json`（缺失字段自动回退默认值，未知字段原样保留）。
- `core::config::get()` 返回共享只读 `Arc<Config>`，写入（`update` / `replace`）通过写锁原子替换快照。
- `apiKey` 与 `tts.apiKey` 经 `core::secret` 使用 Windows DPAPI（CurrentUser）加密为 `dpapi:<base64>` 落盘；加载旧明文或 `.bak` 备份时自动迁移为密文；角色包导出与日志绝不包含任何 Key。

### 右键菜单与快捷面板
- 右键 / 托盘菜单由 `platform/menu.rs` 的 `MENU` 表数据驱动，动态文案、勾选状态与禁用状态由 `label` / `checked` / `enabled` 纯函数计算。
- `platform/quick_panel.rs` 提供可视化快捷操作面板；平台层把所有 `MenuAction` 先交给 `Handler::event`，再在 `after()` 中执行窗口/系统级动作（显示隐藏、番茄钟、开机自启、设置窗口、打开目录、热键同步等）。

### TTS 语音与缓存
- 默认声线优先命中内嵌 Ogg Vorbis 固定台词；在线合成支持 MiMo（`clone` 一次性 mp3、`preset`/`design` SSE 流式 pcm16）与本机 GPT-SoVITS。
- `tts-cache` 每句写入主键与 `T` 前缀文本别名（硬链接共享物理空间），淘汰按 Win32 底层 File ID 统计唯一物理字节，启动后台线程自动清理旧 `.wav` 并裁剪至 ≤ 40 MB / ≤ 400 句。
- AI 与 TTS 错误日志统一经 `core::log::log_error_dedup` 压缩为单行、截断 200 字、脱敏 Key 并在 1 分钟内去重计数。

### 角色包与换装
- 内置 8 套换装清单在 `core/costume.rs`（默认奶白水手服 `sailor` 走分层立绘 + 尾/星独立层）。
- 自定义角色包位于 `%APPDATA%\hakimi-pet\skins\<id>\`，按需解码并带 `skin:<version>:` 缓存隔离，聊天记录与长期记忆自动隔离到 `skins-data\<id>\`；支持通过 `core/skin_import.rs` 导入 `.zip` 包。

### 开发与构建约定
- 工具链：Rust Edition 2024（Windows 平台）；CI 在 `windows-latest` 运行 `cargo test --release` 与 `cargo clippy --release --all-targets -- -D warnings`。
- 渲染缓存按需解码，不在启动时全量解码所有换装立绘；开启 `HAKIMI_TRACE=1` 可在 `hakimi.log` 观察渲染耗时、帧率与 TTS 各阶段延迟。
