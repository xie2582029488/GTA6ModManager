// Translate the text a mod shows in the game (UI, menus, hints, dialogue): machine translation or AI-assisted.
// Originals are backed up so any translation can be restored, and translations are remembered per mod
// for incremental re-translation after mod updates. Users can preview and edit each line before applying.
import { useCallback, useEffect, useMemo, useState } from "react";
import { Check, Eye, Languages, RefreshCw, RotateCcw, Sparkles, TriangleAlert } from "lucide-react";
import { api, type ModTranslatePreview, type ModTranslateReport } from "../api";
import { Button, Empty, Modal, useStore } from "../ui";
import { tr } from "../i18n";
import { getTranslateEngine } from "../live";
import { said } from "../modtext";

const statusOf = (r: ModTranslateReport) =>
  r.language !== "zh"
    ? { cls: "ok", label: "当前语言无需翻译" }
    : r.translatedByManager
      ? { cls: "ok", label: "已翻译（管理器）" }
      : r.stale
        ? { cls: "wait", label: "更新后有新文本" }
        : r.explicitLocale
          ? { cls: "ok", label: "已有中文语言文件" }
          : r.hasTranslation
            ? { cls: "ok", label: "已有中文内容" }
            : r.needsTranslation
              ? { cls: "wait", label: "未翻译" }
              : { cls: "muted", label: "无文本可翻译" };

function details(r: ModTranslateReport) {
  if (r.language !== "zh") return "当前界面语言不是中文，不提示模组翻译。";
  if (r.translatedByManager) return `已由管理器翻译并写入文件${r.backupAt ? `（${r.backupAt}）` : ""}，可随时还原原文。`;
  if (r.stale) return `模组更新后出现了英文原文；翻译记忆里有 ${r.memoryEntries ?? 0} 条旧译文，可只补译新增/改动内容。`;
  if (r.explicitLocale) return "模组自带中文语言文件，无需额外翻译。";
  if (r.hasTranslation) return `在 ${r.files.length} 个文本文件中检测到中文内容。`;
  if (r.translatable > 0) {
    const files = r.files.filter((f) => f.candidates > 0).map((f) => f.file);
    const mem = r.memoryEntries ? `，已记忆 ${r.memoryEntries} 条译文` : "";
    return `共 ${r.translatable} 条可翻译的游戏内文字${mem}，分布在 ${files.length} 个文件（${files.slice(0, 4).join("、")}${files.length > 4 ? " 等" : ""}）。`;
  }
  if (r.memoryEntries) return `当前没有需要翻译的英文文本，已记忆 ${r.memoryEntries} 条译文可供下次更新使用。`;
  return "没有找到可翻译的文本文件（可能是纯二进制或纯资源模组）。";
}

/** Same placeholder rules as the backend, so edits that would break %s / {name} / ${var} are flagged before applying. */
function placeholders(text: string): string[] {
  const out: string[] = [];
  const re = /%(\d+\$)?[sdifxXq%]|\$\{[^}\s]{1,48}\}|\{[^}\s]{1,48}\}/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(text))) out.push(m[0]);
  return out.sort();
}
function placeholdersOk(src: string, dst: string) {
  const a = placeholders(src);
  const b = placeholders(dst);
  return a.length === b.length && a.every((x, i) => x === b[i]);
}

