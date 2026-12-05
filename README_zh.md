[English](README.md) | 简体中文

# tray

系统托盘 / 菜单栏图标支持，拆分为框架无关内核与轻量宿主适配层。

- 一套 API 覆盖 macOS、Windows 和 Linux：每个平台都有原生菜单（Linux 上 `DBusMenu`、macOS 上 `NSMenu`、Windows 上 `HMENU`）。
- `tray-core`：不依赖任何 UI 框架。拥有事件、图标、菜单与选项数据模型、菜单解析和原生平台后端。后端把原生事件上报到宿主提供的通道，宿主在自己的事件循环里泵送该通道。
- `tray-host-gpui`：GPUI 适配层。菜单项携带 GPUI `Action`（经由正常的 action 管线分发）或普通回调，因此托盘菜单的行为与应用菜单、快捷键路径一致。每个操作都接受所选 GPUI flavor 的 `gpui::App`。
- 托盘永不阻塞启动。当平台没有可用托盘（例如未装 AppIndicator 扩展的 GNOME），`Tray::is_available()` 返回 `false`，应用照常运行。

## 用法

```toml
[dependencies]
gpui-kit = "0.8"
tray-host-gpui = { version = "0.1", default-features = false, features = ["gpui-kit"] }
```

```rust
use gpui_kit::*;
use tray_host_gpui::*;

actions!(demo, [ShowWindow, Quit]);

fn main() {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);

        let tray = Tray::new(
            cx,
            TrayOptions::builder("demo.tray")
                .with_left_click(LeftClick::Action(std::sync::Arc::new(ShowWindow)))
                .with_tooltip("Demo")
                .build(),
        )
        .expect("failed to create tray");
        tray.set_menu(cx, tray_menu(|m| {
            m.action(ShowWindow, "Show Window");
            m.separator();
            m.action(Quit, "Quit");
        }))
        .expect("failed to set menu");
    });
}
```

`Tray::new` 必须在 GPUI 线程上运行，即在 `application().run(|cx| ..)` 内部，与其他进入应用状态的句柄一致。托盘是 `!Send` 的：类型在编译期强制其背后原生句柄的主线程约束。左键行为在创建时经 `TrayOptions` 固定——Linux 后端在注册 StatusNotifierItem 时将其烘焙进去。`remove()` 之后，任何克隆上的操作都会报告 `TrayError::Closed`。

框架无关程序直接使用 `tray-core`：构造选项，经由 [`tray_core::PlatformTrayBackend::create`] 创建后端，在自己的事件循环里运行返回的驱动，并自行分发转发的 [`tray_core::TrayEvent`]。

## 框架集成

内核拥有数据模型与原生后端，各宿主仅附加本框架接线。GPUI 宿主接受所选 flavor 的 `gpui::App` 并经桥接任务泵送原生事件，无需显式泵送；egui 宿主在每轮更新中泵送一次并自行安排唤醒。两类句柄均绑定各自 UI 线程，不可用平台经可用性返回而不阻塞启动。仅提供 GPUI 与 egui 适配层，其余框架直接基于内核实现各自泵送。内核与宿主之间没有共享服务，同进程混用各层依然一致；仅在图标本身需要消失时才需移除。

## 选择 GPUI flavor（仅 host crate）

恰好选择一个，且必须与应用自身构建所用的 GPUI 一致——托盘接受该 flavor 的 `gpui::App` 并分发该 flavor 的 `Action`。`tray-core` 没有 flavor：它完全不依赖 UI 框架。

| Feature     | 绑定的 GPUI                        |
| ----------- | ----------------------------------- |
| `gpui-kit`  | GPUI Kit 快照（`gpui-pre`）         |
| `gpui-fast` | GPUI Fast（`gpui-fast`）            |

`gpui-kit` 是默认项。选择另一项意味着关闭默认 features：

```toml
tray-host-gpui = { version = "0.1", default-features = false, features = ["gpui-fast"] }
```

## 平台说明

| 平台    | 后端                           | 左键行为                              | 菜单        |
| ------- | ------------------------------ | ------------------------------------- | ----------- |
| Linux   | `ksni`（StatusNotifierItem）   | 菜单 / 动作，创建时固定（`TrayOptions`） | `DBusMenu`  |
| macOS   | `objc2` `NSStatusItem`         | 菜单 / 动作，创建时固定（`TrayOptions`） | `NSMenu`    |
| Windows | `tray-icon`（`Shell_NotifyIcon`） | 菜单 / 动作，创建时固定（`TrayOptions`） | `HMENU`     |

