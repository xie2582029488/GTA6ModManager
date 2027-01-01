import { useCallback, useEffect, useState } from "react";
import { ArrowRight, CheckCircle2, CircleAlert, FolderOpen, RefreshCw, ShieldCheck, Wrench } from "lucide-react";
import { api, pickFolder, pickLauncher, type LoadGraph, type Preflight as Data } from "./api";
import { t, tr } from "./i18n";
import { Button, Modal, useStore } from "./ui";

type Row = {
  id: string;
  name: string;
  ok: boolean;
  detail: string;
  /** Made good without asking the user anything; part of "一键修复". */
  auto?: () => Promise<unknown>;
  /** Needs an answer from the user (a folder, a download); shown as its own button. */
  manual?: { label: string; run: () => Promise<unknown> | void };
};

/** "启动前体检": every check has to be green before the game starts; "一键修复" fixes what can be fixed. */
export function Preflight({ autoStart, onClose }: { autoStart: boolean; onClose: () => void }) {
  const s = useStore();
  const [pre, setPre] = useState<Data | null>(null);
  const [graph, setGraph] = useState<LoadGraph | null>(null);
  const [busy, setBusy] = useState("");
  const [failed, setFailed] = useState("");

  const run = useCallback(async () => {
    const [p, g] = await Promise.all([api.preflight(), api.loadOrder().catch(() => null)]);
    setPre(p);
    setGraph(g);
  }, []);
  useEffect(() => {
    void run().catch((e) => setFailed(String(e)));
  }, [run, s.tick]);

  const again = async () => {
    await s.attempt(async () => {
      await s.reload();
      await run();
    });
  };

  const chooseGame = async () => {
    const p = await pickFolder(t("Choose the folder that holds the game"));
    if (!p) return;
    await s.attempt(async () => {
      s.setBoot(await api.saveSettings({ ...s.boot.settings, gameDir: p }));
      await run();
    });
  };
  const chooseLauncher = async () => {
    const p = await pickLauncher();
    if (!p) return;
    await s.attempt(async () => {
      s.setBoot(await api.saveSettings({ ...s.boot.settings, launcherExe: p }));
      await run();
    });
  };

  const rows: Row[] = [];
  if (pre) {
    // 1. Game folder and its files.
    const folderOk = pre.gameConfigured && !pre.gameProblem;
    rows.push({
      id: "folder",
      name: t("Game folder"),
      ok: folderOk,
      detail: !pre.gameConfigured
        ? t("No game folder is set yet.")
        : pre.gameProblem
          ? tr(pre.gameProblem)
          : t("{path}{build}", { path: pre.gameDir ?? "", build: pre.gameBuild ? ` · ${t("build {v}", { v: pre.gameBuild })}` : "" }),
      manual: folderOk ? undefined : { label: t("Choose folder"), run: chooseGame },
    });
    rows.push({
      id: "files",
      name: t("Game files"),
      ok: pre.gameOk && pre.gameRpfs > 0,
      detail: t("{exe}, {n} RPF archives", { exe: pre.gameExe ? t("main program found") : t("main program missing"), n: pre.gameRpfs }),
      manual: folderOk && !(pre.gameOk && pre.gameRpfs > 0) ? { label: t("Check again"), run: run } : undefined,
    });
    // 2. System runtimes the game needs.
    const missingRt = pre.runtimes.filter((r) => !r.ok);
    rows.push({
      id: "runtime",
      name: t("System runtimes"),
      ok: missingRt.length === 0,
      detail: missingRt.length
        ? t("Missing: {files}", { files: missingRt.map((r) => r.file).join(", ") })
        : t("Visual C++ and DirectX 12 are in place."),
      manual: missingRt.length ? { label: t("Check again"), run: run } : undefined,
    });
    // 3. Script hooks (VISE / ViceHook) that the installed mods need.
    const neededHooks = pre.hooks.filter((h) => h.needed);
    const broken = neededHooks.filter((h) => !(h.present && (h.enabled || h.fixed || (h.id === "vicehook" && h.viaVise))));
    const missingHooks = broken.filter((h) => !h.present || (h.id === "vicehook" && h.viaVise));
    const offHooks = broken.filter((h) => h.present && !h.enabled && !h.fixed && !(h.id === "vicehook" && h.viaVise));
    rows.push({
      id: "hooks",
      name: t("Script hooks"),
      ok: broken.length === 0,
      detail: broken.length
        ? t("Not ready: {list}", { list: broken.map((h) => `${h.name}${h.present ? ` (${t("switched off")})` : ` (${t("not installed")})`}`).join("、") })
        : neededHooks.length
          ? t("Needed hooks are on: {list}", { list: neededHooks.map((h) => h.name).join("、") })
          : t("No installed mod needs a hook right now."),
      auto:
        offHooks.length > 0
          ? async () => {
              for (const h of offHooks) {
                if (h.id === "vise") await api.toggleVise(true);
                else if (h.record) await api.setEnabled(h.record, true);
                else {
                  const file = h.files.find((p) => /\.(off|disabled)$/i.test(p) || /[\\/]\.disabled[\\/]/i.test(p));
                  if (file) await api.toggleFile(file, true);
                }
              }
            }
          : undefined,
      manual: missingHooks.length
        ? {
            label: t("Open loaders"),
            run: () => {
              onClose();
              s.go("installed", "loaders");
            },
          }
        : undefined,
    });
    // 4. Load order and dependencies (from the Load order tool's graph).
    if (graph) {
      const issues: string[] = [];
      if (graph.cycles.length) issues.push(t("Dependency loop: {list}", { list: graph.cycles.map((c) => c.join(" → ")).join("；") }));
      for (const [who, what] of graph.missing) issues.push(t("{mod} needs {need}, which is not installed", { mod: who, need: what }));
      for (const [who, what] of graph.disabledDeps) issues.push(t("{mod} needs {need}, which is switched off", { mod: who, need: what }));
      rows.push({
        id: "order",
        name: t("Load order and dependencies"),
        ok: issues.length === 0,
        detail: issues.length ? issues.slice(0, 3).join("；") + (issues.length > 3 ? " …" : "") : t("{n} mods in a sound order.", { n: graph.nodes.length }),
        auto:
          graph.cycles.length || graph.disabledDeps.length
            ? async () => {
                await api.loadOrderFix();
              }
            : graph.nodes.length
              ? async () => {
                  await api.loadOrderAuto();
                }
              : undefined,
        manual: graph.missing.length
          ? {
              label: t("Find the missing mods"),
              run: () => {
                onClose();
                s.go("discover");
              },
            }
          : undefined,
      });
    }
    // 5. Launcher and runner version.
    const r = pre.runner;
    const l = pre.launcher;
    const versionKnown = !!(r && r.version);
    const launcherOk = !!r && !!l && !r.test && !pre.runnerError;
    rows.push({
      id: "launcher",
      name: t("Launcher version"),
      ok: launcherOk,
      detail: pre.runnerError
        ? tr(pre.runnerError)
        : !r
          ? t("No runner is set up yet.")
          : r.test
            ? t("{name} {v} is a test build. Switch to the stable version in Runners.", { name: r.name, v: r.version ?? "" })
            : !l
              ? t("{name} {v}: no launcher was found. Choose the launcher you start the game with.", { name: r.name, v: r.version ?? "" })
              : t("{name} {v} · launcher: {launcher}", { name: r.name, v: versionKnown ? (r.version ?? "") : t("version unknown"), launcher: l.name ?? "" }),
      manual: !r
        ? {
            label: t("Open runners"),
            run: () => {
              onClose();
              s.go("runners");
            },
          }
        : r && !l
          ? { label: t("Choose launcher"), run: chooseLauncher }
          : r.test
            ? {
                label: t("Open runners"),
                run: () => {
                  onClose();
                  s.go("runners");
                },
              }
            : undefined,
    });
  }

  const allOk = rows.length > 0 && rows.every((r) => r.ok);
  const canFix = rows.some((r) => !r.ok && r.auto);

  const fixAll = async () => {
    setBusy("all");
    await s.attempt(async () => {
      for (const r of rows) {
        if (!r.ok && r.auto) await r.auto();
      }
      await s.reload();
      await run();
    });
    setBusy("");
  };

  const fixOne = async (r: Row) => {
    setBusy(r.id);
    await s.attempt(async () => {
      if (r.auto) await r.auto();
      else if (r.manual) await r.manual.run();
      await s.reload();
      await run();
    });
    setBusy("");
  };

  const start = () => {
    onClose();
    s.playGame(true);
  };

  return (
    <Modal
      title={t("Startup check")}
      onClose={onClose}
      wide
      glass
      foot={
        <>
          <Button icon={<RefreshCw size={15} />} busy={busy === "again"} disabled={!!busy || !pre} onClick={() => void again()}>
            {t("Check again")}
          </Button>
          {canFix && (
            <Button kind="fix" icon={<Wrench size={15} />} busy={busy === "all"} disabled={!!busy} onClick={() => void fixAll()}>
              {t("Fix all")}
            </Button>
          )}
          {autoStart ? (
            <>
              <Button disabled={!!busy} onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button kind="main" icon={<ShieldCheck size={15} />} disabled={!allOk || !!busy} onClick={start} title={allOk ? undefined : t("Every check has to be green first.")}>
                {t("Start game")}
              </Button>
            </>
          ) : (
            <Button kind="main" onClick={onClose}>
              {t("Close")}
            </Button>
          )}
        </>
      }
    >
      <p className="soft">
        {allOk ? t("All checks are green. The game can start.") : t("Some checks are not green yet. Fix what can be fixed, then start the game.")}
        {!autoStart && allOk ? ` ${t("Everything is ready.")}` : ""}
      </p>
      {failed && <p className="bad-text">{tr(failed)}</p>}
      {!pre ? (
        <p className="soft">{t("Running the checks…")}</p>
      ) : (
        <ul className="preflight">
          {rows.map((r) => (
            <li key={r.id} className={r.ok ? "ok" : "bad"}>
              <span className="pf-dot">{r.ok ? <CheckCircle2 size={18} /> : <CircleAlert size={18} />}</span>
              <div className="pf-what">
                <b>
                  {r.name} <small className={r.ok ? "pf-tag ok" : "pf-tag bad"}>{r.ok ? t("Green") : t("Needs a look")}</small>
                </b>
                <small>{r.detail}</small>
              </div>
              <div className="row">
                {!r.ok && r.manual && (
                  <Button busy={busy === r.id} disabled={!!busy} icon={r.id === "folder" || r.id === "launcher" ? <FolderOpen size={14} /> : <ArrowRight size={14} />} onClick={() => void fixOne(r)}>
                    {r.manual.label}
                  </Button>
                )}
                {!r.ok && r.auto && (
                  <Button kind="fix" busy={busy === r.id} disabled={!!busy} icon={<Wrench size={14} />} onClick={() => void fixOne(r)}>
                    {t("Fix")}
                  </Button>
                )}
              </div>
            </li>
          ))}
        </ul>
      )}
    </Modal>
  );
}
