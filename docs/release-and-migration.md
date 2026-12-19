# Daumhost 自动化发布与旧版迁移指南

## 1. 自动化交付流程概览

| 触发时机 | 工作流 | 执行内容 |
| --- | --- | --- |
| 提交 / 更新 PR | `.github/workflows/ci.yml` | 私钥防泄漏检查、Ubuntu + Windows 跨平台构建、Rust/Go 单元测试、CLI/Relay/发布回滚 E2E、Playwright UI 交互截图、**桌面端直接拉起守护进程的真实联动冒烟测试** |
| PR 合并至 `main`（或手动触发） | `.github/workflows/release.yml` | 1. 强制复跑 `ci.yml` 全部测试（任一失败立即中止发布）<br>2. 自动计算递增稳定版本号（每次合并 `main` 均生成递增稳定版）<br>3. 构建阶段**仅使用公钥**（`vars.DAUMHOST_RELEASE_PUBLIC_KEY`）编译并打包各平台安装包（内含 `daumhostd` 与 Web 资源）<br>4. 独立签名阶段使用 `secrets.DAUMHOST_RELEASE_PRIVATE_KEY` 校验密钥匹配并签发 `release.json`、`SHA256SUMS.txt`<br>5. 使用新构建的 `daumhostd` 端到端验证签名、重启联动（退出码 `42`）与真实损坏二进制自动回滚<br>6. 发布至 GitHub Releases |

### 稳定版与预览版规则
- **稳定版（`stable`，默认）**：每次 PR 合并至 `main` 时，自动对比 `Cargo.toml` 版本与远端已有稳定版 Tag（`vX.Y.Z`）：
  - 若 `Cargo.toml` 版本高于已有最高稳定 Tag（或尚无稳定 Tag），按 `Cargo.toml` 发布（如 `v0.9.0`）；
  - 否则自动对最高稳定 Tag 递增补丁号（如 `v0.9.1` → `v0.9.2` → `v0.9.3`），确保稳定版客户端持续收到更新。
- **预览版（`preview`）**：在 GitHub Actions 中通过 **Run workflow (`workflow_dispatch`)** 选择 `channel: preview` 触发，自动生成 `vX.Y.(Z+1)-preview.<run_number>` 并标记 `prerelease: true`。

---

## 2. 配置 GitHub Actions 公钥变量与私钥 Secret（一次性准备）

发布签名私钥**严禁提交至代码仓库**，且**仅允许最终签名任务读取**；构建任务仅读取非敏感公钥变量：

1. 在本地终端生成 Ed25519 发布密钥对（保存在仓库外部）：
   ```bash
   node scripts/release_manifest.mjs keygen --out-private ~/daumhost-release-private.pem
   ```
   命令会输出对应的 SPKI 公钥 PEM，私钥保存在 `~/daumhost-release-private.pem`（权限 `0600`）。

2. 配置 **公钥 Variable**（供构建阶段编译期注入）：
   - 打开 GitHub 仓库 → **Settings → Secrets and variables → Actions → Variables → New repository variable**
   - **Name**: `DAUMHOST_RELEASE_PUBLIC_KEY`
   - **Value**: 粘贴输出的完整公钥 PEM（包含 `-----BEGIN PUBLIC KEY-----` 与 `-----END PUBLIC KEY-----`）。

3. 配置 **私钥 Secret**（仅供最终签名阶段使用）：
   - 打开 GitHub 仓库 → **Settings → Secrets and variables → Actions → Secrets → New repository secret**
   - **Name**: `DAUMHOST_RELEASE_PRIVATE_KEY`
   - **Secret**: 粘贴 `~/daumhost-release-private.pem` 的完整内容（包含 `-----BEGIN PRIVATE KEY-----` 与 `-----END PRIVATE KEY-----`）。

4. （推荐）在 **Settings → Branches** 为 `main` 启用分支保护，勾选 `Build & Verify (ubuntu-latest)` 与 `Build & Verify (windows-latest)` 为合并必需检查。

---

## 3. 首次从旧版（v0.8.x）迁移至新更新机制

旧版 Daumhost（v0.8.14 及更早的 Node/C 架构）与新版（v0.9.0+，Rust + Go + Tauri 2 架构）的可执行文件结构及签名清单格式已全面升级，因此**首次从旧版升级需执行一次手动过渡安装**，此后所有版本均可完全通过客户端自动检测、校验、重启应用与失败自动回滚：

### Windows 迁移步骤
1. 从系统托盘完全退出旧版 `daumhost.exe`（可先备份 `%APPDATA%\daumhost\`）。
2. 前往 GitHub Releases 下载首个新版 Windows 安装包（`Daumhost_<version>_x64-setup.exe` / `.msi`）或便携包 `daumhost-v<version>-windows-x86_64.zip` 安装至独立目录。
3. 启动新版桌面客户端（将自动拉起内置 `daumhostd.exe`），进入 **设置 → 关于** 确认更新通道为 `stable`（或按需切至 `preview`），点击 **检查 GitHub 更新** 验证连通。
4. 后续有新版本时，点击 **下载并校验安装** 后点击 **重启以应用新版本**，桌面客户端会自动重启新守护进程并刷新界面；若新二进制自检失败，会自动回滚至旧版本。

### Linux 迁移步骤
1. 停止旧版进程并可选备份 `~/.config/daumhost`。
2. 从 GitHub Releases 下载 `.deb` / `.AppImage` 或 `daumhost-v<version>-linux-x86_64.tar.gz` 安装并启动。
3. 在 **设置 → 关于** 中选择通道并验证 **检查 GitHub 更新** 即可接入后续自动更新与失败自动回滚。
