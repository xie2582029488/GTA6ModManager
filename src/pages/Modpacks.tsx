// "Modpacks": collections of mods that users share. Find one, look into it, install it, and look after your own.
import { useCallback, useEffect, useMemo, useState } from "react";
import { ArrowLeft, Boxes, Check, CircleHelp, Cpu, Download, ExternalLink, FileWarning, Flag, Globe, KeyRound, Loader2, Pencil, Plus, RefreshCw, Search, ShieldAlert, ShieldCheck, ShieldQuestion, Trash2, Wrench, X } from "lucide-react";
import { ago, api, day, size, type Pack, type PackFollowed, type PackMod, type PackOpen, type PackRunner, type Scan } from "../api";
import { INTENSITY, KIND, PACK_RUNNERS, PLACE, suits, toDecide, type PackState, type Picks } from "../packs";
import { Art, Button, Empty, Head, inUse, Link, Modal, Run, RunnerPick, StarIt, Tabs, useStore } from "../ui";
import { en, t, tn, tr } from "../i18n";
import { named, said, useModTextTick } from "../modtext";
import { useLiveText } from "../live";
import { Tour, type Stop } from "../Tour";
import { DRAFT, PackEditor } from "./PackEditor";

/** Chinese name of a mod inside a modpack: catalog entry first, else translate the raw pack mod name. */
function packModName(uid: string, raw: string, listed?: { uid: string; name: string; summary?: string }): string {
  if (listed) return named(listed as Parameters<typeof named>[0]);
  if (!raw) return uid;
  const { name } = said({ uid, name: raw, summary: "" });
  return name === raw ? raw : `${name} (${raw})`;
}

/** Set once the tour was finished or skipped. */
const TOURED = "palm.modpacks.tour";
const SORTS: [string, string][] = [
  ["stars", en("Most stars")],
  ["updated", en("Recently updated")],
  ["created", en("Newest")],
  ["mods", en("Most mods")],
  ["name", en("Name")],
];
// Kept while the app runs, so going back lands on the same list.
const kept = { q: "", runner: "", intensity: "", sort: "updated" };

const STOPS: Stop[] = [
  { at: "tab", title: en("Welcome to Community Modpacks"), text: en("Here you find collections of mods that other Palm users put together. Install a whole collection at once, or share your own.") },
  { at: "explore", title: en("Explore modpacks"), text: en("Search here, or show only modpacks for one runner or for the strength of your PC.") },
  { at: "card", title: en("What a modpack tells you"), text: en("Each one names its runner, how demanding it is and how many mods it has. A green runner fits the one you use. Click a modpack to see everything in it.") },
  { at: "safety", title: en("The safety filter"), text: en("Palm looks for programs (.exe) in every mod before it installs anything. It shows which mod brings one and what it is for. You decide, and Palm never starts it.") },
  { at: "create", title: en("Create a modpack"), text: en("Share your own collection here. Choose the mods and the runner, check it, and publish.") },
  { at: "version", title: en("Community updates"), text: en("Creators keep their modpacks up to date. You see the newest version and when it came out, and Palm tells you when one you installed has an update.") },
];
/** Stands in while the tour runs and there is no modpack to show. */
const EXAMPLE: Pack = {
  id: "", name: en("Example modpack"), about: en("This is only an example. Real modpacks look the same."), creator: "Palm", runner: { kind: "universal", name: "", link: "" }, intensity: "moderate",
  version: 3, created: "2026-12-01T12:00:00Z", updated: "2026-12-20T12:00:00Z", stars: 12, count: 15, programs: 1, faces: [], mods: [], history: [],
};

// ---- Marks

/** The runner a pack is for. Green: it fits the runner in use. Never a colour alone. */
export function ForRunner({ runner }: { runner: PackRunner }) {
  const s = useStore();
  const fits = suits(runner, s.boot);
  const Icon = runner.kind === "universal" ? Globe : runner.kind === "custom" ? Wrench : Cpu;
  const name = runner.kind === "universal" ? t("Universal") : runner.kind === "custom" ? t("Custom runner") : runner.name;
  const title = fits === null ? t("Palm cannot tell whether it fits the runner in use") : fits ? t("Fits the runner in use") : t("Does not fit the runner in use");
  return (
    <span className={`pack-for ${runner.kind} ${fits === null ? "" : fits ? "yes" : "no"}`} title={title}>
      <Icon size={13} aria-hidden />
      {name}
      {fits === null ? null : fits ? <Check size={12} strokeWidth={3} aria-label={title} /> : <X size={12} strokeWidth={3} aria-label={title} />}
    </span>
  );
}

/** How demanding a pack is: a word, and one to four bars. */
export function Intensity({ id }: { id: string }) {
  const x = INTENSITY[id];
  if (!x) return null;
  return (
    <span className={`pack-load ${id}`} title={t(x.about)}>
      <span aria-hidden>
        {[1, 2, 3, 4].map((n) => (
          <i key={n} className={n <= x.bars ? "on" : ""} />
        ))}
      </span>
      {t(x.name)}
    </span>
  );
}

const Programs = ({ n }: { n: number }) => (
  <span className={`pack-exe ${n ? "some" : ""}`} data-tour="safety" title={t("Palm checks every mod for programs again before it installs anything.")}>
    {n ? <ShieldAlert size={13} aria-hidden /> : <ShieldCheck size={13} aria-hidden />}
    {n ? tn(n, "1 mod with a program", "{n} mods with a program") : t("No programs stated")}
  </span>
);

