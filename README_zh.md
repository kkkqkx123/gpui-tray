[English](README.md) | 简体中文

# gpui-tray

为 [GPUI](https://github.com/zed-industries/zed) 应用提供的系统托盘 / 菜单栏图标集成。

- 一套 API 覆盖 macOS、Windows 和 Linux；每个操作都接受所选 GPUI flavor 的 `gpui::App`。
- 菜单项既可以携带 GPUI `Action`（走 GPUI 常规的动作分发管线），也可以只挂一个普通回调，
  因此托盘菜单的行为与应用菜单、快捷键路径完全一致。
- 三个平台都使用原生菜单：Linux 上是 `DBusMenu`，macOS 上是 `NSMenu`，Windows 上是 `HMENU`。
- 托盘永不阻塞启动。当平台没有可用的托盘时（例如 GNOME 未安装 AppIndicator 扩展），
  `Tray::is_available()` 返回 `false`，应用照常运行。

## 用法

```toml
[dependencies]
gpui-kit = "0.8"
gpui-tray = { version = "0.1", default-features = false, features = ["gpui-kit"] }
```

```rust
use gpui_kit::*;
use gpui_tray::*;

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

`Tray::new` 必须在 GPUI 线程上、在 `application().run(|cx| ..)` 内部创建，
与其他进入应用状态的句柄一致。`Tray` 是 `!Send` 的：类型层面强制了原生句柄的
主线程约束。左键行为通过 `TrayOptions` 在创建期固定——Linux 后端在注册
StatusNotifierItem 时就已写入该行为。

## GPUI flavor

必须且只能选择一个 flavor，并且要选应用自身所使用的那一个：托盘接收的是该 flavor 的
`gpui::App`，分发的也是该 flavor 的 `Action`。

| Feature     | 绑定的 GPUI                   |
| ----------- | ------------------------------ |
| `gpui-kit`  | GPUI Kit 的快照（`gpui-pre`）  |
| `gpui-fast` | GPUI Fast（`gpui-fast`）       |

默认是 `gpui-kit`。选择另一个 flavor 时需要关闭默认 feature：

```toml
gpui-tray = { version = "0.1", default-features = false, features = ["gpui-fast"] }
```

## 平台说明

| 平台   | 后端                              | 左键行为             | 菜单         |
| ------ | --------------------------------- | -------------------- | ------------ |
| Linux  | `ksni`（StatusNotifierItem）      | 菜单 / Action，创建期经 `TrayOptions` 固定 | `DBusMenu`   |
| macOS  | `objc2` `NSStatusItem`            | 菜单 / Action，创建期经 `TrayOptions` 固定 | `NSMenu`     |
| Windows | `tray-icon`（`Shell_NotifyIcon`） | 菜单 / Action，创建期经 `TrayOptions` 固定 | `HMENU`      |

Linux 上菜单由桌面 Shell 绘制，因此只有会话提供了 StatusNotifierItem 宿主时托盘图标才会出现。该协议走会话 D-Bus，同一条代码路径覆盖 Wayland 与 X11：KDE Plasma 原生支持；GNOME 需要安装 AppIndicator 扩展；wlroots 系合成器（Hyprland、Sway 等）需要自带 SNI 宿主的栏组件，例如 waybar 的 `tray` 模块。宿主中途消失（切换扩展、重启 shell）时，托盘上报 `Unavailable` 但保持注册——宿主回归后图标自动重新注册，无需重启应用。

两条 Linux 契约注记，详见 `docs/archive/linux-wayland-limitations.md`：Linux 事件携带的 `position` 只是 StatusNotifierItem 的激活 *hint*——许多宿主（尤其 Wayland 下）上报 `(0, 0)`——且 scale factor 恒为名义值 `1.0`；图标矩形不会被上报（`Tray::rect()` 返回 `None`）。

## 示例

`examples/tray_demo` 展示了一个带原生菜单、生成图标、提示文字和左键联动的托盘图标：

```bash
cargo run -p tray_demo
```

`examples/tray_probe` 绕过 gpui-tray（以及 GPUI）来隔离平台故障：Windows 上探测 `Shell_NotifyIcon` 的实际放置，Linux 上注册一个裸 `StatusNotifierItem`，并区分三种注册失败原因——没有会话 D-Bus、没有 watcher、有 watcher 但没有宿主：

```bash
cargo run -p tray_probe
```

`examples/tray_matrix` 针对真机会话运行脚本化验证场景，每个场景对应 `docs/archive/linux-wayland-limitations.md` 中记录的一条平台行为——事件坐标 hint、watcher 掉线/恢复（`--expect-flip <秒>` 在窗口内未观察到 `Unavailable → Available` 翻转时以非零码退出）、`set_*`/`bind_menu` 实时生效、`LeftClick::Menu` + `show_menu()` 探测、`request_attention`、确定性 `remove()`：

```bash
cargo run -p tray_matrix -- events
cargo run -p tray_matrix -- recovery --expect-flip 60
cargo run -p tray_matrix -- live-update --tick 3
cargo run -p tray_matrix -- left-menu
cargo run -p tray_matrix -- attention --tick 5
cargo run -p tray_matrix -- remove --hold 15
```

## 许可证

Apache-2.0
