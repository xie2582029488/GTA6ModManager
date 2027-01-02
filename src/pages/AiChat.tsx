import { useEffect, useMemo, useRef, useState } from "react";
import { Bot, Brain, ChevronDown, ChevronRight, Gauge, ListChecks, Loader2, Minimize2, Plug, Send, Settings2, Shield, Sparkles, Trash2, Wrench } from "lucide-react";
import { api, type AgentSkill, type AiMessage, type AiToolCall, type McpServer, type McpToolDef } from "../api";
import { Button, Head, useStore } from "../ui";
import { fields, setValue } from "../ini";
import { said } from "../modtext";
import { getTranslateEngine } from "../live";

const STORE = "palm.aichat.v2";
const MAX_ROUNDS = 16;
const TOOL_AUTO_KEY = "palm.ai.toolAuto.v1";
const AUTO_COMPACT_KEY = "palm.ai.autocompact.v1";

type Step = { name: string; args: string; result: string };
type Turn = { user: string; assistant: string; steps: Step[]; error?: string; plan?: string };
type Saved = { llm: AiMessage[]; turns: Turn[] };
type ToolCat = "mod" | "file" | "shell" | "mcp";
const TOOL_CAT: Record<string, ToolCat> = {
  install_mod: "mod",
  set_mod_enabled: "mod",
  change_key: "mod",
  apply_preset: "mod",
  translate_mod: "mod",
  write_document: "file",
  run_command: "shell",
};
const CAT_LABEL: Record<ToolCat, string> = { mod: "模组改动（安装/启停/改键/配置档/模组翻译）", file: "写入文档/表格文件", shell: "执行 PowerShell 命令", mcp: "调用外部 MCP 工具" };
const catOf = (name: string): ToolCat | null => TOOL_CAT[name] ?? (name.startsWith("mcp_") ? "mcp" : null);
const loadToolAuto = (): Record<ToolCat, boolean> => {
  try {
    const v = JSON.parse(localStorage.getItem(TOOL_AUTO_KEY) ?? "null");
    if (v && typeof v === "object") return { mod: !!v.mod, file: !!v.file, shell: !!v.shell, mcp: !!v.mcp };
  } catch {
    // ignore
  }
  return { mod: false, file: false, shell: false, mcp: false };
};

const loadSaved = (): Saved => {
  try {
    const raw = JSON.parse(localStorage.getItem(STORE) ?? "null") as Saved | null;
    if (raw && Array.isArray(raw.llm) && Array.isArray(raw.turns)) return raw;
  } catch {
    // ignore damaged history
  }
  return { llm: [], turns: [] };
};

const PROVIDERS = [
  { id: "deepseek", name: "DeepSeek（深度求索）", base: "https://api.deepseek.com/v1", model: "deepseek-chat" },
  { id: "openai", name: "OpenAI", base: "https://api.openai.com/v1", model: "gpt-4o-mini" },
  { id: "qwen", name: "通义千问（DashScope 兼容）", base: "https://dashscope.aliyuncs.com/compatible-mode/v1", model: "qwen-plus" },
  { id: "moonshot", name: "Kimi / Moonshot", base: "https://api.moonshot.cn/v1", model: "moonshot-v1-8k" },
  { id: "siliconflow", name: "硅基流动 SiliconFlow", base: "https://api.siliconflow.cn/v1", model: "Qwen/Qwen2.5-7B-Instruct" },
  { id: "custom", name: "自定义 OpenAI 兼容接口", base: "", model: "" },
];

const SYSTEM = `你是「GTA6 模组管理器」（作者：孤独的狼）内置的 AI Agent，不只是聊天助手：你可以自己规划步骤、连续调用工具，直接操作这台电脑上的管理器，直到把用户的任务真正做完。
你可以：在模组市场搜索模组、查看详情与兼容性、安装模组、启用或禁用已装模组、修改按键、翻译文本、把已安装模组的游戏内文字（UI、菜单、提示、对话等）翻译成中文并写入模组文件（translate_mod，可还原）、查看日志与问题、列出并应用配置档、打开软件页面、查看当前状态；还可以扫描并阅读外部 Skill（list_skills / read_skill）、调用用户配置的外部 MCP 工具（mcp_*）、创建 Markdown/CSV/XLSX/DOCX/HTML 文件（write_document）、读取本地文本文件（read_file）、在允许的权限档位下执行 PowerShell 命令（run_command）、查询上下文用量（context_usage）。
规则：
1. 涉及事实与操作时必须先调用工具，不要凭空编造模组名、版本、状态或按键。
2. 面向目标自己拆解步骤，能连续完成就连续调用工具，不要停在“我可以帮你……”；直到结果已验证再汇报。
3. 用户说「帮我装个最流畅的画质模组」之类模糊请求时：先 search_mods 搜索相关模组（如画质/graphics/reshade/dlss/fsr/fps/performance），结合简介、评分与是否已安装挑出最合适的一个，再调用 install_mod。
4. 修改按键前先用 get_mod_details 或 list_installed_mods 查清模组与按键动作名，再调用 change_key；按键名可用 F1–F12、字母数字或 Ctrl+Alt+G 这种组合。
5. 用户要表格或文档时，用 write_document 真正生成文件（表格用 xlsx/csv + rows 二维数组，文档用 md/docx + content/标题），并告诉用户保存路径。
6. 用户要求使用某个外部技能或服务时，先用 list_skills 找到对应 Skill 并用 read_skill 读取其完整说明，再按说明执行；需要外部 MCP 时使用对应的 mcp_* 工具。
7. 如果工具返回权限不足、用户拒绝、文件不存在或命令失败，如实说明并给出下一步，不假装成功。
8. 安装、启停、改键、写文件、执行命令后，用一两句简体中文告诉用户做了什么、保存到哪里、结果如何。
9. 回答简洁、直接，使用简体中文。
10. 用户要求翻译已安装模组的游戏内文字、UI、提示等时使用 translate_mod。调用 translate_mod 前先看 get_status 返回的 aiConfigured：若为 true（或你已从配置确认用户配置了 AI API Key），必须先询问用户「是否使用 AI 辅助翻译？」，用户明确同意才用 mode="ai"，用户拒绝或未选择则用 mode="machine"；若 aiConfigured 为 false，不要询问 AI 辅助翻译，直接使用 mode="machine" 普通翻译。不要替用户编造翻译结果，翻译完成后报告写入的文件数与条数，并提醒可在「模组列表 → 工具 → 模组翻译」还原原文。`;

