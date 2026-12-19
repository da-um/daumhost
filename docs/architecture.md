# Daumhost v2 基础架构说明

本文档说明 Daumhost 重构后的模块边界、协议契约及跨平台/未来扩展接口。

## 1. 目录与技术栈划分

```text
daumhost/
├── Cargo.toml                     # Rust Workspace（核心 + 平台 + 传输 + 守护进程）
├── crates/
│   ├── daumhost-core/             # 领域模型、协议 v2、配置、工作区解析、审批队列、调度器、Ed25519 更新校验
│   ├── daumhost-platform/         # 平台适配抽象（PlatformAdapter）及 Linux/Windows 实现
│   ├── daumhost-transport/        # 传输层（LocalHttp、SSH 反向隧道、HTTPS Upgrade Via、Relay 扩展点）
│   └── daumhost-daemon/           # 设备守护进程 daumhostd（聚合核心业务 + 本地控制与 UI 服务）
├── server/                        # Go 服务端模块（零第三方依赖）
│   ├── cmd/daumhost/              # CLI 客户端（status/presets/run/shell/ws/ls/clip/power/xclip）
│   ├── cmd/daumhost-bridge/       # HTTP Upgrade (daumhost-ssh) 中继桥接服务
│   └── internal/
│       ├── protocol/              # 与 Rust 对齐的 Protocol v2 数据结构
│       ├── device/                # 多设备注册与发现（预留多设备路由）
│       ├── transport/             # 客户端传输抽象（LoopbackHTTP / 未来 Relay/WS）
│       ├── relay/                 # Bridge 升级与双向转发实现
│       └── cli/                   # 命令行入口、文件收集与剪贴板交互
├── apps/
│   ├── web/                       # React 18 + TypeScript + Vite Web 控制台（内嵌于 daumhostd）
│   └── desktop/                   # Tauri 2 + React + TypeScript Windows/Linux 桌面壳
└── kit/                           # 保留现有辅助脚本与预设模板
```

## 2. 模块边界与解耦原则

1. **核心与业务（`daumhost-core` + `daumhost-daemon::service`）**
   - 定义与传输方式无关的 `ControlService` trait（`hello` / `run_job` / `workspace` / `browse` / `clip` / `power`）。
   - 任务并发调度（`JobScheduler`：全局并发 1–16、工作区内串行、排队上限 16）、审批队列（`ApprovalQueue`：Shell 与工作区管理审批）、配置持久化与工作区规范（`daumhost.json`）均完全独立于具体网络协议。
2. **平台适配（`daumhost-platform`）**
   - 统一 `PlatformAdapter` trait 封装进程启动与进程树清理、Shell 执行、管理员权限检测、CPU/内存/GPU 遥测、空闲/息屏/休眠、系统剪贴板与文件目录打开。
   - 当前提供 Linux 与 Windows 原生实现；未来接入 Android（JNI/Kotlin Bridge）、macOS 或 iOS 时仅需新增对应平台实现，不侵入核心业务。
3. **通信与传输（`daumhost-transport` & `server/internal/transport`）**
   - 传输层仅负责通道建立、寻址与帧编解码，调用 `ControlService` 完成业务处理：
     - `local_http`：Protocol v2 本地 HTTP + gzip NDJSON 流式接口（`x-daumhost: 2`）。
     - `ssh_tunnel`：7700–7709 端口反向 SSH 隧道守护与自动重连。
     - `via_proxy`：DoH 与系统 DNS 竞速解析 + HTTP `Upgrade: daumhost-ssh` 隧道代理。
     - `relay`：预留 `TransportAdapter` trait 与 `RelayTransportAdapter` 脚手架，可在不修改业务层的前提下接入 Daumsg 或其他中继/直连传输。
4. **设备与会话管理（`daumhost-core::device` / `session` & `server/internal/device`）**
   - 每个守护进程持久化生成唯一 `DeviceId`，注册 `DeviceDescriptor`（角色、平台、协议版本、特性集、传输类型），并通过 `SessionManager` 跟踪活跃控制会话，为多设备双向控制与设备寻址预留结构基础。
5. **独立运行能力**
   - `daumhostd` 单二进制即可完成任务执行、隧道维护与本地控制 UI 托管（默认 `127.0.0.1:7700` 与 `127.0.0.1:7799`），无需依赖外部数据库或中心服务。

## 3. 构建与运行

### Rust 守护进程
```bash
cargo test --workspace
cargo build --release -p daumhost-daemon
# 产物：target/release/daumhostd
```

### Go CLI 与 Bridge 服务
```bash
cd server
go test ./...
go build -o ../bin/daumhost ./cmd/daumhost
go build -o ../bin/daumhost-bridge ./cmd/daumhost-bridge
```

### Web 客户端
```bash
cd apps/web
npm install
npm run build
# 产物：apps/web/dist（daumhostd 启动时自动加载）
```

### Tauri 2 桌面端（Windows / Linux 桌面环境）
```bash
cd apps/desktop
npm install
npx tauri build
```
> Linux 桌面环境需预装 WebKit2GTK 开发依赖（如 `libwebkit2gtk-4.1-dev`、`libayatana-appindicator3-dev`）；Windows 需 WebView2 运行时与 MSVC 工具链。