/** The pictures of a pack's first mods, as far as they are on this PC's list. */
function Faces({ pack }: { pack: Pack }) {
  const s = useStore();
  const mods = pack.faces.flatMap((u) => s.catalogue?.mods.find((m) => m.uid === u) ?? []).filter((m) => m.image);
  return (
    <div className={`pack-faces n${Math.min(4, mods.length)}`} aria-hidden>
      {mods.length ? mods.slice(0, 4).map((m) => <Art key={m.uid} mod={m} />) : <Boxes size={46} strokeWidth={1.2} />}
    </div>
  );
}

function PackCard({ pack, onOpen, children }: { pack: Pack; onOpen: () => void; children?: React.ReactNode }) {
  return (
    <article className="card pack" data-tour="card">
      <Faces pack={pack} />
      {pack.id && <StarIt target={pack.id} name={pack.name} n={pack.stars} />}
      <div className="info">
        <div className="pack-marks">
          <ForRunner runner={pack.runner} />
          <Intensity id={pack.intensity} />
        </div>
        <h3>
          <button type="button" title={pack.name} onClick={onOpen}>
            {pack.name}
          </button>
        </h3>
        <small>{t("by {author}", { author: pack.creator })}</small>
        <p className="pack-about">{pack.about}</p>
        <div className="pack-marks">
          <span className="pack-count">
            <Boxes size={13} aria-hidden /> {tn(pack.count, "1 mod", "{n} mods")}
          </span>
          <Programs n={pack.programs} />
        </div>
        <div className="by">
          <small data-tour="version" title={day(pack.updated)}>
            {t("Version {n}", { n: pack.version })} · {t("updated {date}", { date: ago(pack.updated) })}
          </small>
          {children}
        </div>
      </div>
    </article>
  );
}

const Ghosts = () => (
  <div className="grid packs" aria-hidden>
    {[1, 2, 3, 4, 5, 6].map((n) => (
      <div key={n} className="card ghost" />
    ))}
  </div>
);

const Trouble = ({ why, again }: { why: string; again: () => void }) => (
  <Empty title={t("Modpacks could not be loaded")} text={tr(why)}>
    <Button icon={<RefreshCw size={15} />} onClick={again}>
      {t("Try again")}
    </Button>
  </Empty>
);

// ---- The page

export function Modpacks() {
  const s = useStore();
  const view = s.views.modpacks ?? "explore";
  const show = (v: string) => s.setView("modpacks", v);
  const [tour, setTour] = useState(!localStorage.getItem(TOURED));
  const [what, id = ""] = view.split(":");
  const inside = what === "pack" || what === "edit";
  // In braces: newer WebView2 versions return a promise here, which is no cleanup.
  useEffect(() => {
    document.querySelector("main")?.scrollTo(0, 0);
  }, [view]);

  if (what === "pack") return <PackPage key={id} id={id} onBack={() => show("explore")} />;
  if (what === "edit") return <PackEditor key={id} id={id === "new" ? null : id} onBack={() => show("mine")} onDone={(p) => show(`pack:${p}`)} />;
  return (
    <>
      <Head title={t("Modpacks")} text={t("Collections of mods, made and looked after by Palm users.")}>
        <button type="button" className="icon" aria-label={t("Show the tutorial")} title={t("Show the tutorial")} onClick={() => (show("explore"), setTour(true))}>
          <CircleHelp size={18} />
        </button>
        <RunnerPick />
        <Button kind="main" icon={<Plus size={16} />} data-tour="create" onClick={() => show("edit:new")}>
          {localStorage.getItem(`${DRAFT}new`) ? t("Continue your modpack") : t("Create a modpack")}
        </Button>
      </Head>
      <Tabs
        label={t("Modpacks")}
        value={view}
        onChange={show}
        items={[
          ["explore", t("Explore")],
          ["installed", t("Installed")],
          ["mine", t("Published by you")],
        ]}
      />
      {view === "installed" ? <Followed open={(p) => show(`pack:${p}`)} explore={() => show("explore")} /> : view === "mine" ? <Mine show={show} /> : <Explore touring={tour} open={(p) => show(`pack:${p}`)} create={() => show("edit:new")} />}
      {tour && !inside && (
        <Tour
          stops={STOPS}
          onEnd={() => {
            localStorage.setItem(TOURED, "1");
            setTour(false);
          }}
        />
      )}
    </>
  );
}

