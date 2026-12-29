# AGENTS.md

面向 AI 编码代理的本仓库工作指引。

## 项目

`spotless`：TUI 缓存清理器。扫描程序员 / AI / 游戏开发环境中各类工具的缓存，列出占用空间（空间清单），
逐项通过**官方命令**清理并显示进度条。设计与工具注册表见 `docs/DESIGN.md`（改注册表必须同步改文档表格）。

- Rust（edition 2024），依赖仅 `ratatui` + `crossterm`；宿主 Windows（win32 / x64），注意路径分隔符与 CRLF。
- 许可证 MIT + NO CLAUDE（MITNC-1.0，见 `LICENSE`）；新增源文件顶部保留
  `// SPDX-License-Identifier: LicenseRef-MITNC-1.0` 与版权行。

## 常用命令

```bash
cargo run                       # 启动 TUI（↑/↓ 移动 · space 选择 · a 全选 · c 清理 · r 重扫 · Esc 取消 · q 退出）
cargo check                     # 快速类型检查
cargo test                      # 全部测试（临时目录，不触碰真实缓存）
cargo clippy --all-targets -- -D warnings   # lint，警告视为错误
cargo fmt                       # 格式化（rustfmt，提交前必须通过 cargo fmt --check）
```

## 模块

```
src/
  main.rs      入口：终端初始化 / 恢复、panic hook、事件循环（100 ms tick）
  app.rs       App 状态机：Item、Phase(Scanning/Idle/Cleaning)、按键处理、消息 drain、清理推进
  registry.rs  Tool 注册表：分类、路径解析（环境变量优先）、probe、官方清理命令、风险等级
  env.rs       Env 环境快照（home / local / roaming / cache / temp + 相关变量）、PATH/PATHEXT 可执行解析
  scan.rs      目录遍历统计（不跟随符号链接 / junction，周期进度回报，可取消）
  cleaner.rs   子进程（probe 超时、Running 带 stderr 收集与进程树 kill）、目录内容递归删除（可取消）
  ui.rs        渲染：清单表格、详情、进度条、帮助
  util.rs      字节 / 计数 / 时长格式化
```

## 约定与不变量

- 缓存目录只来自 `registry.rs`，必须是绝对路径；盘符根 / 用户目录 / AppData 根在扫描阶段被拒绝（`is_protected`）。
- 官方命令的可执行文件按 PATHEXT 解析；不在 PATH 时自动退化为「删除目录内容」。删除策略永远保留目录本身。
- `Clean::Command` 只用于官方 CLI；`Risk::Redownload` 项默认不选中。
- 主线程不阻塞：扫描 / 删除 / probe 在工作线程，通过 `mpsc::Msg` 回报；子进程用 `try_wait` 轮询。
- 新增 Tool：在 `registry()` 加条目 + `docs/DESIGN.md` 表格加一行；路径解析需有环境变量优先级。
- 测试只操作 `tempfile::tempdir()`；需要真实机器数据的检查用一次性脚本，不进仓库。
