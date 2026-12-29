# spotless 设计文档

[English](DESIGN.md) | 简体中文

## 1. 目标

扫描**程序员 / 游戏 / AI** 开发环境中各类工具产生的缓存，列出可清理项与占用空间（空间清单），
逐项通过**官方命令**清理；TUI 展示清单、进度条与结果。

非目标：卸载软件、删除项目内 `target/`、系统级清理（WinSxS / Windows Update 残留）、删除任何非缓存数据。

## 2. 核心概念

| 概念 | 说明 |
|---|---|
| Tool（工具项） | 一个可独立清理的缓存单元，归属一个分类（开发 / AI / 游戏·显卡 / 系统 / 应用） |
| 探测 | 可执行文件在 `PATH` 中（Windows 按 `PATHEXT` 解析）**或**缓存目录存在 → 已安装 |
| 定位 | 优先环境变量 / 官方「打印缓存路径」命令（probe），兜底默认路径；多路径取并集，仅统计存在且可列出的目录（如非管理员下的 `C:\Windows\Temp` 会被跳过） |
| 清理策略 `Clean` | `Command`：官方 CLI；`Delete`：官方无 CLI 时递归删除缓存目录**内容**（保留目录本身） |
| 风险 `Risk` | `Safe`：可自动重建，默认选中；`Redownload`：清理后需重新下载，默认不选中 |
| 退化 | `Command` 的工具不在 `PATH` 时自动退化为 `Delete`，详情面板标注 |
| 树 `Tree` | 缓存里存有同名多个版本（crate、包、模块、模型）的 Tool 被枚举为 `组 → 版本`，**按版本**选择与清理（第 4 节） |

**安全约束**

- 只操作注册表登记的绝对路径；扫描阶段校验：拒绝盘符根、用户目录、`AppData` 根。
- 测量时不跟随符号链接 / junction，避免越界与环。
- 被占用 / 无权限的文件计入 `errors` 并跳过，不中断。
- 子进程 `stdout` 丢弃、`stderr` 单独线程收集（避免管道阻塞），Windows 下 `CREATE_NO_WINDOW`。

## 3. 工具注册表（Windows 路径为主；Linux / macOS 取对应默认位置）

