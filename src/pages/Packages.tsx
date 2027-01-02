import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Bot, Package as PackageIcon, Play, RotateCw, Stethoscope, Trash2 } from "lucide-react";
import { api, type PackageInfo, type PkgRun } from "../api";
import { Button, Empty, Head, Modal, Switch, useStore } from "../ui";
import { t, tr } from "../i18n";

const base = (p: string) => p.replace(/^.*[\\/]/, "");

/** Action of one package run, shown in the confirm dialog and in the result window. */
type Act = "install" | "uninstall" | "status";

/**
 * Local installer packages: a mod folder that brings its own PowerShell installer
 * (Install.ps1 / Uninstall.ps1 / Status.ps1) and rebuilds the game's files. The only thing Palm
 * ever runs for a mod: only after the user confirmed the script in the dialog below.
 */
export function Packages() {
  const s = useStore();
  const [list, setList] = useState<PackageInfo[] | null>(null);
  const [error, setError] = useState("");
  const [confirm, setConfirm] = useState<{ pkg: PackageInfo; action: Act } | null>(null);
  const [busy, setBusy] = useState("");
  const [result, setResult] = useState<{ name: string; action: Act; run: PkgRun } | null>(null);
  const [aiOn, setAiOn] = useState(!!s.boot.settings.pkgAiAssist);
  const [aiSaving, setAiSaving] = useState(false);
  const [aiBusy, setAiBusy] = useState<"" | "pre" | "diag">("");
  const [aiNote, setAiNote] = useState<{ pre?: string; diag?: string; error?: string } | null>(null);
  useEffect(() => setAiOn(!!s.boot.settings.pkgAiAssist), [s.boot.settings.pkgAiAssist]);

  const saveAi = async (v: boolean) => {
    setAiOn(v);
    setAiSaving(true);
    await s.attempt(
      async () => {
        await api.saveSettings({ ...s.boot.settings, pkgAiAssist: v });
        await s.reload();
      },
      v ? "已开启 AI 辅助安装" : "已关闭 AI 辅助安装，将按原程序安装",
    );
    setAiSaving(false);
  };

  const askAi = async (system: string, user: string): Promise<string> => {
    const res = await api.aiChat([{ role: "system", content: system }, { role: "user", content: user }], []);
    const c = res?.choices?.[0]?.message?.content;
    const text = Array.isArray(c) ? c.map((x: { text?: string }) => x?.text ?? "").join("") : String(c ?? "");
    if (!text.trim()) throw new Error("AI 没有返回内容");
    return text.trim();
  };

  const load = () => {
    api.pkgList().then(
      (l) => {
        setList(l);
        setError("");
      },
      (e) => {
        setError(String(e));
        setList([]);
      },
    );
  };
  useEffect(() => void load(), [s.tick]);

  const addFolder = async () => {
    const picked = await open({ directory: true, multiple: false, title: t("Choose the folder that holds the package folders") });
    if (typeof picked !== "string") return;
    try {
      setList(await api.pkgAddRoot(picked));
      setError("");
    } catch (e) {
      setError(String(e));
    }
  };

  const run = async (pkg: PackageInfo, action: Act) => {
    setConfirm(null);
    setBusy(pkg.id);
    setResult(null);
    setAiNote(null);
    setAiBusy("");
    const hooked = aiOn && (action === "install" || action === "uninstall");
    const actionName = action === "install" ? "安装" : action === "uninstall" ? "卸载" : "状态检查";
    let pre = "";
    if (hooked) {
      setAiBusy("pre");
      try {
        const script = await api.pkgScript(pkg.dir, action).catch(() => "");
        pre = await askAi(
          "你是 GTA6 模组管理器的安装包 AI 辅助助手。请用简明中文检查安装/卸载脚本的用途、会改动的文件、环境变量、风险点与执行前注意事项；不要编造脚本里没有的内容，控制在 6 条以内。",
          `软件包：${pkg.name}${pkg.version ? ` v${pkg.version}` : ""}\n操作：${actionName}\n运行器目录：${pkg.runner || "未设置"}\n游戏目录：${pkg.game || "未设置"}\n脚本内容（最多 12000 字）：\n${script.slice(0, 12000)}`,
        );
        setAiNote({ pre });
      } catch (e) {
        setAiNote({ error: `AI 预检不可用（继续按原程序${actionName}）：${String(e)}` });
      }
    }
    let r: PkgRun;
    try {
      r = await api.pkgRun(pkg.dir, action);
    } catch (e) {
      r = { ok: false, code: -1, output: String(e) };
    }
    if (hooked) {
      setAiBusy("diag");
      try {
        const diag = await askAi(
          "你是 GTA6 模组管理器的安装包 AI 辅助助手。根据软件包操作结果与输出，用简明中文给出结论：是否成功、失败原因（如有）、用户下一步该怎么做、如何验证或回滚；不确定时明确说明，不要编造。控制在 8 条以内。",
          `软件包：${pkg.name}${pkg.version ? ` v${pkg.version}` : ""}\n操作：${actionName}\nAI 预检：${pre || "无"}\n退出码：${r.code}\n是否成功：${r.ok ? "成功" : "失败"}\n输出：\n${(r.output || "（无输出）").slice(0, 12000)}`,
        );
        setAiNote((n) => ({ ...n, diag }));
      } catch (e) {
        setAiNote((n) => ({ ...n, error: `${n?.error ? `${n.error}；` : ""}AI 诊断不可用：${String(e)}` }));
      }
    }
    setResult({ name: pkg.name, action, run: r });
    setAiBusy("");
    setBusy("");
    await load();
    await s.reload();
  };

  const removeRoot = async (pkg: PackageInfo) => {
    const parent = pkg.dir.replace(/[\\/][^\\/]+$/, "");
    try {
      setList(await api.pkgRemoveRoot(parent));
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <section>
      <Head title={t("Installer packages")} text={t("Packages that bring their own PowerShell installer and rebuild the game's files. They are installed and removed by running their own scripts, after you confirm.")}>
        <Button kind="main" icon={<PackageIcon size={15} />} onClick={() => void addFolder()}>
          {t("Add folder…")}
        </Button>
        <Button kind="plain" icon={<RotateCw size={15} />} onClick={() => void load()}>
          {t("Refresh")}
        </Button>
      </Head>
      {error && <p className="soft">{tr(error)}</p>}
      <div className="row pkg-ai-toggle">
        <Switch on={aiOn} disabled={aiSaving} label="AI 辅助安装" onChange={(v) => void saveAi(v)} />
        <small className="soft">开启后：安装前由 AI 预检脚本，安装后自动诊断输出并给出处理建议；关闭后：按原程序直接安装。</small>
        {aiBusy && (
          <small className="soft" role="status">
            <Bot size={15} aria-hidden /> {aiBusy === "pre" ? "AI 正在预检安装脚本…" : "AI 正在诊断安装输出…"}
          </small>
        )}
      </div>
      {!list && <p className="soft">{t("Loading…")}</p>}
      {list && list.length === 0 && (
        <Empty title={t("No packages yet")} text={t("Add the folder that holds a package: one with scripts\\Install.ps1 and scripts\\Uninstall.ps1 inside.")} />
      )}
      {list && list.length > 0 && (
        <ul className="mods">
          {list.map((p) => (
            <li key={p.id} className="mod loose" style={{ display: "block", padding: "14px 16px" }}>
              <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
                <b style={{ fontSize: 16 }}>{p.name}</b>
                {p.version && <span style={{ opacity: 0.75 }}>v{p.version}</span>}
                <span
                  style={{
                    padding: "2px 8px",
                    borderRadius: 999,
                    fontSize: 12,
                    background: p.installed ? "rgba(75,232,168,.18)" : "rgba(255,255,255,.08)",
                    color: p.installed ? "#4be8a8" : "inherit",
                  }}
                >
                  {p.installed ? t("Installed") : t("Not installed")}
                </span>
                {p.env !== null && (
                  <span style={{ fontSize: 12, opacity: 0.7 }}>{t("Tequila key LARP_MOD_TITLE_SIZE = {value}", { value: p.env })}</span>
                )}
              </div>
              <div className="soft" style={{ fontSize: 12, marginTop: 4, wordBreak: "break-all" }}>
                {p.dir}
              </div>
              <div className="soft" style={{ fontSize: 12 }}>
                {t("Runner: {path}", { path: p.runner || t("not set") })} · {t("Game: {path}", { path: p.game || t("not set") })}
              </div>
              <div className="soft" style={{ fontSize: 12 }}>
                {t("Script: {name}", { name: base(p.installScript) })} · SHA-256 {p.installSha256.slice(0, 16)}…
              </div>
              <div style={{ display: "flex", gap: 8, marginTop: 10, flexWrap: "wrap" }}>
                {p.installed ? (
                  <Button kind="danger" icon={<Trash2 size={15} />} busy={busy === p.id} onClick={() => setConfirm({ pkg: p, action: "uninstall" })}>
                    {t("Uninstall")}
                  </Button>
                ) : (
                  <Button kind="main" icon={<Play size={15} />} busy={busy === p.id} onClick={() => setConfirm({ pkg: p, action: "install" })}>
                    {t("Install")}
                  </Button>
                )}
                <Button kind="plain" icon={<Stethoscope size={15} />} disabled={busy === p.id} onClick={() => void run(p, "status")}>
                  {t("Check status")}
                </Button>
                <Button kind="quiet" onClick={() => void removeRoot(p)}>
                  {t("Forget this folder")}
                </Button>
              </div>
            </li>
          ))}
        </ul>
      )}
      {confirm && (
        <Modal
          title={confirm.action === "install" ? t("Install {name}", { name: confirm.pkg.name }) : t("Uninstall {name}", { name: confirm.pkg.name })}
          onClose={() => setConfirm(null)}
          foot={
            <>
              <Button kind="plain" onClick={() => setConfirm(null)}>
                {t("Cancel")}
              </Button>
              <Button kind={confirm.action === "install" ? "main" : "danger"} onClick={() => void run(confirm.pkg, confirm.action)}>
                {confirm.action === "install" ? t("Run installer") : t("Run uninstaller")}
              </Button>
            </>
          }
        >
          <p>{t("This runs the package's own PowerShell script. It rebuilds files in the game folder and may take minutes. Close the game and its launcher first.")}</p>
          <p className="soft" style={{ wordBreak: "break-all", fontSize: 12 }}>
            {confirm.action === "install" ? confirm.pkg.installScript : confirm.pkg.uninstallScript}
          </p>
          <p className="soft" style={{ fontSize: 12 }}>
            {t("Runner: {path}", { path: confirm.pkg.runner || t("not set") })}
            <br />
            {t("Game: {path}", { path: confirm.pkg.game || t("not set") })}
          </p>
          {confirm.action === "install" && (
            <p className="soft" style={{ fontSize: 12 }}>
              {t("Script: {name}", { name: base(confirm.pkg.installScript) })} · SHA-256 {confirm.pkg.installSha256.slice(0, 16)}…
            </p>
          )}
        </Modal>
      )}
      {result && (
        <Modal
          wide
          glass
          title={result.run.ok ? t("Done: {name}", { name: result.name }) : t("Failed: {name}", { name: result.name })}
          onClose={() => setResult(null)}
        >
          <p className="soft">{t("Exit code: {code}", { code: result.run.code })}</p>
          {aiNote && (aiNote.pre || aiNote.diag || aiNote.error) && (
            <div className="pkg-ai-note">
              <b>
                <Bot size={16} aria-hidden /> AI 辅助安装
              </b>
              {aiNote.error && <p className="warn-text">{aiNote.error}</p>}
              {aiNote.pre && (
                <>
                  <small>安装前预检</small>
                  <pre>{aiNote.pre}</pre>
                </>
              )}
              {aiNote.diag && (
                <>
                  <small>安装后诊断与建议</small>
                  <pre>{aiNote.diag}</pre>
                </>
              )}
            </div>
          )}
          <pre style={{ whiteSpace: "pre-wrap", maxHeight: "45vh", overflow: "auto", fontSize: 12, lineHeight: 1.5 }}>{result.run.output || t("No output.")}</pre>
        </Modal>
      )}
    </section>
  );
}
