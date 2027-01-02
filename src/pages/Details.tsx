import { useEffect, useState } from "react";
import Markdown from "react-markdown";
import gfm from "remark-gfm";
import { ArrowLeft, ChevronLeft, ChevronRight, Copy, ExternalLink, Images, Languages } from "lucide-react";
import { ago, api, day, size, SOURCES, thumb, type ModInfo, type Release, type Report } from "../api";
import { byFeatured } from "./Discover";
import { ModUse } from "./Keys";
import { useLiveText } from "../live";
import { said } from "../modtext";
import { t, tr } from "../i18n";
import { EngineMenu } from "../EngineMenu";
import { healthName, healthOf } from "../health";
import { rates, useCommunityHealth } from "./CommunityHealth";
import { Art, Button, Category, Empty, Fav, StarIt, Findings, Get, Link, Lists, ModCard, Modal, Tabs, useStore, verdictLook, verdictText, RunList } from "../ui";

const RAW: Record<string, (r: string) => string> = {
  github: (r) => `https://raw.githubusercontent.com/${r}/HEAD/`,
  codeberg: (r) => `https://codeberg.org/${r}/raw/HEAD/`,
  codefloe: (r) => `https://codefloe.com/${r}/raw/HEAD/`,
  gtahub: (r) => `https://git.gtahub.st/${r}/raw/HEAD/`,
  gitlab: (r) => `https://gitlab.com/${r}/-/raw/HEAD/`,
};
const absolute = (url: string | undefined, base: string) => {
  try {
    return new URL(url ?? "", base).href;
  } catch {
    return "";
  }
};

/** Text written by mod authors: no HTML, links open in the browser, pictures go through the cache. */
export function Text({ body, mod }: { body: string; mod: ModInfo }) {
  return (
    <div className="prose">
      <Markdown
        remarkPlugins={[gfm]}
        skipHtml
        components={{
          a: ({ href, children }) => {
            const url = absolute(href, `${mod.repoUrl}/blob/HEAD/`);
            return href?.startsWith("#") || !url.startsWith("https://") ? <span>{children}</span> : <Link url={url}>{children}</Link>;
          },
          img: ({ src, alt }) => {
            const url = absolute(typeof src === "string" ? src : "", RAW[mod.forge]?.(mod.repo) ?? "https://invalid/");
            return url ? <img src={thumb(url)} alt={alt ?? ""} loading="lazy" onError={(e) => (e.currentTarget.hidden = true)} /> : null;
          },
        }}
      >
        {body}
      </Markdown>
    </div>
  );
}

/** Text an author or a changelog wrote: translated live into Chinese when a translator answers, and
 *  in the author's own words while that is on its way or when none could do it. */
function LiveText({ body, mod }: { body: string; mod: ModInfo }) {
  const live = useLiveText(body);
  const [orig, setOrig] = useState(false);
  const [compare, setCompare] = useState(false);
  useEffect(() => {
    setOrig(false);
    setCompare(false);
  }, [body]);
  const on = live.state === "busy" || live.state === "done" || live.state === "failed";
  return (
    <>
      {on && (
        <div className="row live-row">
          {live.state === "busy" && <small className="soft">{t("Translating…")}</small>}
          {live.state === "done" && (
            <>
              <small className="soft">{t("Translated live by {engine}", { engine: live.engine || "—" })}</small>
              <Button kind="quiet" icon={<Languages size={15} />} onClick={() => { setOrig(!orig); setCompare(false); }}>
                {orig ? t("Show translation") : t("Show original")}
              </Button>
              <Button kind="quiet" icon={<Languages size={15} />} aria-pressed={compare} onClick={() => { setCompare(!compare); setOrig(false); }}>
                {compare ? "关闭原文对照" : "原文对照"}
              </Button>
            </>
          )}
          {live.state === "failed" && <small className="soft">{t("Live translation is not available right now. Showing the original.")}</small>}
        </div>
      )}
      {live.state === "done" && compare ? (
        <div className="live-compare">
          <div>
            <small>原文</small>
            <Text body={body} mod={mod} />
          </div>
          <div>
            <small>译文（{live.engine || "自动"}；可在 设置 → 翻译中心 里手工纠正）</small>
            <Text body={live.shown} mod={mod} />
          </div>
        </div>
      ) : (
        <Text body={live.state === "done" && !orig ? live.shown : body} mod={mod} />
      )}
    </>
  );
}