| 分类 | Tool | 缓存位置 | 官方清理命令 | 策略 | 风险 |
|---|---|---|---|---|---|
| 开发 | npm | `%LOCALAPPDATA%\npm-cache`（probe `npm config get cache`） | `npm cache clean --force` | Command | Safe |
| 开发 | pnpm | probe `pnpm store path`；默认 `%LOCALAPPDATA%\pnpm\store` | `pnpm store prune` | Command | Safe |
| 开发 | yarn | `%LOCALAPPDATA%\Yarn\Cache`；`~/.yarn/berry/cache` | `yarn cache clean` | Command | Safe |
| 开发 | bun | `%USERPROFILE%\.bun\install\cache`（`BUN_INSTALL`） | `bun pm cache rm -g` | Command | Safe |
| 开发 | pip | `%LOCALAPPDATA%\pip\cache`（probe `pip cache dir` / `PIP_CACHE_DIR`） | `pip cache purge` | Command | Safe |
| 开发 | uv | probe `uv cache dir` / `UV_CACHE_DIR`；默认 `%LOCALAPPDATA%\uv\cache` | `uv cache clean` | Command | Safe |
| 开发 | poetry | `~/.cache/pypoetry/cache` | `poetry cache clear pypi --all` | Command | Safe |
| 开发 | conda | `~/miniconda3\pkgs`、`~/anaconda3\pkgs` | `conda clean --all -y` | Command | Safe |
| 开发 | scoop | `%USERPROFILE%\scoop\cache` | `scoop cache rm *` | Command | Safe |
| 开发 | deno | `DENO_DIR`；默认 `%LOCALAPPDATA%\deno` | `deno clean` | Command | Safe |
| 开发 | go 构建缓存 | `GOCACHE`（probe `go env GOCACHE`） | `go clean -cache` | Command | Safe |
| 开发 | cargo | `CARGO_HOME\registry`、`CARGO_HOME\git` | 无官方命令 | Delete + 树 | Redownload |
| 开发 | go 模块缓存 | `GOMODCACHE`（probe `go env GOMODCACHE`） | `go clean -modcache`（全清） | Delete + 树 | Redownload |
| 开发 | NuGet http 缓存 | `%LOCALAPPDATA%\NuGet\v3-cache`、`plugins-cache` | `dotnet nuget locals http-cache --clear` | Command | Safe |
| 开发 | NuGet packages | `NUGET_PACKAGES`；默认 `~/.nuget/packages` | `dotnet nuget locals global-packages --clear`（全清） | Delete + 树 | Redownload |
| 开发 | gradle | `GRADLE_USER_HOME\caches` | 无官方命令 | Delete + 树 | Redownload |
| 开发 | Maven 仓库 | `~/.m2/repository` | 无官方命令 | Delete + 树 | Redownload |
| 开发 | JetBrains | `%LOCALAPPDATA%\JetBrains\<Product>\{caches,index,log}` | 无官方命令 | Delete | Safe |
| 开发 | VS Code | `%APPDATA%\Code\{Cache,Code Cache,CachedData,CachedExtensionVSIXs,GPUCache}` | 无官方命令 | Delete | Safe |
| AI | Hugging Face | `HF_HOME\hub`；默认 `~/.cache/huggingface/hub` | `huggingface-cli delete-cache` 仅交互式 | Delete + 树 | Redownload |
| 游戏 | NVIDIA DXCache | `%LOCALAPPDATA%\NVIDIA\DXCache`、`NVIDIA Corporation\NV_Cache` | 无官方命令 | Delete | Safe |
| 游戏 | NVIDIA GLCache | `%LOCALAPPDATA%\NVIDIA\GLCache` | 无官方命令 | Delete | Safe |
| 游戏 | DirectX Shader Cache | `%LOCALAPPDATA%\D3DSCache` | Windows 设置 → 存储 → 临时文件（无 CLI） | Delete | Safe |
| 游戏 | Steam 下载缓存 | `<Steam>\appcache\httpcache`；Steam 路径取注册表 `HKCU\Software\Valve\Steam\SteamPath` | 客户端「清除下载缓存」（无 CLI） | Delete | Safe |
| 游戏 | Steam 着色器缓存 | `<Steam>\steamapps\shadercache` | 无官方命令 | Delete | Redownload |
| 游戏 | Epic Games | `%LOCALAPPDATA%\EpicGamesLauncher\Saved\webcache_*` | 无官方命令 | Delete | Safe |
| 系统 | 临时文件 | `%TEMP%`、`%TMP%`、`%SystemRoot%\Temp` | 磁盘清理（无 CLI） | Delete | Safe |
| 应用 | 剪映专业版 | `%LOCALAPPDATA%\JianyingPro\Apps\<version>`（每个版本一份完整程序；启动器在 `Apps\` 根下） | 无 | Delete + 树 | Safe |

`bun pm cache rm` 必须带 `-g`：否则 bun 在没有 `package.json` 的目录下直接拒绝执行。

## 4. 同名多版本缓存（树）

有些缓存保存了同一名字的多个版本。这些 Tool 带有一个枚举器（`Tool::versions`），把缓存枚举为 `组 → 版本` 路径；
条目以树状展示、按版本选择，清理时删除所选版本的路径 —— 不会走「全清」的官方命令。

| Tool | 布局 | 组 → 版本 | 大小归因 | 策略 |
|---|---|---|---|---|
| Hugging Face hub | `hub/<models\|datasets\|spaces>--org--name/snapshots/<sha>` | 仓库 → 修订；`refs/*` 的内容是被引用的修订 | 快照里的符号链接按 `blobs/` 目标归因 | `ReferencedOnly` |
| cargo registry | `registry/{src,cache}/<index>/<crate>-<version>`（在最右侧「-数字」处切分） | crate → 版本（`src` 目录与 `.crate` 文件合并） | 遍历 | `KeepNewest` |
| NuGet packages | `packages/<Id>/<version>/` | 包 → 版本 | 遍历 | `KeepNewest` |
| go 模块缓存 | `cache/download/<module>/@v/<version>.{zip,ziphash,mod,info}` + 解压目录 `<module>@<version>` | 模块 → 版本 | 遍历 | `KeepNewest` |
| gradle caches | `caches/modules-2/files-2.1/<group>/<artifact>/<version>/` | `group:artifact` → 版本 | 遍历 | `KeepNewest` |
| Maven 仓库 | `repository/<group/path>/<artifact>/<version>/`（子目录全以数字开头的目录即 artifact） | `group.path:artifact` → 版本 | 遍历 | `KeepNewest` |
| 剪映专业版 | `Apps/<version>/`（只取名称以数字开头的子目录） | 应用 → 版本；单个组 | 遍历 | `KeepCurrent` |

**默认选择**（在扫描线程中应用，展开行即可看到）：

- `ReferencedOnly`（Hugging Face）：未被任何 `refs/*` 引用的修订默认选中 —— **但仅当同仓库被引用的修订确有数据**。
  若 `main` 指向一个空快照，未引用的修订就是唯一的数据，什么都不选（删了就得重新下载模型）。删除后清扫不再被任何
  快照链接的 blob：等价于非交互式的 `huggingface-cli delete-cache`。
- `KeepNewest`：每组保留最新版本；其余版本修改时间早于 `OLD_VERSION_AGE`（30 天）的默认选中；修改时间未知视为很久远。
  「最新」按数字比较版本，预发布（`alpha`、`beta`、`rc`、`snapshot`、`cr`、`pre`、`dev`、`milestone`、`M1` …）排在正式版之后；
  `33.0-jre` 这类限定词视为正式版。
- `KeepCurrent`（保留全部版本的应用）：启动器要启动的版本**锁定** —— `space`、`a`、条目行都不能选中它。
  取 `*Packet.xml` 的 `full_appver` / `appver`，其次 `Configure.ini` 的 `last_version`，都没有则取最新。其余版本修改时间
  早于 `OLD_VERSION_AGE` 的默认选中。首段数字 ≥ 8 位的名称（`20231011100919227_1`）是日期编码的旧命名，排在所有 `x.y.z` 之后。
- 没有树的条目沿用简单规则：程序运行生成的（`Safe`）默认选中，`Redownload` 不选。

**展示**：`→` / `Enter` 把条目展开为组、把组展开为版本，`←` 折叠。条目行显示 `删除 k/n 个版本`，组行显示 `已选/总数`，
版本行显示大小、修改日期与 `使用中` / `最新` / `很久未修改` / `近期` / `被引用`。只有一个组的树（剪映专业版）不显示组行，
`→` 直接把版本列在条目下。`space` 切换光标所在行（条目行即全部版本），`a` 作用于所有已安装条目；
`使用中` 的版本永远不会被选中。Hugging Face 修订显示为 7 位 sha。

**清理**：删除所选版本的路径（目录连同自身，文件直接删）；进度条按所选字节计算，完成后重新测量条目。
每次扫描都会重建树，版本删光的条目恢复为普通行。

## 5. 扫描

- 每个 Tool 一个 Job，由固定 8 个 worker 线程处理：定位（probe 子进程 ∪ 默认路径）→ 迭代式 `read_dir`
  → `symlink_metadata` 取大小 → 每 256 个条目回报 `Msg::Scan{bytes, files}` → 测量版本树（`Msg::Tree`）→ `done`。
- 候选路径经 `canonicalize` 去重（大小写 / 分隔符差异），剔除被包含的子目录避免重复计数，拒绝受保护的根目录。
- 主循环 100 ms tick：`crossterm::event::poll` 处理按键 → drain `mpsc::Receiver<Msg>` → 重绘。
- 扫描期间表格实时增长；完成后按（分类, 字节降序）排序并重置光标。
- 每次扫描带 `generation` 代号，旧代消息直接丢弃（重新扫描 `r` 时避免串扰）。

## 6. 清理

- `c` 启动：按清单顺序逐项处理所选 Tool。
- `Command`：`spawn` 后每 tick `try_wait`；官方命令无进度 → 进度条脉冲 + 已用时；退出码 ≠ 0 记录退出状态与 stderr 首行为 `Note::Exit`。
- `Delete`：工作线程递归删除，回报 `Msg::Delete{bytes}`；进度条 = 已删 / 所选。普通条目保留目录本身（`%TEMP%` 必须存在）；
  多版本条目连版本目录一起删除。
- 每项完成后**重扫**该 Tool 的目录：`freed = before − after`；`errors > 0` 标注「部分完成」。
- 总进度条 = (已完成项 + 当前项进度) / 所选总数。
- `Esc`：杀掉当前进程树（Windows 下 `taskkill /T /F`，让孙进程释放 stderr 管道），或对删除线程置取消标志；
  当前项重扫后停止；已完成项保留结果。

## 7. 状态机 · 布局 · 按键

```mermaid
stateDiagram-v2
    [*] --> Scanning
    Scanning --> Idle : 全部 done
    Idle --> Cleaning : c（有所选）
    Cleaning --> Idle : 全部完成 / Esc
    Idle --> Scanning : r
    Cleaning --> Scanning : r（取消当前后）
```

```
┌ spotless  开发 / AI / 游戏 缓存清理                     扫描中 12/27 · 已发现 1.4 GiB ┐
│ 正在探测已安装工具并统计缓存大小…                                                   │
├─────────────────────────────────────────────────────────────────────────────────┤
│     工具                 分类   大小     文件  清理方式               结果           │
│ ▶ ✓  npm                开发    2.5 GiB  18.1k  npm cache clean --force                  │
│   ✓  ▾ cargo registry/git 开发 1.6 GiB  59.3k  删除 412/1459 个版本                   │
│   ✓    ▾ windows         522.8 Mi  3/5                                               │
│         0.62.2                  117.8 Mi        2026-10-29 最新                        │
│   ✓      0.61.3                118.0 Mi        2026-11-11 很久未修改                    │
│     ▸ go 模块缓存      开发    1.6 GiB  58.5k  删除 0/363 个版本                        │
├─────────────────────────────────────────────────────────────────────────────────┤
│ 清理中 3/8 · npm · npm cache clean --force · 1.2s                             38%          │
└─────────────────────────────────────────────────────────────────────────────────┘
  ↑/↓ 移动 · →/← 展开 · space 选择 · a 全选/全不选 · c 清理 · r 重扫 · Esc 取消 · L 语言 · q 退出
```

按键：`↑/↓` 或 `k/j` 移动 · `→`/`Enter` 展开、`←` 折叠 · `space` 切换所在行 · `a` 全选 / 全不选（仅已安装项）·
`c` 清理所选 · `r` 重新扫描 · `Esc` 取消清理 · `L` 切换 English ↔ 简体中文 · `q` 退出（清理中先取消）。

## 8. 模块

```
src/
  main.rs      入口：终端初始化 / 恢复、panic hook、CLI（--lang/--help/--version）、事件循环
  app.rs       App 状态机：Item、Phase、Cleaning、扁平化行（条目 / 组 / 版本）、按键处理、消息 drain、清理推进
  registry.rs  Tool 注册表：分类、路径解析、probe、官方清理命令、风险、版本枚举器
  env.rs       Env：home / local / roaming / cache / temp + 相关环境变量；PATH/PATHEXT 可执行解析
  scan.rs      目录遍历（不跟随链接、进度回报、可取消）
  cleaner.rs   子进程（probe 超时、Running 带 stderr 收集与进程树 kill）；目录内容 / 路径删除（可取消）
  versions.rs  版本树：六种布局的枚举器、大小归因（遍历 / blob 链接）、排序、默认选择策略、blob 清扫
  i18n.rs      Lang（En/Zh）与全部用户可见文本
  ui.rs        渲染：带树状行的表格、详情、进度条、帮助
  util.rs      字节 / 计数 / 时长 / 日期格式化
```

## 9. 测试策略

- `util::fmt_bytes` / `fmt_date`：单位边界；从纪元天数推算公历日期。
- `scan::walk`：临时目录嵌套文件字节数精确；符号链接 / junction 不计入；取消立即停止。
- `cleaner`：`delete_contents` 保留根目录、`remove_path` 连根删除；锁定与只读文件；probe / stderr 收集；进程树 kill。
- `versions`：六种布局的合成目录（合并、分组、含预发布的排序）；两种选择策略（最新保留、旧的选中、近期的不选；
  仅未引用、`main` 为空的情形）；blob 归因与清扫。
- `registry`：每个 Tool 只解析出绝对、非根路径；环境变量优先；名称按语言区分。
- `app` 端到端（无终端）：注入临时目录 Tool → 扫描 → Delete 清理 → `freed == before`、状态回到 Idle；官方命令路径；
  失败命令记为 `Note::Exit`；`Esc` 5 s 内取消；`L` 切换语言；cargo 式的树用 `→`/`←` 展开，按行 / 组 / 条目切换，
  `a` 整体翻转，清理只删所选版本。
