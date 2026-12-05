# tray 补充 winc host（新增 CPUI 宿主适配层）设计

> 状态：待实施（本设计与代码改动同批交付）
> 日期：2026-12-05
> 参照基线：`gui-global-hotkey/crates/host-cpui`（同作者同系列的 CPUI 宿主，先例已验证）；
> 架构模板：`crates/host-egui`（tray 自身的显式 pump 宿主，与 CPUI 的帧驱动模型最接近）
> 约束：不改 `tray-core`（保持零 UI 框架依赖）；不启用任何 GPUI 风味；只新增一个 host crate 并在根 manifest 登记；不改任何版本号。

---

## 1. 结论

能补，且接缝干净。winc 是 CPUI 应用，gui-global-hotkey 已经用 `global-hotkey-host-cpui` 证明了「给框架无关内核配一个 CPUI 宿主」这条路线可行。tray 侧只需照同一形状补一个 `tray-host-cpui`：内核 `tray-core` 原样复用，宿主只负责 CPUI 接线——`Waker` 唤醒、`Action` 触发、带 `&mut Ui` 的回调、每帧 `pump`。

工作量小于 global-hotkey 的 CPUI 适配：tray 的 OS 事件由内核 driver 线程经 `flume` 通道送回，宿主不必处理进程级单例、`OnceCell` OS handler、注销转发与可用性重探测那套机制；tray 的宿主是「每实例自有 runtime + driver 线程 + 每帧 pump」，与 `host-egui` 同构，只是把 egui 的定时重绘换成 CPUI 的 `Waker`，把无参回调换成 `&mut Ui` 回调与 `Action` 触发。

---

## 2. 背景与三仓库关系

| 仓库 | 角色 | 内核 | 已有宿主 | 缺口 |
|---|---|---|---|---|
| `winc` | 应用（CPUI 桌面编辑器） | — | 自身用 CPUI，依赖 `cpui-render` / `cpui-icons` | 无系统托盘入口 |
| `gui-global-hotkey` | 系统级能力库（先例） | `global-hotkey-core`（零框架） | `host-gpui` / `host-egui` / **`host-cpui`** | 已覆盖 CPUI |
| `gui-tray` | 系统级能力库（本次对象） | `tray-core`（零框架） | `host-gpui` / `host-egui` | **缺 `host-cpui`** |

`global-hotkey-host-cpui` 的 README 明确写了 CPUI 宿主的契约：「pumps once per frame at the top of `App::ui` and can also trigger actions」。这正是 winc 需要的接线方式。tray 对齐该契约后，winc 即可像接入全局热键一样接入系统托盘。

**「补充 winc host」的准确含义**：不是修改 winc 源码，而是补齐 gui-tray 的 CPUI 宿主适配层，使 winc 这类 CPUI 应用具备可用的 tray host。本次改动全部落在 gui-tray 仓库。

> 项目规范来源说明：三个目标仓库及其关联仓库（gui-autostart、cpui）的默认分支均无 `AGENTS.md`。本次以仓库内既有 `docs/plan/` 设计文档、`winc/.github/CONTRIBUTING.md` 与现有代码惯例作为项目规范依据。

---

## 3. 目标架构

单内核 + 多宿主，依赖方向严格单向：`core ← host-{gpui,egui,cpui} ← examples`（examples 可选用任一宿主）。

```text
gui-tray/
├── Cargo.toml                      # 新增 tray-host-cpui、cpui 的 workspace 登记
├── crates/
│   ├── core/                       # tray-core：不动，零 UI 框架依赖
│   ├── host-gpui/                  # 不动
│   ├── host-egui/                  # 不动
│   └── host-cpui/                  # 本次新增
│       ├── Cargo.toml
│       └── src/
│           ├── lib.rs              # crate 文档 + 统一 re-export
│           ├── options.rs          # TrayOptions / LeftClick / builder
│           ├── menu.rs             # TrayMenu / builder / ActionTrigger / 加速器转换
│           ├── dispatch.rs         # HostState + dispatch_event
│           └── tray.rs             # Tray / TraySubscription / Waker 桥接
└── docs/plan/tray-host-cpui-design.md   # 本文件
```

`host-cpui` 依赖：`tray-core`、`cpui`、`flume`、`parking_lot`、`pollster`（复用 `host-egui` 的 async driver 执行方式）；开发依赖 `static_assertions`。不依赖任何 GPUI 风味。

---

## 4. 与两个参照物的取舍

