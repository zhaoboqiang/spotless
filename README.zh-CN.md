# spotless

[English](README.md) | **简体中文**

面向程序员 / AI / 游戏开发环境的 TUI 缓存清理器。

`spotless` 找出写代码、训练运行模型、玩游戏所依赖的工具留下的缓存 —— npm、pnpm、bun、pip、uv、cargo、go、NuGet、
VS Code、Hugging Face、NVIDIA / DirectX / Steam 着色器缓存等 —— 列出每项占用的空间，然后把你选中的项目
**逐项通过各工具自己的官方命令**清理，带实时进度条。

```
┌ spotless  开发 / AI / 游戏 缓存清理                               24 项 · 共 31.2 GiB · 已选 15 项 13.6 GiB ┐
│ 按 c 清理所选；标「需重新下载」的项默认不选中                                                           │
├────────────────────────────────────────────────────────────────────────────────────────────────────────────┤
│     工具               分类    大小     文件  清理方式                 结果                                 │
│ ▶ ✓  pnpm               开发    5.2 GiB  298k  pnpm store prune                                           │
│   ✓  npm                开发    2.5 GiB   18k  npm cache clean --force                                    │
│      cargo registry/git 开发    1.6 GiB   59k  删除目录内容 ↓重新下载                                       │
│      Hugging Face hub   AI     13.4 GiB    48  删除目录内容 ↓重新下载                                       │
│   ✓  NVIDIA DXCache     游戏    583.3 MiB  222  删除目录内容                                               │
├────────────────────────────────────────────────────────────────────────────────────────────────────────────┤
│ 清理中 2/3 · DirectX Shader Cache · 删除目录内容 · 0.4s                                 67%          │
└────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
  ↑/↓ 移动 · space 选择 · a 全选/全不选 · c 清理所选 · r 重新扫描 · Esc 取消清理 · L 切换语言 · q 退出
```

## 为什么

- 缓存散落在包管理器、构建工具、IDE、显卡驱动、游戏启动器和 AI 模型仓库里。
- 每个工具都有自己的清理命令（`npm cache clean --force`、`uv cache clean`、`go clean -cache`、
  `dotnet nuget locals …`）。逐个敲很烦；「直接清空 AppData」又很危险。
- `spotless` 知道缓存在哪里（环境变量 → 官方探测命令 → 默认路径）以及哪条官方命令能清。只有在没有官方 CLI
  的地方才退化为删除缓存目录的**内容**，并保留目录本身。

## 特性

- **开发 / AI / 游戏 / 系统**四类共 27 个缓存条目；8 个工作线程并发扫描，界面永不阻塞。
- 路径解析：先看 `CARGO_HOME`、`UV_CACHE_DIR`、`GRADLE_USER_HOME`、`NUGET_PACKAGES`、`HF_HOME` 等环境变量，
  再调用工具自己的「打印缓存路径」命令（`pnpm store path`、`pip cache dir`、`go env GOMODCACHE` …），最后用默认路径。
- 官方命令以独立子进程运行（`CREATE_NO_WINDOW`，收集 stderr）；`.cmd` 垫片按 `PATHEXT` 解析。
- 两档风险：**安全**缓存默认选中；**需重新下载**的缓存（cargo registry、Hugging Face hub、NuGet packages …）需手动勾选。
- `Esc` 取消：杀掉整棵进程树（`taskkill /T`），重新测量当前项后停止。
- 英文与简体中文界面：`--lang zh` 或运行时按 `L`。
- 单个静态可执行文件，仅两个依赖（`ratatui`、`crossterm`），不需要管理员权限。

## 安装

需要 Rust 1.88+。

```sh
cargo install --git https://github.com/zhaoboqiang/spotless
```

或从源码构建：

```sh
cargo build --release       # target/release/spotless[.exe]
```

## 用法

```sh
spotless              # 英文界面
spotless --lang zh    # 简体中文界面
spotless --help
```

