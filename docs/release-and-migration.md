# Daumhost 自动化发布与旧版迁移指南

## 1. 自动化交付流程概览

| 触发时机 | 工作流 | 执行内容 |
| --- | --- | --- |
| 提交 / 更新 PR | `.github/workflows/ci.yml` | 私钥防泄漏检查、Ubuntu + Windows 跨平台构建、Rust/Go 单元测试、CLI/Relay/自动更新与回滚 E2E、Playwright UI 交互截图、Tauri 桌面端启动冒烟测试 |
| PR 合并至 `main`（或手动触发） | `.github/workflows/release.yml` | 1. 强制复跑 `ci.yml` 全部测试（任一失败立即中止发布）<br>2. 解析 `Cargo.toml` 版本与稳定版/预览版通道<br>3. 编译内嵌发布公钥的各平台二进制、便携包及桌面安装包（Windows NSIS/MSI + Linux `.deb`/`.AppImage`）<br>4. 使用 GitHub Secret 私钥生成并签发 `release.json` 与 `SHA256SUMS.txt`<br>5. 使用新编译二进制端到端验证签名、安装与失败自动回滚<br>6. 发布至 GitHub Releases |

### 稳定版与预览版规则
- **稳定版（`stable`）**：当 `Cargo.toml` 中的 `[workspace.package].version`（例如 `0.9.0`）尚未在仓库中发布过对应 Tag（`v0.9.0`）且不含 `-` 预发布后缀时，合并至 `main` 后自动发布为正式版（`prerelease: false`）。
- **预览版（`preview`）**：若合并至 `main` 时未递增 `Cargo.toml` 版本（`v0.9.0` 已存在），或版本号本身带有预发布后缀（如 `0.9.1-rc.1`），工作流会自动按 SemVer 2.0 递增补丁号并发布预览版（例如 `v0.9.1-preview.<run_number>`，`prerelease: true`）。

---

## 2. 配置 GitHub Secrets（一次性准备）

发布签名私钥**严禁提交至代码仓库**（`.gitignore` 与 CI 均已拦截）。请按以下步骤在本地生成并配置：

1. 在本地终端生成 Ed25519 发布密钥对（不写入仓库目录）：
   ```bash
   node scripts/release_manifest.mjs keygen --out-private ~/daumhost-release-private.pem
   ```
   命令会输出对应的公钥 PEM（可妥善留存），私钥保存在 `~/daumhost-release-private.pem`（权限 `0600`）。

2. 打开 GitHub 仓库 → **Settings → Secrets and variables → Actions → New repository secret**：
   - **Name**: `DAUMHOST_RELEASE_PRIVATE_KEY`
   - **Secret**: 粘贴 `~/daumhost-release-private.pem` 的完整内容（包含 `-----BEGIN PRIVATE KEY-----` 与 `-----END PRIVATE KEY-----`）。

3. （推荐）在 GitHub 仓库 **Settings → Branches → Branch protection rules** 中为 `main` 分支启用：
   - Require a pull request before merging
   - Require status checks to pass before merging（勾选 `Build & Verify (ubuntu-latest)` 与 `Build & Verify (windows-latest)`）

> **说明**：`release.yml` 在构建阶段会从 `DAUMHOST_RELEASE_PRIVATE_KEY` 在内存中派生匹配的 SPKI 公钥，通过环境变量 `DAUMHOST_RELEASE_PUBLIC_KEY` 在编译期注入 `daumhostd`，无需手动把私钥写入任何文件。如希望本地手工编译的二进制也默认信任该公钥，可将生成的公钥 PEM 替换到 `crates/daumhost-core/src/update.rs` 的 `RELEASE_PUBLIC_KEY` 常量。

---

## 3. 首次从旧版（v0.8.x）迁移至新更新机制

旧版 Daumhost（v0.8.14 及更早版本，Node/C 架构）与新版（v0.9.0+，Rust + Go + Tauri 2 架构）存在两项本质变化：
1. 可执行文件结构变化（旧版单文件 `daumhost.exe` + `daumhost.html` → 新版 `daumhostd` 守护进程 + `daumhost-desktop` 桌面客户端 + `daumhost` CLI）。
2. 发布清单签名密钥与多平台格式升级（新版使用 GitHub Releases `release.json` + 新 Ed25519 密钥对 + 自动回滚备份）。

因此，**首次从旧版升级需执行一次手动过渡安装**，此后所有版本均可完全通过客户端自动更新：

### Windows 迁移步骤
1. **退出旧版程序**：在系统托盘右键退出旧版 Daumhost，确认任务管理器中无残留 `daumhost.exe` 进程。
2. **备份旧配置（可选）**：旧版配置与工作区记录位于 `%APPDATA%\daumhost\`（或旧安装目录的 `config.json`），可先复制一份留底。新版启动后会自动读取兼容字段，并首次生成独立的设备 Ed25519 密钥（`device_key.json`）。
3. **下载并安装新版首个 Release**：
   - 前往仓库的 **GitHub Releases** 页面，下载首个由新工作流发布的 Windows 安装包（`Daumhost_<version>_x64-setup.exe` 或 `.msi`），或便携包 `daumhost-v<version>-windows-x86_64.zip`。
   - 运行安装程序完成安装，或将便携包解压至新目录（建议不与旧版散落文件混放）。
4. **验证自动更新与回滚已就绪**：
   - 启动新版 Daumhost，进入 **设置 → 关于**，按需选择 **稳定版（stable）** 或 **预览版（preview）** 通道，点击 **检查更新**。
   - 若已配置中继连接，进入 **设置 → 连接** 填写中继地址、令牌与配对码完成设备授权。
5. **后续版本**：均由客户端自动检测 GitHub Releases、下载对应平台二进制、校验 Ed25519 签名与 SHA-256、原子替换并执行启动自检；若自检失败会自动回滚至上一版本，也可在设置页手动回滚。

### Linux 迁移步骤
1. 停止旧版进程并备份 `~/.config/daumhost`（如存在）。
2. 从 GitHub Releases 下载 `daumhost_<version>_amd64.deb`、`*.AppImage` 或便携包 `daumhost-v<version>-linux-x86_64.tar.gz` 并安装。
3. 启动 `daumhostd`（或桌面客户端），在 **设置 → 关于** 中选择更新通道并验证 **检查更新** 即可接入后续自动更新。
