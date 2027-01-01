import { useEffect, useMemo, useRef, useState } from "react";
import { Bot, ChevronDown, ChevronRight, Loader2, Send, Settings2, Sparkles, Trash2, Wrench } from "lucide-react";
import { api, type AiMessage, type AiToolCall } from "../api";
import { Button, Head, useStore } from "../ui";
import { fields, setValue } from "../ini";
import { said } from "../modtext";

const STORE = "palm.aichat.v2";
const MAX_ROUNDS = 8;

type Step = { name: string; args: string; result: string };
type Turn = { user: string; assistant: string; steps: Step[]; error?: string };
type Saved = { llm: AiMessage[]; turns: Turn[] };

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

const SYSTEM = `你是「GTA6 模组管理器」（作者：孤独的狼）内置的 AI 助手，可以用工具直接操作这台电脑上的管理器。
你可以：在模组市场搜索模组、查看模组详情与兼容性、安装模组、启用或禁用已装模组、修改模组按键、翻译文本、查看运行日志与问题、列出并应用配置档、打开软件页面、查看当前状态。
规则：
1. 涉及事实与操作时必须先调用工具，不要凭空编造模组名、版本、状态或按键。
2. 用户说「帮我装个最流畅的画质模组」之类模糊请求时：先 search_mods 搜索相关模组（如画质/graphics/reshade/dlss/fsr/fps/performance），结合简介、评分与是否已安装挑出最合适的一个，再调用 install_mod。
3. 修改按键前先用 get_mod_details 或 list_installed_mods 查清模组与按键动作名，再调用 change_key；按键名可用 F1–F12、字母数字或 Ctrl+Alt+G 这种组合。
4. 安装、启停、改键后，用一两句简体中文告诉用户做了什么、结果如何；失败时说明原因与下一步。
5. 回答简洁、直接，使用简体中文。`;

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
  const endRef = useRef<HTMLDivElement>(null);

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
  }, [set.aiBaseUrl, set.aiModel, set.aiApiKey]);

  const saveConfig = async (): Promise<boolean> => {
    if (!baseUrl.trim() || !model.trim()) {
      s.toast("请填写接口地址和模型名", true);
      return false;
    }
    return s.attempt(async () => {
      const b = await api.saveSettings({ ...s.boot.settings, aiBaseUrl: baseUrl.trim(), aiModel: model.trim(), aiApiKey: apiKey.trim() });
      s.setBoot(b);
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
    switch (name) {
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

  const send = async (preset?: string) => {
    const text = (preset ?? input).trim();
    if (!text || running) return;
    if (!(s.boot.settings.aiApiKey ?? "").trim()) {
      setShowCfg(true);
      s.toast("请先在「AI 配置」里填写 API Key", true);
      return;
    }
    setInput("");
    const idx = turns.length;
    setTurns((t) => [...t, { user: text, assistant: "", steps: [] }]);
    setOpenSteps((o) => ({ ...o, [idx]: true }));
    setRunning(true);
    let next: AiMessage[] = [...llm, { role: "user", content: text }];
    setLlm(next);
    const steps: Step[] = [];
    let answer = "";
    let failure = "";
    const updateTurn = (patch: Partial<Turn>) => setTurns((t) => t.map((x, i) => (i === idx ? { ...x, ...patch } : x)));
    try {
      for (let round = 0; round < MAX_ROUNDS; round++) {
        const res = await api.aiChat([{ role: "system", content: SYSTEM }, ...next], TOOLS);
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
              result = await executeTool(name, args);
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
        next = next;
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
  const suggestions = ["帮我找一个画质最好/最流畅的画质模组并安装", "列出已安装的模组，并告诉我哪些没启用", "查看最近的日志，有没有报错", "列出配置档，并说明每个配置档包含什么"];

  return (
    <>
      <Head title="AI 助手" text="用你自己的 API Key 驱动：能搜索、安装、启停模组，修改按键，翻译文本与查看诊断。">
        <span className="soft ai-model-tag">
          <Sparkles size={14} /> {latestModel}
        </span>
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
          </div>
          <div className="row">
            <Button kind="main" busy={cfgBusy === "save"} onClick={() => void saveConfig().then((ok) => ok && setShowCfg(false))}>
              保存配置
            </Button>
            <Button busy={cfgBusy === "test"} onClick={() => void testConfig()}>
              测试连接
            </Button>
            <small className="soft">测试会真的发一条很短的消息确认 Key 与模型可用。</small>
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
          <Button kind="main" icon={<Send size={15} />} busy={running} disabled={!input.trim()} onClick={() => void send()}>
            发送
          </Button>
        </div>
      </section>
    </>
  );
}
