import { useEffect, useState } from "react";
import { Check, Copy, Download, FolderOpen, ListChecks, Pause, Play, RotateCcw, ShieldAlert, ShieldCheck, ShieldQuestion, Trash2, X } from "lucide-react";
import { ago, api, size, type Item } from "../api";
import { Art, Button, Empty, Head, Modal, Tabs, useStore } from "../ui";
import { t, en, tr, tn } from "../i18n";
import { named } from "../modtext";

/** Speeds the user may cap downloads at, in KB/s. 0: no limit. */
const LIMITS: [kbps: number, name: string][] = [
  [0, en("No speed limit")],
  [500, en("500 KB/s")],
  [1024, en("1 MB/s")],
  [2048, en("2 MB/s")],
  [5120, en("5 MB/s")],
  [10240, en("10 MB/s")],
];

function left(i: Item) {
  if (!i.speed || !i.size) return "";
  const s = Math.ceil((i.size - i.received) / i.speed);
  return s < 60 ? `, ${t("{n} s left", { n: s })}` : `, ${t("{n} min left", { n: Math.ceil(s / 60) })}`;
}

/** Security checks found something: the user may still install after the risk warning. */
const flagged = (i: Item) => i.hashCheck === "mismatch" || i.scan === "threat" || i.virustotal?.state === "suspect";

function riskReasons(i: Item): string[] {
  const out: string[] = [];
  if (i.hashCheck === "mismatch") out.push(t("SHA-256 does not match the published checksum; the file may have been tampered with."));
  if (i.scan === "threat") out.push(i.threat ? t("Windows Defender detected: {threat}", { threat: i.threat }) : t("Windows Defender detected a threat."));
  if (i.virustotal?.state === "suspect") out.push(t("VirusTotal: {n} engines flagged this file", { n: i.virustotal.malicious + i.virustotal.suspicious }));
  return out;
}

/** Shown before installing a flagged download: explains the risk and lets the user continue or cancel. */
function RiskDialog({ items, onCancel, onConfirm }: { items: Item[]; onCancel: () => void; onConfirm: () => void }) {
  return (
    <Modal
      wide
      title={t("Install flagged files anyway?")}
      onClose={onCancel}
      foot={
        <>
          <Button onClick={onCancel}>{t("Cancel")}</Button>
          <Button kind="danger" data-focus onClick={onConfirm}>
            {t("Install anyway")}
          </Button>
        </>
      }
    >
      <p>
        <b>{t("Security checks flagged these downloads:")}</b>
      </p>
      <ul className="paths">
        {items.map((i) => (
          <li key={i.id}>
            <b>
              {named(i.info)} {i.version ?? ""}
            </b>
            <ul>
              {riskReasons(i).map((r) => (
                <li key={r} className="bad-text">
                  {r}
                </li>
              ))}
            </ul>
          </li>
        ))}
      </ul>
      <p className="bad-text">
        <b>{t("Installing flagged files can harm your PC: they may steal passwords, delete files or take over your computer. Only continue if you trust the file and understand the risk.")}</b>
      </p>
      <p className="soft">{t("GTA6 Mod Manager will still ask again if Windows Security blocks the file while installing.")}</p>
    </Modal>
  );
}

