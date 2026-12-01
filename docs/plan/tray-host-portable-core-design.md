# tray 通用内核 + 宿主适配层改造设计

> 状态：已实施（`tray-core` / `tray-host-gpui` 拆分完成，平台后端下沉为驱动，纯净性脚本见 `scripts/check-core-purity.sh`）
> 日期：2026-12-01
> 参照基线：`crates/compograph/docs/plan/compograph-host-portable-core-design.md`；
> 先行验证：`crates/autostart` 已按同一模式完成 `autostart-core` / `autostart-host-gpui` 拆分（含 `scripts/check-core-purity.sh` 与虚拟 workspace 布局），本设计复用其结论与步骤形状
> 约束：不做向后兼容，不保留 legacy shim；只按职责拆分，不建 v2 替代模块；改造期间不升级任何版本号与 GPUI 快照 pin

---

## 1. 结论

能改，但工作量明显大于 autostart，更接近 compograph 的复杂度。

autostart 的框架耦合只有一个（`&mut gpui::App` 形参加线程检查），而 tray 的 GPUI 足迹贯穿三层：菜单模型直接持有 `Action` 与回调（`menu.rs`）、运行时通过 `AsyncApp::update` 做事件分发（`runtime.rs`）、三个平台后端各自拥有 `cx.spawn` 桥接任务并消费 `Keystroke`/`SharedString`。好消息是现有分层已经给出干净接缝：`TrayBackend` trait、`ResolvedMenu` 渲染快照、平台分发器 `PlatformTrayBackend`，改造即把已存在的纯数据部分与反应式布线断开，与 compograph 的四条接缝同构。

---

## 2. 现状依赖审计

| 位置 | GPUI 足迹 | 性质 |
|---|---|---|
| `event.rs` | 无（纯数据与几何量） | 纯净，直接进内核 |
| `icon.rs` | `SharedString`（仅具名字符串载体）、`TrayError` | 载体替换后纯净 |
| `options.rs` | `SharedString`（id、标题、提示） | 载体替换后纯净 |
| `error.rs` | `SharedString`（错误载荷） | 载体替换后纯净 |
| `menu.rs` | `Action`（分发目标）、`Keystroke`（快捷键展示）、`App`（回调签名与单测宏） | 模型纯净，分发耦合；需拆分 |
| `backend.rs` | `SharedString`（tooltip/title 参数） | 签名替换后纯净 |
| `runtime.rs` | `App`/`AsyncApp`（分发与订阅通知）、`TrayBackend` 转发 | 状态机纯净，执行器耦合；需拆分 |
| `platform/linux.rs`、`macos.rs`、`windows.rs` | 各自持有 `gpui::Task` 桥接、`cx.spawn`/`to_async` 建桥、`Keystroke` 转平台快捷键、`SharedString` | 原生图标与菜单代码框架无关，桥接与转换耦合；按平台逐个下沉 |
| `platform/null.rs` | 仅 `App`/`SharedString` 签名 | 随 trait 签名自动解耦 |
| `lib.rs`（`Tray`、`LeftClick`、`bind_menu`、`on_event`） | `App`、`Entity`、`Subscription`、`dispatch_action` | 宿主层，整体移入 host |

---

## 3. 目标架构

单内核加单宿主（tray 体量不需要 compograph 式的多 crate 内核）：

```text
crates/tray/
├── Cargo.toml              # 虚拟 workspace 清单；gpui 后端 pin 留在
│                           # [workspace.dependencies]（见 §6）
├── crates/
│   ├── core/               # tray-core：零 UI 框架依赖（见 §4）
│   └── host-gpui/          # tray-host-gpui：桥接、分发、绑定（见 §5）
├── examples/*              # 改调 host-gpui，行为不变
└── docs/plan/              # 本目录
```

依赖方向严格单向：`core ← host-gpui ← examples`；未来 `host-slint` 等按需新增，互不依赖。纯净性脚本照抄 autostart 的 `check-core-purity.sh`，对 `tray-core` 做 `cargo tree` 扫查。

---

## 4. 内核的归属

以下整体或经载体替换后搬入 `core`，平台逻辑不动：