/** The mod's cover with the author's other pictures under it. Arrows and a 3.5 s timer turn the preview; each opens large. */
function Gallery({ mod }: { mod: ModInfo }) {
  const [shots, setShots] = useState<string[]>([]);
  const [at, setAt] = useState<number | null>(null);
  const [cur, setCur] = useState(0);
  useEffect(() => {
    let here = true;
    setShots([]);
    setAt(null);
    setCur(0);
    api.pictures(mod.uid).then((p) => here && setShots(p), () => {});
    return () => void (here = false);
  }, [mod.uid]);
  const n = shots.length;
  const go = (i: number) => setCur(n ? ((i % n) + n) % n : 0);
  useEffect(() => {
    if (n < 2 || at !== null) return;
    const timer = window.setInterval(() => setCur((c) => (c + 1) % n), 3500);
    return () => window.clearInterval(timer);
  }, [n, at, cur]);
  const label = (i: number) => t("Picture {n} of {total}", { n: i + 1, total: n });
  return (
    <div className="gallery">
      <div className="shot-stage">
        <button type="button" className={`shot-big${n ? " has-shot" : ""}`} disabled={!n} aria-label={t("View pictures of {name}", { name: mod.name })} onClick={() => setAt(cur)}>
          {n ? (
            <span className="shot-view">
              <img key={shots[cur]} src={thumb(shots[cur], 1200)} alt={label(cur)} />
            </span>
          ) : (
            <Art mod={mod} big />
          )}
        </button>
        {n > 1 && (
          <>
            <button type="button" className="shot-nav prev" aria-label={t("Previous picture")} title={t("Previous picture")} onClick={(e) => { e.stopPropagation(); go(cur - 1); }}>
              <ChevronLeft size={24} />
            </button>
            <button type="button" className="shot-nav next" aria-label={t("Next picture")} title={t("Next picture")} onClick={(e) => { e.stopPropagation(); go(cur + 1); }}>
              <ChevronRight size={24} />
            </button>
            <span className="shot-count" aria-live="polite">
              <Images size={14} /> {cur + 1} / {n}
            </span>
          </>
        )}
      </div>
      {n > 1 && (
        <div className="shots">
          {shots.map((u, i) => (
            <button key={u} type="button" className={i === cur ? "active" : ""} aria-label={label(i)} title={label(i)} onClick={() => setCur(i)}>
              <img src={thumb(u, 240)} alt="" loading="lazy" decoding="async" />
            </button>
          ))}
        </div>
      )}
      {at !== null && n > 0 && (
        <Modal title={mod.name} onClose={() => setAt(null)}>
          <Viewer shots={shots} at={at} go={setAt} label={label(at)} />
        </Modal>
      )}
    </div>
  );
}

function Viewer({ shots, at, go, label }: { shots: string[]; at: number; go: (i: number) => void; label: string }) {
  const n = shots.length;
  useEffect(() => {
    if (n < 2) return;
    const timer = window.setInterval(() => go((at + 1) % n), 3500);
    return () => window.clearInterval(timer);
  }, [at, n, go]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const step = e.key === "ArrowLeft" ? n - 1 : e.key === "ArrowRight" ? 1 : 0;
      if (!step || n < 2 || e.altKey || e.ctrlKey || e.shiftKey || e.metaKey) return;
      e.preventDefault();
      go((at + step) % n);
    };
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [at, n, go]);
  return (
    <div className="viewer">
      <div className="viewer-stage">
        <img key={shots[at]} src={thumb(shots[at])} alt={label} />
        {n > 1 && (
          <>
            <button type="button" className="viewer-nav prev" aria-label={t("Previous picture")} title={t("Previous picture")} onClick={() => go((at + n - 1) % n)}>
              <ChevronLeft size={24} />
            </button>
            <button type="button" className="viewer-nav next" aria-label={t("Next picture")} title={t("Next picture")} onClick={() => go((at + 1) % n)}>
              <ChevronRight size={24} />
            </button>
          </>
        )}
      </div>
      {n > 1 && (
        <div className="row">
          <small className="soft" aria-live="polite">
            <Images size={14} aria-hidden /> {t("{n} of {total}", { n: at + 1, total: n })}
          </small>
        </div>
      )}
    </div>
  );
}