function Row({ i, pick, selected, onPick, onInstall }: { i: Item; pick: boolean; selected: boolean; onPick: (id: string) => void; onInstall: (i: Item) => void }) {
  const s = useStore();
  const [copied, setCopied] = useState(false);
  const act = (a: "start" | "pause" | "cancel") => void s.attempt(() => api.downloadAction(i.id, a));
  const pct = i.size ? Math.min(100, (i.received / i.size) * 100) : 0;
  const done = i.state === "done";
  const blocked = /^Windows (Security|would not let Palm save)/.test(i.error ?? "");
  const here = s.installed.some((m) => m.record.info.uid === i.info.uid && m.record.version === i.version);
  const dangerous = flagged(i);
  // Finished files are checked once by themselves: SHA-256 is already kept by the backend; this asks
  // for the Windows Defender scan (and the optional VirusTotal hash lookup).
  useEffect(() => {
    if (i.state === "done" && !i.scan) {
      void api.downloadVerify(i.id).catch(() => {});
    }
  }, [i.id, i.state, i.scan]);
  const copyHash = () => {
    const hash = i.actualSha256 ?? "";
    if (!hash) return;
    navigator.clipboard?.writeText(hash).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    }).catch(() => s.toast("复制失败，请手动选择哈希值", true));
  };
  const recheck = () => void s.attempt(async () => {
    await api.downloadVerify(i.id);
  }, "已重新校验");
  const status = {
    queued: t("Waiting for its turn"),
    active: `${t("{got} of {all}", { got: size(i.received), all: i.size ? size(i.size) : t("unknown size") })}, ${size(i.speed)}/s${left(i)}`,
    paused: t("Paused at {got} of {all}", { got: size(i.received), all: size(i.size) }),
    done: `${size(i.size)}, ${ago(i.added)}${i.sha256 ? `, ${t("checksum matched")}` : ""}`,
    failed: i.error ? tr(i.error) : t("Failed"),
  }[i.state];
  return (
    <li className="mod">
      <div className="line">
        {pick && <input type="checkbox" className="pick" checked={selected} onChange={() => onPick(i.id)} aria-label={t("Select {name}", { name: named(i.info) })} />}
        <Art mod={i.info} size="row" />
        <div className="who">
          <b>
            {named(i.info)} {i.version}
          </b>
          <small className="path">{i.file}</small>
          {!done && i.state !== "failed" && <progress max={100} value={pct} aria-label={t("{name} download", { name: named(i.info) })} />}
          <small className={i.state === "failed" ? "bad-text" : ""}>{status}</small>
          {done && (
            <div className="verify-box">
              <div className="verify-hash">
                <span>SHA-256</span>
                {i.actualSha256 ? (
                  <>
                    <code title={i.actualSha256}>{i.actualSha256}</code>
                    <button type="button" className="verify-copy" title="复制 SHA-256" aria-label="复制 SHA-256" onClick={copyHash}>
                      {copied ? <Check size={13} /> : <Copy size={13} />}
                    </button>
                  </>
                ) : (
                  <small>正在计算哈希…</small>
                )}
              </div>
              <div className="verify-badges">
                {i.hashCheck === "match" && (
                  <span className="verify-badge ok">
                    <ShieldCheck size={13} /> 哈希一致：与发布方公布的 SHA-256 匹配
                  </span>
                )}
                {i.hashCheck === "unpublished" && (
                  <span className="verify-badge warn">
                    <ShieldQuestion size={13} /> 发布方未公布 SHA-256，已记录实际哈希供核对
                  </span>
                )}
                {i.hashCheck === "mismatch" && (
                  <span className="verify-badge bad">
                    <ShieldAlert size={13} /> 哈希不一致：文件可能被篡改，已拦截（确认风险后仍可安装）
                  </span>
                )}
                {i.scan === "clean" && (
                  <span className="verify-badge ok">
                    <ShieldCheck size={13} /> Windows Defender：未发现威胁
                  </span>
                )}
                {i.scan === "threat" && (
                  <span className="verify-badge bad">
                    <ShieldAlert size={13} /> Windows Defender 发现威胁{i.threat ? `：${i.threat}` : ""}，已拦截（确认风险后仍可安装）
                  </span>
                )}
                {i.scan === "unavailable" && (
                  <span className="verify-badge warn">
                    <ShieldQuestion size={13} /> Windows Defender 未启用或未返回结果，建议开启后再安装
                  </span>
                )}
                {!i.scan && i.hashCheck && <span className="verify-badge pending">正在用 Windows Defender 扫描…</span>}
                {i.virustotal &&
                  (i.virustotal.state === "clean" || i.virustotal.state === "suspect" ? (
                    <span className={`verify-badge ${i.virustotal.state === "clean" ? "ok" : "bad"}`}>
                      {i.virustotal.state === "clean" ? <ShieldCheck size={13} /> : <ShieldAlert size={13} />}
                      VirusTotal：{i.virustotal.malicious + i.virustotal.suspicious} / {i.virustotal.total} 家引擎报毒
                    </span>
                  ) : (
                    <span className="verify-badge warn">
                      <ShieldQuestion size={13} /> {i.virustotal.message ?? "VirusTotal 暂无结果"}
                    </span>
                  ))}
                {i.hashCheck && (
                  <button type="button" className="verify-redo" onClick={recheck}>
                    重新校验
                  </button>
                )}
              </div>
            </div>
          )}
        </div>
        {i.state === "active" && (
          <Button icon={<Pause size={15} />} onClick={() => act("pause")}>
            {t("Pause")}
          </Button>
        )}
        {i.state === "paused" && (
          <Button icon={<Play size={15} />} onClick={() => act("start")}>
            {t("Resume")}
          </Button>
        )}
        {i.state === "failed" && blocked && (
          // Retrying after allowing it in Windows opens the window where the user can let the file through.
          <Button onClick={() => void s.attempt(() => api.openProtectionHistory())}>{t("Open Protection history")}</Button>
        )}
        {i.state === "failed" && !blocked && (
          <Button kind="quiet" onClick={() => s.report({ category: "download", title: t("{name} could not be downloaded", { name: named(i.info) }), error: i.error ?? "" })}>
            {t("Report this problem")}
          </Button>
        )}
        {i.state === "failed" && (
          <Button icon={<RotateCcw size={15} />} onClick={() => act("start")}>
            {t("Retry")}
          </Button>
        )}
        {done && (
          <>
            <Button
              kind={here ? "plain" : dangerous ? "danger" : "main"}
              disabled={!!s.jobs[i.info.uid] || !s.boot.runner}
              title={dangerous ? t("Flagged by security checks. You can still install it after confirming the risk.") : undefined}
              onClick={() => onInstall(i)}>
              {dangerous ? t("Install anyway") : here ? t("Reinstall") : t("Install")}
            </Button>
            <Button icon={<FolderOpen size={15} />} onClick={() => void s.attempt(() => api.reveal(i.path))}>
              {t("Show file")}
            </Button>
          </>
        )}
        <button
          type="button"
          className="icon"
          aria-label={done ? t("Remove from list: {name}", { name: named(i.info) }) : t("Cancel: {name}", { name: named(i.info) })}
          title={done ? t("Remove from list. The file stays.") : t("Cancel and delete what was downloaded")}
          onClick={() => act("cancel")}
        >
          <X size={17} />
        </button>
      </div>
    </li>
  );
}