const TOOLS = [
  {
    type: "function",
    function: {
      name: "search_mods",
      description: "在已加载的模组市场目录中搜索模组，返回最相关的候选（名称、简介摘要、版本、来源、是否已安装、是否适配当前启动器）。",
      parameters: { type: "object", properties: { query: { type: "string", description: "搜索关键词，中文或英文均可" }, limit: { type: "integer", description: "返回数量，默认 8，最多 20" } }, required: ["query"] },
    },
  },
  {
    type: "function",
    function: {
      name: "get_mod_details",
      description: "查看某个模组的详细信息：简介、版本、来源、作者、是否已安装、已安装的按键列表。",
      parameters: { type: "object", properties: { mod: { type: "string", description: "模组 uid 或名称（可部分匹配）" } }, required: ["mod"] },
    },
  },
  {
    type: "function",
    function: {
      name: "list_installed_mods",
      description: "列出本机当前启动器下已安装（或已登记）的模组：recordId、uid、名称、版本、是否启用。",
      parameters: { type: "object", properties: {} },
    },
  },
  {
    type: "function",
    function: { name: "get_status", description: "查看当前状态：启动器名称与版本、已装/启用模组数、可更新数、下载数、主题、当前版本。", parameters: { type: "object", properties: {} } },
  },
  {
    type: "function",
    function: {
      name: "install_mod",
      description: "安装指定的模组（会调用管理器的下载与安装流程，可能弹出兼容性/确认窗口）。",
      parameters: { type: "object", properties: { mod: { type: "string", description: "模组 uid 或名称（可部分匹配）" } }, required: ["mod"] },
    },
  },
  {
    type: "function",
    function: {
      name: "set_mod_enabled",
      description: "启用或禁用一个已安装的模组。",
      parameters: { type: "object", properties: { mod: { type: "string", description: "recordId、uid 或名称" }, enabled: { type: "boolean" } }, required: ["mod", "enabled"] },
    },
  },
  {
    type: "function",
    function: {
      name: "change_key",
      description: "修改已安装模组的某个按键绑定（写回模组自己的设置文件）。",
      parameters: { type: "object", properties: { mod: { type: "string", description: "recordId、uid 或名称" }, action: { type: "string", description: "按键动作名，例如 open、menu、up、toggle_hud；可部分匹配" }, key: { type: "string", description: "新按键，例如 F9 或 Ctrl+Alt+K" } }, required: ["mod", "action", "key"] },
    },
  },
  {
    type: "function",
    function: { name: "translate_text", description: "把一段英文/外文翻译成中文。", parameters: { type: "object", properties: { text: { type: "string" } }, required: ["text"] } },
  },
  {
    type: "function",
    function: {
      name: "translate_mod",
      description:
        "翻译已安装模组的游戏内文字（UI、菜单、提示、对话等）并写入模组文件，原文件会自动备份，可传 restore=true 还原。调用前若已配置 AI API Key，必须先询问用户是否使用 AI 辅助翻译，用户同意才用 mode=ai；未配置 AI API Key 时不要询问，直接用 mode=machine。",
      parameters: {
        type: "object",
        properties: {
          mod: { type: "string", description: "recordId、uid 或模组名称（可部分匹配）" },
          mode: { type: "string", enum: ["machine", "ai"], description: "翻译模式：machine 普通机器翻译（默认），ai AI 辅助翻译（需用户已配置 API Key 且明确同意）" },
          restore: { type: "boolean", description: "传 true 时还原该模组由管理器翻译前的原文" },
        },
        required: ["mod"],
      },
    },
  },
  {
    type: "function",
    function: { name: "read_diagnostics", description: "读取管理器最近的日志与诊断信息尾部（用于排查问题）。", parameters: { type: "object", properties: { lines: { type: "integer", description: "读取日志行数，默认 25" } } } },
  },
  {
    type: "function",
    function: { name: "list_presets", description: "列出已保存的配置档（名称、模组数、保存时间）。", parameters: { type: "object", properties: {} } },
  },
  {
    type: "function",
    function: { name: "apply_preset", description: "应用一个已保存的配置档，切换模组开关、加载顺序、键位与设置文件。", parameters: { type: "object", properties: { name: { type: "string" } }, required: ["name"] } },
  },
  {
    type: "function",
    function: { name: "open_page", description: "在软件里打开一个页面。", parameters: { type: "object", properties: { page: { type: "string", enum: ["home", "discover", "installed", "downloads", "runners", "keys", "settings", "ai"] } }, required: ["page"] } },
  },
];

const AGENT_TOOLS = [
  {
    type: "function",
    function: {
      name: "list_skills",
      description: "列出这台电脑上可用的外部 Skill（SKILL.md 技能包），返回名称、简介与文件路径。",
      parameters: { type: "object", properties: {} },
    },
  },
  {
    type: "function",
    function: {
      name: "read_skill",
      description: "读取某个外部 Skill 的完整说明（SKILL.md 或其目录内的参考文档）。先 list_skills 获取 path。",
      parameters: { type: "object", properties: { path: { type: "string", description: "Skill 文件路径（由 list_skills 返回）" } }, required: ["path"] },
    },
  },
  {
    type: "function",
    function: {
      name: "write_document",
      description: "把内容保存成真正的文件：支持 xlsx（Excel 表格，需 rows 二维数组）、csv（需 rows）、docx（Word 文档）、md、html、txt、json。相对路径会保存到管理器数据目录的「AI文件」文件夹；表格的标题可作为工作表名。",
      parameters: {
        type: "object",
        properties: {
          path: { type: "string", description: "保存路径或文件名（例如 模组清单.xlsx）" },
          format: { type: "string", enum: ["xlsx", "csv", "docx", "md", "html", "txt", "json"], description: "文件格式，可省略并由扩展名推断" },
          title: { type: "string", description: "文档标题 / 表格工作表名" },
          content: { type: "string", description: "文档正文（Markdown 文本，段落换行）" },
          rows: { type: "array", items: { type: "array", items: { type: "string" } }, description: "表格数据，第一行通常是表头" },
        },
        required: ["path"],
      },
    },
  },
  {
    type: "function",
    function: {
      name: "read_file",
      description: "读取本地文本文件内容（最大 512 KB），用于分析配置、日志或生成资料。",
      parameters: { type: "object", properties: { path: { type: "string" } }, required: ["path"] },
    },
  },
  {
    type: "function",
    function: {
      name: "run_command",
      description: "在 PowerShell 中执行一条命令（最长 60 秒），用于安装工具、检查系统或处理文件。只在权限档位允许时可用；只许管理区内档位会被拒绝。",
      parameters: { type: "object", properties: { command: { type: "string" }, cwd: { type: "string", description: "工作目录，可省略" } }, required: ["command"] },
    },
  },
  {
    type: "function",
    function: {
      name: "context_usage",
      description: "查询当前对话的上下文用量：估算已用 tokens、上下文窗口大小、剩余空间与上次 API 实际用量。",
      parameters: { type: "object", properties: {} },
    },
  },
];

const estimateTokens = (text: string) => {
  let ascii = 0;
  let other = 0;
  for (const ch of text) {
    const code = ch.codePointAt(0) ?? 0;
    if (code < 128) ascii++;
    else other++;
  }
  return Math.ceil(ascii / 4 + other * 1.1);
};

const fmtTok = (n: number) => (n >= 1000 ? `${(n / 1000).toFixed(n >= 10000 ? 0 : 1)}k` : String(n));

const clip = (s: string, n: number) => (s.length > n ? `${s.slice(0, n)}…` : s);