function Explore({ touring, open, create }: { touring: boolean; open: (id: string) => void; create: () => void }) {
  const [f, setF] = useState({ ...kept });
  const [packs, setPacks] = useState<Pack[] | null>(null);
  const [total, setTotal] = useState(0);
  const [more, setMore] = useState(false);
  const [page, setPage] = useState(0);
  const [again, setAgain] = useState(0);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState("");
  const [snapshot, setSnapshot] = useState(false);
  const set = (x: Partial<typeof kept>) => {
    setF((o) => Object.assign(kept, { ...o, ...x }) && { ...o, ...x });
    setPage(0);
  };
  useEffect(() => {
    // An answer to an older question must not take the place of a newer one.
    let off = false;
    setBusy(true);
    const ask = setTimeout(
      () =>
        void api.packsList(f.q, f.runner, f.intensity, f.sort, page).then(
          (got) => {
            if (off) return;
            setPacks((old) => (page && old ? [...old, ...got.packs.filter((p) => !old.some((o) => o.id === p.id))] : got.packs));
            setTotal(got.total);
            setMore(got.more);
            setSnapshot(!!got.snapshot);
            setError("");
            setBusy(false);
          },
          (e) => {
            if (off) return;
            setError(String(e));
            setBusy(false);
          },
        ),
      f.q ? 250 : 0,
    );
    return () => {
      off = true;
      clearTimeout(ask);
    };
  }, [f, page, again]);
  const filtered = !!(f.q || f.runner || f.intensity);
  const reset = () => set({ q: "", runner: "", intensity: "" });

  return (
    <>
      <div className="pack-find" data-tour="explore">
        <div className="tools">
          <label className="search">
            <Search size={19} aria-hidden />
            <input value={f.q} maxLength={80} onChange={(e) => set({ q: e.target.value })} placeholder={t("Search modpacks")} aria-label={t("Search modpacks")} />
            {f.q && (
              <button type="button" className="icon" aria-label={t("Clear search")} onClick={() => set({ q: "" })}>
                <X size={16} />
              </button>
            )}
          </label>
          <select value={f.runner} aria-label={t("Runner")} onChange={(e) => set({ runner: e.target.value })}>
            <option value="">{t("All runners")}</option>
            {PACK_RUNNERS.map((r) => (
              <option key={r} value={r}>
                {t("Works with {runner}", { runner: r })}
              </option>
            ))}
            <option value="universal">{t("Universal only")}</option>
            <option value="custom">{t("Custom runner only")}</option>
          </select>
          <select value={f.sort} aria-label={t("Sort by")} title={t("Sort by")} onChange={(e) => set({ sort: e.target.value })}>
            {SORTS.map(([id, name]) => (
              <option key={id} value={id}>
                {t(name)}
              </option>
            ))}
          </select>
          <button type="button" className="icon box" aria-label={t("Refresh")} title={t("Refresh")} disabled={busy} onClick={() => (setPage(0), setAgain((n) => n + 1))}>
            <RefreshCw size={18} className={busy ? "spin" : ""} />
          </button>
        </div>
        <div className="chips" role="group" aria-label={t("Usage intensity")}>
          {Object.entries(INTENSITY).map(([id, x]) => (
            <button key={id} type="button" aria-pressed={f.intensity === id} title={t(x.about)} onClick={() => set({ intensity: f.intensity === id ? "" : id })}>
              {t(x.name)}
            </button>
          ))}
          {filtered && (
            <Button kind="quiet" onClick={reset}>
              {t("Clear filters")}
            </Button>
          )}
          {packs && !error && <small className="apart">{tn(total, "1 modpack", "{n} modpacks")}</small>}
        </div>
      </div>
      {snapshot && !error && (
        <p className="pack-snapshot" role="status">
          {t("Showing a read-only community snapshot because the live modpack server is unreachable. It refreshes every 30 minutes.")}
        </p>
      )}
      {packs?.length && !error ? (
        <>
          <div className="grid packs">
            {packs.map((p) => (
              <PackCard key={p.id} pack={p} onOpen={() => open(p.id)} />
            ))}
          </div>
          {more && (
            <div className="row pack-more">
              <Button busy={busy} onClick={() => setPage(page + 1)}>
                {t("Show more")}
              </Button>
            </div>
          )}
        </>
      ) : touring ? (
        <div className="grid packs">
          <PackCard pack={{ ...EXAMPLE, name: t(EXAMPLE.name), about: t(EXAMPLE.about) }} onOpen={() => {}} />
        </div>
      ) : busy ? (
        <Ghosts />
      ) : error ? (
        <Trouble why={error} again={() => setAgain((n) => n + 1)} />
      ) : filtered ? (
        <Empty title={t("No modpacks match")} text={t("Try fewer words or another filter.")}>
          <Button onClick={reset}>{t("Clear filters")}</Button>
        </Empty>
      ) : (
        <Empty title={t("No modpacks yet")} text={t("Be the first to share one.")}>
          <Button kind="main" icon={<Plus size={15} />} onClick={create}>
            {t("Create a modpack")}
          </Button>
        </Empty>
      )}
    </>
  );
}

/** The packs installed for the runner in use, and which of them have a newer version. */
function Followed({ open, explore }: { open: (id: string) => void; explore: () => void }) {
  const s = useStore();
  const [all, setAll] = useState<PackFollowed[] | null>(null);
  const [error, setError] = useState("");
  const load = useCallback(() => void api.packsHere().then((x) => (setAll(x), setError("")), (e) => setError(String(e))), []);
  useEffect(load, [load, s.tick]);
  if (error) return <Trouble why={error} again={load} />;
  if (!all) return <Ghosts />;
  if (!all.length)
    return (
      <Empty title={t("No modpack installed")} text={t("Modpacks you install for this runner appear here, with their updates.")}>
        <Button onClick={explore}>{t("Explore modpacks")}</Button>
      </Empty>
    );
  return (
    <ul className="pack-lines">
      {all.map((p) => {
        const fresh = !!p.latest && p.latest > p.version;
        return (
          <li key={p.id} className="panel">
            <Boxes size={22} aria-hidden />
            <div>
              <b>{p.name}</b>
              <small>
                {t("Version {n}", { n: p.version })} · {t("installed {date}", { date: day(p.at) })}
                {!!p.missing.length && ` · ${tn(p.missing.length, "1 mod left out", "{n} mods left out")}`}
              </small>
              <small className={p.gone ? "warn-text" : ""}>
                {p.gone ? t("Its creator took it down. Your mods stay.") : fresh ? t("Version {n} is out", { n: p.latest! }) : p.latest ? t("This is the latest version") : t("Palm could not check for a newer version")}
              </small>
            </div>
            {!p.gone && (
              <Button kind={fresh ? "main" : "plain"} onClick={() => open(p.id)}>
                {fresh ? t("See the update") : t("Open")}
              </Button>
            )}
            <button type="button" className="icon" aria-label={t("Take {name} off this list", { name: p.name })} title={t("Take it off this list. The mods stay installed.")} onClick={() => void s.attempt(() => api.packForget(p.id)).then(load)}>
              <X size={16} />
            </button>
          </li>
        );
      })}
    </ul>
  );
}

