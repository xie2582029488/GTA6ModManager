# GTA6 模组管理器

面向 GTA VI PC 运行器（Tequila、Suspect、Shadder、LMB、Vodka Continued 等）的模组管理器：找模组、对照你的环境做检查、一键安装、管理按键与更新。

- **作者**：孤独的狼
- **版本**：0.1.0（从 0.1.0 重新开始计数）
- **许可**：MIT（见 [LICENSE](LICENSE)）

## 原作者声明

本软件是基于开源项目 **Palm**（GTA VI 模组管理器）二次开发的非官方版本，**不是原作者的官方发布**。

- 原项目：Palm（仓库：<https://github.com/signup098ezxs/Palm>，原 README 存档于 [README.Palm.md](README.Palm.md)）
- 原作者与贡献者：Palm 项目作者，以及包括 **Stefan Knaak（[@corgan2222](https://github.com/corgan2222)）** 在内的各位贡献者；原项目采用 MIT 许可证，本软件保留原版权声明并同样以 MIT 许可发布。
- 本版本由 **孤独的狼** 修改维护：改名换品牌、重写更新日志、增加实时翻译、新模组来源等（详见下方更新日志与 `src/changelog.ts`）。

## 0.1.0 更新日志

**第一个版本** · 作者：孤独的狼

### 改头换面
- 软件更名为「GTA6 模组管理器」，侧边栏、启动画面、关于页、日志、诊断与 MCP 服务里不再出现旧名字。
- 版本号从 0.1.0 重新计数；作者署名 **孤独的狼**，关于页与首次启动提示里声明原作者。
- 更新日志换成自己的（`src/changelog.ts`）。

### 全新界面
- Vice City 霓虹日落 × 液态玻璃主题与新 VI 图标；修复设置里的配色切换（日落 / 海洋 / 兰紫 / 树叶 / 金色 / 火烈鸟 / 余烬 / 薄荷 / 天空 / 银色 共 10 套真正生效）。
- 安装包页面、按键说明页的键盘热力图与按键反查。

### 发现页与模组来源
- 新增来源 **Vre+**（`vreone.cn`，Tequila 中文社区模组列表）。
- 新增「自定义来源」：设置 → 模组来源 → 添加来源，填名称和 JSON 地址即可接入自己的列表。
- 修复 ViceMods 改版后读到 0 个的问题；修复发现页配图与读取失败提示；模组名 / 简介中文翻译与全部来源的配图加载。

### 实时翻译
- 简介、版本与文件（改动内容）、检查页条目全部支持实时译成中文：Bing → 彩云小译 → 有道 → MyMemory 四个引擎依次兜底。
- 翻译中、翻译失败都先显示原文，绝不留白；代码块、链接与 Tequila / VISE / Vodka Continued 等专名原样保留；译文缓存在本地。
- GTA6-Mods.io 的模组现在读取页面「About this mod」全文作为简介；Vre+ 与自定义来源直接显示列表里的中文说明。

### AI 智能体
- 设置 → AI 智能体 新增「一键连接」：自动写入 Claude Desktop、Cursor、Windsurf、VS Code、Cline 的 MCP 配置并打开连接开关，也能一键断开；豆包等客户端复制 JSON 手动粘贴。
- 新增 MCP 使用教程；MCP 服务名改为 `gta6modmanager`：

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

## 从源码构建

需要 Node.js、Rust 工具链与 Tauri 2 依赖（Windows 上为 WebView2）。

```powershell
npm install
npm run build                      # 词典检查 + TypeScript + Vite
npx tauri build --no-bundle        # 产物：src-tauri\target\release\palm.exe
Copy-Item src-tauri\target\release\palm.exe GTA6ModManager.exe -Force
```

数据目录：`%APPDATA%\app.gta6modmanager`（为兼容旧数据保留原目录名）。

## 目录结构（主要）

```
src/                     React + TypeScript 界面
  changelog.ts           本软件的更新日志
  live.ts                实时翻译前端钩子（简介 / 版本与文件 / 检查）
  pages/                 各个页面（发现、详情、设置、AI 智能体…）
src-tauri/src/           Rust 后端
  translate.rs           多引擎实时翻译（Bing / 彩云 / 有道 / MyMemory）
  mcp.rs                 MCP 一键连接：写入各 AI 客户端的配置
  sources/jsonlist.rs    Vre+ 与自定义来源（JSON 列表）
  sources/…              其余模组来源
  agent.rs               --mcp / --json（AI 智能体与脚本接口）
```

## 发布与自动更新（GitHub Actions）

仓库自带 `.github/workflows/release.yml`：推一个 `v*` 标签就自动在 Windows 上构建 NSIS 安装包、生成更新签名文件 `latest.json`，并创建一份草稿 Release；到 Releases 里点「Publish release」后，客户端就会从 `https://github.com/xie2582029488/GTA6ModManager/releases/latest/download/latest.json` 收到更新。版本号在 `src-tauri/Cargo.toml`、`package.json`、`src-tauri/tauri.conf.json` 中的 `version` 与 `src/changelog.ts` 同步维护。

首次配置（只做一次）：

1. 生成一对更新签名密钥：`npx tauri signer generate -w %USERPROFILE%\.tauri\gta6modmanager.key`（会提示设置私钥密码）。
2. 把输出的**公钥**填进 `src-tauri/tauri.conf.json` → `plugins.updater.pubkey`（换掉原来的）。
3. 在 GitHub 仓库 Settings → Secrets and variables → Actions 新建两个 Secret：`TAURI_SIGNING_PRIVATE_KEY`（`gta6modmanager.key` 文件全文，或 `gta6modmanager.key.pub` 旁边的私钥内容）与 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`（第 1 步设的密码）。
4. 发版：`git tag v0.3.0 && git push origin v0.3.0`，等 Actions 跑完到 Releases 里发布草稿。

说明：私钥只存在你本地与仓库 Secrets 里，绝不提交进仓库（`.gitignore` 已排除 `*.key`）；客户端只接受用对应私钥签名过的更新包。0.x 版本会忽略旧仓库遗留的 1.x 发布，只认 0.x（以及将来 1.x 之后同线的）本仓库发布。
