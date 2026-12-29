# spotless

[English](README.md) | **简体中文**

面向程序员 / AI / 游戏 / 桌面应用环境的 TUI 缓存清理器。

`spotless` 找出写代码、训练运行模型、玩游戏所依赖的工具留下的缓存 —— npm、pnpm、bun、pip、uv、cargo、go、NuGet、
VS Code、Hugging Face、NVIDIA / DirectX / Steam 着色器缓存、剪映专业版旧版本等 —— 列出每项占用的空间，然后把你选中的项目
**逐项通过各工具自己的官方命令**清理，带实时进度条。

```
┌ spotless  开发 / AI / 游戏 / 应用 缓存清理                               24 项 · 共 31.2 GiB · 已选 13 项 18.6 GiB ┐
│ 按 c 清理所选；标「需重新下载」的项默认不选中                                                           │
├────────────────────────────────────────────────────────────────────────────────────────────────────────────┤
│     工具                 分类   大小     文件  清理方式               结果                                 │
│ ▶ ✓  pnpm               开发    5.2 GiB  298k  pnpm store prune                                           │
│   ✓  npm                开发    2.5 GiB   18k  npm cache clean --force                                    │
│   ✓  ▾ cargo registry/git 开发 1.6 GiB  59k  删除 412/1459 个版本                                     │
│   ✓    ▾ windows              522.8 Mi  3/5                                                           │
│         0.62.2                117.8 Mi        2026-10-29 最新                                         │
│   ✓      0.61.3              118.0 Mi        2026-11-11 很久未修改                                    │
│     ▸ go 模块缓存      开发    1.6 GiB   58k  删除 0/363 个版本                                        │
│     ▸ Hugging Face hub AI      13.4 GiB    48  删除 0/6 个版本                                        │
│   ✓  NVIDIA DXCache     游戏    583.3 MiB  222  删除目录内容                                            │
├────────────────────────────────────────────────────────────────────────────────────────────────────────────┤
│ 清理中 2/3 · DirectX Shader Cache · 删除目录内容 · 0.4s                                 67%          │
└────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
  ↑/↓ 移动 · →/← 展开 · space 选择 · a 全选/全不选 · c 清理 · r 重扫 · Esc 取消 · L 语言 · q 退出
```

## 为什么

- 缓存散落在包管理器、构建工具、IDE、显卡驱动、游戏启动器和 AI 模型仓库里。
- 每个工具都有自己的清理命令（`npm cache clean --force`、`uv cache clean`、`go clean -cache`、
  `dotnet nuget locals …`）。逐个敲很烦；「直接清空 AppData」又很危险。
- `spotless` 知道缓存在哪里（环境变量 → 官方探测命令 → 默认路径）以及哪条官方命令能清。只有在没有官方 CLI
  的地方才退化为删除缓存目录的**内容**，并保留目录本身。

## 特性

- **开发 / AI / 游戏 / 系统 / 应用**五类共 28 个缓存条目；8 个工作线程并发扫描，界面永不阻塞。
- 路径解析：先看 `CARGO_HOME`、`UV_CACHE_DIR`、`GRADLE_USER_HOME`、`NUGET_PACKAGES`、`HF_HOME` 等环境变量，
  再调用工具自己的「打印缓存路径」命令（`pnpm store path`、`pip cache dir`、`go env GOMODCACHE` …），最后用默认路径。
- 官方命令以独立子进程运行（`CREATE_NO_WINDOW`，收集 stderr）；`.cmd` 垫片按 `PATHEXT` 解析。
- 两档风险：**安全**缓存默认选中；**需重新下载**的缓存（cargo registry、Hugging Face hub、NuGet packages …）需手动勾选。
- 同名多版本的缓存（cargo crate、NuGet 包、go 模块、gradle / maven 构件、Hugging Face 仓库）以**树状**展示：`→` 把工具展开为组、把组展开为版本，
  每个版本可单独勾选；很久未修改的旧版本默认选中，最新版本保留。
- 需要重新下载的永远不默认选中：`需重新下载` 的缓存整体不选，crate / 包的最新版本不选，被引用的 Hugging Face 修订没有数据时未引用修订也不选。
- 自动更新后保留全部版本的桌面应用（剪映专业版）：启动器要启动的版本锁定不可选，其余版本超过 30 天即默认选中。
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
| `→` `Enter` / `←` | 把工具展开为版本组、把组展开为版本 / 折叠 |
| `space` | 切换光标所在行：条目（全部版本）、组或单个版本 |
| `a` | 全选 / 全不选已安装项 |
| `c` | 逐项清理所选，带进度条 |
| `r` | 重新扫描 |
| `Esc` | 取消当前清理（当前项结束后停止） |
| `L` | 切换语言（English ↔ 简体中文） |
| `q` / `Ctrl+C` | 退出（清理中先取消） |

每项清理完成后都会重新测量其目录，所以**结果**列显示的是实际释放的空间。被占用的文件会被计数并跳过，
该项标记为「部分完成」。

### 默认选择规则

| 缓存类型 | 默认选中？ |
|---|---|
| 程序运行时生成的（构建缓存、IDE 缓存、着色器缓存、临时文件、包管理器下载缓存） | 是 |
| 整体需要重新下载的（cargo registry、Hugging Face hub、NuGet packages、go 模块、gradle、maven） | 否 —— 除非它有多个版本 |
| 不是同名中最新、**且** 30 天内未修改的版本 | 是（最新版本保留） |
| 没有任何 `refs/*` 指向的 Hugging Face 修订 | 是，但仅当被引用的修订确有数据 |
| 保留全部版本的应用（剪映专业版）的旧版本 | 是；启动器要启动的版本锁定不可选 |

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
| 剪映专业版（旧版本） | — | 按版本删除 | 安全 |

完整路径、探测规则、探测命令与多版本树的布局见 [docs/DESIGN.zh-CN.md](docs/DESIGN.zh-CN.md)。

## 安全

- 只操作注册表中登记的绝对路径；盘符根、用户目录与 `AppData` 根在扫描阶段即被拒绝。
- 不跟随符号链接 / junction：只删链接本身，目标不动。
- 目录保留，只删内容；只读文件先清除只读属性。
- 被占用或无权限的文件计入错误并跳过，不强制任何操作。
- 「需重新下载」的项永远不会被默认选中。

## 开发

```sh
cargo run                                    # 启动 TUI
cargo test                                   # 48 个单元 / 集成测试，全部在临时目录中运行
cargo clippy --all-targets -- -D warnings    # lint，警告视为错误
cargo fmt --check                            # rustfmt 必须干净
```

架构、状态机与完整工具注册表：[docs/DESIGN.zh-CN.md](docs/DESIGN.zh-CN.md)
（[English](docs/DESIGN.md)）。代理协作约定：[AGENTS.md](AGENTS.md)。

## 许可证

MIT + NO CLAUDE（MITNC-1.0）—— 见 [LICENSE](LICENSE)：MIT 条款，但许可证第 2 节定义的 Excluded Party 不获得任何授权。
