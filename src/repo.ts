// Our own repository. Suggestions, bug reports and modpack submissions all go here, never to the original Palm server.
import type { Made } from "./api";

export const OUR_REPO = "https://github.com/xie2582029488/GTA6ModManager";
export const ISSUES_URL = `${OUR_REPO}/issues`;
export const NEW_ISSUE_URL = `${OUR_REPO}/issues/new`;

/** A GitHub "new issue" link with the title and body pre-filled. */
export function issueUrl(title: string, body: string): string {
  return `${NEW_ISSUE_URL}?title=${encodeURIComponent(title)}&body=${encodeURIComponent(body)}`;
}

const cut = (text: string, most: number) => (text.length > most ? `${text.slice(0, most)}\n…（内容过长已截断，完整报告可另附 zip）` : text);

/** Turn a finished report into a GitHub Issue body. The report zip stays on the PC for attaching. */
export function reportIssueBody(made: Made, savedPath?: string): string {
  const d = made;
  const category: Record<string, string> = { mod: "模组安装/使用", display: "界面显示", performance: "卡顿/性能", crash: "崩溃", update: "更新", other: "其他", auto: "自动崩溃报告", idea: "功能建议" };
  const raw = made.files?.["report.json"] ?? "";
  const lines = [
    `### 报告编号`,
    `GH-${String(made.key ?? "").slice(0, 8).toUpperCase()}`,
    ``,
    `### 问题描述`,
    cut(d.description || "（未填写）", 3000),
    d.steps ? `\n### 复现步骤\n${cut(d.steps, 2000)}` : "",
    d.expected ? `\n### 期望结果\n${cut(d.expected, 1000)}` : "",
    d.actual ? `\n### 实际结果\n${cut(d.actual, 1000)}` : "",
    d.error ? `\n### 错误信息\n\`\`\`\n${cut(d.error, 2000)}\n\`\`\`` : "",
    ``,
    `### 环境信息`,
    `- 软件版本：${made.version || "未知"}${made.build ? `（${made.build}）` : ""}`,
    `- 分类：${category[d.category] ?? d.category}`,
    `- 出现频率：${d.frequency || "未知"}`,
    `- 系统：${made.os || "未知"}`,
    `- 启动器：${made.runner || "未设置"}`,
    made.fingerprint ? `- 错误指纹：${made.fingerprint}` : "",
    savedPath ? `\n> 本机已保存完整报告 zip：\`${savedPath}\`（可直接拖进本 Issue 附件区上传）` : "",
    raw ? `\n<details>\n<summary>report.json（已自动去除敏感信息）</summary>\n\n\`\`\`json\n${cut(raw, 5000)}\n\`\`\`\n\n</details>` : "",
    ``,
    `---`,
    `由 GTA6 模组管理器（作者：孤独的狼）生成，提交后请留意 GitHub 回复。`,
  ];
  return lines.filter(Boolean).join("\n");
}

export function reportIssueUrl(made: Made, savedPath?: string): string {
  return issueUrl(`[反馈] ${made.title || "问题报告"}`, reportIssueBody(made, savedPath));
}

export function ideaIssueUrl(title: string, description: string, version: string): string {
  const body = [
    `### 功能建议`,
    title,
    ``,
    `### 希望怎么实现 / 解决什么问题`,
    description || "（未填写）",
    ``,
    `### 版本信息`,
    `- GTA6 模组管理器：${version || "未知"}`,
    ``,
    `---`,
    `由 GTA6 模组管理器（作者：孤独的狼）提交。`,
  ].join("\n");
  return issueUrl(`[建议] ${title}`, body);
}

/** A player's modpack submission: opens a pre-filled GitHub Issue on OUR repository. */
export function packSubmissionIssueUrl(pack: unknown, json: string, savedPath: string): string {
  const p = pack as { id?: string; name?: string; about?: string; creator?: string; version?: number; mods?: unknown[] };
  const canPaste = encodeURIComponent(json).length <= 4500;
  const body = [
    `### 模组包投稿`,
    `- 模组包 ID：\`${p.id ?? ""}\``,
    `- 名称：${p.name ?? ""}`,
    `- 版本：v${p.version ?? 1}`,
    `- 作者：${p.creator ?? ""}`,
    `- 模组数：${p.mods?.length ?? 0}`,
    ``,
    `### 简介`,
    (p.about ?? "").slice(0, 800),
    ``,
    `### 投稿文件`,
    savedPath ? `本机已保存投稿 JSON：\`${savedPath}\`` : "",
    canPaste
      ? `内容已附在下方，直接提交即可：\n\n\`\`\`json\n${json}\n\`\`\``
      : `模组较多，JSON 超出链接长度。请把本机保存的 \`${p.id ?? "modpack"}.json\` 文件直接拖到本 Issue 的附件区上传。`,
    ``,
    `---`,
    `提交后由 GitHub Actions 自动校验并合并进仓库的 \`docs/modpacks/user-packs/\`，之后所有玩家都能在模组包预览里看到。`,
  ];
  return issueUrl(`[模组包投稿] ${p.name ?? p.id ?? "未命名模组包"}`, body.join("\n"));
}