Linux 上菜单由桌面 shell 绘制，因此只有会话提供 StatusNotifierItem host 时托盘图标才会出现。协议走 session D-Bus，同一份代码同时服务 Wayland 与 X11：KDE Plasma 原生托管托盘；GNOME 需要 AppIndicator 扩展；wlroots 合成器（Hyprland、Sway 等）需要提供 SNI host 的面板，如 waybar 的 `tray` 模块。当 host 消失（扩展开关、shell 重启），托盘报告 `Unavailable` 但保持注册——host 回来后图标自动重新注册，无需重启应用。

平台契约详见 `docs/archive/platform-limitations.md`：Linux 事件 `position` 是激活*提示*（尤其 Wayland 上多为 `(0, 0)`），缩放因子恒为标称 `1.0` 且无矩形上报；Windows 上接受不等于落位（以 `rect()` 区分）；macOS 激活不带矩形。激活坐标仅是提示，绝不能用作弹窗锚点。

### 桌面环境指引（Linux）

`tray_probe` 的注册失败与会话缺失的环节一一对应；按合成器的详细矩阵见
`docs/archive/linux-compositor-hosts.md`：

| 环境 | 要求 | 探针结果 |
| ---- | ---- | -------- |
| KDE Plasma（Wayland/X11） | 无——shell 原生托管 | 注册成功，图标可见 |
| GNOME 未装 AppIndicator | 启用 AppIndicator 扩展 | `Watcher`/`WontShow` → `Unavailable(NoStatusNotifierHost)` |
| GNOME + AppIndicator | 扩展已启用 | 注册成功；提示/提醒渲染依 host 而异 |
| Hyprland / Sway（wlroots） | 提供 SNI host 的面板（如 waybar `tray`） | 面板运行后注册成功，否则 `Watcher`/`WontShow` |
| 无头 / 无会话总线 | 会话 D-Bus | `Dbus` → `Unavailable(Native(...))` |
| 沙箱未转发总线 | 转发 session bus | `Dbus` 失败——并非缺少扩展 |

### Windows 恢复与首加落位

shell 回归时 `tray-icon` 会自行重注册图标（其窗口过程处理 `TaskbarCreated`
广播），库内无需监听；矩形缓存随下一次事件刷新。`NIM_ADD` 之后库内以单次矩形
查询判定首加落位：可查询 → `Available`；不可查询 → `Registering`（"已接受未落
位"）。复显（`set_visible(true)`）或首个携带矩形的事件将其翻转为 `Available`
——库内不做定时轮询；探针的 `--renotify` 保留手工复显验证。重注册失败仍报告
`Unavailable`，而非静默成功。

## 示例

`examples/tray_demo` 展示带原生菜单、生成图标、提示与左键接线的托盘图标：

```bash
cargo run -p tray-gpui-examples --bin tray_demo
```

`examples/tray_probe` 绕过托盘 crates（与 GPUI），用于隔离平台故障：Windows 上探测 `Shell_NotifyIcon` 落位，Linux 上注册裸 `StatusNotifierItem` 并区分三种注册失败原因——无 session D-Bus、无 watcher、有 watcher 无 host：

```bash
cargo run -p tray_probe
```

`examples/tray_matrix` 针对真实桌面会话运行脚本化验证场景，每个场景对应 `docs/archive/platform-limitations.md` 中的一条平台行为——事件提示、watcher 离线/在线恢复（`--expect-flip <secs>` 在 `Unavailable → Available` 翻转始终不发生时以非零退出）、`set_*`/`bind_menu` 实时更新、`LeftClick::Menu` + `show_menu()` 探针、`request_attention`，以及确定性的 `remove()`：

```bash
cargo run -p tray-gpui-examples --bin tray_matrix -- events
cargo run -p tray-gpui-examples --bin tray_matrix -- recovery --expect-flip 60
cargo run -p tray-gpui-examples --bin tray_matrix -- live-update --tick 3
cargo run -p tray-gpui-examples --bin tray_matrix -- left-menu
cargo run -p tray-gpui-examples --bin tray_matrix -- attention --tick 5
cargo run -p tray-gpui-examples --bin tray_matrix -- remove --hold 15
```

## License

Apache-2.0