| 维度 | `host-egui`（架构模板，取） | `global-hotkey-host-cpui`（CPUI 惯例，取） | `host-gpui`（不取） |
|---|---|---|---|
| runtime 归属 | 每实例自有 core runtime + driver 线程 + channel | 进程级单例（OS handler 只装一次） | 每实例，靠 `cx.spawn` |
| 事件回主线程的载体 | `flume` channel + `pump` | `flume` bridge + `pump` | `AsyncApp::update` |
| 帧间唤醒 | `ctx.request_repaint_after` 定时重绘 | 存 `Waker`，事件到达即 `wake()` | 异步任务常驻 |
| 分发目标 | 无参 `FnMut()` 回调 | `Action`（`ui.trigger`）+ `FnMut(&mut Ui, E)` 回调 | `gpui::Action` + `FnMut(&mut App)` |
| pump 签名 | `pump(&egui::Context)` | `pump(&mut Ui)` | 无（异步任务） |

结论：`host-cpui` 采用 host-egui 的 **runtime 所有权与 driver 线程模型**，叠加 global-hotkey-host-cpui 的 **Waker 唤醒 + Action/带 Ui 回调分发语义**。二者结合即为 CPUI 版的 tray 宿主。

---

## 5. host-cpui 职责与公开 API

宿主只做接线，禁止容纳平台逻辑（平台逻辑全在 `tray-core`）。

### 5.1 类型别名（menu.rs / dispatch.rs）

```rust
/// UI 线程内触发的 CPUI Action。`Action` 非 dyn-compatible（Copy + Eq + 'static），
/// 不能像 gpui host 那样存 Arc<dyn Action>，改为在构造时捕获进闭包，pump 时 ui.trigger。
pub type ActionTrigger = Box<dyn for<'a> Fn(&mut Ui<'a>) + Send + Sync + 'static>;
/// 菜单项回调，拿到 pumping 帧的 Ui。
type ItemCallback = Box<dyn for<'a> FnMut(&mut Ui<'a>) + Send + 'static>;
/// 事件订阅回调，拿到 Ui 以便触发 action / 操作 UI。
type Listener = Box<dyn for<'a> FnMut(TrayEvent, &mut Ui<'a>) + Send + 'static>;
```

### 5.2 Tray handle（tray.rs）

```rust
impl Tray {
    /// 在 CPUI 主线程创建；waker 通常取 ui.waker()，用于帧间事件唤醒。
    pub fn new(waker: Waker, options: TrayOptions) -> Result<Self, TrayError>;

    /// 每帧在 App::ui 顶部调用一次；刷新 waker、drain 待分发事件，返回分发条数。
    pub fn pump(&self, ui: &mut Ui) -> usize;

    pub fn id(&self) -> &TrayId;
    pub fn availability(&self) -> TrayAvailability;
    pub fn is_available(&self) -> bool;
    pub fn is_visible(&self) -> bool;
    pub fn rect(&self) -> Option<TrayRect>;
    pub fn on_event(&self, handler: impl for<'a> FnMut(TrayEvent, &mut Ui<'a>) + Send + 'static) -> TraySubscription;
    pub fn set_visible(&self, visible: bool) -> Result<(), TrayError>;
    pub fn set_icon(&self, icon: Option<TrayIcon>) -> Result<(), TrayError>;
    pub fn set_tooltip(&self, tooltip: Option<String>) -> Result<(), TrayError>;
    pub fn set_title(&self, title: Option<String>) -> Result<(), TrayError>;
    pub fn set_menu(&self, menu: TrayMenu) -> Result<(), TrayError>;
    pub fn show_menu(&self) -> Result<(), TrayError>;
    pub fn request_attention(&self, attention: bool) -> Result<(), TrayError>;
    pub fn remove(self);
}
```

`Tray` 带 `PhantomData<Rc<()>>` 刻意 `!Send`，与 host-egui / host-gpui 一致：backend 原生句柄绑定创建线程。

### 5.3 菜单 DSL（menu.rs）

对齐 host-gpui / global-hotkey-host-cpui，提供：`m.action(a, "Quit")`、`m.check(checked, a, "Flag")`、`m.callback("Run", |ui| …)`、`m.item(id,label).with_action(a)` / `.with_callback(cb)`、`m.separator()`、`m.submenu("More", |m| …)`，以及 `tray_menu(|m| …)` 入口。`with_accelerator(cpui::Shortcut)` 由 `accelerator_from_cpui` 转成内核 `TrayAccelerator`（修饰键映射 `ctrl/alt/shift/cmd→platform`，键名走 `cpui_key_name`，与 `hotkey_from_cpui` 同源）。

### 5.4 左键与选项（options.rs）