function Mine({ show }: { show: (v: string) => void }) {
  const [mine, setMine] = useState<{ name: string; packs: Pack[] } | null>(null);
  const [error, setError] = useState("");
  const [gone, setGone] = useState<Pack | null>(null);
  const [key, setKey] = useState(false);
  const load = useCallback(() => void api.packsMine().then((x) => (setMine(x), setError("")), (e) => setError(String(e))), []);
  useEffect(load, [load]);
  const keyButton = mine?.name ? (
    <Button icon={<KeyRound size={15} />} onClick={() => setKey(true)}>
      {t("Creator key")}
    </Button>
  ) : null;
  return (
    <>
      {error ? (
        <Trouble why={error} again={load} />
      ) : !mine ? (
        <Ghosts />
      ) : !mine.packs.length ? (
        <Empty title={t("You have not published a modpack yet")} text="在这里创建模组包并投稿到 GTA6ModManager 自有仓库：提交后在 GitHub Issue 上传投稿 JSON，作者审核合并后所有玩家都能在模组包预览里看到。">
          <div className="row">
            <Button kind="main" icon={<Plus size={15} />} onClick={() => show("edit:new")}>
              {t("Create a modpack")}
            </Button>
            {keyButton}
          </div>
        </Empty>
      ) : (
        <>
          <div className="bar">
            <p className="soft">
              {mine.name
                ? t("You publish as {name}. Only this PC can change these modpacks, so keep a copy of your creator key.", { name: mine.name })
                : "以下是你在这台电脑保存并投稿过的模组包；投稿会在 GitHub Issue 中提交，作者合并进仓库后所有玩家都能看到。"}
            </p>
            {keyButton}
          </div>
          <div className="grid packs">
            {mine.packs.map((p) => (
              <PackCard key={p.id} pack={p} onOpen={() => show(`pack:${p.id}`)}>
                <span className="acts pack-own">
                  <button type="button" className="icon" aria-label={t("Edit {name}", { name: p.name })} title={t("Edit {name}", { name: p.name })} onClick={() => show(`edit:${p.id}`)}>
                    <Pencil size={16} />
                  </button>
                  {mine.name && (
                    <button type="button" className="icon" aria-label={t("Take {name} down", { name: p.name })} title={t("Take {name} down", { name: p.name })} onClick={() => setGone(p)}>
                      <Trash2 size={16} />
                    </button>
                  )}
                </span>
              </PackCard>
            ))}
          </div>
        </>
      )}
      {gone && <TakeDown pack={gone} onClose={() => setGone(null)} onDone={() => (setGone(null), load())} />}
      {key && <CreatorKey name={mine?.name ?? ""} onClose={() => setKey(false)} onDone={() => (setKey(false), load())} />}
    </>
  );
}

function TakeDown({ pack, onClose, onDone }: { pack: Pack; onClose: () => void; onDone: () => void }) {
  const s = useStore();
  const [busy, setBusy] = useState(false);
  return (
    <Modal
      title={t("Take {name} down?", { name: pack.name })}
      onClose={onClose}
      foot={
        <>
          <Button data-focus onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button
            kind="danger"
            busy={busy}
            onClick={() => {
              setBusy(true);
              void s.attempt(() => api.packDelete(pack.id), t("{name} is no longer public", { name: pack.name })).then((ok) => (ok ? onDone() : setBusy(false)));
            }}
          >
            {t("Take it down")}
          </Button>
        </>
      }
    >
      <p>{t("It disappears for everyone, with its version history. This cannot be undone. Whoever installed it keeps the mods.")}</p>
    </Modal>
  );
}

/** The key is the only proof of who owns the packs: keep a copy, or bring it from another PC. */
function CreatorKey({ name, onClose, onDone }: { name: string; onClose: () => void; onDone: () => void }) {
  const s = useStore();
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <Modal title={t("Creator key")} onClose={onClose}>
      <p>{t("Palm made a secret key when you first published. It proves that your modpacks are yours. Whoever has it can change them, so never share it.")}</p>
      {name && (
        <Button icon={<KeyRound size={15} />} onClick={() => void s.attempt(async () => navigator.clipboard.writeText(await api.packKey()), t("Creator key copied. Keep it in a safe place."))}>
          {t("Copy your key")}
        </Button>
      )}
      <label className="field">
        {t("Use a key from another PC")}
        <input type="password" autoComplete="off" value={text} onChange={(e) => setText(e.target.value)} />
      </label>
      {name && text && <p className="warn-text">{t("This replaces the key of {name} on this PC. Copy that one first, or you can no longer change its modpacks.", { name })}</p>}
      <div className="row end">
        <Button
          kind="main"
          busy={busy}
          disabled={!text.trim()}
          onClick={() => {
            setBusy(true);
            void s.attempt(async () => s.toast(t("You now publish as {name}", { name: await api.packKey(text) }))).then((ok) => (ok ? onDone() : setBusy(false)));
          }}
        >
          {t("Use this key")}
        </Button>
      </div>
    </Modal>
  );
}

// ---- One pack

type Pick = "allow" | "without" | "skip";