export function ModTranslate() {
  const s = useStore();
  const [list, setList] = useState<ModTranslateReport[] | null>(null);
  const [selected, setSelected] = useState<string>("");
  const [mode, setMode] = useState<"machine" | "ai">("machine");
  const [busy, setBusy] = useState<"" | "run" | "restore" | "refresh" | "preview">("");
  const [error, setError] = useState("");
  const [note, setNote] = useState("");
  const [preview, setPreview] = useState<{ report: ModTranslateReport; data: ModTranslatePreview; drafts: Record<string, string>; mode: "machine" | "ai" } | null>(null);
  const [onlyMissing, setOnlyMissing] = useState(false);

  const load = useCallback(async (keep = true) => {
    setBusy("refresh");
    setError("");
    try {
      const got = await api.modTranslateList();
      setList(got);
      if (!keep || !got.some((r) => r.recordId === selected)) {
        const first = got.find((r) => r.needsTranslation) ?? got.find((r) => r.translatable > 0) ?? got[0];
        setSelected(first?.recordId ?? "");
      }
    } catch (e) {
      setError(String(e));
    }
    setBusy("");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected]);

  useEffect(() => {
    void load(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const cur = list?.find((r) => r.recordId === selected);
  const aiOn = !!cur?.aiConfigured || !!(s.boot.settings.aiApiKey ?? "").trim();

  const run = async (r: ModTranslateReport, m: "machine" | "ai", overrides?: Record<string, string>) => {
    if (busy) return;
    setBusy("run");
    setError("");
    setNote("");
    try {
      const res = await api.modTranslateRun(r.recordId, m, getTranslateEngine(), overrides ?? null);
      setNote(res.message);
      s.toast(res.message);
      setPreview(null);
      await load(true);
      await s.reload();
    } catch (e) {
      setError(String(e));
      s.toast(tr(String(e)), true);
    }
    setBusy("");
  };

  const openPreview = async (r: ModTranslateReport) => {
    if (busy) return;
    const m = aiOn ? mode : "machine";
    setBusy("preview");
    setError("");
    setNote("");
    try {
      const data = await api.modTranslatePreview(r.recordId, m, getTranslateEngine());
      const drafts: Record<string, string> = {};
      for (const it of data.items) drafts[it.source] = it.translation;
      setPreview({ report: r, data, drafts, mode: m });
      // Preview caches newly translated strings in translation memory; refresh memory counts quietly.
      void load(true);
    } catch (e) {
      setError(String(e));
      s.toast(tr(String(e)), true);
    }
    setBusy("");
  };

  const restore = async (r: ModTranslateReport) => {
    if (busy) return;
    setBusy("restore");
    setError("");
    setNote("");
    try {
      const res = await api.modTranslateRestore(r.recordId);
      setNote(res.message);
      s.toast(res.message);
      await load(true);
      await s.reload();
    } catch (e) {
      setError(String(e));
      s.toast(tr(String(e)), true);
    }
    setBusy("");
  };

  const showMod = (r: ModTranslateReport) => said({ uid: r.uid, name: r.name, summary: "" }).name || r.name;

  const previewItems = preview
    ? preview.data.items.filter((it) => {
        if (!onlyMissing) return true;
        const dst = preview.drafts[it.source] ?? "";
        return !dst.trim() || !placeholdersOk(it.source, dst);
      })
    : [];
  const badDrafts = useMemo(() => {
    if (!preview) return 0;
    let n = 0;
    for (const it of preview.data.items) {
      const dst = preview.drafts[it.source] ?? "";
      if (!placeholdersOk(it.source, dst)) n++;
    }
    return n;
  }, [preview]);

  return (
    <section className="modtr">
      <div className="modtr-top">
        <p className="soft">
          把已安装模组的游戏内文字（菜单、UI、提示、对话等）翻译成简体中文并写入模组文件。支持 <b>普通机器翻译</b> 与 <b>AI 辅助翻译</b>；
          可以 <b>先预览并逐条修改译文</b> 再应用，修改前会自动备份原文件，可随时还原。纯二进制模组（.dll / .asi 等）不会被改写。
        </p>
        <Button icon={<RefreshCw size={15} />} busy={busy === "refresh"} onClick={() => void load(true)}>
          重新检测
        </Button>
      </div>

      {error && (
        <p className="bad-text" role="alert">
          <TriangleAlert size={15} aria-hidden /> {tr(error)}
        </p>
      )}
      {note && (
        <p className="good-text" role="status">
          <Check size={15} aria-hidden /> {note}
        </p>
      )}

      {list === null ? (
        <p className="soft">正在扫描已安装模组的文本…</p>
      ) : list.length === 0 ? (
        <Empty title="还没有安装模组" text="先安装一个模组，再回来翻译它的游戏内文字。" />
      ) : (
        <div className="modtr-list">
          {list.map((r) => {
            const st = statusOf(r);
            const open = selected === r.recordId;
            const canRun = r.language === "zh" && !r.explicitLocale && !r.translatedByManager && r.translatable > 0;
            return (
              <article key={r.recordId} className={`modtr-card ${open ? "on" : ""}`}>
                <button type="button" className="modtr-head" onClick={() => setSelected(open ? "" : r.recordId)} aria-expanded={open}>
                  <span className="modtr-icon">
                    <Languages size={18} aria-hidden />
                  </span>
                  <span className="modtr-title">
                    <b>{showMod(r)}</b>
                    <small className="soft">
                      {r.name !== showMod(r) ? `${r.name} · ` : ""}
                      {details(r)}
                    </small>
                  </span>
                  <i className={`modtr-badge ${st.cls}`}>{st.label}</i>
                </button>
                {open && (
                  <div className="modtr-body">
                    {canRun && (
                      <div className="modtr-options">
                        {aiOn ? (
                          <>
                            <span className="soft">选择翻译方式：</span>
                            <button type="button" className={`modtr-mode ${mode === "machine" ? "on" : ""}`} onClick={() => setMode("machine")}>
                              普通翻译
                              <small>使用设置中的实时翻译引擎，速度较快</small>
                            </button>
                            <button type="button" className={`modtr-mode ${mode === "ai" ? "on" : ""}`} onClick={() => setMode("ai")}>
                              <Sparkles size={14} aria-hidden /> AI 辅助翻译
                              <small>使用 AI 配置中的 API，更懂语境，速度较慢</small>
                            </button>
                          </>
                        ) : (
                          <span className="soft">使用普通翻译引擎。未配置 AI API Key，因此不显示 AI 辅助翻译。</span>
                        )}
                      </div>
                    )}
                    <div className="modtr-actions">
                      {canRun && (
                        <>
                          <Button kind="main" icon={<Eye size={15} />} busy={busy === "preview"} disabled={!!busy} onClick={() => void openPreview(r)}>
                            预览并编辑译文
                          </Button>
                          <Button icon={<Languages size={15} />} busy={busy === "run"} disabled={!!busy} onClick={() => void run(r, aiOn ? mode : "machine")}>
                            {r.stale ? "直接增量重译" : "直接翻译"}
                          </Button>
                        </>
                      )}
                      {r.translatedByManager && (
                        <Button icon={<RotateCcw size={15} />} busy={busy === "restore"} disabled={!!busy} onClick={() => void restore(r)}>
                          还原原文
                        </Button>
                      )}
                      {!canRun && !r.translatedByManager && <span className="soft">这个模组当前不需要翻译。</span>}
                    </div>
                    {r.files.length > 0 && (
                      <ul className="modtr-files">
                        {r.files.slice(0, 12).map((f) => (
                          <li key={f.path} title={f.path}>
                            <span>{f.file}</span>
                            <small className="soft">
                              {f.translatedByManager ? "已写入译文" : f.candidates > 0 ? `${f.candidates} 条待翻译` : f.chinese > 0 ? `${f.chinese} 条中文` : "无文本"}
                            </small>
                          </li>
                        ))}
                        {r.files.length > 12 && <li className="soft">还有 {r.files.length - 12} 个文件…</li>}
                      </ul>
                    )}
                  </div>
                )}
              </article>
            );
          })}
        </div>
      )}

      {preview && (
        <Modal
          title={`预览译文 · ${showMod(preview.report)}`}
          onClose={() => (busy === "run" ? undefined : setPreview(null))}
          locked={busy === "run"}
          wide
          glass
          foot={
            <>
              <Button disabled={busy === "run"} onClick={() => setPreview(null)}>
                取消
              </Button>
              <Button
                kind="main"
                icon={<Check size={15} />}
                busy={busy === "run"}
                disabled={!!busy || badDrafts > 0}
                title={badDrafts > 0 ? `有 ${badDrafts} 条译文的占位符/变量与原文不一致，请先修正` : "把当前预览里的译文写入模组文件"}
                onClick={() => void run(preview.report, preview.mode, preview.drafts)}
              >
                应用译文并写入（{preview.data.items.length} 条）
              </Button>
            </>
          }
        >
          <div className="modtr-preview">
            <div className="modtr-preview-head">
              <p className="soft">
                共 <b>{preview.data.strings}</b> 条可翻译文本，其中 <b>{preview.data.cached}</b> 条来自翻译记忆（旧译文/缓存），
                <b>{preview.data.strings - preview.data.cached}</b> 条为本次新译。你可以直接修改任意译文，留空表示保持原文；含 %s、{`{name}`} 等占位符的条目会实时校验。
              </p>
              <label className="modtr-only">
                <input type="checkbox" checked={onlyMissing} onChange={(e) => setOnlyMissing(e.target.checked)} /> 只看未翻译/占位符异常项
              </label>
              {badDrafts > 0 && (
                <p className="modtr-bad" role="alert">
                  <TriangleAlert size={14} aria-hidden /> 有 {badDrafts} 条译文的占位符或变量与原文不一致，修正后才能应用。
                </p>
              )}
            </div>
            {previewItems.length === 0 ? (
              <Empty title="没有需要处理的条目" text="取消勾选「只看未翻译/占位符异常项」可查看全部译文。" />
            ) : (
              <div className="modtr-preview-list">
                {previewItems.map((it) => {
                  const dst = preview.drafts[it.source] ?? "";
                  const bad = !placeholdersOk(it.source, dst);
                  return (
                    <article key={`${it.path}-${it.source}`} className={`modtr-pv ${bad ? "bad" : ""}`}>
                      <header>
                        <span className="modtr-pv-src">{it.source}</span>
                        <small className="soft" title={it.path}>
                          {it.file}
                        </small>
                        <i className={`modtr-pv-tag ${it.cached ? "cached" : "new"}`}>{it.cached ? "记忆/缓存" : "新译"}</i>
                      </header>
                      <textarea
                        value={dst}
                        rows={Math.max(1, Math.min(4, Math.ceil(dst.length / 48) || 1))}
                        spellCheck={false}
                        onChange={(e) => setPreview((p) => (p ? { ...p, drafts: { ...p.drafts, [it.source]: e.target.value } } : p))}
                        placeholder="留空则保持原文不写入"
                      />
                      {bad && <small className="modtr-pv-err">占位符不一致：原文 {placeholders(it.source).join(" ") || "无"}，译文 {placeholders(dst).join(" ") || "无"}</small>}
                    </article>
                  );
                })}
              </div>
            )}
          </div>
        </Modal>
      )}
    </section>
  );
}

/** Asked right after a mod finishes installing when it has no Chinese text yet. Only offered with AI when an API Key is configured. */
export function ModTranslatePrompt({ report, onClose, onDone }: { report: ModTranslateReport; onClose: () => void; onDone: () => void }) {
  const s = useStore();
  const [busy, setBusy] = useState<"" | "machine" | "ai">("");
  const [error, setError] = useState("");
  const aiOn = report.aiConfigured && !!(s.boot.settings.aiApiKey ?? "").trim();
  const name = said({ uid: report.uid, name: report.name, summary: "" }).name || report.name;

  const run = async (m: "machine" | "ai") => {
    if (busy) return;
    setBusy(m);
    setError("");
    try {
      const res = await api.modTranslateRun(report.recordId, m, getTranslateEngine());
      s.toast(res.message);
      await s.reload();
      onDone();
    } catch (e) {
      setError(String(e));
      s.toast(tr(String(e)), true);
      setBusy("");
    }
  };

  return (
    <Modal
      title={`模组翻译 · ${name}`}
      onClose={busy ? () => {} : onClose}
      locked={!!busy}
      glass
      wide
      foot={
        <>
          <Button disabled={!!busy} onClick={onClose}>
            暂不翻译
          </Button>
          {busy === "ai" ? (
            <Button kind="main" busy>
              AI 辅助翻译中…
            </Button>
          ) : busy === "machine" ? (
            <Button kind="main" busy>
              翻译中…
            </Button>
          ) : aiOn ? (
            <>
              <Button icon={<Languages size={15} />} onClick={() => void run("machine")}>
                普通翻译
              </Button>
              <Button kind="main" icon={<Sparkles size={15} />} onClick={() => void run("ai")}>
                AI 辅助翻译
              </Button>
            </>
          ) : (
            <Button kind="main" icon={<Languages size={15} />} onClick={() => void run("machine")}>
              立即翻译
            </Button>
          )}
        </>
      }
    >
      <p>
        检测到模组 <b>《{name}》</b> 没有简体中文翻译，共有 <b>{report.translatable}</b> 条可翻译的游戏内文字（
        {report.files
          .filter((f) => f.candidates > 0)
          .slice(0, 4)
          .map((f) => f.file)
          .join("、")}
        {report.files.length > 4 ? " 等" : ""}）。是否现在翻译？
      </p>
      {aiOn && <p className="soft">你已配置 AI API，可以选择「AI 辅助翻译」（语境更自然）或「普通翻译」；翻译前会自动备份原文件，之后可在「模组列表 → 工具 → 模组翻译」预览、逐条修改或还原原文。</p>}
      {!aiOn && <p className="soft">翻译前会自动备份原文件，之后可在「模组列表 → 工具 → 模组翻译」预览、逐条修改或还原原文。</p>}
      {error && (
        <p className="bad-text" role="alert">
          {tr(error)}
        </p>
      )}
    </Modal>
  );
}
