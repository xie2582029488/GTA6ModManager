// Make a modpack, or a new version of one: what it is, which runner, which mods, then a last look before everyone sees it.
import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowLeft, ArrowRight, Check, Cpu, ExternalLink, Globe, Layers, Loader2, Plus, Replace, Search, Send, ShieldCheck, Trash2, TriangleAlert, Wrench } from "lucide-react";
import { api, type GitHub, type ModInfo, type PackDraft, type PackMod, type Scan } from "../api";
import { INTENSITY, PACK_RUNNERS, toDecide } from "../packs";
import { Art, Button, Empty, Modal, useStore } from "../ui";
import { en, t, tn, tr } from "../i18n";
import { named, said, useModTextTick } from "../modtext";
import { packSubmissionIssueUrl } from "../repo";

const shown = (uid: string, raw: string, listed?: { uid: string; name: string; summary?: string }) => {
  if (listed) return named(listed as Parameters<typeof named>[0]);
  if (!raw) return uid;
  const { name } = said({ uid, name: raw, summary: "" });
  return name === raw ? raw : `${name} (${raw})`;
};
const newPackId = () => "M-" + Array.from(crypto.getRandomValues(new Uint8Array(8)), (b) => "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"[b % 32]).join("");

/** Unfinished packs stay here until published, so nothing is lost by looking at another page. */
export const DRAFT = "palm.modpacks.draft.";
const STEPS = [en("Details"), en("Runner"), en("Mods"), en("Review")];
const MOST = 100;
type Work = PackDraft & { creator: string; note: string; base: number | null };
const BLANK: Work = { name: "", about: "", runner: { kind: "", name: "", link: "" }, intensity: "", mods: [], creator: "", note: "", base: null };

const read = (key: string): Work | null => {
  try {
    return { ...BLANK, ...(JSON.parse(localStorage.getItem(key) ?? "null") as Work) };
  } catch {
    return null;
  }
};
const secure = (link: string) => {
  try {
    const u = new URL(link.trim());
    return u.protocol === "https:" && u.hostname.includes(".") && !u.username;
  } catch {
    return false;
  }
};