```rust
pub enum LeftClick {
    None,
    Menu,
    Action(ActionTrigger),   // ui.trigger(action)
    Callback(ItemCallback),  // 直接拿到 &mut Ui
}
```
builder 提供 `with_left_click(LeftClick)`、`with_left_action(a)`、`with_left_callback(cb)`、`with_title` / `with_tooltip` / `with_icon`。`Action` / `Callback` 在构造 core options 时映射为 `tray_core::options::LeftClick::Dispatch`，与 host-gpui 的处理同构。

### 5.5 Waker 桥接（关键设计）

core 的 driver 线程把 `TrayEvent` 送进宿主给的 `flume::Sender`，但 core 不能引用 `cpui::Waker`。因此宿主在 `new` 时：

1. 建 `(native_tx, native_rx)`，`native_tx` 交给 `PlatformTrayBackend::create`；
2. 建 `pending: Arc<Mutex<VecDeque<TrayEvent>>>` 与 `waker: Arc<Mutex<Option<Waker>>>`；
3. 起 driver 线程 `pollster::block_on(driver.run())`（同 host-egui）；
4. 起 bridge 线程阻塞在 `native_rx.recv()`：每收到事件先入 `pending`，再 `waker.lock().wake()`——与 global-hotkey-host-cpui「send 即 wake」语义一致；
5. `pump(&mut Ui)` 每帧先 `waker = ui.waker()` 刷新，再 drain `pending` 并 `dispatch_event`。

bridge 线程无忙等（阻塞在 recv），随 `native_tx` drop / tray shutdown 自然退出。多一个常驻阻塞线程是 tray 与 global-hotkey 的客观差异（后者复用 OS 回调线程 wake）；该线程只做 I/O 等待，不轮询、不占 CPU。

### 5.6 分发顺序（dispatch.rs）

与 host-egui 一致：`MenuItemActivated` → 取 handler（Action 触发优先，其次回调）→ 通知订阅者；`Activated` → 执行左键 Action/回调 → 通知订阅者；`AvailabilityChanged` 及其它 → 仅通知订阅者。用户代码（action/回调/订阅）在锁外执行，回调重入不死锁。

---

## 6. 实施步骤与验收

| 步骤 | 内容 | 验收 |
|---|---|---|
| M1 | 根 `Cargo.toml` 登记 `tray-host-cpui` 与 `cpui` workspace 依赖 | `cargo metadata` 能解析新成员 |
| M2 | 新增 crate 骨架 + `options.rs` + `menu.rs`（含加速器转换与单测） | menu builder 纯逻辑单测全绿 |
| M3 | 新增 `dispatch.rs` + `tray.rs`（runtime 所有权、driver/bridge 线程、Waker） | `pump` 语义、`!Send` 断言通过 |
| M4 | `lib.rs` re-export + crate 文档；`docs/plan` 本设计 | `cargo doc` 无 missing_docs 告警 |
| M5 | 全 crate 校验 | `cargo check -p tray-host-cpui`、`cargo clippy -p tray-host-cpui --all-targets -- -D warnings`、`cargo test -p tray-host-cpui` 通过 |

编译器/工具链：`rustc/cargo 1.99.1`（与 winc `rust-toolchain.toml` 一致）；edition 2024 继承 workspace。

---

## 7. 风险与开放点

- **Action 不可 dyn 分发**：`cpui::Action` 为 `Copy + Eq + 'static` 且非 dyn-compatible，必须以闭包捕获（构造期）而不是 `Arc<dyn Action>`（运行期）存储；这是与 host-gpui 最大的实现差异，已在 §5.1 / §5.3 固化。
- **帧间唤醒依赖 Waker 刷新**：多窗口时每个 pumping 窗口每帧刷新 waker，最后一帧的窗口赢得唤醒权（与 global-hotkey-host-cpui 的同名开放点一致）；单窗口的 winc 无此问题。
- **bridge 线程生命周期**：依赖 `native_tx` drop 触发 `recv` 结束；`remove(self)` 调 `core.shutdown()` 关闭 shared state，driver 退出后 `native_tx` drop，bridge 随之退出。需在 demo 中验证 remove 后无残留线程。
- ** accelerator 键名覆盖**：`cpui::Key` 为 `#[non_exhaustive]`，未知键回退到不会命中的名字，注册/展示阶段落到内核已有校验路径，不做抓取副作用；与 `hotkey_from_cpui` 的处理一致。
- **无真实会话验证**：Linux(DBus/SNI)、Windows(Shell_NotifyIcon) 托盘行为依赖桌面会话；本机为无显示环境，仅做编译与纯逻辑单测，平台交互回归留待有会话主机验证（沿用 `tray-code-solvable-fixes.md` 的原则）。
- **未纳入 example**：本次先交付 host crate 与设计；CPUI 可运行 demo 需在 winc 侧或独立 cpui 示例工程中接线，另立改动。
