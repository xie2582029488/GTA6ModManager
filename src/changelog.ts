// 本软件自己的更新日志（从 0.1.0 起由本软件维护）。更新日志页与「新版本有什么」弹窗都读这里，不再去 GitHub 上找旧项目的发布记录。
export type Change = { version: string; date: string; notes: string };

/** Newest first. `version` matches the build's version so the running version is shown first. */
export const CHANGELOG: Change[] = [
  {
    version: "0.1.0",
    date: "2027-01-02",
    notes: `**第一个版本** · 作者：孤独的狼

以开源项目 **Palm** 为基础二次开发的 GTA VI 模组管理器。原项目作者与贡献者：Palm 项目团队、Stefan Knaak（@corgan2222）等，原项目采用 MIT 许可，详见 README.Palm.md 与 LICENSE。

### 改头换面
- 软件更名为「GTA6 模组管理器」，侧边栏、启动画面、关于页、日志、诊断与 MCP 服务里不再出现旧名字。
- 版本号从 0.1.0 重新计数；作者署名 **孤独的狼**，关于页与首次启动提示里声明原作者。
- 更新日志换成自己的（就是你正在看的这份）。

### 全新界面
- Vice City 霓虹日落 × 液态玻璃主题与新 VI 图标；修复设置里的配色切换（日落 / 海洋 / 兰紫 / 树叶 / 金色 / 火烈鸟 / 余烬 / 薄荷 / 天空 / 银色 共 10 套真正生效）。
- 安装包页面、按键说明页的键盘热力图与按键反查。

### 发现页与模组来源
- 新增来源 Vre+（vreone.cn，Tequila 中文社区模组列表）。
- 新增「自定义来源」：设置 → 模组来源 → 添加来源，填名称和 JSON 地址即可接入自己的列表。
- 修复 ViceMods 改版后读到 0 个的问题；修复发现页配图与读取失败提示；模组名 / 简介中文翻译与全部来源的配图加载。

### 实时翻译
- 简介、版本与文件（改动内容）、检查页条目全部支持实时译成中文：Bing → 彩云小译 → 有道 → MyMemory 四个引擎依次兜底。
- 翻译中、翻译失败都先显示原文，绝不留白；代码块、链接、Tequila / VISE / Vodka Continued 等专名原样保留；译文缓存在本地，再打开不重复请求。

### 简介修复
- GTA6-Mods.io 的模组现在读取页面里的「About this mod」全文作为简介（以前只写「完整简介在模组的页面上」）。
- Vre+ 与自定义来源的模组简介直接显示列表里的中文说明。

### AI 智能体
- 设置 → AI 智能体 新增「一键连接」：自动写入 Claude Desktop、Cursor、Windsurf、VS Code、Cline 的 MCP 配置并打开连接开关，也能一键断开；豆包等客户端可复制 JSON 手动粘贴。
- 新增 MCP 使用教程；MCP 服务名改为 \`gta6modmanager\`。`,
  },
];
