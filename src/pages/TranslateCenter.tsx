import { useEffect, useMemo, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Download, Plus, RotateCcw, Save, Trash2, Upload } from "lucide-react";
import { api, type GlossaryItem, type TranslationEntry } from "../api";
import { Button, useStore } from "../ui";

const ENGINE_NAME: Record<string, string> = { manual: "手工纠正", glossary: "术语表", bing: "Bing", bing_global: "Bing 全球", caiyun: "彩云小译", youdao: "有道", mymemory: "MyMemory", google: "Google", sogou: "搜狗翻译", baidu: "百度翻译", alibaba: "阿里翻译", iciba: "金山爱词霸", iflyrec: "讯飞翻译", reverso: "Reverso", itranslate: "iTranslate", lingvanex: "Lingvanex" };
const en = (e: string) => ENGINE_NAME[e] ?? e;

/** 设置 → 翻译中心：术语表、手工纠正译文、清空机器翻译缓存。 */
export function TranslateCenter() {
  const s = useStore();
  const [terms, setTerms] = useState<GlossaryItem[]>([]);
  const [draft, setDraft] = useState<GlossaryItem[]>([]);
  const [entries, setEntries] = useState<TranslationEntry[]>([]);
  const [edits, setEdits] = useState<Record<string, string>>({});
  const [q, setQ] = useState("");
  const [busy, setBusy] = useState("");
  const [loaded, setLoaded] = useState(false);
  const [baiduId, setBaiduId] = useState(s.boot.settings.baiduAppId ?? "");
  const [baiduKey, setBaiduKey] = useState(s.boot.settings.baiduApiKey ?? "");

  const saveBaidu = async () => {
    setBusy("baidu");
    await s.attempt(async () => {
      const boot = await api.saveSettings({ ...s.boot.settings, baiduAppId: baiduId.trim(), baiduApiKey: baiduKey.trim() });
      s.setBoot(boot);
    }, "百度翻译配置已保存，可在「切换翻译引擎」中测速或直接使用");
    setBusy("");
  };

  const loadTerms = async () => {
    const list = await api.glossaryGet().catch(() => []);
    setTerms(list);
    setDraft(list);
  };
  const loadEntries = async () => {
    const list = await api.translationCenter().catch(() => []);
    setEntries(list);
    setEdits({});
  };
  useEffect(() => {
    void loadTerms();
    void loadEntries().then(() => setLoaded(true));
  }, []);

  const dirty = JSON.stringify(draft.filter((x) => x.from.trim() || x.to.trim())) !== JSON.stringify(terms);
  const filtered = useMemo(() => {
    const w = q.trim().toLowerCase();
    if (!w) return entries;
    return entries.filter((e) => `${e.from} ${e.text}`.toLowerCase().includes(w));
  }, [entries, q]);

  const saveTerms = async () => {
    setBusy("terms");
    const ok = await s.attempt(async () => {
      const clean = draft.map((g) => ({ from: g.from.trim(), to: g.to.trim() })).filter((g) => g.from && g.to);
      const list = await api.glossarySave(clean);
      setTerms(list);
      setDraft(list);
    }, "术语表已保存，新翻译会立即按术语表处理");
    setBusy("");
    if (!ok) void loadTerms();
  };

  const exportTerms = async () => {
    const path = await save({ defaultPath: "gta6-glossary.json", filters: [{ name: "JSON", extensions: ["json"] }] });
    if (!path) return;
    await s.attempt(async () => api.glossaryExport(path), "术语表已导出");
  };

  const importTerms = async () => {
    const path = await open({ multiple: false, filters: [{ name: "JSON", extensions: ["json"] }] });
    if (!path || Array.isArray(path)) return;
    await s.attempt(async () => {
      const list = await api.glossaryImport(path);
      setTerms(list);
      setDraft(list);
    }, "术语表已导入");
  };

  const saveEdit = async (e: TranslationEntry) => {
    const text = (edits[e.key] ?? e.text).trim();
    if (!text) {
      s.toast("译文不能为空", true);
      return;
    }
    setBusy(e.key);
    await s.attempt(async () => {
      await api.translationOverride(e.from, e.to, text);
      await loadEntries();
    }, "译文已保存，之后会优先使用你的版本");
    setBusy("");
  };

  const resetEdit = async (e: TranslationEntry) => {
    setBusy(e.key);
    await s.attempt(async () => {
      await api.translationOverrideRemove(e.from, e.to);
      await loadEntries();
    }, "已恢复为自动翻译");
    setBusy("");
  };

  const clearCache = async () => {
    setBusy("clear");
    await s.attempt(async () => {
      await api.translationClear();
      await loadEntries();
    }, "翻译缓存已清空（术语表与手工译文保留）");
    setBusy("");
  };

  return (
    <>
      <section className="panel">
        <h2>百度翻译（免费 AppID 与密钥）</h2>
        <p className="soft">
          百度官方通用翻译 API 提供免费额度：到 fanyi-api.baidu.com 开通「通用文本翻译」后，把 APP ID 和密钥填在这里，「切换翻译引擎」里的「百度翻译」即可使用，自动模式也会把它纳入测速。密钥只保存在本机；不填写时其他 13 个免费引擎照常工作。
        </p>
        <div className="mirror-add">
          <input value={baiduId} onChange={(e) => setBaiduId(e.target.value)} placeholder="百度翻译 APP ID" spellCheck={false} autoComplete="off" />
          <input value={baiduKey} type="password" onChange={(e) => setBaiduKey(e.target.value)} placeholder="百度翻译密钥" spellCheck={false} autoComplete="off" />
          <Button kind="main" busy={busy === "baidu"} onClick={() => void saveBaidu()}>
            保存百度配置
          </Button>
        </div>
      </section>

      <section className="panel">
        <h2>术语表</h2>
        <p className="soft">
          固定专有名词的译法（车型、人名、枪名、任务名、启动器名等）。翻译时整词命中会直接使用右侧译名，机器译文里出现的词也会被替换成统一译法；英文词按整词、不区分大小写匹配。
        </p>
        <div className="glossary-list">
          {draft.map((g, i) => (
            <div className="glossary-row" key={i}>
              <input value={g.from} placeholder="原文，例如 Tequila" onChange={(e) => setDraft((all) => all.map((x, j) => (j === i ? { ...x, from: e.target.value } : x)))} />
              <span className="arrow">→</span>
              <input value={g.to} placeholder="固定译名，例如 龙舌兰启动器" onChange={(e) => setDraft((all) => all.map((x, j) => (j === i ? { ...x, to: e.target.value } : x)))} />
              <Button kind="quiet" icon={<Trash2 size={14} />} title="删除这一条" aria-label="删除这一条" onClick={() => setDraft((all) => all.filter((_, j) => j !== i))} />
            </div>
          ))}
          {!draft.length && <p className="soft">还没有术语。点「添加术语」开始，例如：ViceHook → 罪恶钩子，或保留原名只改其他词。</p>}
        </div>
        <div className="row">
          <Button icon={<Plus size={15} />} onClick={() => setDraft((all) => [...all, { from: "", to: "" }])}>
            添加术语
          </Button>
          <Button kind="main" icon={<Save size={15} />} busy={busy === "terms"} disabled={!dirty} onClick={() => void saveTerms()}>
            保存术语表
          </Button>
          <Button icon={<Upload size={15} />} onClick={() => void importTerms()}>
            导入 JSON
          </Button>
          <Button icon={<Download size={15} />} onClick={() => void exportTerms()}>
            导出 JSON
          </Button>
        </div>
      </section>

      <section className="panel">
        <h2>译文纠正与对照</h2>
        <p className="soft">
          这里列出已经翻译过的模组简介、更新说明与检查页文字（新的翻译会记录原文；旧版缓存没有保存原文，所以不会出现在这里）。直接修改译文并保存即可覆盖自动翻译，原文与译文左右对照查看。
        </p>
        <div className="row">
          <input className="trans-search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="搜索原文或译文…" />
          <span className="soft">
            共 {entries.length} 条{entries.some((e) => e.engine === "manual") ? `，其中手工纠正 ${entries.filter((e) => e.engine === "manual").length} 条` : ""}
          </span>
          <Button kind="quiet" busy={busy === "clear"} onClick={() => void clearCache()} title="删除机器翻译缓存，术语表与手工译文保留">
            清空机器翻译缓存
          </Button>
        </div>
        <div className="trans-list">
          {filtered.slice(0, 200).map((e) => {
            const val = edits[e.key] ?? e.text;
            const changed = val.trim() !== e.text.trim();
            return (
              <div className="trans-row" key={e.key}>
                <div className="trans-col">
                  <small>原文</small>
                  <div className="trans-from">{e.from}</div>
                </div>
                <div className="trans-col">
                  <small>
                    译文 · <span className={e.engine === "manual" ? "manual-tag" : ""}>{en(e.engine)}</span>
                  </small>
                  <textarea rows={Math.min(8, Math.max(2, Math.ceil(val.length / 42)))} value={val} onChange={(ev) => setEdits((old) => ({ ...old, [e.key]: ev.target.value }))} />
                </div>
                <div className="trans-act">
                  <Button kind="main" disabled={!changed} busy={busy === e.key} onClick={() => void saveEdit(e)}>
                    保存
                  </Button>
                  {e.engine === "manual" && (
                    <Button kind="quiet" icon={<RotateCcw size={14} />} onClick={() => void resetEdit(e)} title="删除手工译文，重新使用自动翻译">
                      还原
                    </Button>
                  )}
                </div>
              </div>
            );
          })}
          {loaded && !filtered.length && <p className="soft">没有匹配的译文。翻译过新的模组简介后，这里就会出现可纠正的条目。</p>}
          {filtered.length > 200 && <p className="soft">只显示前 200 条，请用搜索缩小范围。</p>}
        </div>
      </section>
    </>
  );
}
