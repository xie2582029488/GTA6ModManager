# GTA6 模组管理器

面向 GTA VI PC 运行器（Tequila、Suspect、Shadder、LMB、Vodka Continued 等）的模组管理器：找模组、对照你的环境做检查、一键安装、管理按键与更新。

![GTA6 模组管理器主页](docs/readme/v0.6.4-home.png)

- **作者**：孤独的狼
- **版本**：1.1.4（完整更新日志见 [CHANGELOG.md](CHANGELOG.md)，软件内「更新日志」同步显示）
- **许可**：MIT（见 [LICENSE](LICENSE)）
- **仓库**：<https://github.com/xie2582029488/GTA6ModManager>

> 当前进度：1.1.4 为最新版本。从 0.9.0 起提供 **Windows 安装包（NSIS）与自动更新**，到 [Releases](https://github.com/xie2582029488/GTA6ModManager/releases) 下载安装包即可；已安装的旧版本启动时会检查本仓库的 Release 并提示更新（1.0.0 安装包已发布，1.1.4 的安装包与 Release 待下一轮打包发布）。

## 原作者声明

本软件是基于开源项目 **Palm**（GTA VI 模组管理器）二次开发的非官方版本，**不是原作者的官方发布**。

- 原项目：Palm（仓库：<https://github.com/signup098ezxs/Palm>，原 README 存档于 [README.Palm.md](README.Palm.md)）
- 原作者与贡献者：Palm 项目作者，以及包括 **Stefan Knaak（[@corgan2222](https://github.com/corgan2222)）** 在内的各位贡献者；原项目采用 MIT 许可证，本软件保留原版权声明并同样以 MIT 许可发布。
- 本版本由 **孤独的狼** 修改维护：改名换品牌、全新 Logo 与界面、版本号规则、模组市场与翻译、下载加速、启动前体检、更新回滚、加载顺序、配置档等（详见 [CHANGELOG.md](CHANGELOG.md)）。

## 功能一览

### 模组市场与模组来源
- 内置 **PortWatch、GitHub、GTA6-Mods.io、GTA6-Mods.fr、GTAHub、aVIary、LibertyCity、ViceMods、Vre+（vreone.cn，中文模组社区 vre+）、GTA6Mods.cn、SixMods** 11 个模组来源；保留分类、适用启动器、前置与冲突信息。
- **自定义来源**：设置 → 模组来源 → 添加来源，填名称和 JSON 地址即可接入自己的模组列表。
- 来源默认 **每 1 小时** 自动重读；可在来源页把读取间隔改为 15 分钟 / 30 分钟 / 1 小时 / 2 小时 / 6 小时 / 12 小时 / 每天，改完立即生效。
- **慢源自动择优**：上次真实读取超过 8 秒的来源在自动刷新时直接走本地缓存，不拖慢其它来源，并标出「慢源 / 已用缓存」。
- 模组图片多通道并行加载；图片与翻译结果缓存在本地。GitHub 附件预览图自动走本仓库 WebP 镜像，避免 302 到 S3 的慢线路。
- **社区模组包**：直连 `workers.dev` 失败时自动回退到本仓库只读快照（约每 30 分钟同步），仍可浏览模组包列表、详情与预览图。

### 实时翻译（14 个引擎）
- 模组名称、简介、版本与文件（改动说明）、检查页条目都支持实时翻译成中文。
- 简介里的「切换翻译引擎」会显示每个引擎的连接/响应速度；可选 **自动（最快）** 或 Bing / Bing 全球 / 彩云小译 / 有道 / MyMemory / Google / 搜狗翻译 / 百度翻译 / 阿里翻译 / 金山爱词霸 / 讯飞翻译 / Reverso / iTranslate / Lingvanex 共 14 个引擎；百度翻译可在设置 → 翻译中心填自己的免费 AppID 与密钥。
- 「自动」会持续记录每个引擎每次的耗时，始终挑最快能应答的引擎；长文按段落 8 路并行翻译，代码块、链接与 Tequila / VISE / Vodka 等专名原样保留。

### 安装、卸载与改键
- 模组一键安装 / 一键卸载，可单独启用或禁用模组。
- 改键：显示每个模组的按键说明、实时冲突预检、按键录制与写回配置；按键说明页提供键盘热力图与按键反查（哪些模组占用了某个键）。
- 前置依赖检测与冲突检测；一键关闭全部模组、保存为组合。
- 模组一键更新：有新版本红点提示，更新前自动打包旧版快照，出错或更新后可一键回滚。

### 下载
- 下载队列：进度显示、暂停 / 继续、取消、重试、清空已完成，支持把本地下载的模组包拖进窗口导入。
- 2 MB 以上文件自动 8 段并行下载、断点续传、SHA-256 校验；下载限速可选不限速 / 500 KB/s / 1 MB/s / 2 MB/s / 5 MB/s / 10 MB/s。
- **GitHub 加速**：下载前对直连与 GitHub 加速镜像实测 512 KB 吞吐（探测阶段读取 256 KB、4 秒超时），按真实下载速度选最快线路；大文件 8 路并行与断点续传同样走选中的线路。
- **下载安全校验**：完成后自动核对 SHA-256 与 Windows Defender 扫描，可选配置 VirusTotal API Key 按哈希查询；哈希不一致或发现威胁时自动拦截安装。

### 启动前体检与崩溃归因
- 点「启动游戏」先弹体检窗口，逐项检查：游戏目录、游戏文件（主程序 + RPF 数量）、系统运行库（VC++ / DirectX 12）、脚本钩子（VISE / ViceHook 等）、加载顺序冲突、启动器版本；全绿才放行，可「一键修复」可自动修复项。
- 崩溃归因：读取崩溃日志与最近改动，提示「疑似 XXX 模组」并支持「隔离 XXX 并重试」（自动关闭点名模组后重新启动游戏）。

### 加载顺序与依赖图
- 拖拽或上下箭头调整加载先后；自动读取依赖关系（加载于其后 / 被谁需要 / 缺少的前置）。
- 循环依赖红色报警，缺少前置 / 前置被关闭黄色提醒；可「自动开启前置」与「按依赖自动排序」。

### 配置档（Preset）
- 把当前启用的模组、加载顺序、键位（bindings.ini）与画质设置（Tequila settings.ini）保存成一份配置档，帧率优先 / 画质优先 / 剧情等一键切换。
- 可生成 **分享码** 发给好友，对方粘贴导入即可复用；没装的模组会列出来。

### 界面与桌面体验
- Vice City 霓虹日落 × 液态玻璃风格；**14 套配色**（日落、海洋、兰紫、棕榈叶、金色、火烈鸟、余烬、薄荷、天空、银色、霓虹、极光、暗红、冰蓝），强调色、描边、光晕与 Logo 同步变色。
- 自有标志 **「一气 G6」**：单线连笔的 G6 玻璃徽标，标题栏、侧栏、启动画面、欢迎卡、设置向导、关于与更新界面统一使用，并随主题配色变色。
- 界面缩放 90% / 100% / 110% / 125% / 150%；全局热键呼出窗口（Ctrl+Alt+G 等）；关闭窗口最小化到托盘；开机自启；界面音效与减少动画开关。

### 模组健康度与社区汇总
- 模组市场与详情页显示「稳定 / 实验」标签并给出原因（版本号、上架时间、崩溃记录、社区反馈等）。
- 详情页可本地自评「运行稳定 / 帧率下降 / 导致崩溃」，只保存在本机，用来生成健康度标签。
- **社区健康度**（设置 → 社区健康度）：填写汇总 JSON 地址并同步，或导入本地汇总文件，详情页会显示社区稳定率 / 帧率下降 / 崩溃比例并参与健康度判定；可导出自己的匿名自评贡献（仅模组 uid 与三档评价），程序不会自动上传。

### 内置 AI 助手（新页面）
![AI 助手](docs/readme/v0.9.0-ai.png)

- 侧栏「AI 助手」：右上角「AI 配置」可选择 DeepSeek / OpenAI / 通义千问 / Kimi / 硅基流动 / 自定义 OpenAI 兼容接口，填入模型与自己的 API Key（只存本机）；支持「测试连接」。
- 多步工具调用（ReAct）：搜索模组市场、查看模组详情与按键、列出已装模组、查看状态、安装模组、启用/禁用、修改按键绑定、翻译文本、读取日志诊断、列出/应用配置档、打开页面。
- 真正的 **Agent 能力**：可读取本机外部 **Skill**（列出并读取 SKILL.md 及其参考文档）、连接外部 **MCP**（stdio JSON-RPC，加载 tools/list 为可调用工具）、设置 **推理强度**（自动 / 低 / 中 / 高）、三档 **权限**（按需确认 / 只许管理区内 / 全部允许，按需确认会弹窗展示操作与参数）、随时查询 **上下文用量**（顶部徽标与明细弹窗）。
- **生成表格与文档**：直接让 AI 生成并保存真正的 **xlsx / csv / docx / md / html / json / txt** 文件（默认在数据目录的「AI文件」），也可读取本地文本文件辅助分析。
- 直接说「帮我装个最流畅的画质模组」会自动搜索→挑选→安装；「把 ViceHook 的菜单键改成 F9」会先查按键表再写回配置；「帮我做一份已装模组清单的 Excel 表格」会生成真实表格文件。对话保存在本机，工具执行轨迹可展开查看。

### 下载与网络（设置 → 下载与网络）
![下载与网络](docs/readme/v0.9.0-network.png)

- **GitHub 加速线路可管理**：增删镜像（可只填域名）、置顶、恢复默认、一键测速（直连与每个镜像的可用性、延迟、速度）；线路模式可选「自动（直连 + 镜像择优）/ 仅直连 / 仅用镜像」。
- **应用级代理**：支持 `http://`、`https://`、`socks5://`、`socks5h://`，下载、来源读取、翻译、图片与 AI 助手统一走代理；保存后重启生效。

### 翻译中心（设置 → 翻译中心）
- **术语表**：固定车型、人名、枪名、任务名、启动器名的统一译法，整词匹配并应用到机器译文；支持增删改与 JSON 导入导出。
- **译文纠正与对照**：列出已翻译内容（原文 + 译文），可手工修改覆盖自动翻译并随时还原；模组详情的简介 / 更新说明新增「原文对照」并排查看；可一键清空机器翻译缓存（保留术语表与手工译文）。

### 数据迁移与存储（设置 → 备份）
- **个人资料包**：一键导出 / 导入设置与外观、模组来源、收藏与列表、备注、配置档、加载顺序、健康度自评、术语表与手工译文、网络与 AI 配置（不含 API Key 与本机路径）。
- **存储占用面板**：统计下载文件、安装备份、图片与来源缓存、翻译缓存、报告草稿、日志的大小与文件数，支持安全清理。

### 关注更新、系统通知与托盘
- 收藏与自定义列表里的模组也纳入更新关注：版本变化后在主页提示「关注的模组有新版本」，打开详情或点「全部知道了」后消除。
- Windows 系统通知：下载完成、已装模组出现更新、关注的模组有新版本时提醒。
- 托盘增强：显示可更新数量与下载状态，新增「启动前体检」「切换配置档」子菜单、「暂停全部下载 / 继续全部下载」。

### AI 智能体（MCP）
- 设置 → AI 智能体 → **一键连接**：按钮弹出窗口，自动识别本机 AI 软件（Claude Desktop、Cursor、Windsurf、VS Code、Cline、豆包、Cherry Studio、Chatbox、Claude Code 等），勾选后批量写入 MCP 配置并记住选择；只支持粘贴 JSON 的软件可在窗口里直接「复制 JSON」。
- MCP 服务名 `gta6modmanager`，通过 stdio 启动：

```json
{
  "mcpServers": {
    "gta6modmanager": {
      "command": "E:\\BaiduNetdiskDownload\\GTA6\\qdq\\GTA6ModManager\\GTA6ModManager.exe",
      "args": ["--mcp"]
    }
  }
}
```

（`command` 换成你自己的 `GTA6ModManager.exe` 路径；软件内「AI 智能体」页可以一键生成。）

## 从源码构建

需要 Node.js、Rust 工具链与 Tauri 2 依赖（Windows 上为 WebView2）。

```powershell
npm install
npm run build                      # 词典检查 + TypeScript + Vite
npx tauri build --no-bundle        # 产物：src-tauri\target\release\palm.exe
Copy-Item src-tauri\target\release\palm.exe GTA6ModManager.exe -Force
```

重新生成图标（改动 `src/logo.svg` 后）：

```powershell
npm i --no-save @resvg/resvg-js
node scripts/make-icons.mjs        # 生成 src-tauri/icons 下的 png / ico / icns
```

数据目录：`%APPDATA%\app.gta6modmanager`（为兼容旧数据保留原目录名）。

## 目录结构（主要）

```
src/                     React + TypeScript 界面
  changelog.ts           本软件的更新日志（软件内显示）
  Logo.tsx               自有标志「一气 G6」（随主题配色变色）
  Preflight.tsx          启动前体检窗口
  health.ts              模组健康度判定
  live.ts                实时翻译前端钩子（简介 / 版本与文件 / 检查）
  pages/                 各个页面（模组市场、详情、设置、AI 智能体、加载顺序、配置档…）
src-tauri/
  icons/                 应用图标（由 scripts/make-icons.mjs 生成）
  src/
    downloads.rs         下载队列、分段并行、断点续传、GitHub 加速镜像择优与镜像测速
    translate.rs         多引擎实时翻译 + 术语表 + 手工译文覆盖
    aichat.rs            内置 AI 助手：转发 OpenAI 兼容接口
    community.rs         社区健康度汇总解析、合并与贡献导出
    profile.rs           个人资料包导出/导入、存储占用统计与安全清理
    extras.rs            v0.9 新增命令（网络、翻译中心、资料包、社区、AI、通知）
    net.rs               网络客户端（代理）与磁盘缓存
    order.rs             加载顺序与依赖图
    presets.rs           配置档与分享码
    hotkey.rs            全局热键
    preflight.rs         启动前体检
    mcp.rs               MCP 一键连接：写入各 AI 客户端的配置
    sources/             各模组来源（含 jsonlist.rs：Vre+ 与自定义来源）
    agent.rs             --mcp / --json（AI 智能体与脚本接口）
```

## 发布与自动更新（GitHub Actions）

仓库自带 `.github/workflows/release.yml`：推一个 `v*` 标签会自动在 Windows 上构建 NSIS 安装包、生成更新签名文件 `latest.json` 并创建 Release。**从 v0.9.0 起已发布 Release**：客户端从 `https://github.com/xie2582029488/GTA6ModManager/releases/latest/download/latest.json` 检查更新，安装包与签名文件在 [Releases](https://github.com/xie2582029488/GTA6ModManager/releases) 页面。

以后发版步骤（首次配置已完成：签名密钥在 GitHub Actions Secrets，公钥在 `tauri.conf.json`）：

1. 同步更新 `src-tauri/Cargo.toml`、`package.json`、`package-lock.json`、`src/changelog.ts` 的版本号与更新日志。
2. `git tag v0.9.1 && git push origin v0.9.1`，等 Actions 跑完自动发布 Release（含安装包、签名与 `latest.json`）。

版本号按内容累计：从 `0.1.0` 起步，每新增 1 个功能或修复 1 个问题记 `0.0.1`，满 5 项进 `0.1.0`。版本号在 `src-tauri/Cargo.toml`、`package.json` 与 `src/changelog.ts` 三处同步维护。

## 更新日志

完整更新日志见 [CHANGELOG.md](CHANGELOG.md)。各版本摘要：

| 版本 | 内容 |
|---|---|
| [1.1.4](CHANGELOG.md#114---2027-01-02) | 新增 GTA6Mods.cn 与 SixMods 模组来源；AI 助手升级为 Agent（外部 Skills / 外部 MCP / 推理强度 / 三档权限 / 上下文用量 / 生成表格文档）；「建议新功能」移入设置关于页；GitHub 下载按 512 KB 真实吞吐选源 + 8 路并行 |
| [1.0.0](CHANGELOG.md#100---2027-01-02) | 免费翻译引擎扩充到 14 个（百度 / 搜狗 / 阿里等）、下载哈希与病毒校验、社区模组包 GitHub 只读快照回退、GitHub 附件图片 WebP 镜像加速、Vre+ 名称更正 |
| [0.9.0](CHANGELOG.md#090---2027-01-02) | 内置 AI 助手（工具调用）、下载与网络设置（镜像管理 / 测速 / 代理）、翻译中心、个人资料包与存储面板、社区健康度、关注更新与系统通知、托盘增强、性能优化；提供安装包与自动更新 |
| [0.6.4](CHANGELOG.md#064---2027-01-02) | 新标志「一气 G6」上线：方案 A 单线连笔徽标替换全软件 Logo 与全套应用图标；更新仓库介绍与独立更新日志 |
| [0.6.3](CHANGELOG.md#063---2027-01-02) | 修复 GitHub 下载超时（10 个镜像并行探测择优）；主页旧日落棕榈插画换成自有 Logo；版本号按内容重算 |
| [0.6.1](CHANGELOG.md#061---2027-01-02) | 更新回滚、启动前体检 + 一键修复、加载顺序与依赖图、配置档与分享码、慢源自动择优、全局热键、健康度标签 |
| [0.4.4](CHANGELOG.md#044---2027-01-02) | 翻译引擎切换与测速（自动选最快 + 6 引擎）、全新 G6 标志随配色变色、AI 一键连接弹窗、关于页自有仓库链接 |
| [0.3.4](CHANGELOG.md#034---2027-01-02) | 界面缩放、4 套新配色、托盘最小化、开机自启、下载限速、崩溃一键隔离重试、来源测速、GitHub Actions 发布流水线 |
| [0.2.1](CHANGELOG.md#021---2027-01-02) | 「发现」更名模组市场、来源默认 1 小时自动刷新且可设间隔、图片 / 翻译 / 大文件下载全面提速 |
| [0.1.0](CHANGELOG.md#010---2027-01-02) | 第一个版本：去旧品牌、自有更新日志、液态玻璃界面、Vre+ 与自定义来源、实时翻译、MCP 一键连接 |

## 致谢

感谢开源项目 [Palm](https://github.com/signup098ezxs/Palm) 及其作者与贡献者打下的基础；感谢各模组来源与模组作者的分享。