export function PackEditor({ id, onBack, onDone }: { /** Null: a new one. */ id: string | null; onBack: () => void; onDone: (id: string) => void }) {
  useModTextTick();
  const s = useStore();
  const key = DRAFT + (id ?? "new");
  const [w, setW] = useState<Work | null>(() => (localStorage.getItem(key) ? read(key) : id ? null : BLANK));
  const [error, setError] = useState("");
  const [step, setStep] = useState(0);
  const [tried, setTried] = useState(false);
  const [known, setKnown] = useState<string | null>(null);
  const [adding, setAdding] = useState<{ instead?: string } | null>(null);
  const [scans, setScans] = useState<Record<string, Scan>>({});
  const [busy, setBusy] = useState(false);
  const [submitted, setSubmitted] = useState<{ id: string; path: string; json: string; url: string } | null>(null);
  const [gh, setGh] = useState<GitHub | null>(null);
  const [loginOpen, setLoginOpen] = useState(false);
  const [ghToken, setGhToken] = useState("");
  const [ghBusy, setGhBusy] = useState(false);
  const [ghCode, setGhCode] = useState<{ userCode: string; uri: string } | null>(null);
  const publishRef = useRef<() => Promise<void>>(async () => {});
  const pendingPublish = useRef(false);
  const TOKEN_PAGE = "https://github.com/settings/personal-access-tokens/new";
  useEffect(() => {
    void api.github().then(setGh, () => setGh(null));
  }, []);
  const afterLogin = (g: GitHub) => {
    setGh(g);
    setLoginOpen(false);
    if (pendingPublish.current) {
      pendingPublish.current = false;
      window.setTimeout(() => void publishRef.current(), 160);
    }
  };
  const signInToken = async () => {
    if (!ghToken.trim() || ghBusy) return;
    setGhBusy(true);
    await s.attempt(async () => {
      const g = await api.githubSignIn(ghToken.trim());
      setGhToken("");
      afterLogin(g);
      s.toast(`已登录 GitHub：${g.login ?? ""}`);
    });
    setGhBusy(false);
  };
  const signInDevice = async () => {
    if (ghBusy) return;
    setGhBusy(true);
    await s.attempt(async () => {
      const c = await api.githubDeviceStart();
      setGhCode(c);
      await api.openUrl(c.uri);
      const g = await api.githubDeviceWait();
      setGhCode(null);
      afterLogin(g);
      s.toast(`已登录 GitHub：${g.login ?? ""}`);
    });
    setGhBusy(false);
  };

  const fetchIt = () =>
    void api.packOpen(id!).then(
      ({ pack }) => (setError(""), setW({ ...BLANK, name: pack.name, about: pack.about, creator: pack.creator, runner: pack.runner, intensity: pack.intensity, mods: pack.mods, base: pack.version })),
      (e) => setError(String(e)),
    );
  useEffect(() => {
    if (id && !w) fetchIt();
    // Only a first pack asks for a creator name.
    void api.packsMine().then((m) => setKnown(m.name), () => setKnown(""));
  }, []);
  const set = (x: Partial<Work>) =>
    setW((o) => {
      const next = { ...o!, ...x };
      localStorage.setItem(key, JSON.stringify(next));
      return next;
    });

  // What each mod's download holds, for the last step.
  const wanted = step === 3 ? JSON.stringify(w?.mods.map((m) => [m.uid, m.version])) : "";
  useEffect(() => {
    if (!wanted) return;
    let off = false;
    setScans({});
    for (const [uid, version] of JSON.parse(wanted) as [string, string | null][]) void api.packScan(uid, version).then((x) => off || setScans((all) => ({ ...all, [uid]: x })));
    return () => void (off = true);
  }, [wanted]);

  const back = (
    <Button kind="quiet" icon={<ArrowLeft size={16} />} onClick={onBack}>
      {t("Your modpacks")}
    </Button>
  );
  if (!w)
    return (
      <>
        {back}
        {error ? (
          <Empty title={t("Modpacks could not be loaded")} text={tr(error)}>
            <Button onClick={fetchIt}>{t("Try again")}</Button>
          </Empty>
        ) : (
          <div className="card ghost" role="status" aria-label={t("Loading")} />
        )}
      </>
    );

  const first = !id && known === "";
  const creatorName = w.creator.trim() || gh?.login || "";
  const programs = w.mods.filter((m) => toDecide(scans[m.uid]).length);
  const gone = w.mods.filter((m) => scans[m.uid]?.state === "gone");
  const checking = w.mods.some((m) => !scans[m.uid]);
  const why = (m: PackMod, file: string) => m.programs.find((p) => p.file === file)?.why ?? "";
  // What is missing on each step, in words.
  const lacks: string[][] = [
    [
      w.name.trim().length < 3 && t("The name needs at least 3 characters"),
      w.about.trim().length < 10 && t("The description needs at least 10 characters"),
      first && !creatorName && "请登录 GitHub 账号（或填写创作者名称）",
      first && !!w.creator.trim() && !/^[A-Za-z0-9][A-Za-z0-9_.-]{1,22}[A-Za-z0-9]$/.test(w.creator.trim()) && t("A creator name has 3 to 24 letters, digits, dots, dashes or underscores"),
    ],
    [
      (!w.runner.kind || (w.runner.kind === "specific" && !w.runner.name)) && t("Choose the runner this modpack is for"),
      w.runner.kind === "custom" && !secure(w.runner.link) && t("A custom runner needs a link that starts with https://"),
      !w.intensity && t("Choose how demanding this modpack is"),
    ],
    [!w.mods.length && t("Add at least one mod")],
    [
      checking && t("Palm is still checking the mods"),
      gone.length > 0 && t("Others cannot get these versions: {list}. Choose another version or remove them.", { list: gone.map((m) => m.name).join(", ") }),
      ...programs.filter((m) => toDecide(scans[m.uid]).some((p) => !why(m, p.file).trim())).map((m) => t("Say why {name} comes with a program", { name: m.name })),
    ],
  ].map((l) => l.filter((x): x is string => !!x));
  const missing = lacks[step]!;

  const publish = async () => {
    if (!gh?.login) {
      pendingPublish.current = true;
      setLoginOpen(true);
      return;
    }
    setBusy(true);
    await s.attempt(async () => {
      const mods = w.mods.map((m) => {
        const scan = scans[m.uid];
        // The tag its source uses, so that everyone gets exactly this file.
        return { ...m, version: m.version && (scan?.version ?? m.version), programs: toDecide(scan).map((p) => ({ file: p.file, why: why(m, p.file).trim() })) };
      });
      const packId = id ?? newPackId();
      const now = new Date().toISOString();
      // Upload = save the pack JSON locally, then open a pre-filled Issue on OUR repository for the player to attach.
      const pack = {
        id: packId,
        name: w.name.trim(),
        about: w.about.trim(),
        creator: creatorName || "anonymous",
        runner: w.runner,
        intensity: w.intensity,
        version: id ? (w.base ?? 1) + 1 : 1,
        created: now,
        updated: now,
        stars: 0,
        count: mods.length,
        programs: mods.reduce((n, m) => n + m.programs.length, 0),
        faces: mods.slice(0, 4).map((m) => m.uid),
        mods,
        history: [],
      };
      const path = await api.packSubmit(pack);
      const json = JSON.stringify(pack, null, 2);
      const url = packSubmissionIssueUrl(pack, JSON.stringify(pack), path);
      setSubmitted({ id: packId, path, json, url });
      await api.openUrl(url);
    }, id ? "投稿文件已生成" : "模组包投稿文件已生成");
    setBusy(false);
  };
  publishRef.current = publish;
  const next = () => {
    if (missing.length) return setTried(true);
    setTried(false);
    if (step < 3) setStep(step + 1);
    else if (!gh?.login) {
      pendingPublish.current = true;
      setLoginOpen(true);
    } else void publish();
  };

  return (
    <>
      <div className="bar">
        {back}
        {localStorage.getItem(key) && (
          <Button
            kind="quiet"
            icon={<Trash2 size={14} />}
            onClick={() => {
              localStorage.removeItem(key);
              onBack();
            }}
          >
            {id ? t("Discard changes") : t("Discard draft")}
          </Button>
        )}
      </div>
      <h1>{id ? t("New version of {name}", { name: w.name }) : t("Create a modpack")}</h1>
      <ol className="pack-steps">
        {STEPS.map((name, i) => (
          <li key={name}>
            <button type="button" aria-current={i === step ? "step" : undefined} disabled={i > step && lacks.slice(0, i).some((l) => l.length)} onClick={() => (setTried(false), setStep(i))}>
              <i>{i < step ? <Check size={13} strokeWidth={3} /> : i + 1}</i>
              {t(name)}
            </button>
          </li>
        ))}
      </ol>

      <section className="panel pack-form">
        {step === 0 && (
          <>
            <label className="field">
              {t("Name")}
              <input maxLength={60} value={w.name} onChange={(e) => set({ name: e.target.value })} placeholder={t("Leonida at night")} />
            </label>
            <label className="field">
              {t("Description")}
              <textarea rows={5} maxLength={1500} value={w.about} onChange={(e) => set({ about: e.target.value })} placeholder={t("What does it change, and who is it for?")} />
            </label>
            {first && (
              <label className="field">
                {t("Your creator name")}
                <input maxLength={24} value={w.creator} onChange={(e) => set({ creator: e.target.value })} />
                <small>{t("Everyone sees it on your modpacks. It cannot be changed later, so do not use your real name.")}</small>
              </label>
            )}
          </>
        )}
        {step === 1 && (
          <>
            <h2>{t("Which runner is it for?")}</h2>
            <div className="seg pack-kinds" role="group" aria-label={t("Which runner is it for?")}>
              {(
                [
                  ["specific", Cpu, t("One runner"), t("Made and tested for one runner Palm supports.")],
                  ["custom", Wrench, t("Custom runner"), t("For another runner. You must link it.")],
                  ["universal", Globe, t("Universal"), t("Works with every runner Palm supports.")],
                ] as const
              ).map(([kind, Icon, name, about]) => (
                <button key={kind} type="button" aria-pressed={w.runner.kind === kind} onClick={() => w.runner.kind !== kind && set({ runner: { kind, name: "", link: "" } })}>
                  <Icon size={20} aria-hidden />
                  <span>
                    <b>{name}</b>
                    <small>{about}</small>
                  </span>
                </button>
              ))}
            </div>
            {w.runner.kind === "specific" && (
              <div className="chips" role="group" aria-label={t("Runner")}>
                {PACK_RUNNERS.map((name) => (
                  <button key={name} type="button" aria-pressed={w.runner.name === name} onClick={() => set({ runner: { kind: "specific", name, link: "" } })}>
                    {name}
                  </button>
                ))}
              </div>
            )}
            {w.runner.kind === "custom" && (
              <>
                <label className="field">
                  {t("Link to the runner (required)")}
                  <input type="url" required maxLength={300} value={w.runner.link} onChange={(e) => set({ runner: { ...w.runner, link: e.target.value } })} placeholder="https://github.com/author/runner" />
                  <small>{t("Everyone who opens your modpack sees this link. Without it you cannot publish.")}</small>
                </label>
                <label className="field">
                  {t("Name of the runner")}
                  <input maxLength={60} value={w.runner.name} onChange={(e) => set({ runner: { ...w.runner, name: e.target.value } })} />
                </label>
              </>
            )}
            {w.runner.kind === "universal" && <p className="soft">{t("Choose this only if every mod in it works on every supported runner. Palm shows your word to everyone.")}</p>}
            <h2>{t("How demanding is it?")}</h2>
            <div className="seg pack-kinds" role="group" aria-label={t("Usage intensity")}>
              {Object.entries(INTENSITY).map(([k, x]) => (
                <button key={k} type="button" aria-pressed={w.intensity === k} onClick={() => set({ intensity: k })}>
                  <span className={`pack-load ${k}`} aria-hidden>
                    <span>
                      {[1, 2, 3, 4].map((n) => (
                        <i key={n} className={n <= x.bars ? "on" : ""} />
                      ))}
                    </span>
                  </span>
                  <span>
                    <b>{t(x.name)}</b>
                    <small>{t(x.about)}</small>
                  </span>
                </button>
              ))}
            </div>
          </>
        )}
        {step === 2 && (
          <>
            <div className="bar">
              <h2>
                {t("Mods")} <small>{w.mods.length}</small>
              </h2>
              <div className="row">
                <Button
                  icon={<Layers size={15} />}
                  disabled={w.mods.length >= MOST}
                  onClick={() => {
                    const more = s.installed.map((i) => i.record).filter((r) => r.info.source !== "file" && !w.mods.some((m) => m.uid === r.info.uid));
                    set({ mods: [...w.mods, ...more.map((r) => ({ uid: r.info.uid, name: r.info.name, version: r.version, programs: [] }))].slice(0, MOST) });
                    if (!more.length) s.toast(t("Nothing to add. Mods from a file on your PC cannot be shared."));
                  }}
                >
                  {t("Add all my installed mods")}
                </Button>
                <Button kind="main" icon={<Plus size={15} />} disabled={w.mods.length >= MOST} onClick={() => setAdding({})}>
                  {t("Add mods")}
                </Button>
              </div>
            </div>
            {!w.mods.length && <Empty title={t("No mods yet")} text={t("Add mods from Discover, or the ones you have installed.")} />}
            {w.mods.length > 1 && <p className="soft">{t("Palm installs them from top to bottom, VISE and ViceHook first. Put a mod above the ones that need it. If two bring the same file, the upper one is installed and Palm refuses the lower one.")}</p>}
            <ol className="pack-mods">
              {w.mods.map((m, i) => {
                const listed = s.catalogue?.mods.find((x) => x.uid === m.uid);
                const mine = s.installed.find((i) => i.record.info.uid === m.uid)?.record.version;
                const versions = [...new Set([m.version, mine, listed?.version].filter((v): v is string => !!v))];
                return (
                  <li key={m.uid}>
                    <select className="pack-at num" value={i} disabled={w.mods.length < 2} aria-label={t("Place of {name} in the install order", { name: m.name })} title={t("Place of {name} in the install order", { name: m.name })} onChange={(e) => set({ mods: w.mods.filter((x) => x !== m).toSpliced(Number(e.target.value), 0, m) })}>
                      {w.mods.map((x, n) => (
                        <option key={x.uid} value={n}>
                          {n + 1}
                        </option>
                      ))}
                    </select>
                    {listed && <Art mod={listed} size="row" />}
                    <div>
                      <b>{shown(m.uid, m.name, listed)}</b>
                      <small>{listed ? t("by {author}", { author: listed.author || t("unknown") }) : m.uid}</small>
                    </div>
                    <select value={m.version ?? ""} aria-label={t("Version of {name}", { name: m.name })} onChange={(e) => set({ mods: w.mods.map((x) => (x === m ? { ...x, version: e.target.value || null } : x)) })}>
                      {versions.map((v) => (
                        <option key={v} value={v}>
                          {v}
                        </option>
                      ))}
                      <option value="">{t("Always the newest")}</option>
                    </select>
                    <button type="button" className="icon" aria-label={t("Replace {name}", { name: m.name })} title={t("Replace {name}", { name: m.name })} onClick={() => setAdding({ instead: m.uid })}>
                      <Replace size={16} />
                    </button>
                    <button type="button" className="icon" aria-label={t("Remove {name}", { name: m.name })} title={t("Remove {name}", { name: m.name })} onClick={() => set({ mods: w.mods.filter((x) => x !== m) })}>
                      <Trash2 size={16} />
                    </button>
                  </li>
                );
              })}
            </ol>
          </>
        )}
        {step === 3 && (
          <>
            <dl className="facts">
              {(
                [
                  [t("Name"), w.name],
                  [t("Description"), w.about],
                  [t("Runner"), w.runner.kind === "universal" ? t("Universal") : w.runner.kind === "custom" ? `${t("Custom runner")}: ${[w.runner.name, w.runner.link].filter(Boolean).join(", ")}` : w.runner.name],
                  [t("Usage intensity"), t(INTENSITY[w.intensity]?.name ?? "")],
                ] as const
              ).map(([k, v]) => (
                <div key={k}>
                  <dt>{k}</dt>
                  <dd className="pack-text">{v}</dd>
                </div>
              ))}
            </dl>
            <h2>
              {t("Mods")} <small>{w.mods.length}</small>
            </h2>
            <ul className="pack-mods">
              {w.mods.map((m) => {
                const x = scans[m.uid];
                return (
                  <li key={m.uid} className={toDecide(x).length ? "tall" : ""}>
                    {!x ? <Loader2 size={16} className="spin" aria-label={t("Checking")} /> : x.state === "clean" || x.state === "programs" && !toDecide(x).length ? <ShieldCheck size={16} className="ok-text" aria-hidden /> : <TriangleAlert size={16} className="warn-text" aria-hidden />}
                    <div>
                      <b>{shown(m.uid, m.name, s.catalogue?.mods.find((c) => c.uid === m.uid))}</b>
                      <small>
                        {m.version ? (x?.version ?? m.version) : t("Always the newest")}
                        {x && ` · ${x.state === "clean" ? t("No program found") : x.state === "programs" ? t("Comes with a program: {list}", { list: x.programs.map((p) => p.file).join(", ") }) : x.state === "gone" ? t("This version is no longer offered") : x.state === "failed" ? tr(x.why) : t("Can only be checked once downloaded")}`}
                      </small>
                      {toDecide(x).map(({ file }) => (
                        <label key={file} className="field">
                          {t("What is {file} for, and does the mod need it?", { file: file.split("/").pop()! })}
                          <input maxLength={300} value={why(m, file)} onChange={(e) => set({ mods: w.mods.map((y) => (y === m ? { ...y, programs: [...y.programs.filter((p) => p.file !== file), { file, why: e.target.value }] } : y)) })} />
                          <small>{t("Shown as your word to everyone before they install.")}</small>
                        </label>
                      ))}
                    </div>
                  </li>
                );
              })}
            </ul>
            {id && (
              <label className="field">
                {t("What is new in this version?")}
                <textarea rows={3} maxLength={500} value={w.note} onChange={(e) => set({ note: e.target.value })} />
              </label>
            )}
            <p className="soft">{id ? t("Everyone who opens or installs this modpack gets this version from now on.") : t("Everyone with Palm can see and install it. No mod files are uploaded: each mod still comes from its author.")}</p>
            <p className="soft">发布模组包必须登录 GitHub 账号。{gh?.login ? <>当前已登录：<b>{gh.login}</b>。</> : <>当前未登录，点击上传时会提示登录。</>}</p>
            <p className="soft">点击下一步会把模组包保存为投稿 JSON，并打开作者「孤独的狼」的 GitHub Issue 页面；在 Issue 中提交（必要时把 JSON 拖进附件区），作者合并进仓库 docs/modpacks 后所有玩家都能在模组包预览中看到。</p>
          </>
        )}
        {(tried || step === 3) &&
          missing.map((x) => (
            <p key={x} className="warn-text" role="alert">
              {x}
            </p>
          ))}
        <div className="row end">
          {step > 0 && (
            <Button icon={<ArrowLeft size={15} />} onClick={() => (setTried(false), setStep(step - 1))}>
              {t("Back")}
            </Button>
          )}
          <Button kind="main" busy={busy} disabled={step === 3 && missing.length > 0} icon={step === 3 ? <Send size={15} /> : <ArrowRight size={15} />} onClick={next}>
            {step < 3 ? t("Next") : "上传到 GTA6ModManager 仓库"}
          </Button>
        </div>
      </section>
      {adding && (
        <Picker
          taken={w.mods}
          instead={w.mods.find((m) => m.uid === adding.instead)}
          onPick={(m) => {
            const mine = s.installed.find((i) => i.record.info.uid === m.uid)?.record.version;
            const one = { uid: m.uid, name: m.name, version: mine ?? m.version, programs: [] };
            set({ mods: adding.instead ? w.mods.map((x) => (x.uid === adding.instead ? one : x)) : [...w.mods, one] });
            if (adding.instead) setAdding(null);
          }}
          onClose={() => setAdding(null)}
        />
      )}
      {loginOpen && (
        <Modal
          wide
          glass
          title="登录 GitHub 后发布模组包"
          onClose={() => {
            setLoginOpen(false);
            setGhCode(null);
            void api.githubDeviceCancel().catch(() => {});
          }}
          foot={
            <>
              <Button icon={<ArrowLeft size={15} />} onClick={() => { setLoginOpen(false); setGhCode(null); void api.githubDeviceCancel().catch(() => {}); }}>
                暂不登录
              </Button>
              <Button
                icon={<ExternalLink size={15} />}
                onClick={() => void s.attempt(() => api.openUrl(TOKEN_PAGE))}
              >
                打开 GitHub 创建 Token 页面
              </Button>
            </>
          }
        >
          <p className="soft">
            模组包发布必须登录 GitHub 账号。登录信息保存在 Windows 凭据管理器，仅用于识别投稿作者；发布时仍会打开预填好的 GitHub Issue 页面，由你的 GitHub 账号提交。
          </p>
          {gh?.login ? (
            <>
              <p>
                当前已登录：<b>{gh.login}</b>
              </p>
              <div className="row">
                <Button
                  kind="main"
                  icon={<Check size={15} />}
                  onClick={() => {
                    pendingPublish.current = false;
                    setLoginOpen(false);
                    void publishRef.current();
                  }}
                >
                  已登录，继续发布
                </Button>
              </div>
            </>
          ) : (
            <>
              <label className="field">
                GitHub 访问令牌（Token）
                <input
                  type="password"
                  value={ghToken}
                  autoComplete="off"
                  spellCheck={false}
                  placeholder="粘贴 GitHub Token（无需勾选任何权限即可登录）"
                  onChange={(e) => setGhToken(e.target.value)}
                  onKeyDown={(e) => e.key === "Enter" && void signInToken()}
                />
              </label>
              <div className="row">
                <Button kind="main" busy={ghBusy} disabled={!ghToken.trim()} onClick={() => void signInToken()}>
                  使用 Token 登录
                </Button>
                {gh?.device && !ghCode && (
                  <Button busy={ghBusy} onClick={() => void signInDevice()}>
                    使用 GitHub 设备码登录
                  </Button>
                )}
              </div>
              {ghCode && (
                <p className="soft">
                  在浏览器打开的 GitHub 页面输入此设备码：<kbd className="code">{ghCode.userCode}</kbd>（正在等待你确认…）
                </p>
              )}
              <p className="soft">
                还没有 Token？点下方「打开 GitHub 创建 Token 页面」，登录 GitHub 后生成一个 Token 并复制粘贴到上面即可。
              </p>
            </>
          )}
        </Modal>
      )}
      {submitted && (
        <Modal
          wide
          glass
          title="投稿模组包到 GTA6ModManager 仓库"
          onClose={() => {
            localStorage.removeItem(key);
            onDone(submitted.id);
          }}
          foot={
            <>
              <Button
                icon={<Check size={15} />}
                onClick={() => {
                  void navigator.clipboard?.writeText(submitted.json).then(() => s.toast("已复制投稿 JSON"), () => {});
                }}
              >
                复制 JSON
              </Button>
              <Button icon={<Layers size={15} />} onClick={() => void api.reveal(submitted.path)}>
                打开文件位置
              </Button>
              <Button icon={<Send size={15} />} onClick={() => void api.openUrl(submitted.url)}>
                重新打开 GitHub 投稿页
              </Button>
              <Button
                kind="main"
                onClick={() => {
                  localStorage.removeItem(key);
                  onDone(submitted.id);
                }}
              >
                完成
              </Button>
            </>
          }
        >
          <p>
            已生成投稿文件：<code className="path">{submitted.path}</code>
          </p>
          <p className="soft">
            已在浏览器打开作者「孤独的狼」的 GitHub Issue 页面。请登录 GitHub 并点击 <b>Submit new issue</b> 提交；如果内容太长没有自动附上 JSON，请点「打开文件位置」把
            <code> {submitted.id}.json </code>拖进 Issue 的附件区上传。作者合并进仓库后，所有玩家都能在模组包预览里看到。
            <br />
            正文 JSON 不超过链接长度时会自动提交并被 GitHub Actions 收录进仓库的 <code>docs/modpacks/user-packs/</code>。
          </p>
          <label className="field">
            投稿 JSON
            <textarea rows={8} readOnly value={submitted.json} onFocus={(e) => e.currentTarget.select()} />
          </label>
        </Modal>
      )}
    </>
  );
}