export function Downloads() {
  const s = useStore();
  const view = s.views.downloads ?? "all";
  const parts: [id: string, name: string, list: Item[]][] = [
    ["active", t("In progress"), s.items.filter((i) => i.state !== "done" && i.state !== "failed")],
    ["failed", t("Failed"), s.items.filter((i) => i.state === "failed")],
    ["done", t("Finished"), s.items.filter((i) => i.state === "done")],
  ];
  const [active, failed, done] = parts.map((p) => p[2]);
  const going = active.filter((i) => i.state !== "paused");
  const paused = active.filter((i) => i.state === "paused");
  const shown = parts.filter(([id, , list]) => list.length && (view === "all" || view === id));
  const visible = shown.flatMap(([, , list]) => list);
  const each = (list: Item[], a: "start" | "pause") => void s.attempt(() => Promise.all(list.map((i) => api.downloadAction(i.id, a))));

  /** Multi-select for batch clearing or deleting. */
  const [pick, setPick] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const [risk, setRisk] = useState<{ flagged: Item[]; rest?: Item[] } | null>(null);
  const [clearAsk, setClearAsk] = useState(false);
  const [deleteAsk, setDeleteAsk] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    setSelected((was) => {
      const live = new Set(s.items.map((i) => i.id));
      const next = new Set([...was].filter((id) => live.has(id)));
      return next.size === was.size ? was : next;
    });
  }, [s.items]);
  const toggle = (id: string) =>
    setSelected((was) => {
      const next = new Set(was);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  const allPicked = visible.length > 0 && visible.every((i) => selected.has(i.id));
  const toggleAll = () => setSelected(allPicked ? new Set() : new Set(visible.map((i) => i.id)));

  /** One-click install covers finished downloads that are not already installed at this version. */
  const doneReady = done.filter((i) => !s.installed.some((m) => m.record.info.uid === i.info.uid && m.record.version === i.version));
  const installOne = (i: Item, allowThreat = false) =>
    s.install({ key: i.info.uid, name: i.info.name, from: { download: i.id }, allowThreat });
  const installList = async (list: Item[]) => {
    for (const i of list) {
      if (s.jobs[i.info.uid]) continue;
      await s.installWait({ key: i.info.uid, name: i.info.name, from: { download: i.id }, allowThreat: flagged(i) });
    }
  };
  const askInstall = (i: Item) => {
    if (!s.boot.runner) {
      s.toast(t("Set up a runner first, so Palm knows where to install mods."), true);
      return;
    }
    if (flagged(i)) setRisk({ flagged: [i] });
    else installOne(i);
  };
  const askInstallAll = () => {
    if (!doneReady.length) return;
    const risky = doneReady.filter(flagged);
    if (risky.length) setRisk({ flagged: risky, rest: doneReady.filter((i) => !flagged(i)) });
    else void installList(doneReady);
  };
  const confirmRisk = () => {
    const ask = risk;
    setRisk(null);
    if (ask) void installList([...ask.flagged, ...(ask.rest ?? [])]);
  };

  const clearDone = (deleteFiles: boolean) =>
    void s.attempt(async () => {
      await api.downloadAction("", deleteFiles ? "clear-files" : "clear");
      setClearAsk(false);
      setSelected(new Set());
    }, deleteFiles ? t("Finished downloads and their files deleted") : t("Finished records cleared. Files kept."));

  const removeSelected = (deleteFiles: boolean) => {
    setBusy(true);
    void s.attempt(async () => {
      for (const id of selected) await api.downloadAction(id, deleteFiles ? "remove-files" : "remove");
      setSelected(new Set());
      setDeleteAsk(false);
    }, deleteFiles ? t("Selected files deleted") : t("Selected records cleared")).finally(() => setBusy(false));
  };

  return (
    <>
      <Head title={t("Downloads")}>
        {going.length > 1 && (
          <Button icon={<Pause size={15} />} onClick={() => each(going, "pause")}>
            {t("Pause all")}
          </Button>
        )}
        {paused.length > 1 && (
          <Button icon={<Play size={15} />} onClick={() => each(paused, "start")}>
            {t("Resume all")}
          </Button>
        )}
        {failed.length > 1 && (
          <Button icon={<RotateCcw size={15} />} onClick={() => each(failed, "start")}>
            {t("Retry all")}
          </Button>
        )}
        {done.length > 0 && (
          <Button kind="main" icon={<Download size={15} />} disabled={!doneReady.length || !s.boot.runner} title={doneReady.length ? t("Install all finished downloads one by one") : t("Every finished download is already installed")} onClick={askInstallAll}>
            {t("Install all")}
          </Button>
        )}
        {done.length > 0 && <Button onClick={() => setClearAsk(true)}>{t("Clear finished")}</Button>}
        {s.items.length > 0 && (
          <Button
            icon={<ListChecks size={15} />}
            aria-pressed={pick}
            onClick={() => {
              setPick(!pick);
              setSelected(new Set());
            }}
          >
            {pick ? t("Done") : t("Multi-select")}
          </Button>
        )}
        <Button icon={<FolderOpen size={16} />} onClick={() => void s.attempt(() => api.reveal(s.boot.settings.downloadDir))}>
          {t("Open folder")}
        </Button>
        <select
          value={String(s.boot.settings.downloadLimitKbps ?? 0)}
          aria-label={t("Download speed limit")}
          title={t("Download speed limit")}
          onChange={(e) => void s.attempt(async () => s.setBoot(await api.saveSettings({ ...s.boot.settings, downloadLimitKbps: Number(e.target.value) })))}
        >
          {LIMITS.map(([kbps, name]) => (
            <option key={kbps} value={kbps}>
              {t(name)}
            </option>
          ))}
        </select>
      </Head>
      <Tabs
        label={t("Show")}
        value={view}
        onChange={(v) => s.setView("downloads", v)}
        items={[["all", t("All"), s.items.length], ...parts.map(([id, name, list]) => [id, name, list.length] as [string, string, number])]}
      />
      {pick && (
        <div className="row sel-bar">
          <Button kind="quiet" onClick={toggleAll}>
            {allPicked ? t("Select none") : t("Select all")}
          </Button>
          <span className="soft">{t("{n} selected", { n: selected.size })}</span>
          <Button disabled={!selected.size || busy} onClick={() => removeSelected(false)}>
            {t("Clear records")}
          </Button>
          <Button kind="danger" icon={<Trash2 size={15} />} disabled={!selected.size || busy} onClick={() => setDeleteAsk(true)}>
            {t("Delete files")}
          </Button>
        </div>
      )}
      <p className="soft dl-assure">
        <ShieldCheck size={14} aria-hidden /> 下载完成后不会自动安装：所有模组统一留在本页，由你手动点击「安装」或「一键安装」；暂停、关闭程序或网络中断后，继续下载会从已下载的字节自动断点续传；GitHub 文件会同时探测直连与各镜像的真实速度并自动选择最快线路；大文件支持多连接并行分段下载，校验通过后才会保留文件。
      </p>
      {!s.items.length ? (
        <Empty title={t("No downloads")} text={t("Anything Palm downloads shows up here.")}>
          <Button kind="main" onClick={() => s.go("discover")}>
            {t("Discover mods")}
          </Button>
        </Empty>
      ) : (
        !shown.length && <Empty title={t("Nothing here")} text={t("No download is in this state.")} />
      )}
      {shown.map(([id, name, list]) => (
        <section key={id}>
          {view === "all" && <h2>{name}</h2>}
          <ul className="mods">
            {list.map((i) => (
              <Row key={i.id} i={i} pick={pick} selected={selected.has(i.id)} onPick={toggle} onInstall={askInstall} />
            ))}
          </ul>
        </section>
      ))}
      {risk && <RiskDialog items={risk.flagged} onCancel={() => setRisk(null)} onConfirm={confirmRisk} />}
      {clearAsk && (
        <Modal
          title={t("Clear finished downloads?")}
          onClose={() => setClearAsk(false)}
          foot={
            <>
              <Button onClick={() => setClearAsk(false)}>{t("Cancel")}</Button>
              <Button onClick={() => clearDone(false)}>{t("Clear records only")}</Button>
              <Button kind="danger" icon={<Trash2 size={15} />} onClick={() => clearDone(true)}>
                {t("Delete files")}
              </Button>
            </>
          }
        >
          <p>{t("Choose what to do with the finished downloads. Clearing records keeps the mod files on disk; deleting files removes them completely.")}</p>
          <p className="soft">{t("This affects {n} finished downloads.", { n: done.length })}</p>
        </Modal>
      )}
      {deleteAsk && (
        <Modal
          title={t("Delete selected files?")}
          onClose={() => setDeleteAsk(false)}
          locked={busy}
          foot={
            <>
              <Button disabled={busy} onClick={() => setDeleteAsk(false)}>
                {t("Cancel")}
              </Button>
              <Button kind="danger" busy={busy} disabled={busy} onClick={() => removeSelected(true)}>
                {t("Delete files")}
              </Button>
            </>
          }
        >
          <p>{t("The selected downloads and their mod files will be deleted from disk. This cannot be undone.")}</p>
          <p className="soft">{tn(selected.size, "1 download selected.", "{n} downloads selected.")}</p>
        </Modal>
      )}
    </>
  );
}