- 事件与几何：`event.rs` 原样搬入（`TrayEvent`、`TrayPoint`、`TrayRect` 等已纯净）。
- 图标、选项、错误：`icon.rs`、`options.rs`、`error.rs` 搬入，把 `SharedString` 换成 `String`。图标字节校验、ID 规则保持不变。
- 菜单模型：`menu.rs` 的 authored 模型与 `resolve_menu`（含重复 id 与冒号校验）搬入；`accelerator` 由 `Keystroke` 改为内核自有结构化数据（四个修饰键布尔加主键字符串，展示文本由内核生成），`Action` 与 `App` 回调从模型中移除。
- 后端 trait 与分发器：`backend.rs` 的 `TrayBackend` 与 `platform.rs` 的静态分发搬入，签名中的 `SharedString` 换成 `String` 或字符串切片；`null.rs` 随之搬入。
- 运行时状态：`runtime.rs` 的共享状态（可用性、可见性、处理器表、监听器表、关闭标志）搬入；其中依赖执行器的三处（动作分发、监听器通知、可用性变更通知）改为向调用方返回待分发事项，由 host 在主线程泵送，内核不再引用 `App`/`AsyncApp`。
- 平台原生部分：三平台后端的图标注册、菜单构建、原生事件接收搬入 `core`；`ksni` 的异步运行时是框架无关依赖，随 Linux 后端留在内核。

---

## 5. 宿主适配层的归属

`host-gpui` 只做三件事，禁止容纳平台逻辑：

- 分发与回调：内核的处理器表只记录“哪个条目被激活”，`Action` 分发（`LeftClick::Action`、菜单 `action`）与 `App` 回调的实际持有与执行全部留在 host；`resolve_menu` 拆分为内核的结构校验加 host 的分发表装配。
- 桥接任务：各平台后端的 `cx.spawn` 建桥、`AsyncApp::update` 泵送、`on_event` 的 `Subscription`、`bind_menu` 的 `Entity::observe` 全部移入 host；macOS 的 `Keystroke` 转键位等价物、Windows 的加速键构造、Linux 的快捷键分组所需 `Keystroke` 解析由 host 在建菜单时一次性译为内核加速键数据后传入。
- 双风味开关：现状 `gpui-kit` / `gpui-fast` 互斥 feature 与 `extern crate … as gpui` 别名原样保留在 host，内核侧彻底删除 GPUI 依赖。

---

## 6. 实施步骤与验收

| 步骤 | 内容 | 验收 |
|---|---|---|
| M1 | 建 workspace 与 `core` 骨架：搬入事件、图标、选项、错误（载体替换为 `String`），加纯净性脚本 | `cargo tree -p tray-core` 无框架依赖；单测通过 |
| M2 | 菜单与后端 trait 内核化：加速键结构化、分发表拆分、trait 签名去 `SharedString`；`null` 后端随迁 | `resolve_menu` 校验单测在无 GPUI 下全绿 |
| M3 | 运行时内核化：分发事项改为返回值，host 接管泵送与通知 | 现有运行时语义不变 |
| M4 | 三平台后端逐个下沉（建议按 Linux、Windows、macOS 顺序，每平台独立可验证），host 重建桥接与转换 | 三平台 demo 行为不变；视觉与交互回归通过 |
| M5 | 文档与收尾：README（core 直用与 host 用法）、demo 改调、锁文件刷新、pin 与主仓一致性确认 | `cargo clippy --all-targets`、`cargo test` 通过 |

根 manifest 转虚拟 workspace 时，把 `gpui-kit-backend` / `gpui-fast-backend` 的 pin 保留在 `[workspace.dependencies]`（autostart 已验证该写法可被 `script/check-submodule-pins.py` 正常检出），否则 host 的 pin 检查会误报缺失。

---

## 7. 风险与开放点

- 快捷键语义：`Keystroke` 含平台相关修饰键解释，内核加速键数据只保留“控制、 alt、shift、platform 四布尔加主键名”，各平台后端按现状映射规则消费，展示文本由内核统一生成，避免三平台各行其是。
- macOS 主线程：AppKit 调用期望主线程，host 的线程模型天然覆盖；core 文档需写明该平台约束，裸调用者自行保证。
- 菜单打开态更新：macOS 在 notify 时重建原生菜单、Windows 延迟到下次打开，该行为是平台事实，改造时原样保留在平台后端内，不抽象。
- 单测迁移：`menu.rs` 现有单测依赖 `gpui::actions!` 宏，内核化后改用纯数据断言（id 唯一性、冒号拒绝、嵌套解析），分发语义的测试上移到 host。
