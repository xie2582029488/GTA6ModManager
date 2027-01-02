import { useEffect, useState } from "react";
import { Check, Copy, FolderOpen, Pause, Play, RotateCcw, ShieldAlert, ShieldCheck, ShieldQuestion, X } from "lucide-react";
import { ago, api, size, type Item } from "../api";
import { Art, Button, Empty, Head, Tabs, useStore } from "../ui";
import { t, en, tr } from "../i18n";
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

function Row({ i }: { i: Item }) {
  const s = useStore();
  const [copied, setCopied] = useState(false);
  const act = (a: "start" | "pause" | "cancel") => void s.attempt(() => api.downloadAction(i.id, a));
  const pct = i.size ? Math.min(100, (i.received / i.size) * 100) : 0;
  const done = i.state === "done";
  const blocked = /^Windows (Security|would not let Palm save)/.test(i.error ?? "");
  const here = s.installed.some((m) => m.record.info.uid === i.info.uid && m.record.version === i.version);
  const dangerous = i.hashCheck === "mismatch" || i.scan === "threat" || i.virustotal?.state === "suspect";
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
                    <ShieldAlert size={13} /> 哈希不一致：文件可能被篡改，请勿安装并删除重下
                  </span>
                )}
                {i.scan === "clean" && (
                  <span className="verify-badge ok">
                    <ShieldCheck size={13} /> Windows Defender：未发现威胁
                  </span>
                )}
                {i.scan === "threat" && (
                  <span className="verify-badge bad">
                    <ShieldAlert size={13} /> Windows Defender 发现威胁{i.threat ? `：${i.threat}` : ""}，请勿安装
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
          // Installing again brings the window where the user can allow the file.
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
              kind={here ? "plain" : "main"}
              disabled={dangerous || !!s.jobs[i.info.uid] || !s.boot.runner}
              title={dangerous ? "校验发现风险，已禁止安装" : undefined}
              onClick={() => s.install({ key: i.info.uid, name: i.info.name, from: { download: i.id } })}>
              {dangerous ? "已拦截（危险文件）" : here ? t("Reinstall") : t("Install")}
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
  const each = (list: Item[], a: "start" | "pause") => void s.attempt(() => Promise.all(list.map((i) => api.downloadAction(i.id, a))));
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
        {done.length > 0 && <Button onClick={() => void s.attempt(() => api.downloadAction("", "clear"))}>{t("Clear finished")}</Button>}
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
      <p className="soft dl-assure">
        <ShieldCheck size={14} aria-hidden /> 下载稳定性已开启：暂停、关闭程序或网络中断后，继续下载会从已下载的字节自动断点续传；GitHub 文件会同时探测直连与各镜像的真实速度并自动选择最快线路；大文件支持多连接并行分段下载，校验通过后才会保留文件。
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
              <Row key={i.id} i={i} />
            ))}
          </ul>
        </section>
      ))}
    </>
  );
}