/** A mod with a program: what is known about it, from whom, and the user's decision. */
function Warning({ mod, scan, pick, onPick }: { mod: PackMod; scan: Scan; pick: Pick | null; onPick?: (p: Pick) => void }) {
  useModTextTick();
  const s = useStore();
  const listed = s.catalogue?.mods.find((m) => m.uid === mod.uid);
  const shown = packModName(mod.uid, mod.name, listed);
  const page = listed?.repoUrl || listed?.page || (mod.uid.startsWith("github:") ? `https://github.com/${mod.uid.slice(7)}` : "");
  const programs = toDecide(scan);
  const whyOf = (file: string) => mod.programs.find((x) => x.file.toLowerCase() === file.toLowerCase())?.why;
  return (
    <li className="pack-row">
      <details>
        <summary>
          <b>{shown}</b>
          {programs.map((p) => (
            <span key={p.file}>
              <code title={p.file}>{p.file.split("/").pop()}</code>
              {!whyOf(p.file) && <small>{t("The modpack's creator did not mention it.")}</small>}
            </span>
          ))}
        </summary>
        {programs.map((p) => {
          const why = whyOf(p.file);
          return (
            <div key={p.file} className="pack-prog">
              <p>
                <code className="path">{p.file}</code> <small>{size(p.size)}</small>
              </p>
              <dl className="facts">
                <div>
                  <dt>{t("Why it is there")}</dt>
                  <dd>{why ? t("The modpack's creator says: “{why}”", { why }) : t("The modpack's creator did not mention it.")}</dd>
                </div>
                <div>
                  <dt>{t("What it does")}</dt>
                  <dd>
                    {p.said ? t("The mod's author says: “{why}”", { why: p.said }) : t(KIND[p.kind])}{" "}
                    {!p.said && p.kind === "unknown" ? t("Its purpose cannot be verified. Do not assume it is safe.") : t("Palm cannot verify this.")}
                  </dd>
                </div>
                <div>
                  <dt>{t("Is it needed?")}</dt>
                  <dd>{t(PLACE[p.place])}</dd>
                </div>
              </dl>
            </div>
          );
        })}
        <div className="row">
          {page && (
            <Button kind="quiet" icon={<ExternalLink size={14} />} onClick={() => void s.attempt(() => api.openUrl(page))}>
              {t("Open its page")}
            </Button>
          )}
          {scan.sha256 && (
            <Button kind="quiet" icon={<ExternalLink size={14} />} title={t("What other antivirus programs say about this download. Only its checksum is sent.")} onClick={() => void s.attempt(() => api.openUrl(`https://www.virustotal.com/gui/file/${scan.sha256}`))}>
              {t("Antivirus results")}
            </Button>
          )}
        </div>
      </details>
      {onPick && (
        <span className="pack-pick" role="group" aria-label={t("Your decision about {name}", { name: shown })}>
          <Button aria-pressed={pick === "skip"} title={t("Leave this mod out")} onClick={() => onPick("skip")}>
            {t("Leave out")}
          </Button>
          {programs.every((p) => p.place !== "alone") && (
            <Button aria-pressed={pick === "without"} title={t("Palm installs the mod and leaves the program out.")} onClick={() => onPick("without")}>
              {t("Without program")}
            </Button>
          )}
          <Button aria-pressed={pick === "allow"} title={t("Also for its later updates. You can take this back in Settings, Behaviour.")} onClick={() => onPick("allow")}>
            {t("With program")}
          </Button>
        </span>
      )}
    </li>
  );
}

const DOES: Record<string, string> = {
  install: en("Will be installed"),
  update: en("Changes from {version}"),
  have: en("Already installed"),
  newer: en("Your newer version {version} stays"),
  kept: en("You keep version {version}"),
  gone: en("Not on your mod list"),
};
const STATE: Record<PackState, string> = { wait: en("Waiting"), busy: en("Installing now"), ok: en("Installed"), left: en("Left out"), failed: en("Not installed") };

/** What stands between the user and installing: said in words, with the way out. */
function Fits({ o, sure, setSure }: { o: PackOpen; sure: boolean; setSure: (v: boolean) => void }) {
  const s = useStore();
  const { fit, pack } = o;
  const own = pack.runner.name || t("the creator's runner");
  const link = pack.runner.link && (
    <p>
      {t("Its creator's link:")} <Link url={pack.runner.link}>{pack.runner.link}</Link>
    </p>
  );
  const setUp = <Button onClick={() => s.go("runners")}>{t("Set up a runner")}</Button>;
  if (fit.state === "fits")
    return (
      <div className="note good">
        <p>
          <Check size={16} aria-hidden /> {pack.runner.kind === "universal" ? t("Universal: its creator says it works with every supported runner. You use {runner}.", { runner: fit.runner }) : t("Made for {runner}, the runner you use.", { runner: fit.runner })}
        </p>
      </div>
    );
  if (fit.state === "none")
    return (
      <div className="note bad">
        <p>{t("No runner is set up, so there is nowhere to install this modpack.")}</p>
        {setUp}
      </div>
    );
  if (fit.state === "other")
    return (
      <div className="note bad" role="alert">
        <p>
          <b>{t("This modpack is for {runner}, and you use {now}.", { runner: pack.runner.name, now: tr(fit.runner) })}</b>
          <br />
          {fit.switchTo ? t("{runner} is set up in Palm too. Switch to it to install this modpack there.", { runner: pack.runner.name }) : t("Set up {runner} in Palm first, or look for a universal modpack.", { runner: pack.runner.name })}
        </p>
        {fit.switchTo ? <Button onClick={() => void s.useRunner(fit.switchTo!)}>{t("Switch to {runner}", { runner: pack.runner.name })}</Button> : setUp}
      </div>
    );
  if (fit.state === "needsCustom")
    return (
      <div className="note bad" role="alert">
        <div>
          <b>{t("This modpack needs a custom runner: {runner}.", { runner: own })}</b>
          <p>{t("You use {now}. Get the runner from its creator's link, set it up in Palm under Runners, then come back.", { now: fit.runner })}</p>
          {link}
          <p>{t("Palm has not checked this link. Only download from it if you trust the creator.")}</p>
        </div>
        {setUp}
      </div>
    );
  return (
    <div className="note">
      <div>
        {fit.state === "custom" ? (
          <>
            <b>{t("This modpack needs a custom runner: {runner}.", { runner: own })}</b>
            {link}
            <p>{t("You use {now}. Palm cannot tell whether that is the right one.", { now: tr(fit.runner) })}</p>
          </>
        ) : (
          <p>{t("This modpack works with every supported runner, but {now} is not one of them. The mods may not load.", { now: tr(fit.runner) })}</p>
        )}
        <label className="check">
          <input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} />
          {fit.state === "custom" ? t("I set up the runner this modpack needs") : t("Install it here anyway")}
        </label>
      </div>
    </div>
  );
}