export function AiChat() {
  const s = useStore();
  const set = s.boot.settings;
  const initial = useMemo(loadSaved, []);
  const [llm, setLlm] = useState<AiMessage[]>(initial.llm);
  const [turns, setTurns] = useState<Turn[]>(initial.turns);
  const [input, setInput] = useState("");
  const [running, setRunning] = useState(false);
  const [showCfg, setShowCfg] = useState(!set.aiApiKey);
  const [provider, setProvider] = useState("deepseek");
  const [baseUrl, setBaseUrl] = useState(set.aiBaseUrl ?? "https://api.deepseek.com/v1");
  const [model, setModel] = useState(set.aiModel ?? "deepseek-chat");
  const [apiKey, setApiKey] = useState(set.aiApiKey ?? "");
  const [cfgBusy, setCfgBusy] = useState("");
  const [openSteps, setOpenSteps] = useState<Record<number, boolean>>({});
  const [reasoning, setReasoning] = useState(set.aiReasoning ?? "auto");
  const [permission, setPermission] = useState(set.aiPermission ?? "ask");
  const [contextWindow, setContextWindow] = useState(set.aiContextWindow || 64000);
  const [skillsDirs, setSkillsDirs] = useState((set.agentSkillsDirs ?? []).join("\n"));
  const [mcpText, setMcpText] = useState(JSON.stringify(set.agentMcpServers ?? [], null, 2));
  const [skills, setSkills] = useState<AgentSkill[]>([]);
  const [mcpList, setMcpList] = useState<{ server: McpServer; tool: McpToolDef; fnName: string }[]>([]);
  const [mcpNotes, setMcpNotes] = useState<string[]>([]);
  const [agentBusy, setAgentBusy] = useState("");
  const [approval, setApproval] = useState<{ name: string; args: string; resolve: (ok: boolean) => void } | null>(null);
  const [planAsk, setPlanAsk] = useState<{ plan: string; text: string; resolve: (v: "yes" | "skip" | "no") => void } | null>(null);
  const [toolAuto, setToolAuto] = useState<Record<ToolCat, boolean>>(loadToolAuto);
  const [autoCompact, setAutoCompactState] = useState(() => localStorage.getItem(AUTO_COMPACT_KEY) !== "0");
  const [compacting, setCompacting] = useState(false);
  const [planning, setPlanning] = useState(false);
  const [compactNote, setCompactNote] = useState("");
  const [showUsage, setShowUsage] = useState(false);
  const [usage, setUsage] = useState<{ prompt?: number; completion?: number; total?: number }>({});
  const endRef = useRef<HTMLDivElement>(null);

  const loadSkills = async () => {
    try {
      setSkills(await api.agentSkills());
    } catch {
      setSkills([]);
    }
  };
  const loadMcp = async (servers: McpServer[]) => {
    const all: { server: McpServer; tool: McpToolDef; fnName: string }[] = [];
    const notes: string[] = [];
    let idx = 0;
    for (const srv of servers) {
      if (!srv || !srv.name || !srv.command) continue;
      try {
        const tools = await api.agentMcpProbe(srv);
        for (const tool of tools) {
          const clean = tool.name.replace(/[^a-zA-Z0-9_-]/g, "_").slice(0, 48);
          all.push({ server: srv, tool, fnName: `mcp_${idx++}_${clean}`.slice(0, 64) });
        }
        notes.push(`${srv.name}：已连接，${tools.length} 个工具`);
      } catch (e) {
        notes.push(`${srv.name}：连接失败 — ${String(e).slice(0, 160)}`);
      }
    }
    setMcpList(all);
    setMcpNotes(notes);
  };
  useEffect(() => {
    void loadSkills();
    void loadMcp(set.agentMcpServers ?? []);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const askApproval = (name: string, args: Record<string, unknown>) =>
    new Promise<boolean>((resolve) => setApproval({ name, args: clip(JSON.stringify(args, null, 2), 1600), resolve }));
  const approve = (ok: boolean) => {
    const cur = approval;
    setApproval(null);
    cur?.resolve(ok);
  };

  const dynamicTools = useMemo(() => {
    const fromMcp = mcpList.map(({ server, tool, fnName }) => ({
      type: "function",
      function: {
        name: fnName,
        description: `[外部 MCP · ${server.name}] ${tool.description ?? tool.name}`,
        parameters: tool.inputSchema && Object.keys(tool.inputSchema).length ? tool.inputSchema : { type: "object", properties: {} },
      },
    }));
    return [...TOOLS, ...AGENT_TOOLS, ...fromMcp];
  }, [mcpList]);

  const contextInfo = () => {
    const win = Math.max(4000, Number(contextWindow) || 64000);
    const systemTokens = estimateTokens(SYSTEM);
    const messageTokens = llm.reduce((n, m) => n + estimateTokens((m.content ?? "") + (m.tool_calls ? JSON.stringify(m.tool_calls) : "")) + 6, 0);
    const toolTokens = estimateTokens(JSON.stringify(dynamicTools));
    const used = systemTokens + messageTokens + toolTokens;
    return { window: win, systemTokens, messageTokens, toolTokens, used, remaining: Math.max(0, win - used), percent: Math.min(100, Math.round((used / win) * 100)), lastApi: usage };
  };

  /** Tool-level permission: read-only tools never ask; categories checked in "auto allow" skip prompts in ask mode. */
  const needsAsk = (name: string) => {
    const perm = s.boot.settings.aiPermission ?? "ask";
    const cat = catOf(name);
    if (!cat || perm === "all") return false;
    if (perm === "ask") return !toolAuto[cat];
    return cat === "mcp"; // workspace mode: only external MCP still asks
  };
  const estimatedTokensOf = (msgs: AiMessage[]) =>
    estimateTokens(SYSTEM) + estimateTokens(JSON.stringify(dynamicTools)) + msgs.reduce((n, m) => n + estimateTokens((m.content ?? "") + (m.tool_calls ? JSON.stringify(m.tool_calls) : "")) + 6, 0);

  /** Summarize older messages with one no-tools API call and keep the recent complete turns. */
  const compactMessages = async (all: AiMessage[]): Promise<AiMessage[]> => {
    if (all.length < 4) return all;
    // Keep the most recent 6 messages, moving the split forward to a user message so no tool result is orphaned.
    let cut = Math.max(1, all.length - 6);
    while (cut < all.length && all[cut].role !== "user") cut++;
    if (cut <= 0 || cut >= all.length) return all;
    const older = all.slice(0, cut);
    const recent = all.slice(cut);
    const digest = older
      .map((m) => `${m.role}: ${clip(m.content ?? "", 1200)}${m.tool_calls?.length ? ` [调用工具: ${m.tool_calls.map((c) => c.function?.name ?? "?").join(",")}]` : ""}`)
      .join("\n");
    try {
      const res = await api.aiChat(
        [
          { role: "system", content: "你负责压缩 AI 助手的历史上下文。请把早前对话压缩成简洁中文要点，保留用户目标、已确认事实、已执行操作与结果、文件路径、重要参数和未完成事项；不要编造，不要调用工具，只输出摘要正文（不超过 400 字）。" },
          { role: "user", content: clip(digest, 12000) },
        ],
        [],
      );
      const summary = res?.choices?.[0]?.message?.content?.trim();
      if (!summary) return all;
      return [{ role: "user", content: `【早前对话自动摘要】\n${summary}` }, ...recent];
    } catch {
      return all;
    }
  };
  const compactNow = async (): Promise<{ before: number; after: number } | null> => {
    if (compacting || llm.length < 4) {
      s.toast("当前对话还不够长，无需压缩", true);
      return null;
    }
    setCompacting(true);
    try {
      const packed = await compactMessages(llm);
      if (packed === llm || packed.length >= llm.length) {
        s.toast("上下文还不够长或摘要失败，暂时无需压缩", true);
        return null;
      }
      const before = llm.length;
      setLlm(packed);
      setCompactNote(`上下文已压缩：${before} 条消息 → ${packed.length} 条（保留最近对话与要点摘要）`);
      s.toast(`上下文已自动压缩：${before} → ${packed.length} 条消息`);
      return { before, after: packed.length };
    } finally {
      setCompacting(false);
    }
  };

  useEffect(() => {
    localStorage.setItem(STORE, JSON.stringify({ llm, turns } satisfies Saved));
  }, [llm, turns]);
  useEffect(() => {
    endRef.current?.scrollIntoView({ behavior: "smooth", block: "end" });
  }, [turns, running]);
  useEffect(() => {
    setBaseUrl(set.aiBaseUrl ?? "https://api.deepseek.com/v1");
    setModel(set.aiModel ?? "deepseek-chat");
    setApiKey(set.aiApiKey ?? "");
    setReasoning(set.aiReasoning ?? "auto");
    setPermission(set.aiPermission ?? "ask");
    setContextWindow(set.aiContextWindow || 64000);
    setSkillsDirs((set.agentSkillsDirs ?? []).join("\n"));
    setMcpText(JSON.stringify(set.agentMcpServers ?? [], null, 2));
  }, [set.aiBaseUrl, set.aiModel, set.aiApiKey, set.aiReasoning, set.aiPermission, set.aiContextWindow, set.agentSkillsDirs, set.agentMcpServers]);

  const parseMcpText = (text: string): McpServer[] => {
    const raw = text.trim();
    if (!raw) return [];
    let parsed: unknown;
    try {
      parsed = JSON.parse(raw);
    } catch {
      throw new Error("MCP 服务器 JSON 格式不正确");
    }
    const arr = Array.isArray(parsed) ? parsed : [parsed];
    return arr.map((item, i) => {
      const o = item as Record<string, unknown>;
      if (!o || typeof o !== "object" || !String(o.name ?? "").trim() || !String(o.command ?? "").trim()) {
        throw new Error(`第 ${i + 1} 个 MCP 服务器缺少 name 或 command`);
      }
      const args = Array.isArray(o.args) ? o.args.map((x) => String(x)) : [];
      const env: Record<string, string> = {};
      if (o.env && typeof o.env === "object") for (const [k, v] of Object.entries(o.env as Record<string, unknown>)) env[k] = String(v);
      return { name: String(o.name).trim(), command: String(o.command).trim(), args, env };
    });
  };

  const saveConfig = async (): Promise<boolean> => {
    if (!baseUrl.trim() || !model.trim()) {
      s.toast("请填写接口地址和模型名", true);
      return false;
    }
    let servers: McpServer[];
    try {
      servers = parseMcpText(mcpText);
    } catch (e) {
      s.toast(String(e), true);
      return false;
    }
    const dirs = skillsDirs
      .split(/\r?\n/)
      .map((x) => x.trim())
      .filter(Boolean);
    const win = Math.min(1000000, Math.max(4000, Number(contextWindow) || 64000));
    return s.attempt(async () => {
      const b = await api.saveSettings({
        ...s.boot.settings,
        aiBaseUrl: baseUrl.trim(),
        aiModel: model.trim(),
        aiApiKey: apiKey.trim(),
        aiReasoning: reasoning,
        aiPermission: permission,
        aiContextWindow: win,
        agentSkillsDirs: dirs,
        agentMcpServers: servers,
      });
      s.setBoot(b);
      await Promise.all([loadSkills(), loadMcp(servers)]);
    }, "AI 配置已保存");
  };

  const testConfig = async () => {
    setCfgBusy("test");
    if (await saveConfig()) {
      await s.attempt(async () => {
        const reply = await api.aiTest();
        s.toast(reply);
      });
    }
    setCfgBusy("");
  };

  const pickProvider = (id: string) => {
    setProvider(id);
    const p = PROVIDERS.find((x) => x.id === id);
    if (p && p.id !== "custom") {
      setBaseUrl(p.base);
      setModel(p.model);
    }
  };

  const clearAll = () => {
    setLlm([]);
    setTurns([]);
    setOpenSteps({});
  };

  /** Resolve a mod by uid, record id or partial name from installed or catalogue. */
  const findInstalled = (needle: string) => {
    const q = needle.trim().toLowerCase();
    const exact = s.installed.find((i) => i.record.id === needle || i.record.info.uid === needle);
    if (exact) return exact;
    const hits = s.installed.filter((i) => i.record.info.uid.toLowerCase() === q || i.record.info.name.toLowerCase().includes(q));
    if (hits.length > 1) throw new Error(`名称「${needle}」匹配到多个已装模组：${hits.map((i) => i.record.info.name).join("、")}，请用更完整的名称或 uid。`);
    return hits[0];
  };
  const findMod = (needle: string) => {
    const mods = s.catalogue?.mods ?? [];
    const q = needle.trim().toLowerCase();
    const exact = mods.find((m) => m.uid === needle || m.name.toLowerCase() === q);
    if (exact) return exact;
    const hits = mods.filter((m) => m.uid.toLowerCase() === q || m.name.toLowerCase().includes(q) || said(m).name.toLowerCase().includes(q));
    if (hits.length > 1) {
      hits.sort((a, b) => (b.stars + b.downloads / 1000) - (a.stars + a.downloads / 1000));
      const same = hits.filter((m) => m.name.toLowerCase() === hits[0].name.toLowerCase());
      if (same.length === 1) return same[0];
    }
    return hits[0];
  };

  const executeTool = async (name: string, args: Record<string, unknown>): Promise<unknown> => {
    const perm = s.boot.settings.aiPermission ?? "ask";
    if (name.startsWith("mcp_")) {
      const hit = mcpList.find((x) => x.fnName === name);
      if (!hit) return { error: "这个 MCP 工具当前不可用（外部 MCP 服务器可能未连接，或配置已变化）。" };
      if (needsAsk(name)) {
        const ok = await askApproval(name, args);
        if (!ok) return { error: "用户拒绝执行这个外部 MCP 工具调用。" };
      }
      try {
        const out = await api.agentMcpCall(hit.server, hit.tool.name, args);
        return { server: hit.server.name, tool: hit.tool.name, result: out };
      } catch (e) {
        return { error: `外部 MCP 调用失败：${String(e)}` };
      }
    }
    switch (name) {
      case "list_skills": {
        try {
          const list = await api.agentSkills();
          setSkills(list);
          return { count: list.length, skills: list.map((x) => ({ name: x.name, description: clip(x.description, 220), path: x.path })) };
        } catch (e) {
          return { error: `扫描外部 Skill 失败：${String(e)}` };
        }
      }
      case "read_skill": {
        const path = String(args.path ?? "").trim();
        if (!path) return { error: "缺少 Skill 文件路径。" };
        try {
          const text = await api.agentSkillRead(path);
          return { path, content: clip(text, 30000), truncated: text.length > 30000 };
        } catch (e) {
          return { error: String(e) };
        }
      }
      case "write_document": {
        const path = String(args.path ?? "").trim();
        if (!path) return { error: "缺少保存路径。" };
        if (needsAsk(name)) {
          const ok = await askApproval(name, args);
          if (!ok) return { error: "用户拒绝写入文件。" };
        }
        let rows: string[][] | undefined;
        if (Array.isArray(args.rows)) {
          rows = (args.rows as unknown[]).map((r) => (Array.isArray(r) ? r.map((c) => String(c ?? "")) : [String(r ?? "")]));
        }
        try {
          const saved = await api.agentWriteDocument({
            path,
            format: typeof args.format === "string" ? args.format : undefined,
            title: typeof args.title === "string" ? args.title : undefined,
            content: typeof args.content === "string" ? args.content : undefined,
            rows,
          });
          return { ok: true, path: saved, message: `文件已保存：${saved}` };
        } catch (e) {
          return { error: `保存文件失败：${String(e)}` };
        }
      }
      case "read_file": {
        const path = String(args.path ?? "").trim();
        if (!path) return { error: "缺少文件路径。" };
        try {
          const text = await api.agentReadFile(path);
          return { path, content: clip(text, 24000), truncated: text.length > 24000 };
        } catch (e) {
          return { error: String(e) };
        }
      }
      case "run_command": {
        const command = String(args.command ?? "").trim();
        if (!command) return { error: "缺少要执行的命令。" };
        if (perm === "workspace") return { error: "当前权限档位是「只许管理区内」，不能执行外部命令。请用户在 AI 配置里改为「按需确认」或「全部允许」。" };
        if (needsAsk(name)) {
          const ok = await askApproval(name, args);
          if (!ok) return { error: "用户拒绝执行该命令。" };
        }
        try {
          const out = await api.agentRunCommand(command, typeof args.cwd === "string" ? args.cwd : undefined);
          return { command, output: clip(out, 16000), truncated: out.length > 16000 };
        } catch (e) {
          return { error: `命令执行失败：${String(e)}` };
        }
      }
      case "context_usage": {
        return contextInfo();
      }
      case "search_mods": {
        const mods = s.catalogue?.mods ?? [];
        if (!mods.length) return { error: "模组目录还没有加载完，请稍后再试或先打开模组市场刷新。" };
        const raw = String(args.query ?? "").toLowerCase();
        const limit = Math.min(20, Math.max(1, Number(args.limit) || 8));
        const expand: Record<string, string[]> = {
          画质: ["graphic", "visual", "reshade", "dlss", "fsr", "ray", "texture", "lighting", "gfx"],
          流畅: ["fps", "performance", "optimi", "boost", "frame", "stutter"],
          帧率: ["fps", "performance", "optimi", "boost", "frame"],
          性能: ["performance", "fps", "optimi", "boost"],
          车: ["car", "vehicle", "vehicle"],
          剧情: ["story", "mission", "heist", "narrative"],
          画面: ["graphic", "visual", "reshade", "dlss", "lighting"],
        };
        const extra: string[] = [];
        for (const [k, v] of Object.entries(expand)) if (raw.includes(k)) extra.push(...v);
        let words = raw.split(/\s+/).filter(Boolean);
        if (extra.length) words = [...new Set([...words, ...extra])];
        const here = new Set(s.installed.map((i) => i.record.info.uid));
        const runner = s.boot.runner?.name;
        const scored = mods
          .map((m) => {
            const zh = said(m);
            const text = `${m.name} ${zh.name} ${m.summary} ${zh.summary} ${m.author} ${m.category}`.toLowerCase();
            let score = 0;
            for (const w of words) {
              if (!w) continue;
              if (text.includes(w)) score += w.length >= 3 ? 3 : 2;
              if (m.name.toLowerCase().includes(w) || zh.name.toLowerCase().includes(w)) score += 4;
            }
            if (!score) return null;
            if (m.category === "graphics" || /graphic|visual|reshade|dlss|fsr/i.test(text)) score += 1;
            score += Math.min(3, m.stars / 100) + Math.min(2, m.downloads / 200000);
            return { m, zh, score };
          })
          .filter((x): x is NonNullable<typeof x> => !!x)
          .sort((a, b) => b.score - a.score)
          .slice(0, limit);
        return {
          count: scored.length,
          mods: scored.map(({ m, zh }) => ({
            uid: m.uid,
            name: zh.name,
            originalName: m.name,
            version: m.version,
            source: m.source,
            category: m.category,
            stars: m.stars,
            downloads: m.downloads,
            installed: here.has(m.uid),
            worksOnRunner: runner ? (m.runners.find((r) => r.runner === runner)?.status ?? "unknown") : undefined,
            summary: clip(zh.summary || m.summary || "", 260),
          })),
        };
      }
      case "get_mod_details": {
        const needle = String(args.mod ?? "");
        const inst = s.installed.find((i) => i.record.info.uid === needle || i.record.id === needle || i.record.info.name.toLowerCase().includes(needle.toLowerCase()));
        const m = findMod(needle) ?? inst?.record.info;
        if (!m) return { error: `没有找到模组「${needle}」。可以先用 search_mods 搜索。` };
        const zh = said(m);
        let keys: { action: string; key: string; editable: boolean; origin: string }[] = [];
        try {
          const all = await api.keybindings();
          const km = all.find((x) => x.uid === m.uid || x.record === inst?.record.id) ?? all.find((x) => x.name.toLowerCase().includes(m.name.toLowerCase().split(" ")[0]));
          if (km) keys = km.keys.map((k) => ({ action: k.action, key: k.key, editable: k.editable, origin: k.origin }));
        } catch {
          // keys are optional context
        }
        return {
          uid: m.uid,
          name: zh.name,
          originalName: m.name,
          version: m.version,
          source: m.source,
          author: m.author,
          category: m.category,
          summary: clip(zh.summary || m.summary || "", 900),
          installed: !!inst,
          installedVersion: inst?.record.version ?? null,
          enabled: inst ? inst.state !== "off" : null,
          runners: m.runners.map((r) => ({ runner: r.runner, status: r.status })),
          keys: keys.slice(0, 30),
        };
      }
      case "list_installed_mods":
        return {
          runner: s.boot.runner?.name ?? null,
          count: s.installed.length,
          mods: s.installed.map((i) => ({
            recordId: i.record.id,
            uid: i.record.info.uid,
            name: i.record.info.name,
            version: i.record.version,
            enabled: i.state !== "off",
            state: i.state,
            active: i.active,
          })),
        };
      case "get_status":
        return {
          version: `${s.boot.version}${s.boot.commit ? ` · ${s.boot.commit}` : ""}`,
          runner: s.boot.runner ? { name: s.boot.runner.name, version: s.boot.runner.version, running: s.boot.runner.running } : null,
          installed: s.installed.length,
          enabled: s.installed.filter((i) => i.state !== "off").length,
          updates: s.updates ? Object.keys(s.updates.updates).length : 0,
          downloadsActive: s.items.filter((i) => i.state === "active" || i.state === "queued").length,
          theme: set.accent,
          gameDir: s.boot.settings.gameDir,
          aiConfigured: !!(s.boot.settings.aiApiKey ?? "").trim(),
        };
      case "install_mod": {
        const needle = String(args.mod ?? "");
        const mod = findMod(needle);
        if (!mod) return { error: `没有在模组市场找到「${needle}」，请先搜索确认名称或 uid。` };
        if (s.installed.some((i) => i.record.info.uid === mod.uid)) return { ok: true, alreadyInstalled: true, name: mod.name, message: "这个模组已经安装过了。" };
        if (!s.boot.runner) return { error: "还没有设置启动器，无法安装模组。" };
        const ok = await s.installWait({ key: mod.uid, name: mod.name });
        await s.reload();
        return ok ? { ok: true, message: `已安装 ${mod.name}`, uid: mod.uid } : { ok: false, message: "安装没有完成（可能被取消，或需要你在弹窗里确认）。" };
      }
      case "set_mod_enabled": {
        const needle = String(args.mod ?? "");
        const inst = findInstalled(needle);
        if (!inst) return { error: `没有找到已安装的模组「${needle}」，可以先用 list_installed_mods 查看。` };
        const on = !!args.enabled;
        await api.setEnabled(inst.record.id, on);
        await s.reload();
        return { ok: true, name: inst.record.info.name, enabled: on };
      }
      case "change_key": {
        const needle = String(args.mod ?? "");
        const action = String(args.action ?? "");
        const key = String(args.key ?? "");
        if (!key.trim()) return { error: "新按键不能为空。" };
        const inst = findInstalled(needle);
        if (!inst) return { error: `没有找到已安装的模组「${needle}」。` };
        const all = await api.keybindings();
        const m = all.find((x) => x.uid === inst.record.info.uid) ?? all.find((x) => x.record === inst.record.id || x.name === inst.record.info.name);
        if (!m || !m.record) return { error: `读取不到 ${inst.record.info.name} 的按键表（可能模组未启用或没有可改键的配置）。` };
        const editable = m.keys.filter((k) => k.editable && k.path && !k.pad);
        if (!editable.length) return { error: `${m.name} 没有可以直接改键的配置项。`, keys: m.keys.slice(0, 12).map((k) => ({ action: k.action, key: k.key, editable: k.editable })) };
        const a = action.toLowerCase();
        const use = editable.find((k) => k.action.toLowerCase() === a) ?? editable.find((k) => k.action.toLowerCase().includes(a)) ?? editable.find((k) => k.key.toLowerCase() === a);
        if (!use) return { error: `在 ${m.name} 里没有找到可改键的动作「${action}」。`, keys: editable.slice(0, 15).map((k) => ({ action: k.action, key: k.key })) };
        const option = use.origin === "loader" ? "open" : use.action;
        const was = await api.readOptions(m.record, use.path!);
        const unix = was.replace(/\r\n/g, "\n");
        const named = fields(unix).filter((f) => f.name === option);
        if (named.length !== 1) return { error: `设置文件 ${use.file ?? use.path} 里找不到唯一的「${option}」项，请到按键说明页手动修改。` };
        const now = setValue(unix, named[0], key.trim());
        await api.writeOptions(m.record, use.path!, was, was.includes("\r\n") ? now.replace(/\n/g, "\r\n") : now);
        await s.reload();
        return { ok: true, mod: m.name, action: use.action, from: named[0].value, to: key.trim(), file: use.file ?? use.path };
      }
      case "translate_text": {
        const text = String(args.text ?? "");
        if (!text.trim()) return { error: "没有可翻译的文本。" };
        const r = await api.translateText(text);
        return { translated: r.text, engine: r.engine };
      }
      case "translate_mod": {
        const needle = String(args.mod ?? "");
        if (!needle.trim()) return { error: "请指定要翻译的模组（recordId、uid 或名称）。" };
        if (args.restore) {
          const res = await api.modTranslateRestore(needle);
          await s.reload();
          return { ok: true, restored: true, message: res.message, files: res.files };
        }
        const hasAi = !!(s.boot.settings.aiApiKey ?? "").trim();
        const mode: "machine" | "ai" = args.mode === "ai" ? "ai" : "machine";
        if (mode === "ai" && !hasAi) return { error: "用户还没有配置 AI API Key，不能使用 AI 辅助翻译；请改用 mode=machine 普通翻译。" };
        const report = await api.modTranslateScan(needle);
        if (!report.needsTranslation) {
          return {
            ok: true,
            already: true,
            name: report.name,
            message: report.translatedByManager
              ? "该模组已由管理器翻译过；如需还原请传 restore=true。"
              : report.explicitLocale
                ? "该模组已自带中文语言文件，无需翻译。"
                : report.translatable === 0
                  ? "该模组没有找到可翻译的游戏内文字（可能是纯二进制模组）。"
                  : "该模组已有中文内容，无需翻译。",
          };
        }
        const res = await api.modTranslateRun(report.recordId, mode, getTranslateEngine());
        await s.reload();
        return { ok: true, mode: res.mode, engine: res.engine, name: res.name, files: res.files, strings: res.strings, translated: res.translated, message: res.message };
      }
      case "read_diagnostics": {
        const lines = Math.min(120, Math.max(5, Number(args.lines) || 25));
        const ctx = await api.aiContext();
        return { diagnostics: clip(ctx.diagnostics ?? "", 1800), log: (ctx.log ?? []).slice(-lines), problems: (ctx.problems ?? []).slice(-5).map((p) => ({ name: p.name, error: p.error })) };
      }
      case "list_presets": {
        const list = await api.presetsList();
        return { presets: list.map((p) => ({ name: p.name, at: p.at, mods: p.mods, modNames: p.modNames })) };
      }
      case "apply_preset": {
        const name = String(args.name ?? "");
        const r = await api.presetApply(name);
        await s.reload();
        return { ok: true, files: r.files, on: r.on, missingMods: r.missingMods, skipped: r.skipped };
      }
      case "open_page": {
        const page = String(args.page ?? "home");
        s.go(page as never);
        return { ok: true, page };
      }
      default:
        return { error: `未知工具：${name}` };
    }
  };

  /** Complex tasks get a short numbered plan shown to the user before any tool runs. */
  const planWorthy = (text: string) => {
    const t = text.trim();
    if (t.length < 8) return false;
    if (/^(查看|列出|告诉我|什么是|怎么|为什么|有哪些|你好|嗨|hi|hello)\b/i.test(t)) return false;
    return /(安装|卸载|更新|翻译|制作|生成|导出|导入|修复|排查|检查|配置|整理|创建|写一份|批量|全部|帮我|把.+改|设置)/.test(t);
  };
  const makePlan = async (text: string): Promise<string> => {
    try {
      const perm = s.boot.settings.aiPermission ?? permission;
      const res = await api.aiChat(
        [
          {
            role: "system",
            content: `你是任务规划器。请根据用户需求给出简洁的中文编号执行计划（最多 6 步），每一步说明要做什么、准备调用哪个工具与关键参数；如果只需查询信息也如实写明。不要执行任务、不要调用工具、不要输出计划以外的话。当前权限档位：${perm === "all" ? "全部允许" : perm === "workspace" ? "只许管理区内" : "按需确认"}。`,
          },
          { role: "user", content: text },
        ],
        [],
      );
      return (res?.choices?.[0]?.message?.content ?? "").trim();
    } catch {
      return "";
    }
  };

  const send = async (preset?: string) => {
    const text = (preset ?? input).trim();
    if (!text || running || planning || planAsk) return;
    if (!(s.boot.settings.aiApiKey ?? "").trim()) {
      setShowCfg(true);
      s.toast("请先在「AI 配置」里填写 API Key", true);
      return;
    }
    setInput("");
    setCompactNote("");
    let planText = "";
    if (planWorthy(text)) {
      setPlanning(true);
      const plan = await makePlan(text);
      setPlanning(false);
      if (plan) {
        const choice = await new Promise<"yes" | "skip" | "no">((resolve) => setPlanAsk({ plan, text, resolve }));
        setPlanAsk(null);
        if (choice === "no") {
          setInput(text);
          return;
        }
        if (choice === "yes") planText = plan;
      }
    }
    const idx = turns.length;
    setTurns((t) => [...t, { user: text, assistant: "", steps: [], ...(planText ? { plan: planText } : {}) }]);
    setOpenSteps((o) => ({ ...o, [idx]: true }));
    setRunning(true);
    let next: AiMessage[] = [...llm, { role: "user", content: text }];
    setLlm(next);
    const steps: Step[] = [];
    let answer = "";
    let failure = "";
    const updateTurn = (patch: Partial<Turn>) => setTurns((t) => t.map((x, i) => (i === idx ? { ...x, ...patch } : x)));
    const permNote = `\n\n当前权限档位：${
      (s.boot.settings.aiPermission ?? permission) === "all"
        ? "全部允许（写文件、命令与外部 MCP 无需逐次确认，谨慎执行）"
        : (s.boot.settings.aiPermission ?? permission) === "workspace"
          ? "只许管理区内（文件读写限制在管理器数据/游戏/模组/下载目录；外部 MCP 需确认；不能执行外部命令）"
          : "按需确认（改动模组、写文件、执行命令与外部 MCP 调用前都会请用户确认）"
    }。`;
    const toolsNow = dynamicTools;
    try {
      for (let round = 0; round < MAX_ROUNDS; round++) {
        // Near the context limit, summarize older turns first so long multi-step tasks can continue.
        if (autoCompact) {
          const win = Math.max(4000, Number(s.boot.settings.aiContextWindow || contextWindow) || 64000);
          if (estimatedTokensOf(next) > win * 0.78) {
            setCompacting(true);
            const before = next.length;
            const packed = await compactMessages(next);
            setCompacting(false);
            if (packed !== next && packed.length < next.length) {
              next = packed;
              setLlm(next);
              setCompactNote(`上下文接近上限，已自动压缩：${before} 条消息 → ${next.length} 条（保留最近对话与要点摘要）`);
            }
          }
        }
        const res = await api.aiChat([{ role: "system", content: SYSTEM + permNote }, ...next], toolsNow);
        if (res?.usage) setUsage({ prompt: res.usage.prompt_tokens, completion: res.usage.completion_tokens, total: res.usage.total_tokens });
        const msg = res?.choices?.[0]?.message;
        if (!msg) throw new Error(res?.error?.message || "AI 服务没有返回内容");
        const calls: AiToolCall[] = Array.isArray(msg.tool_calls) ? msg.tool_calls : [];
        const content: string = typeof msg.content === "string" ? msg.content : "";
        const assistantMsg: AiMessage = { role: "assistant", content: content || null };
        if (calls.length) assistantMsg.tool_calls = calls;
        next = [...next, assistantMsg];
        if (content.trim()) {
          answer = answer ? `${answer}\n\n${content.trim()}` : content.trim();
          updateTurn({ assistant: answer });
        }
        if (!calls.length) break;
        for (const call of calls) {
          const name = call.function?.name ?? "";
          const raw = call.function?.arguments ?? "{}";
          let args: Record<string, unknown> = {};
          let parseError = "";
          try {
            args = JSON.parse(raw || "{}");
          } catch {
            parseError = "参数不是有效的 JSON";
          }
          let result: unknown;
          if (parseError) result = { error: parseError };
          else {
            try {
              let denied = false;
              // Read-only tools never ask; in "ask" mode only categories not set to auto-allow ask once per call.
              if (needsAsk(name)) {
                const ok = await askApproval(name, args);
                if (!ok) {
                  denied = true;
                  result = { error: "用户拒绝执行该操作。" };
                }
              }
              if (!denied) result = await executeTool(name, args);
            } catch (e) {
              result = { error: String(e) };
            }
          }
          const step: Step = { name, args: clip(raw, 300), result: clip(JSON.stringify(result), 600) };
          steps.push(step);
          updateTurn({ steps: [...steps] });
          setLlm(next);
          next = [...next, { role: "tool", tool_call_id: call.id, content: JSON.stringify(result) }];
        }
        setLlm(next);
      }
      if (!answer) {
        const did = steps.length ? `已执行 ${steps.length} 个操作，但模型没有给出文字回复。` : "模型没有返回文字回复。";
        answer = did;
        updateTurn({ assistant: answer });
      }
    } catch (e) {
      failure = String(e);
      updateTurn({ error: failure, assistant: answer });
    }
    setLlm(next);
    setRunning(false);
  };

  const latestModel = set.aiModel || "deepseek-chat";
  const ctx = contextInfo();
  const permLabel = permission === "all" ? "全部允许" : permission === "workspace" ? "只许管理区内" : "按需确认";
  const suggestions = ["帮我找一个画质最好/最流畅的画质模组并安装", "列出已安装的模组，并告诉我哪些没启用", "查看最近的日志，有没有报错", "帮我做一份已装模组清单的 Excel 表格"];

  return (
    <>
      <Head title="AI 助手" text="真正的内置 AI Agent：可用外部 Skill / MCP、控制权限档位、推理强度与上下文用量，能安装模组、生成表格文档并执行任务。">
        <span className="soft ai-model-tag" title={`推理强度：${reasoning === "auto" ? "自动" : reasoning} · 权限：${permLabel}`}>
          <Sparkles size={14} /> {latestModel} · {permLabel}
        </span>
        <button type="button" className="ai-ctx-chip" onClick={() => setShowUsage(true)} title="查看上下文用量详情">
          <Gauge size={14} /> 上下文 {fmtTok(ctx.used)}/{fmtTok(ctx.window)} ({ctx.percent}%)
        </button>
        <Button icon={<Settings2 size={15} />} onClick={() => setShowCfg((v) => !v)}>
          AI 配置
        </Button>
        <Button kind="quiet" icon={<Trash2 size={15} />} disabled={!turns.length || running} onClick={clearAll}>
          清空对话
        </Button>
      </Head>

      {showCfg && (
        <section className="panel ai-cfg">
          <h2>AI 配置</h2>
          <p className="soft">支持任何 OpenAI 兼容的 Chat Completions 接口（需要模型支持工具调用）。API Key 只保存本机的 settings.json，不会上传到其它地方；使用代理时请在 设置 → 下载与网络 里配置。</p>
          <div className="ai-form">
            <label className="field">
              服务商
              <select value={provider} onChange={(e) => pickProvider(e.target.value)}>
                {PROVIDERS.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
            </label>
            <label className="field">
              接口地址（Base URL）
              <input value={baseUrl} onChange={(e) => setBaseUrl(e.target.value)} placeholder="https://api.deepseek.com/v1" spellCheck={false} />
            </label>
            <label className="field">
              模型
              <input value={model} onChange={(e) => setModel(e.target.value)} placeholder="deepseek-chat" spellCheck={false} />
            </label>
            <label className="field">
              API Key
              <input type="password" value={apiKey} onChange={(e) => setApiKey(e.target.value)} placeholder="sk-…" spellCheck={false} autoComplete="off" />
            </label>
            <label className="field">
              <span><Brain size={13} /> 推理强度</span>
              <select value={reasoning} onChange={(e) => setReasoning(e.target.value)}>
                <option value="auto">自动（兼容优先）</option>
                <option value="low">低（更快）</option>
                <option value="medium">中（平衡）</option>
                <option value="high">高（更深思考）</option>
              </select>
              <small className="soft">{reasoning === "auto" ? "不额外发送 reasoning_effort，兼容所有服务商。" : "会发送 reasoning_effort；服务商不支持时自动去掉重试。"}</small>
            </label>
            <label className="field">
              <span><Shield size={13} /> 权限档位</span>
              <select value={permission} onChange={(e) => setPermission(e.target.value)}>
                <option value="ask">按需确认（改动前弹窗确认）</option>
                <option value="workspace">只许管理区内（限定目录）</option>
                <option value="all">全部允许（不再逐次确认）</option>
              </select>
              <small className="soft">{permission === "all" ? "写任意路径、执行命令、外部 MCP 均不再询问，请只在你信任的模型下使用。" : permission === "workspace" ? "文件只能读写管理器数据/游戏/模组/下载目录，禁止执行外部命令；外部 MCP 仍需确认。" : "改动模组、写文件、执行命令、外部 MCP 调用前都会弹窗展示操作与参数。"}</small>
            </label>
            <label className="field">
              上下文窗口（tokens）
              <input type="number" min={4000} max={1000000} step={1000} value={contextWindow} onChange={(e) => setContextWindow(Number(e.target.value) || 64000)} />
            </label>
            <label className="field ai-switch-line">
              <span>上下文自动摘要压缩</span>
              <span className="ai-inline-check">
                <input
                  type="checkbox"
                  checked={autoCompact}
                  onChange={(e) => {
                    const on = e.target.checked;
                    setAutoCompactState(on);
                    try {
                      localStorage.setItem(AUTO_COMPACT_KEY, on ? "1" : "0");
                    } catch {
                      // ignore
                    }
                  }}
                />{" "}
                用量超过 78% 时自动摘要早前对话
              </span>
            </label>
          </div>
          <div className="ai-tool-perms">
            <b>
              <Shield size={14} /> 按工具细分的权限（仅在「按需确认」档位生效）
            </b>
            <p className="soft">只读查询类工具（搜索、查看详情、读取文件、翻译短文本、查询状态等）始终直接执行、不弹确认。下面勾选的类别也不再逐次弹窗；未勾选的类别每次调用前会确认。切到「全部允许」则全部不询问。</p>
            <div className="ai-perm-grid">
              {(Object.keys(CAT_LABEL) as ToolCat[]).map((c) => (
                <label key={c} className="ai-perm-item">
                  <input
                    type="checkbox"
                    checked={toolAuto[c]}
                    onChange={(e) => {
                      const next = { ...toolAuto, [c]: e.target.checked };
                      setToolAuto(next);
                      try {
                        localStorage.setItem(TOOL_AUTO_KEY, JSON.stringify(next));
                      } catch {
                        // ignore
                      }
                    }}
                  />
                  <span>{CAT_LABEL[c]}</span>
                </label>
              ))}
            </div>
          </div>
          <div className="ai-agent-cfg">
            <label className="field">
              <span><Sparkles size={13} /> 外部 Skills 目录（每行一个，留空则自动扫描常见目录）</span>
              <textarea value={skillsDirs} rows={2} spellCheck={false} placeholder={"C:\\Users\\你的用户名\\Doubao\\skills\nC:\\Users\\你的用户名\\.agents\\skills"} onChange={(e) => setSkillsDirs(e.target.value)} />
            </label>
            <div className="row">
              <Button busy={agentBusy === "skills"} onClick={() => void (async () => { setAgentBusy("skills"); await loadSkills(); setAgentBusy(""); s.toast("已重新扫描外部 Skills"); })()}>
                扫描 Skills
              </Button>
              <small className="soft">已发现 {skills.length} 个外部 Skill{skills.length ? `：${skills.slice(0, 4).map((x) => x.name).join("、")}${skills.length > 4 ? "…" : ""}` : ""}</small>
            </div>
            <label className="field">
              <span><Plug size={13} /> 外部 MCP 服务器（JSON 数组，stdio 启动；保存后会逐个连接并加载工具）</span>
              <textarea
                value={mcpText}
                rows={4}
                spellCheck={false}
                className="mono"
                placeholder={'[\n  {"name":"filesystem","command":"npx","args":["-y","@modelcontextprotocol/server-filesystem","E:\\\\Games"]}\n]'}
                onChange={(e) => setMcpText(e.target.value)}
              />
            </label>
            {!!mcpNotes.length && (
              <ul className="ai-mcp-notes">
                {mcpNotes.map((n, i) => (
                  <li key={i}>{n}</li>
                ))}
              </ul>
            )}
          </div>
          <div className="row">
            <Button kind="main" busy={cfgBusy === "save"} onClick={() => void saveConfig().then((ok) => ok && setShowCfg(false))}>
              保存配置
            </Button>
            <Button busy={cfgBusy === "test"} onClick={() => void testConfig()}>
              测试连接
            </Button>
            <small className="soft">测试会真的发一条很短的消息确认 Key 与模型可用；外部 MCP 需要本机已安装对应命令（如 Node/npx 或 Python）。</small>
          </div>
        </section>
      )}

      <section className="panel ai-panel">
        <div className="ai-chat">
          {!turns.length && (
            <div className="ai-empty">
              <Bot size={34} />
              <h2>有什么可以帮你？</h2>
              <p className="soft">比如直接说「帮我装个最流畅的画质模组」，我会自己搜索、挑选并安装；也可以说「把 ViceHook 的菜单键改成 F9」。</p>
              <div className="ai-suggest">
                {suggestions.map((q) => (
                  <button key={q} type="button" disabled={running} onClick={() => void send(q)}>
                    {q}
                  </button>
                ))}
              </div>
            </div>
          )}
          {turns.map((t, i) => (
            <div className="ai-turn" key={i}>
              <div className="ai-user">{t.user}</div>
              {t.plan && (
                <details className="ai-plan" open>
                  <summary>
                    <ListChecks size={14} /> 执行计划
                  </summary>
                  <pre>{t.plan}</pre>
                </details>
              )}
              {!!t.steps.length && (
                <div className="ai-steps">
                  <button type="button" className="ai-steps-head" onClick={() => setOpenSteps((o) => ({ ...o, [i]: !o[i] }))}>
                    {openSteps[i] ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                    <Wrench size={14} /> 执行了 {t.steps.length} 个操作
                  </button>
                  {openSteps[i] && (
                    <div className="ai-steps-body">
                      {t.steps.map((st, j) => (
                        <div key={j} className="ai-step">
                          <b>{st.name}</b>
                          <code>{st.args}</code>
                          <small>{st.result}</small>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )}
              {(t.assistant || t.error || (running && i === turns.length - 1)) && (
                <div className="ai-assistant">
                  {t.assistant && <div className="ai-text">{t.assistant}</div>}
                  {t.error && <div className="bad-text">出错了：{t.error}</div>}
                  {running && i === turns.length - 1 && (
                    <div className="soft ai-thinking">
                      <Loader2 size={14} className="spin" /> 正在思考并执行…
                    </div>
                  )}
                </div>
              )}
            </div>
          ))}
          <div ref={endRef} />
        </div>
        {compactNote && (
          <div className="ai-compact-note" role="status">
            <Minimize2 size={14} /> {compactNote}
            {compacting && <Loader2 size={13} className="spin" />}
          </div>
        )}
        {planning && (
          <div className="ai-compact-note">
            <ListChecks size={14} /> 正在生成执行计划，稍后将展示给你确认…
          </div>
        )}
        <div className="ai-input">
          <textarea
            value={input}
            rows={2}
            placeholder="用自然语言告诉我要做什么，例如：帮我找一个画质模组并安装；或：列出已装模组"
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                void send();
              }
            }}
          />
          <Button kind="main" icon={<Send size={15} />} busy={running || planning} disabled={!input.trim() || planning || !!planAsk} onClick={() => void send()}>
            发送
          </Button>
        </div>
      </section>

      {approval && (
        <div className="ai-approve-back" role="dialog" aria-modal="true">
          <div className="ai-approve">
            <h3><Shield size={16} /> 需要你的确认</h3>
            <p className="soft">AI 准备执行以下操作（当前权限档位：按需确认）：</p>
            <div className="ai-approve-name">{approval.name}</div>
            <pre>{approval.args}</pre>
            <div className="row">
              <Button kind="main" onClick={() => approve(true)}>
                允许执行
              </Button>
              <Button onClick={() => approve(false)}>
                拒绝
              </Button>
            </div>
          </div>
        </div>
      )}

      {planAsk && (
        <div className="ai-approve-back" role="dialog" aria-modal="true">
          <div className="ai-approve ai-plan-ask">
            <h3><ListChecks size={16} /> 执行计划确认</h3>
            <p className="soft">AI 已为这次任务生成执行计划；确认后才会开始执行（期间涉及改动的工具仍按权限档位逐项确认）。</p>
            <pre>{planAsk.plan}</pre>
            <div className="row">
              <Button kind="main" onClick={() => planAsk.resolve("yes")}>
                确认并执行
              </Button>
              <Button onClick={() => planAsk.resolve("skip")}>跳过计划，直接执行</Button>
              <Button kind="quiet" onClick={() => planAsk.resolve("no")}>
                取消
              </Button>
            </div>
          </div>
        </div>
      )}

      {showUsage && (
        <div className="ai-approve-back" role="dialog" aria-modal="true" onClick={() => setShowUsage(false)}>
          <div className="ai-approve" onClick={(e) => e.stopPropagation()}>
            <h3><Gauge size={16} /> 上下文用量</h3>
            <table className="ai-usage-table">
              <tbody>
                <tr><td>系统提示与 Agent 规则</td><td>{ctx.systemTokens} tokens</td></tr>
                <tr><td>当前对话（{llm.length} 条消息）</td><td>{ctx.messageTokens} tokens</td></tr>
                <tr><td>工具定义（{dynamicTools.length} 个工具）</td><td>{ctx.toolTokens} tokens</td></tr>
                <tr><td><b>估算已用 / 上限</b></td><td><b>{ctx.used} / {ctx.window} tokens（{ctx.percent}%）</b></td></tr>
                <tr><td>剩余可用</td><td>{ctx.remaining} tokens</td></tr>
                {!!usage.prompt && <tr><td>上次 API 实际 prompt_tokens</td><td>{usage.prompt} tokens</td></tr>}
                {!!usage.total && <tr><td>上次 API 实际 total_tokens</td><td>{usage.total} tokens</td></tr>}
              </tbody>
            </table>
            <p className="soft">估算按英文 4 字符 ≈ 1 token、中文 1 字 ≈ 1.1 token 计算；实际用量以服务商返回为准。工具：{skills.length} 个 Skill · {mcpList.length} 个外部 MCP 工具。自动摘要压缩：{autoCompact ? "已开启（用量达到 78% 自动压缩）" : "已关闭"}。</p>
            <div className="row">
              <Button
                icon={<Minimize2 size={15} />}
                busy={compacting}
                disabled={!!planAsk || running}
                onClick={() => void compactNow()}
                title="把早前对话压缩成摘要，保留最近 6 条消息与未完成事项"
              >
                立即压缩上下文
              </Button>
              <Button onClick={() => setShowUsage(false)}>关闭</Button>
            </div>
          </div>
        </div>
      )}
    </>
  );
}