| 按键 | 作用 |
|---|---|
| `↑` `↓` / `k` `j` | 移动光标 |
| `space` | 切换当前项选中 |
| `a` | 全选 / 全不选已安装项 |
| `c` | 逐项清理所选，带进度条 |
| `r` | 重新扫描 |
| `Esc` | 取消当前清理（当前项结束后停止） |
| `L` | 切换语言（English ↔ 简体中文） |
| `q` / `Ctrl+C` | 退出（清理中先取消） |

每项清理完成后都会重新测量其目录，所以**结果**列显示的是实际释放的空间。被占用的文件会被计数并跳过，
该项标记为「部分完成」。

## 支持的缓存

以 Windows 路径为主；跨平台工具同时包含 Linux / macOS 默认位置（仅 Windows 存在的条目在其他平台跳过）。

| 工具 | 官方命令 | 策略 | 风险 |
|---|---|---|---|
| npm | `npm cache clean --force` | Command | 安全 |
| pnpm | `pnpm store prune` | Command | 安全 |
| yarn | `yarn cache clean` | Command | 安全 |
| bun | `bun pm cache rm -g` | Command | 安全 |
| pip | `pip cache purge` | Command | 安全 |
| uv | `uv cache clean` | Command | 安全 |
| poetry | `poetry cache clear pypi --all` | Command | 安全 |
| conda | `conda clean --all -y` | Command | 安全 |
| scoop | `scoop cache rm *` | Command | 安全 |
| deno | `deno clean` | Command | 安全 |
| go 构建缓存 | `go clean -cache` | Command | 安全 |
| go 模块缓存 | `go clean -modcache` | Command | 需重新下载 |
| NuGet http 缓存 | `dotnet nuget locals http-cache --clear` | Command | 安全 |
| NuGet packages | `dotnet nuget locals global-packages --clear` | Command | 需重新下载 |
| cargo registry/git | — | Delete | 需重新下载 |
| gradle 缓存 | — | Delete | 需重新下载 |
| Maven 仓库 | — | Delete | 需重新下载 |
| JetBrains 缓存 | — | Delete | 安全 |
| VS Code 缓存 | — | Delete | 安全 |
| Hugging Face hub | — | Delete | 需重新下载 |
| NVIDIA DXCache / GLCache | — | Delete | 安全 |
| DirectX Shader Cache | — | Delete | 安全 |
| Steam 下载缓存 | — | Delete | 安全 |
| Steam 着色器缓存 | — | Delete | 需重新下载 |
| Epic Games webcache | — | Delete | 安全 |
| Windows 临时文件 | — | Delete | 安全 |

完整路径、探测规则与探测命令见 [docs/DESIGN.zh-CN.md](docs/DESIGN.zh-CN.md)。

## 安全

- 只操作注册表中登记的绝对路径；盘符根、用户目录与 `AppData` 根在扫描阶段即被拒绝。
- 不跟随符号链接 / junction：只删链接本身，目标不动。
- 目录保留，只删内容；只读文件先清除只读属性。
- 被占用或无权限的文件计入错误并跳过，不强制任何操作。
- 「需重新下载」的项永远不会被默认选中。

## 开发

```sh
cargo run                                    # 启动 TUI
cargo test                                   # 34 个单元 / 集成测试，全部在临时目录中运行
cargo clippy --all-targets -- -D warnings    # lint，警告视为错误
cargo fmt --check                            # rustfmt 必须干净
```

架构、状态机与完整工具注册表：[docs/DESIGN.zh-CN.md](docs/DESIGN.zh-CN.md)
（[English](docs/DESIGN.md)）。代理协作约定：[AGENTS.md](AGENTS.md)。

## 许可证

MIT + NO CLAUDE（MITNC-1.0）—— 见 [LICENSE](LICENSE)：MIT 条款，但许可证第 2 节定义的 Excluded Party 不获得任何授权。