/** Mods others can get too: those in Discover, and installed ones that came from there. */
function Picker({ taken, instead, onPick, onClose }: { taken: PackMod[]; instead?: PackMod; onPick: (m: ModInfo) => void; onClose: () => void }) {
  useModTextTick();
  const s = useStore();
  const [q, setQ] = useState("");
  const all = useMemo(() => {
    const mine = s.installed.map((i) => i.record.info).filter((m) => m.source !== "file");
    return [...new Map([...mine, ...(s.catalogue?.mods ?? [])].map((m) => [m.uid, m])).values()];
  }, [s.installed, s.catalogue]);
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  const hits = all.filter((m) => words.every((x) => `${m.name} ${m.author} ${named(m)}`.toLowerCase().includes(x)));
  return (
    <Modal wide title={instead ? t("Replace {name}", { name: instead.name }) : t("Add mods")} onClose={onClose} foot={<Button onClick={onClose}>{t("Done")}</Button>}>
      <label className="search">
        <Search size={19} aria-hidden />
        <input data-focus value={q} onChange={(e) => setQ(e.target.value)} placeholder={t("Search {n} GTA VI mods", { n: all.length })} aria-label={t("Search mods")} />
      </label>
      <ul className="pack-mods pack-pickable">
        {hits.slice(0, 60).map((m) => {
          const has = taken.some((x) => x.uid === m.uid);
          return (
            <li key={m.uid}>
              <Art mod={m} size="row" />
              <div>
                <b>{named(m)}</b>
                <small>{t("by {author}", { author: m.author || t("unknown") })}</small>
              </div>
              <Button icon={has ? <Check size={14} /> : <Plus size={14} />} disabled={has || taken.length >= MOST + (instead ? 1 : 0)} aria-label={t("Add {name}", { name: named(m) })} onClick={() => onPick(m)}>
                {has ? t("Added") : instead ? t("Choose") : t("Add")}
              </Button>
            </li>
          );
        })}
      </ul>
      <p className="soft">{hits.length > 60 ? t("Only the first 60 are shown. Type more of the name.") : tn(hits.length, "1 mod", "{n} mods")}</p>
    </Modal>
  );
}