/** `near` is the list the mod was opened from, in its order, for the arrows to the previous and next mod. */
export function Details({ uid, near, onBack }: { uid: string; near: string[] | null; onBack: () => void }) {
  const s = useStore();
  const set = s.boot.settings;
  const community = useCommunityHealth();
  const here = s.installed.find((i) => i.record.info.uid === uid);
  const listed = s.catalogue?.mods.find((m) => m.uid === uid);
  const mod = listed ?? here?.record.info;
  const vote = set.healthVotes?.[uid];
  const cstat = community?.mods?.[uid];
  const health = mod ? healthOf(mod, here, set.healthVotes, cstat) : null;
  const voteHealth = (v: string) =>
    void s.attempt(async () => {
      const votes = { ...(set.healthVotes ?? {}) };
      if (votes[uid] === v) delete votes[uid];
      else votes[uid] = v;
      s.setBoot(await api.saveSettings({ ...set, healthVotes: votes }));
    }, t("Saved on this PC"));
  const words = listed?.runners ?? here?.runners;
  const repo = mod?.repo;
  /** Its page lists versions, but only a person may download there. */
  const byHand = !repo && (["gta6mods", "gta6modscn", "sixmods", "gta6modsfr", "libertycity", "vicemods", "vreone"].includes(mod?.source ?? "") || (mod?.source ?? "").startsWith("custom-"));
  /** aVIary names the files itself when a repository holds several mods. */
  const listsFiles = !repo && mod?.source === "aviary";
  /** Its description is read from its page, like a README. */
  const told = !!repo || listsFiles || byHand;
  const [rels, setRels] = useState<Release[] | null>(null);
  const [relError, setRelError] = useState("");
  const [tag, setTag] = useState("");
  const [about, setAbout] = useState<string | null>(null);
  const [report, setReport] = useState<Report | null>(null);
  const [view, setView] = useState("about");

  useEffect(() => {
    if (!repo && !byHand && !listsFiles) return setRels([]);
    api
      .releases(uid)
      .then((r) => {
        setRels(r);
        setTag((r.find((x) => !x.prerelease && x.assets.some((a) => !a.unusable)) ?? r[0])?.tag ?? "");
      })
      .catch((e) => setRelError(String(e)));
    if (!told) return;
    api
      .readme(uid)
      .then(setAbout)
      .catch((e) => setAbout(t("Could not load the description: {why}", { why: tr(String(e)) })));
  }, [uid, repo, byHand, listsFiles, told]);
  useEffect(() => void api.precheck(uid).then(setReport, () => {}), [uid, s.tick]);
  const at = near?.indexOf(uid) ?? -1;
  const prev = at > 0 ? near![at - 1] : null;
  const next = at >= 0 && at < near!.length - 1 ? near![at + 1] : null;
  const name = (u: string | null) => s.catalogue?.mods.find((m) => m.uid === u)?.name ?? "";
  // Left and Right step through the list, unless a text field or a dialog has the keys.
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.altKey || e.ctrlKey || e.shiftKey || e.metaKey || (e.key !== "ArrowLeft" && e.key !== "ArrowRight")) return;
      const el = document.activeElement;
      if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement || (el as HTMLElement | null)?.isContentEditable || document.querySelector("dialog[open]")) return;
      const to = e.key === "ArrowLeft" ? prev : next;
      if (to) {
        e.preventDefault();
        s.stepMod(to);
      }
    };
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [prev, next, s]);

  if (!mod)
    return (
      <Empty title={t("Mod not found")} text={t("It may have been removed from its source, or the list is still loading.")}>
        <Button onClick={onBack}>{t("Back")}</Button>
      </Empty>
    );
  const rel = rels?.find((r) => r.tag === tag);
  const busy = !!s.jobs[uid];
  const rest = (s.catalogue?.mods ?? []).filter((m) => m.uid !== uid).sort(byFeatured);
  const author = mod.author ? rest.filter((m) => m.author === mod.author).slice(0, 3) : [];
  const alike = ["other", "unsorted"].includes(mod.category) ? [] : rest.filter((m) => m.category === mod.category && !author.includes(m)).slice(0, 3);
  // A repository's page shows the README, which is the description.
    const watch = report?.findings.filter((f) => f.level === "warn" || f.level === "block").length;

  return (
    <div className="details">
      <div className="row step">
        <Button kind="quiet" icon={<ArrowLeft size={16} />} onClick={onBack}>
          {t("Back")}
        </Button>
        {near && at >= 0 && (
          <>
            <span className="push" />
            <small className="soft">{t("{n} of {total}", { n: at + 1, total: near.length })}</small>
            <button type="button" className="icon box" disabled={!prev} aria-label={t("Previous mod: {name}", { name: name(prev) })} title={t("Previous mod: {name}", { name: name(prev) })} onClick={() => prev && s.stepMod(prev)}>
              <ChevronLeft size={18} />
            </button>
            <button type="button" className="icon box" disabled={!next} aria-label={t("Next mod: {name}", { name: name(next) })} title={t("Next mod: {name}", { name: name(next) })} onClick={() => next && s.stepMod(next)}>
              <ChevronRight size={18} />
            </button>
          </>
        )}
      </div>
      <div className="lead">
        <Gallery mod={mod} />
        <div>
          <Category id={mod.category} />
          <h1>{said(mod).name}</h1>
          {health && (
            <p className="health-why">
              <span className={`hbadge ${health.label}`}>{healthName(health)}</span> <small>{health.why}</small>
            </p>
          )}
          {cstat && cstat.stable + cstat.slow + cstat.crash > 0 && (() => {
            const r = rates(cstat);
            return (
              <p className="community-line">
                社区健康度（{r.n} 人自愿反馈）：稳定 {r.stable}% · 帧率下降 {r.slow}% · <span className={r.crash >= 15 ? "bad-text" : ""}>崩溃 {r.crash}%</span>
              </p>
            );
          })()}
          {said(mod).name !== mod.name && <p className="soft">{t("Original name: {name}. Translated by Palm.", { name: mod.name })}</p>}
          <p className="soft">{t("by {author}", { author: mod.author || t("unknown") })}</p>
          <p>{said(mod).summary || (told && !repo ? "" : t("The author has not written a summary."))}</p>
          <div className="row">
            <Get mod={mod} big />
            <StarIt target={mod.uid} name={mod.name} />
            <Fav mod={mod} />
            <Lists mod={mod} />
          </div>
          {(mod.beside || mod.program) && !here && !set.allowPrograms && !set.allowedPrograms.some((a) => a.uid === mod.uid) && (
            <p className="soft">{t("This mod comes with a program (.exe). A program can harm your PC, so Palm asks before it installs one.")}</p>
          )}
          {report && !mod.beside && (
            <p className={`health ${report.verdict} ${verdictLook(report)}`}>
              <span className={`dot ${verdictLook(report)}`} />
              {verdictText(report)}
            </p>
          )}
        </div>
      </div>
      <Tabs
        label={t("About this mod")}
        value={view}
        onChange={setView}
        items={[
          ["about", t("Description")],
          ["versions", t("Versions and files")],
          ["checks", t("Checks"), watch],
        ]}
      />
      <div className="split">
        <section className="panel">
          {view === "about" && (
            <div className="row">
              <EngineMenu />
              {about && (
                <Button kind="quiet" icon={<Copy size={15} />} title={t("Copies the description, so you can paste it into any translator")} onClick={() => void s.attempt(() => navigator.clipboard.writeText(about), t("Copied"))}>
                  {t("Copy description")}
                </Button>
              )}
            </div>
          )}
          {view === "versions" ? (
            relError ? (
              <p className="bad-text">{tr(relError)}</p>
            ) : !rels ? (
              <p className="soft">{t("Looking up versions.")}</p>
            ) : !rel ? (
              <p className="soft">{repo ? t("No releases.") : byHand ? t("The mod's page lists no versions. Its files are there.") : t("Its files are on the mod's own page.")}</p>
            ) : (
              <>
                <div className="bar">
                  <select value={tag} onChange={(e) => setTag(e.target.value)} aria-label={t("Version")}>
                    {rels.map((r) => (
                      <option key={r.tag} value={r.tag}>
                        {r.tag}
                        {r.prerelease ? ` ${t("(test version)")}` : ""}
                      </option>
                    ))}
                  </select>
                  <small>{t("Released {date}", { date: day(rel.at) })}</small>
                </div>
                <ul className="assets">
                  {rel.assets.map((a) => (
                    <li key={a.name} className={a.unusable ? "off" : ""}>
                      <div>
                        <b className="path">{a.name}</b>
                        <small>{[a.size ? size(a.size) : "", tr(a.unusable)].filter(Boolean).join(". ")}</small>
                      </div>
                      {!a.unusable && (
                        <Button
                          disabled={busy || !s.boot.runner}
                          onClick={() => s.download({ key: uid, name: mod.name, tag: rel.tag, asset: a.name })}
                        >
                          {t("Install")}
                        </Button>
                      )}
                    </li>
                  ))}
                </ul>
                {byHand && !rel.assets.length && (
                  <div className="row">
                    {rel === rels[0] ? (
                      <p className="soft">{t("This is the newest version.")}</p>
                    ) : (
                      <>
                        <p className="soft">{t("An older version. GTA6-Mods.io links only to the newest file, so you can read about this one but not install it.")}</p>
                        <Button icon={<ExternalLink size={15} />} onClick={() => void s.attempt(() => api.openUrl(`${mod.page}#changelog`))}>
                          {t("See it on the page")}
                        </Button>
                      </>
                    )}
                  </div>
                )}
                {rel.notes && (
                  <>
                    <h2>{t("What changed")}</h2>
                    <LiveText body={rel.notes} mod={mod} />
                  </>
                )}
              </>
            )
          ) : view === "checks" ? (
            <>
              {report ? <Findings list={report.findings} /> : <p className="soft">{t("Checking.")}</p>}
              {report?.findings.some((f) => f.level === "warn" || f.level === "block") && (
                <p>
                  <Button
                    onClick={() =>
                      s.askAi({
                        tried: t("I looked at {name} in Palm before installing it.", { name: mod.name }),
                        mod,
                        findings: report.findings.filter((f) => f.level === "warn" || f.level === "block"),
                      })
                    }
                  >
                    {t("Ask an AI")}
                  </Button>
                </p>
              )}
              {mod.works.length > 0 && (
                <>
                  <h2>{t("Test results")}</h2>
                  <dl className="facts">
                    {mod.works.map((w) => (
                      <div key={w.build}>
                        <dt>{w.name || w.build}</dt>
                        <dd>
                          {t("{yes} of {n} say it works", { yes: w.yes, n: w.n })}
                        </dd>
                      </div>
                    ))}
                  </dl>
                </>
              )}
            </>
          ) : about === null && told ? (
            <p className="soft">{t("Loading the description.")}</p>
          ) : about ? (
            <LiveText body={about} mod={mod} />
          ) : (
            <p className="soft">{told ? t("The author has not written a description.") : t("The full description is on the mod's page.")}</p>
          )}
        </section>
        <aside className="panel">
          {here && <ModUse uid={uid} />}
          <dl className="facts">
            <dt>{t("Version")}</dt>
            <dd>{here?.record.version ? t("{version} installed", { version: here.record.version }) : (rel?.tag ?? mod.version ?? t("unknown"))}</dd>
            <dt>{t("Updated")}</dt>
            <dd>{ago(mod.updated)}</dd>
            <dt>{t("Licence")}</dt>
            <dd>{mod.licence ?? t("not stated")}</dd>
            <dt>{t("Listed by")}</dt>
            <dd>{t(SOURCES[mod.source] ?? mod.source)}</dd>
          </dl>
          <h3>{t("How does it run for you?")}</h3>
          <p className="soft">{t("Kept on this PC only and used for the 稳定 / 实验 label.")}</p>
          <div className="row health-vote">
            {([["stable", t("Runs stable")], ["slow", t("Lower FPS")], ["crash", t("Crashed")]] as const).map(([v, label]) => (
              <Button key={v} kind={vote === v ? "main" : "plain"} onClick={() => voteHealth(v)}>
                {label}
              </Button>
            ))}
          </div>
          {words && (
            <>
              <h3>{t("Works on your runner?")}</h3>
              <RunList words={words} />
            </>
          )}
          <div className="row">
            {mod.archived && <span className="tag">{t("No longer maintained")}</span>}
          </div>
          <div className="row">
            {mod.page && (
              <Button icon={<ExternalLink size={15} />} onClick={() => void s.attempt(() => api.openUrl(mod.page))}>
                {t("Original page")}
              </Button>
            )}
            {mod.repoUrl && mod.repoUrl !== mod.page && (
              <Button icon={<ExternalLink size={15} />} onClick={() => void s.attempt(() => api.openUrl(mod.repoUrl))}>
                {t("Repository")}
              </Button>
            )}
            {mod.source === "link" && (
              <Button
                kind="quiet"
                onClick={() =>
                  void s.attempt(async () => {
                    await api.removeLink(uid);
                    await s.refreshCatalogue(false);
                    onBack();
                  })
                }
              >
                {t("Remove my link")}
              </Button>
            )}
          </div>
        </aside>
      </div>
      {[[t("More by {author}", { author: mod.author }), author] as const, [t("Similar mods"), alike] as const].map(
        ([title, list]) =>
          list.length > 0 && (
            <section key={title}>
              <h2>{title}</h2>
              <div className="grid">
                {list.map((m) => (
                  <ModCard key={m.uid} mod={m} />
                ))}
              </div>
            </section>
          ),
      )}
    </div>
  );
}
