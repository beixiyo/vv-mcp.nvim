# vv-mcp.nvim

## 项目概览

`vv-mcp.nvim` 通过 MCP（Model Context Protocol）将 Neovim 的 LSP 能力与实时编辑器状态暴露给 AI Agent，同时提供独立 CLI 子命令

- **Rust 服务端 / CLI**：`crates/vv-mcp/`（Rust 1.97.0 / edition 2024，`rmcp` + `tokio` + `clap`）
- **Neovim Lua 插件**：`lua/vv-mcp/`（依赖 `vv-utils.nvim` ≥ 0.4.0，通过 MessagePack RPC 与 Rust 端通信）
- **版本文件**：`crates/vv-mcp/Cargo.toml`、`lua/vv-mcp/version.lua`
- **脚本与测试**：`scripts/build-dev`、`tests/run.sh`
- **CI / Release**：`.github/workflows/ci.yml`、`.github/workflows/release.yml`

---

## 本地构建、安装与测试

### 本地安装到 `~/.local/bin/vv-mcp`

修改 Rust 代码后，直接执行：

```bash
./scripts/build-dev
```

脚本会执行 `cargo build --release --locked`，将 release 二进制原子替换安装到 `~/.local/bin/vv-mcp` 并同步更新 `~/.local/bin/vv-mcp.version`，安装后即可直接用 CLI 或重载 MCP 客户端测试

### 验证命令（与 CI 一致）

```bash
# Rust 格式、测试、Lint（所有命令均依赖 --locked）
cargo fmt --all -- --check
cargo test --locked --all-targets --all-features
cargo clippy --locked --all-targets --all-features -- -D warnings

# Lua 测试（mini.test）
./tests/run.sh [literal-filter]
```

> 增删或升级 Rust 依赖时优先使用 `cargo add` / `cargo update`，并确保同步更新 `Cargo.lock`（CI 与 `scripts/build-dev` 均强制 `--locked`）

---

## 发版要求（必须严格遵守）

GitHub Actions 的 `.github/workflows/release.yml` 在推送 `v*` tag 时触发，并会硬校验版本号一致性；以下任意一项遗漏都会导致 CI/CD 失败或插件下载到错误版本：

1. **更新 Rust 版本号**：修改 `crates/vv-mcp/Cargo.toml` 中的 `version = '<x.y.z>'`，并同步更新 `Cargo.lock`
   - 必须保留**单引号**格式（`release.yml` 与 `scripts/build-dev` 均通过 `sed` 匹配 `^version = '(.*)'`）
2. **更新 Lua 版本号**：修改 `lua/vv-mcp/version.lua` 中的 `  version = '<x.y.z>',`，保持与 Rust 版本完全一致
   - 必须保留**两格缩进 + 单引号 + 尾逗号**格式（`release.yml` 通过 `sed` 匹配 `^  version = '(.*)',`）
3. **更新变更日志**：在 `CHANGELOG.md` 顶部补充 `## <x.y.z> - YYYY-MM-DD` 及本次改动说明
4. **本地通过完整校验**：确保 `cargo fmt --all -- --check`、`cargo test --locked --all-targets --all-features`、`cargo clippy --locked --all-targets --all-features -- -D warnings` 与 `./tests/run.sh` 全部通过
5. **Push 并打 tag 触发发布**：
   - tag 名必须严格为 `v<x.y.z>`（例如 `v0.4.2`），满足 `v<Cargo.toml version> == tag` 且 `<version.lua version> == <Cargo.toml version>`
   - 推送代码与 tag 后，GitHub Actions 会自动执行 verify → 跨平台 5 目标构建 → 生成 `checksums.sha256` → 创建 GitHub Release