const INFO: Record<string, string> = { name: en("Name"), about: en("Description"), runner: en("Runner"), intensity: en("Usage intensity"), order: en("Install order") };

function PackPage({ id, onBack }: { id: string; onBack: () => void }) {
  useModTextTick();
  const s = useStore();
  const [o, setO] = useState<PackOpen | null>(null);
  const [error, setError] = useState("");
  const [scans, setScans] = useState<Record<string, Scan>>({});
  const [again, setAgain] = useState(0);
  const [picks, setPicks] = useState<Record<string, Pick>>({});
  const [stay, setStay] = useState<string[]>([]);
  const [sure, setSure] = useState(false);
  const [busy, setBusy] = useState(false);
  const liveName = useLiveText(o?.pack.name ?? "");
  const liveAbout = useLiveText(o?.pack.about ?? "");
  const load = useCallback(
    () =>
      api.packOpen(id).then(
        (x) => (setO(x), setError(""), x),
        (e) => (setError(String(e)), null),
      ),
    [id],
  );
  const runner = s.boot.runner?.dir;
  useEffect(() => void load(), [load, s.tick, runner, again]);
  useEffect(() => setSure(false), [runner]);

  // Every mod is looked into before anything is installed, whatever the creator said about it. Again for another runner or version.
  const version = o?.pack.version;
  // Which entry stands for a mod can change once the mod lists are read.
  const uids = o?.pack.mods.map((m) => m.uid).join(" ");
  useEffect(() => {
    if (!o) return;
    let off = false;
    setScans({});
    setPicks({});
    for (const m of o.pack.mods) void api.packScan(m.uid, m.version).then((x) => off || setScans((all) => ({ ...all, [m.uid]: x })));
    return () => void (off = true);
  }, [version, uids, runner, again]);

  const run = s.packs.run?.id === id ? s.packs.run : null;
  const others = !!s.packs.run && !s.packs.run.over;
  const act = useMemo(() => new Map(o?.steps.map((x) => [x.uid, x])), [o]);
  if (!o)
    return (
      <>
        <Button kind="quiet" icon={<ArrowLeft size={16} />} onClick={onBack}>
          {t("All modpacks")}
        </Button>
        {error ? <Trouble why={error} again={() => void load()} /> : <div className="card ghost" aria-label={t("Loading")} role="status" />}
      </>
    );

  const { pack, here } = o;
  const coming = pack.mods.filter((m) => ["install", "update"].includes(act.get(m.uid)?.act ?? ""));
  const checked = pack.mods.filter((m) => scans[m.uid]);
  const risky = pack.mods.filter((m) => toDecide(scans[m.uid]).length);
  const strange = pack.mods.flatMap((m) => scans[m.uid]?.odd.map((x) => ({ ...x, mod: packModName(m.uid, m.name, s.catalogue?.mods.find((c) => c.uid === m.uid)) })) ?? []);
  const odd = strange.filter((x) => !x.left_out);
  const leftOut = strange.filter((x) => x.left_out);
  const later = pack.mods.filter((m) => ["later", "failed"].includes(scans[m.uid]?.state ?? ""));
  const byHand = pack.mods.filter((m) => scans[m.uid]?.state === "hand");
  const pickOf = (uid: string): Pick | null =>
    picks[uid] ??
    (scans[uid]?.allowed
      ? "allow"
      : // A program apart from the mod's files is probably not needed. It stays out unless the user wants it.
        s.boot.settings.allowedPrograms.some((a) => a.uid === uid && a.without) || toDecide(scans[uid]).every((p) => p.place === "beside")
        ? "without"
        : null);
  const open = coming.filter((m) => toDecide(scans[m.uid]).length && !pickOf(m.uid));
  const ready = coming.filter((m) => pickOf(m.uid) !== "skip" && scans[m.uid]?.state !== "gone");
  const fresh = !!here && here.version < pack.version;
  const settled = !!here && !fresh && !coming.length;
  const waits = !["fits", "custom", "unknown"].includes(o.fit.state)
    ? o.fit.state === "none" ? t("Set up a runner first") : t("The runner does not fit.")
    : o.fit.state !== "fits" && !sure
      ? t("Confirm the runner first.")
      : s.boot.runner?.running
        ? t("Close the game first.")
        : checked.length < pack.mods.length
          ? t("Palm checks the mods: {n} of {total}", { n: checked.length, total: pack.mods.length })
          : open.length
            ? tn(open.length, "Decide about 1 mod with a program first.", "Decide about {n} mods with a program first.")
            : others
              ? t("Another modpack is being installed.")
              : "";

  const start = async () => {
    setBusy(true);
    // The creator may have published, or the runner may have changed, while this page was open.
    const now = await load();
    setBusy(false);
    if (!now) return;
    if (now.pack.version !== pack.version) return s.toast(t("Its creator just published version {n}. Look through it, then install it.", { n: now.pack.version }));
    // Those are looked into first; the page does so by itself.
    if (now.pack.mods.some((m) => !scans[m.uid])) return;
    if (now.fit.state !== o.fit.state || now.fit.runner !== o.fit.runner) return s.toast(t("The runner does not fit."), true);
    const all: Picks = {
      allow: coming.filter((m) => toDecide(scans[m.uid]).length && pickOf(m.uid) === "allow").map((m) => m.uid),
      without: coming.filter((m) => toDecide(scans[m.uid]).length && pickOf(m.uid) === "without").map((m) => m.uid),
      skip: coming.filter((m) => pickOf(m.uid) === "skip").map((m) => m.uid),
      remove: now.leaving.filter((x) => !stay.includes(x.id)).map((x) => x.id),
      scans,
    };
    void s.packs.start(now, all);
  };

  return (
    <>
      <Button kind="quiet" icon={<ArrowLeft size={16} />} onClick={onBack}>
        {t("All modpacks")}
      </Button>
      <section className="panel pack-hero">
        <Faces pack={pack} />
        <div>
          <h1 title={pack.name}>{liveName.shown}</h1>
          <p className="soft">{t("by {author}", { author: pack.creator })}</p>
          <div className="pack-marks">
            <ForRunner runner={pack.runner} />
            <Intensity id={pack.intensity} />
            <span className="pack-count">
              <Boxes size={13} aria-hidden /> {tn(pack.count, "1 mod", "{n} mods")}
            </span>
            <span className="pack-count">
              <Check size={13} aria-hidden /> {t("Version {n}, the latest", { n: pack.version })} · {t("updated {date}", { date: day(pack.updated) })}
            </span>
          </div>
          <p className="pack-text" title={pack.about}>{liveAbout.shown}</p>
          <div className="row">
            <Button kind="main" icon={<Boxes size={16} />} busy={busy || (!!run && !run.over)} disabled={!!waits || settled || (!ready.length && !fresh && !(here === null && !coming.length))} onClick={() => void start()}>
              {run && !run.over ? t("Installing now") : settled ? t("Installed") : fresh ? t("Update to version {n}", { n: pack.version }) : ready.length ? tn(ready.length, "Install 1 mod", "Install {n} mods") : t("Follow its updates")}
            </Button>
            <StarIt target={id} name={pack.name} n={pack.stars} />
            {o.mine && (
              <Button icon={<Pencil size={15} />} onClick={() => s.setView("modpacks", `edit:${id}`)}>
                {t("Edit")}
              </Button>
            )}
            {!o.mine && (
              <Button kind="quiet" icon={<Flag size={14} />} onClick={() => s.report({ category: "other", title: t("Modpack {name} ({id})", { name: pack.name, id }) })}>
                {t("Report this modpack")}
              </Button>
            )}
            {waits && !settled && <small role="status">{waits}</small>}
            {here && <small>{fresh ? t("You have version {n}.", { n: here.version }) : t("You have the latest version.")}</small>}
          </div>
        </div>
      </section>

      <section>
        <h2>{t("Compatibility")}</h2>
        <Fits o={o} sure={sure} setSure={setSure} />
      </section>

      <section>
        <div className="bar">
          <h2>{t("Safety check")}</h2>
          {later.some((m) => scans[m.uid]!.state === "failed") && (
            <Button kind="quiet" icon={<RefreshCw size={14} />} onClick={() => setAgain((n) => n + 1)}>
              {t("Check again")}
            </Button>
          )}
        </div>
        {checked.length < pack.mods.length ? (
          <p className="soft" role="status">
            <Loader2 size={15} className="spin" aria-hidden /> {t("Palm checks the mods: {n} of {total}", { n: checked.length, total: pack.mods.length })}
          </p>
        ) : (
          !risky.length && !strange.length && !later.length && !byHand.length && (
            <div className="note good">
              <p>
                <ShieldCheck size={16} aria-hidden /> {t("No programs and no unexpected files found. Windows Security scans each download too.")}
              </p>
            </div>
          )
        )}
        {risky.length > 0 && (
          <div className="pack-warn">
            <header>
              <ShieldAlert size={20} aria-hidden />
              <b>{tn(risky.length, "1 mod comes with a program", "{n} mods come with a program")}</b>
            </header>
            <p className="soft">{t("Do not run it unless the mod's author tells you to and you trust them. A program can steal passwords or delete files. Palm never starts it, but the mod may.")}</p>
            <ul>
              {risky.map((m) => (
                <Warning key={m.uid} mod={m} scan={scans[m.uid]!} pick={pickOf(m.uid)} onPick={coming.includes(m) && !(run && !run.over) ? (p) => setPicks((all) => ({ ...all, [m.uid]: p })) : undefined} />
              ))}
            </ul>
          </div>
        )}
        {odd.length > 0 && (
          <div className="note stack pack-odd">
            <b>
              <FileWarning size={16} aria-hidden /> {t("Unexpected files")}
            </b>
            <ul>
              {[...new Set(odd.map((x) => x.why))].map((why) => (
                <li key={why}>
                  {t(why)}
                  {[...new Set(odd.filter((x) => x.why === why).map((x) => x.mod))].map((mod) => (
                    <div key={mod}>
                      <small>{mod}</small>{" "}
                      {odd.filter((x) => x.why === why && x.mod === mod).map((x) => (
                        <code key={x.file} className="path" title={x.file}>
                          {x.file.split("/").pop()}{" "}
                        </code>
                      ))}
                    </div>
                  ))}
                </li>
              ))}
            </ul>
          </div>
        )}
        {later.length > 0 && (
          <div className="note stack pack-odd">
            <b>
              <ShieldQuestion size={16} aria-hidden /> {t("Not checked yet")}
            </b>
            <p>{t("Palm could not look into these before the download. It checks them once downloaded, and stops to ask if it finds a program.")}</p>
            <ul>
              {later.map((m) => (
                <li key={m.uid}>
                  {packModName(m.uid, m.name, s.catalogue?.mods.find((c) => c.uid === m.uid))} {scans[m.uid]!.why && <small>{tr(scans[m.uid]!.why)}</small>}
                </li>
              ))}
            </ul>
          </div>
        )}
        {byHand.length > 0 && (
          <div className="pack-odd">
            <b>
              <Download size={16} aria-hidden /> {t("You download these yourself")}
            </b>
            <p className="soft">{t("Their websites do not let Palm download. During the install, Palm shows you each page, then picks the file up, checks it and asks if it finds a program.")}</p>
            <ul>
              {byHand.map((m) => (
                <li key={m.uid}>{packModName(m.uid, m.name, s.catalogue?.mods.find((c) => c.uid === m.uid))}</li>
              ))}
            </ul>
          </div>
        )}
        {leftOut.length > 0 && (
          <details className="pack-odd">
            <summary>{tn(leftOut.length, "Palm leaves 1 file out", "Palm leaves {n} files out")}</summary>
            <p className="soft">{t("Scripts, and files that would replace a Windows library. Many mods bring them for installing by hand. Palm does not install or run them.")}</p>
            <ul>
              {leftOut.map((x) => (
                <li key={x.mod + x.file}>
                  <code className="path">{x.file}</code> <small>{x.mod}</small>
                </li>
              ))}
            </ul>
          </details>
        )}
      </section>

      <section>
        <h2>{t("Included mods")}</h2>
        {pack.mods.length > 1 && <p className="soft">{t("Palm installs them from top to bottom, VISE and ViceHook first.")}</p>}
        <ol className="pack-mods">
          {pack.mods.map((m, i) => {
            const listed = s.catalogue?.mods.find((x) => x.uid === m.uid);
            const x = act.get(m.uid);
            const scan = scans[m.uid];
            const word = listed?.runners.find((w) => w.runner === inUse.runner);
            const state = run?.mods[m.uid];
            const gone = scan?.state === "gone";
            const label = state && !(run!.over && state === "ok") ? t(STATE[state]) : gone ? t("This version is no longer offered") : pickOf(m.uid) === "skip" && coming.includes(m) ? t("Left out") : t(DOES[x?.act ?? "gone"]!, { version: x?.have ?? "" });
            return (
              <li key={m.uid} className={state ?? ""}>
                <span className="pack-at num">{i + 1}</span>
                {listed ? <Art mod={listed} size="row" /> : <div className="art none"><span className="cover"><Boxes strokeWidth={1.2} /></span></div>}
                <div>
                  <b>{listed ? <button type="button" onClick={() => s.openMod(m.uid)}>{named(listed)}</button> : packModName(m.uid, m.name)}</b>
                  <small>
                    {listed ? t("by {author}", { author: listed.author || t("unknown") }) : m.uid} · {m.version ?? t("newest version")}
                  </small>
                </div>
                {word && <Run word={word} />}
                {scan?.programs.length ? (
                  <span className="pack-exe some">
                    <ShieldAlert size={13} aria-hidden /> {t("Program")}
                  </span>
                ) : null}
                <span className={`pack-act ${gone || x?.act === "gone" || state === "failed" ? "bad" : ""}`}>
                  {state === "busy" && <Loader2 size={13} className="spin" aria-hidden />}
                  {label}
                </span>
              </li>
            );
          })}
        </ol>
        {o.steps.some((x) => x.act === "gone") && <p className="soft">{t("Mods that are not on your list come from a source that is off, or were taken down. Turn sources on in Settings, Mod sources.")}</p>}
        {o.leaving.length > 0 && (
          <div className="panel">
            <b>{t("No longer in this modpack")}</b>
            <p className="soft">{t("An earlier version brought these. Palm uninstalls the ones you leave ticked.")}</p>
            {o.leaving.map((x) => (
              <label key={x.id} className="check">
                <input type="checkbox" checked={!stay.includes(x.id)} onChange={() => setStay((all) => (all.includes(x.id) ? all.filter((y) => y !== x.id) : [...all, x.id]))} /> {said({ uid: x.id, name: x.name, summary: "" }).name}
              </label>
            ))}
          </div>
        )}
      </section>

      <section>
        <h2>{t("Version history")}</h2>
        <ol className="pack-log">
          {pack.history.map(({ version, at, note, changes: c }) => (
            <li key={version}>
              <b>{t("Version {n}", { n: version })}</b> <small>{day(at)}</small>
              {version === pack.version && <span className="pack-tag">{t("Latest")}</span>}
              {version === here?.version && <span className="pack-tag">{t("Yours")}</span>}
              {note && <p>{note}</p>}
              {version === 1 ? (
                <p>{t("First version")}</p>
              ) : (
                <ul>
                  {!!c.added.length && <li className="plus">{t("Added: {list}", { list: c.added.map((u) => { const info = s.catalogue?.mods.find((x) => x.uid === u); return info ? named(info) : u; }).join(", ") })}</li>}
                  {!!c.removed.length && <li className="minus">{t("Removed: {list}", { list: c.removed.map((u) => { const info = s.catalogue?.mods.find((x) => x.uid === u); return info ? named(info) : u; }).join(", ") })}</li>}
                  {c.changed.map((x) => (
                    <li key={x.name}>{t("{name}: {from} to {to}", { name: said({ uid: "", name: x.name, summary: "" }).name, from: x.from ?? t("newest version"), to: x.to ?? t("newest version") })}</li>
                  ))}
                  {!!c.info.length && <li>{t("Changed: {list}", { list: c.info.map((k) => t(INFO[k] ?? k)).join(", ") })}</li>}
                </ul>
              )}
            </li>
          ))}
        </ol>
      </section>
    </>
  );
}
