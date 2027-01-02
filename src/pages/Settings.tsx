import { useEffect, useState, type ReactNode } from "react";
import { Bug, Check, Copy, ExternalLink, EyeOff, FolderOpen, Lightbulb, Mail, Plus, ShieldAlert, Skull, UserCheck } from "lucide-react";
import { ago, api, day, versionText, pickFolder, pickLauncher, pickRunner, type Backup, type GitHub, type McpClient, type Settings } from "../api";
import { Button, Head, Link, Modal, Restart, Switch, Tabs, useStore } from "../ui";
import { MyReports } from "./Report";
import { en, t, tn, tr } from "../i18n";
import { Loaders } from "./Loaders";
import { Saves } from "./Saves";
import { NetworkSettings } from "./NetworkSettings";
import { TranslateCenter } from "./TranslateCenter";
import { CommunityHealthSettings } from "./CommunityHealth";
import { ProfilePanel, StoragePanel } from "./DataTools";

const Line = ({ name, text, children }: { name: string; text?: ReactNode; children?: ReactNode }) => (
  <div className="set">
    <div>
      <b>{name}</b>
      {text && <small>{text}</small>}
    </div>
    <div className="row">{children}</div>
  </div>
);

/** The tabs, in order. Also read by quick search. */
export const SETTINGS: [id: string, name: string][] = [
  ["folders", en("Folders")],
  ["loaders", en("Foundations")],
  ["sources", en("Mod sources")],
  ["network", "下载与网络"],
  ["translate", "翻译中心"],
  ["community", "社区健康度"],
  ["look", en("Look and sound")],
  ["behaviour", en("Behaviour")],
  ["saves", en("Game saves")],
  ["backups", en("Backups")],
  ["agents", en("AI agents")],
  ["about", en("About Palm")],
];
export const COLOURS = [
  ["sunset", en("Sunset")],
  ["ocean", en("Ocean")],
  ["orchid", en("Orchid")],
  ["palm", en("Palm leaf")],
  ["gold", en("Gold")],
  ["flamingo", en("Flamingo")],
  ["ember", en("Ember")],
  ["mint", en("Mint")],
  ["sky", en("Sky")],
  ["silver", en("Silver")],
  ["neon", en("Neon")],
  ["aurora", en("Aurora")],
  ["crimson", en("Crimson")],
  ["ice", en("Ice")],
];
/** How often a source's list is read again, in minutes. As kept in the settings and the core. */
/** How long reading a source took this round, and whether that counts as slow. */
const readTime = (ms?: number | null) =>
  ms == null ? "" : ms >= 8000 ? ` · ${t("read in {s} s, slow", { s: (ms / 1000).toFixed(1) })}` : ` · ${t("read in {s} s", { s: (ms / 1000).toFixed(1) })}`;
const READ_EVERY: [mins: number, name: string][] = [
  [15, en("Every 15 minutes")],
  [30, en("Every 30 minutes")],
  [60, en("Every hour")],
  [120, en("Every 2 hours")],
  [360, en("Every 6 hours")],
  [720, en("Every 12 hours")],
  [1440, en("Every day")],
];
const KEYS = [
  [en("Ctrl K"), en("Search for a mod, page or setting")],
  [en("Ctrl F"), en("Search on this page")],
  [en("Ctrl 1 to 5"), en("Go to a page")],
  [en("Ctrl I"), en("Your mods")],
  [en("Alt Left"), en("Back, like the Back button on a mouse")],
  [en("Left, Right"), en("Previous or next mod of the list you came from")],
];

type Ask = { title: string; text: string; go: string; run: () => Promise<unknown> };

/** Whether an AI agent may connect, how, and whether it may change mods. Off until the user turns it on. */
function Agents({ save }: { save: (p: Partial<Settings>) => Promise<boolean> }) {
  const s = useStore();
  const command = `"${s.boot.exe}" --mcp`;
  const config = JSON.stringify({ mcpServers: { gta6modmanager: { command: s.boot.exe, args: ["--mcp"] } } }, null, 2);
  const copy = (text: string) => void s.attempt(() => navigator.clipboard.writeText(text), t("Copied"));
  const [clients, setClients] = useState<McpClient[]>([]);
  const [mcpBusy, setMcpBusy] = useState("");
  const [picking, setPicking] = useState(false);
  const [chosen, setChosen] = useState<string[]>([]);
  const load = () => void api.mcpClients().then(setClients, () => {});
  useEffect(load, [s.tick, s.boot.settings.agentsOn]);
  const found = clients.filter((c) => c.installed || c.exists || c.connected);
  const missing = clients.filter((c) => !(c.installed || c.exists || c.connected));
  const names = (list: McpClient[]) => list.map((c) => c.name).join("、");
  const openPicker = () => {
    const kept = s.boot.settings.mcpChosen;
    setChosen(found.filter((c) => !c.manual && !c.connected && (kept ? kept.includes(c.id) : true)).map((c) => c.id));
    setPicking(true);
    load();
  };
  const toggle = (id: string) => setChosen((old) => (old.includes(id) ? old.filter((x) => x !== id) : [...old, id]));
  const disconnect = async (id: string) => {
    setMcpBusy(id);
    await s.attempt(async () => {
      const c = await api.mcpDisconnect(id);
      s.toast(t("Disconnected from {name}.", { name: c.name }));
    });
    load();
    setMcpBusy("");
  };
  const connectChosen = async () => {
    if (!chosen.length) return;
    setMcpBusy("batch");
    let ok = 0;
    let failed = 0;
    for (const id of chosen) {
      try {
        await api.mcpConnect(id);
        ok += 1;
      } catch {
        failed += 1;
      }
    }
    await save({ agentsOn: true, mcpChosen: chosen });
    load();
    setMcpBusy("");
    s.toast(failed ? t("Connected {ok}, {failed} failed", { ok, failed }) : t("Connected {n} AI apps. Restart them to use the connection.", { n: ok }), failed > 0);
    setPicking(false);
  };
  return (
    <section className="panel">
      <h2>{t("AI agents")}</h2>
      <p className="soft">
        {t("An AI assistant that supports the Model Context Protocol (MCP) can work with Palm: search mods, read their checks, see your installed mods and find out why an install failed.")}
      </p>
      <Line name={t("Let AI agents connect")} text={t("Off: an agent can read and change nothing. What an agent reads goes to the company that runs it.")}>
        <Switch on={s.boot.settings.agentsOn} label={t("Let AI agents connect")} onChange={(v) => void save({ agentsOn: v })} />
      </Line>
      {s.boot.settings.agentsOn && (
        <>
          <Line
            name={t("AI agents may change mods")}
            text={t("Lets a connected agent install, update, switch and uninstall mods, with the same checks and backups as your own clicks. It can never install past a conflict.")}
          >
            <Switch on={s.boot.settings.agentsMayChange} label={t("AI agents may change mods")} onChange={(v) => void save({ agentsMayChange: v })} />
          </Line>
          <Line name={t("Command")} text={<span className="path">{command}</span>}>
            <Button icon={<Copy size={15} />} onClick={() => copy(command)}>
              {t("Copy")}
            </Button>
          </Line>
          <Line name={t("For an MCP client's settings")} text={t("Paste this where your assistant lists its MCP servers, often a file named like mcp.json.")}>
            <Button icon={<Copy size={15} />} onClick={() => copy(config)}>
              {t("Copy")}
            </Button>
          </Line>
          <pre className="log snippet">{config}</pre>
          <p className="soft">
            {t("Scripts run the same tools with JSON output:")} <span className="path">GTA6ModManager.exe --json</span> {t("lists them,")} <span className="path">GTA6ModManager.exe --json status</span> {t("runs one.")}
          </p>
          <h3>{t("One-click connect")}</h3>
          <p className="soft">{t("Finds the AI apps on this PC. Press the button, tick what to connect and the manager writes itself into their settings.")}</p>
          <div className="row">
            <Button kind="main" onClick={openPicker}>
              {t("One-click connect…")}
            </Button>
            <span className="soft">{t("Found on this PC: {names}", { names: found.length ? names(found) : t("none yet") })}</span>
          </div>
          <h3>{t("How to connect an AI assistant")}</h3>
          <ol className="mcp-guide">
            <li>{t("Turn on Let AI agents connect above; connecting turns it on for you.")}</li>
            <li>{t("Press One-click connect: the window lists the AI apps found on this PC. Tick the ones to connect and press Connect selected; your choice is saved. Apps that take only a pasted JSON, such as Doubao, show a Copy JSON button right there.")}</li>
            <li>{t("Restart the AI client so that it reads its settings again.")}</li>
            <li>{t("Ask it, for example: search the GTA6 mods for bank heist, or which mods do I have installed.")}</li>
            <li>{t("To let it install, update, switch and uninstall mods, turn on AI agents may change mods as well.")}</li>
          </ol>
        </>
      )}
      {picking && (
        <Modal
          title={t("One-click connect")}
          onClose={() => setPicking(false)}
          wide
          glass
          foot={
            <>
              <Button onClick={() => setPicking(false)}>{t("Cancel")}</Button>
              <Button kind="main" busy={mcpBusy === "batch"} disabled={!chosen.length} onClick={() => void connectChosen()}>
                {t("Connect selected")}
              </Button>
            </>
          }
        >
          <p className="soft">{t("These AI apps were found on this PC. Tick the ones to connect: the manager writes itself into their settings. Your choice is saved for next time.")}</p>
          {found.length ? (
            <ul className="mcp-pick">
              {found.map((c) => (
                <li key={c.id} className={c.connected ? "on" : undefined}>
                  {c.manual || c.connected ? (
                    <span className="mcp-check fixed" aria-hidden>
                      {c.connected && <Check size={13} />}
                    </span>
                  ) : (
                    <button type="button" role="checkbox" aria-checked={chosen.includes(c.id)} aria-label={c.name} className="mcp-check" onClick={() => toggle(c.id)}>
                      {chosen.includes(c.id) && <Check size={13} />}
                    </button>
                  )}
                  <div className="mcp-what">
                    <b>{c.name}</b>
                    <small className={c.manual ? "" : "path"}>{c.manual ? t("Found on this PC. This app takes the JSON above: copy it into its own MCP settings.") : c.path}</small>
                  </div>
                  {c.connected ? (
                    <div className="row">
                      <span className="mcp-state on">{t("Connected")}</span>
                      <Button busy={mcpBusy === c.id} onClick={() => void disconnect(c.id)}>
                        {t("Disconnect")}
                      </Button>
                    </div>
                  ) : c.manual ? (
                    <Button icon={<Copy size={14} />} onClick={() => copy(config)}>
                      {t("Copy JSON")}
                    </Button>
                  ) : (
                    <span className="mcp-state">{t("Not connected")}</span>
                  )}
                </li>
              ))}
            </ul>
          ) : (
            <p className="soft">{t("No AI app was found on this PC yet. Install one or paste the JSON above into its own MCP settings.")}</p>
          )}
          {missing.length > 0 && <p className="soft">{t("Not found on this PC: {names}", { names: names(missing) })}</p>}
        </Modal>
      )}
    </section>
  );
}
/** Our own repository (author 孤独的狼), shown on the About page. */
const OUR_REPO = "https://github.com/xie2582029488/GTA6ModManager";
const PALM_REPO = "https://github.com/signup098ezxs/Palm";
const TOKEN_PAGE = "https://github.com/settings/personal-access-tokens/new";

/** Optional: signed in, GitHub answers 5,000 requests an hour instead of 60. */
function GitHubSignIn() {
  const s = useStore();
  const [gh, setGh] = useState<GitHub | null>(null);
  const [token, setToken] = useState("");
  const [code, setCode] = useState<{ userCode: string; uri: string } | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => void api.github().then(setGh, () => {}), [s.tick]);
  if (!gh) return null;
  const signIn = async () => {
    setBusy(true);
    await s.attempt(async () => {
      const g = await api.githubSignIn(token);
      setGh(g);
      setToken("");
      s.toast(t("Signed in to GitHub as {login}", { login: g.login ?? "" }));
    });
    setBusy(false);
  };
  const device = async () => {
    await s.attempt(async () => {
      const c = await api.githubDeviceStart();
      setCode(c);
      await api.openUrl(c.uri);
      const g = await api.githubDeviceWait();
      setGh(g);
      s.toast(t("Signed in to GitHub as {login}", { login: g.login ?? "" }));
    });
    setCode(null);
  };
  return (
    <>
      <Line
        name={t("GitHub sign-in")}
        text={
          <>
            {gh.login
              ? t("Signed in as {login}. GitHub now allows 5,000 requests an hour instead of 60.", { login: gh.login })
              : t("Optional. GitHub allows Palm 60 requests an hour without it, 5,000 with it. Palm only reads public data.")}{" "}
            {t("The token is kept in the Windows Credential Manager, not in Palm's settings.")}
            {gh.dropped && <span className="bad-text"> {tr("GitHub no longer accepts your sign-in, so Palm signed you out. Sign in again in Settings, Mod sources.")}</span>}
          </>
        }
      >
        {gh.login ? (
          <Button onClick={() => void s.attempt(async () => setGh(await api.githubSignOut()), t("Signed out of GitHub"))}>{t("Sign out")}</Button>
        ) : (
          gh.device &&
          !code && (
            <Button kind="main" icon={<ExternalLink size={15} />} onClick={() => void device()}>
              {t("Sign in with GitHub")}
            </Button>
          )
        )}
      </Line>
      {code && (
        <Line name={t("Enter this code on GitHub")} text={t("GitHub's page opened in your browser. Palm signs in by itself once you have entered the code there.")}>
          <kbd className="code">{code.userCode}</kbd>
          <Button icon={<Copy size={15} />} onClick={() => void s.attempt(() => navigator.clipboard.writeText(code.userCode), t("Copied"))}>
            {t("Copy")}
          </Button>
          <Button kind="quiet" onClick={() => void api.githubDeviceCancel()}>
            {t("Cancel")}
          </Button>
        </Line>
      )}
      {!gh.login && !code && (
        <Line
          name={t("Sign in with a token")}
          text={
            <>
              {t("A token without any permission is enough.")} <Link url={TOKEN_PAGE}>{t("Create one on GitHub")}</Link>
            </>
          }
        >
          <input
            type="password"
            value={token}
            autoComplete="off"
            spellCheck={false}
            placeholder={t("Paste the token")}
            aria-label={t("GitHub token")}
            onChange={(e) => setToken(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && token.trim() && void signIn()}
          />
          <Button busy={busy} disabled={!token.trim()} onClick={() => void signIn()}>
            {t("Sign in")}
          </Button>
        </Line>
      )}
    </>
  );
}

export function SettingsPage() {
  const s = useStore();
  const set = s.boot.settings;
  const view = s.views.settings ?? "folders";
  const [backups, setBackups] = useState<Backup[]>([]);
  const [log, setLog] = useState<string | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [danger, setDanger] = useState(false);
  const [uninstallAsk, setUninstallAsk] = useState(false);
  const [uninstallData, setUninstallData] = useState(false);
  const [busy, setBusy] = useState(false);
  /** The little form for a source the user adds: its name and the address of its JSON list. */
  const [sourceForm, setSourceForm] = useState<{ name: string; url: string } | null>(null);
  useEffect(() => {
    void api.backups().then(setBackups);
  }, [s.tick]);

  const save = async (p: Partial<Settings>) => {
    const ok = await s.attempt(async () => s.setBoot(await api.saveSettings({ ...set, ...p })));
    if (ok) await s.reload();
    return ok;
  };
  /** Discover lists mods that are only a program while they are allowed. */
  const programs = async (allowPrograms: boolean) => {
    if (await save({ allowPrograms })) void s.refreshCatalogue(false);
  };
  const addSource = async () => {
    if (!sourceForm || !sourceForm.url.trim()) return;
    const ok = await save({ customSources: [...(set.customSources ?? []), { id: "", name: sourceForm.name.trim(), url: sourceForm.url.trim() }] });
    if (ok) {
      setSourceForm(null);
      void s.refreshCatalogue(false);
    }
  };
  const dropSource = async (id: string) => {
    if (await save({ customSources: (set.customSources ?? []).filter((x) => x.id !== id) })) void s.refreshCatalogue(false);
  };
  const folder = async (title: string, k: "modsDir" | "gameDir" | "downloadDir") => {
    const p = await pickFolder(title);
    if (p) await save({ [k]: p });
  };
  const toggle = (k: "reduceMotion" | "sounds" | "refreshOnStart" | "deleteAfterInstall" | "startupNotice" | "loadersByHand" | "fetchLoaders" | "pagesInBrowser", name: string, text?: string) => (
    <Line name={name} text={text}>
      <Switch on={set[k]} label={name} onChange={(v) => void save({ [k]: v })} />
    </Line>
  );

  return (
    <>
      <Head title={t("Settings")} />
      <Tabs label={t("Settings")} value={view} onChange={(v) => s.setView("settings", v)} items={SETTINGS.map(([id, name]) => [id, t(name)])} />
      {view === "folders" && (
        <section className="panel">
          <h2>{t("Folders")}</h2>
          <p className="soft">{t("Palm doesn't include or download GTA VI. Supply your own game files, then set your folders so Palm knows where to install mods.")}</p>
          <Line
            name={s.boot.runner ? t("Runner: {name}", { name: s.boot.runner.name }) : t("Runner")}
            text={
              <>
                <span className="path">{set.runnerExe ?? t("Not set")}</span>.{" "}
                {t("Palm installs mods here. Choosing another one, such as Shadder's engine, keeps this one in the list below.")}
              </>
            }
          >
            {s.boot.runnerError && <span className="bad-text">{tr(s.boot.runnerError)}</span>}
            <Button onClick={() => void pickRunner().then((p) => (p ? save({ runnerExe: p }) : false))}>{t("Choose another")}</Button>
          </Line>
          {s.boot.targets
            .filter((x) => !x.current)
            .map((x) => (
              <Line key={x.exe} name={t("Also set up: {name}", { name: x.name })} text={<><span className="path">{x.exe}</span>. {tn(x.mods, "1 mod tracked there.", "{n} mods tracked there.")}</>}>
                <Button kind="quiet" onClick={() => void s.attempt(async () => s.setBoot(await api.forgetTarget(x.exe)), t("{name} removed from the list. Its mods stay.", { name: x.name }))}>
                  {t("Remove from list")}
                </Button>
                <Button onClick={() => void s.useRunner(x.exe)}>{t("Use {name}", { name: x.name })}</Button>
              </Line>
            ))}
          <Line
            name={t("Game folder")}
            text={
              <>
                <span className="path">{set.gameDir ?? t("Not set")}</span>. {t("Changed only when you let a mod replace game files.")}
              </>
            }
          >
            {s.boot.gameError && <span className="bad-text">{tr(s.boot.gameError)}</span>}
            <Button onClick={() => void folder(t("Choose your GTA VI folder"), "gameDir")}>{t("Change")}</Button>
          </Line>
          <Line
            name={t("Launcher")}
            text={
              s.boot.launcher ? (
                <>
                  <span className="path">{s.boot.launcher.path}</span>.{" "}
                  {s.boot.launcher.direct ? t("Play starts the game with its saved settings.") : t("Palm opens it and you press Play there.")}
                </>
              ) : (
                t("Not set. Choose the program you start the game with, so Palm can open it for you.")
              )
            }
          >
            {set.launcherExe && (
              <Button kind="quiet" onClick={() => void save({ launcherExe: null })}>
                {t("Find it for me")}
              </Button>
            )}
            <Button onClick={() => void pickLauncher().then((p) => (p ? save({ launcherExe: p }) : false))}>{t("Change")}</Button>
          </Line>
          <Line
            name={t("Separate mods folder")}
            text={
              set.modsDir ? (
                <span className="path">{set.modsDir}</span>
              ) : (
                t("Only needed if you set one in your runner too. Otherwise the runner's own mods folder is used.")
              )
            }
          >
            {set.modsDir && (
              <Button kind="quiet" onClick={() => void save({ modsDir: null })}>
                {t("Use the runner's own")}
              </Button>
            )}
            <Button onClick={() => void folder(t("Choose your mods folder"), "modsDir")}>{t("Change")}</Button>
          </Line>
          <Line
            name={t("Download folder")}
            text={
              <>
                <span className="path">{set.downloadDir}</span>
                {s.boot.defaultDownloadDir && set.downloadDir !== s.boot.defaultDownloadDir && ` · ${t("Default: {path}", { path: s.boot.defaultDownloadDir })}`}
              </>
            }
          >
            {s.boot.defaultDownloadDir && set.downloadDir !== s.boot.defaultDownloadDir && (
              <Button kind="quiet" onClick={() => void save({ downloadDir: s.boot.defaultDownloadDir! })}>
                {t("Use default")}
              </Button>
            )}
            <Button onClick={() => void folder(t("Choose a download folder"), "downloadDir")}>{t("Change")}</Button>
          </Line>
          <Line name={t("Search again")} text={t("Look for your runner and your game on every drive.")}>
            <Button onClick={() => void save({ onboarded: false })}>{t("Open setup")}</Button>
          </Line>
        </section>
      )}

      {view === "loaders" && (
        <section className="panel">
          <h2>{s.boot.runner ? t("Foundations in {name}", { name: s.boot.runner.name }) : t("Foundations")}</h2>
          <p className="soft">{t("Most mods run on VISE or ViceHook. Both can be installed side by side.")}</p>
          <Loaders />
          {toggle("loadersByHand", t("Update VISE and ViceHook only on their own button"), t("Update all leaves them out, because a new loader can break mods that worked before."))}
          {toggle("fetchLoaders", t("Get a missing VISE or ViceHook with the mod that needs it"), t("Without this, Palm asks before it installs one."))}
        </section>
      )}

      {view === "sources" && (
        <section className="panel">
          <h2>{t("Mod sources")}</h2>
          <p className="soft">
            {t("Palm uses only sites with real GTA VI mods, last checked by hand on {date}. A mod appears in Discover once Palm has found that it is for GTA VI and has a file to install.", { date: day(s.boot.sources[0].checked) })}
          </p>
          <Line
            name={t("Read each source every")}
            text={t("How long a source's mod list counts as current before its site is asked again. New mods show up after that at the latest. The app reads by itself while it is open; the ↻ button on the market always asks right away.")}
          >
            <select
              value={set.sourceRefreshMins || 60}
              aria-label={t("Read each source every")}
              onChange={async (e) => {
                // The next read uses the new time at once: a list older than it is asked for again.
                if (await save({ sourceRefreshMins: Number(e.target.value) })) void s.refreshCatalogue(false);
              }}
            >
              {READ_EVERY.map(([mins, name]) => (
                <option key={mins} value={mins}>
                  {t(name)}
                </option>
              ))}
            </select>
          </Line>
          <Line
            name={t("Prefer fast sources")}
            text={t("A source whose last real read took 8 seconds or longer is answered from its cache during automatic refreshes, so it no longer holds the others up. The ↻ button on the market still asks every site again.")}
          >
            <Switch on={set.autoFastSources ?? true} label={t("Prefer fast sources")} onChange={(v) => void save({ autoFastSources: v })} />
          </Line>
          {s.boot.sources.map((x) => {
            const state = s.catalogue?.sources.find((i) => i.id === x.id);
            return (
              <Line
                key={x.id}
                name={x.name}
                text={
                  <>
                    {tr(x.access)} <Link url={x.home}>{t("Visit site")}</Link>
                    {state?.fetchedAt ? `. ${t("{n} mods, read {when}.", { n: state.count, when: ago(state.fetchedAt) })}` : ""}{readTime(state?.tookMs)}{state?.skipped ? ` · ${t("slow, answered from cache")}` : state?.slow ? ` · ${t("slow source")}` : ""}
                  </>
                }
              >
                <Switch
                  on={x.optional ? set.sourcesOn.includes(x.id) : !set.sourcesOff.includes(x.id)}
                  label={t("Use {name}", { name: x.name })}
                  onChange={async (on) => {
                    // Each list names the sources that differ from how they start out.
                    const list = x.optional ? "sourcesOn" : "sourcesOff";
                    const rest = set[list].filter((i) => i !== x.id);
                    if (await save({ [list]: on === !!x.optional ? [...rest, x.id] : rest })) await s.refreshCatalogue(false);
                  }}
                />
              </Line>
            );
          })}
          {(s.boot.customSources ?? []).map((x) => {
            const state = s.catalogue?.sources.find((i) => i.id === x.id);
            const why = state?.error ? ` ${tr(state.error)}` : "";
            return (
              <Line
                key={x.id}
                name={x.name}
                text={
                  <>
                    <span className="path">{x.home}</span>
                    {state?.fetchedAt ? `. ${t("{n} mods, read {when}.", { n: state.count, when: ago(state.fetchedAt) })}` : why || `. ${tr(x.access)}`}{readTime(state?.tookMs)}{state?.skipped ? ` · ${t("slow, answered from cache")}` : state?.slow ? ` · ${t("slow source")}` : ""}
                  </>
                }
              >
                <Button kind="quiet" onClick={() => void dropSource(x.id)}>
                  {t("Remove")}
                </Button>
              </Line>
            );
          })}
          <Line name={t("Your own sources")} text={t("Add a site that publishes its GTA VI mods as one JSON list, shaped like Vre+'s (vreone.cn/api/tequila/mods.json).")}>
            <Button icon={<Plus size={15} />} onClick={() => setSourceForm({ name: "", url: "" })}>
              {t("Add a source")}
            </Button>
          </Line>
          {toggle("pagesInBrowser", t("Open mod pages in my browser"), t("For sites that let only people download. Your browser can translate the page. Palm then takes the file from your Downloads folder."))}
          <GitHubSignIn />
          <Line name={t("Saved listings and pictures")} text={t("Palm keeps these so it asks each site as little as possible.")}>
            <Button onClick={() => void s.attempt(api.clearCache, t("Cleared"))}>{t("Clear")}</Button>
          </Line>
        </section>
      )}

      {view === "network" && <NetworkSettings />}
      {view === "translate" && <TranslateCenter />}
      {view === "community" && <CommunityHealthSettings />}

      {view === "look" && (
        <section className="panel">
          <h2>{t("Look and sound")}</h2>
          <Line name={t("Language")} text={t("Automatic follows the Windows language.")}>
            <select value={set.language} onChange={(e) => void save({ language: e.target.value as Settings["language"] })} aria-label={t("Language")}>
              <option value="auto">{t("Automatic")}</option>
              <option value="en">English</option>
              <option value="de">Deutsch</option>
              <option value="zh">中文</option>
            </select>
          </Line>
          <Line
            name={t("Interface scale")}
            text={
              <>
                {t("Makes everything in the window larger or smaller.")} {t("Automatic shrinks the interface when the window is small so buttons and text are not cut off.")}
              </>
            }
          >
            <select
              value={!set.uiScale || set.uiScale === "auto" ? "auto" : set.uiScale}
              onChange={(e) => void save({ uiScale: e.target.value })}
              aria-label={t("Interface scale")}
            >
              <option value="auto">{t("Automatic")}</option>
              {["90", "100", "110", "125", "150"].map((v) => (
                <option key={v} value={v}>
                  {v}%
                </option>
              ))}
            </select>
          </Line>
          <Line name={t("Colours")}>
            <div className="chips" role="group" aria-label={t("Colours")}>
              {COLOURS.map(([id, name]) => (
                <button
                  key={id}
                  type="button"
                  className="swatch"
                  data-accent={id}
                  aria-pressed={set.accent === id}
                  onClick={() => void save({ accent: id })}
                >
                  {t(name)}
                </button>
              ))}
            </div>
          </Line>
          {toggle("sounds", t("Interface sounds"))}
          {toggle("reduceMotion", t("Reduce motion"))}
          <Line name={t("Keep in the tray when the window is closed")} text={t("The tray icon brings the window back with a click; Quit there ends the program.")}>
            <Switch on={set.tray ?? true} label={t("Keep in the tray when the window is closed")} onChange={(v) => void save({ tray: v })} />
          </Line>
          <Line name={t("Start GTA6 Mod Manager with Windows")} text={t("Only adds an entry to your own start-up list; turn it off here any time.")}>
            <Switch on={!!set.autoStart} label={t("Start GTA6 Mod Manager with Windows")} onChange={(v) => void save({ autoStart: v })} />
          </Line>
          <Line name={t("Global hotkey to bring the window back")} text={t("Works from any program and while the window waits in the tray. If another program already uses the key, nothing changes and a message says so.")}>
            <select value={set.hotkey ?? "Ctrl+Alt+G"} aria-label={t("Global hotkey to bring the window back")} onChange={(e) => void save({ hotkey: e.target.value })}>
              <option value="off">{t("Off")}</option>
              {["Ctrl+Alt+G", "Ctrl+Shift+G", "Ctrl+Alt+M", "Alt+F9", "F9"].map((h) => (
                <option key={h} value={h}>
                  {h}
                </option>
              ))}
            </select>
          </Line>
        </section>
      )}

      {view === "behaviour" && (
        <section className="panel">
          <h2>{t("Behaviour")}</h2>
          <Line name={t("Open Palm on")}>
            <select value={set.startPage} onChange={(e) => void save({ startPage: e.target.value })} aria-label={t("Start page")}>
              <option value="home">{t("Home")}</option>
              <option value="discover">{t("Discover")}</option>
              <option value="installed">{t("Your mods")}</option>
            </select>
          </Line>
          {toggle("refreshOnStart", t("Check installed mods for updates at start"))}
          {toggle("startupNotice", t("Show the game files notice at start"), t("Palm does not include GTA VI. You supply your own game files."))}
          {toggle("deleteAfterInstall", t("Delete the download after installing"))}
          <Line
            name={t("Block programs (.exe) that come with mods")}
            text={
              set.allowPrograms ? (
                <b className="bad-text">{t("Blocking is off. This is not safe: a program from a mod can harm your PC. Turn it back on.")}</b>
              ) : (
                t("Recommended. When a mod brings a program, Palm asks whether to install the mod with or without it. VISE and ViceHook are not affected.")
              )
            }
          >
            <Switch on={!set.allowPrograms} label={t("Block programs (.exe) that come with mods")} onChange={(v) => (v ? void programs(false) : setDanger(true))} />
          </Line>
          {!set.allowPrograms &&
            set.allowedPrograms.map((a) => (
              <Line key={a.uid} name={a.name} text={a.without ? t("Palm leaves the program out of this mod.") : t("You allowed the program in this mod.")}>
                <Button onClick={() => void save({ allowedPrograms: set.allowedPrograms.filter((x) => x.uid !== a.uid) })}>{a.without ? t("Ask me again") : t("Block it again")}</Button>
              </Line>
            ))}
        </section>
      )}

      {view === "saves" && <Saves />}

      {view === "backups" && (
        <>
        <section className="panel">
          <h2>{t("Backups")}</h2>
          <p className="soft">{t("Palm copies every file before it replaces or removes it.")}</p>
          <Line name={t("Keep backups for")} text={t("Originals that an installed mod replaced are always kept.")}>
            <select
              value={set.backupDays}
              onChange={(e) => void save({ backupDays: Number(e.target.value) })}
              aria-label={t("Keep backups for")}
            >
              <option value={0}>{t("Until I delete them")}</option>
              <option value={30}>{t("{n} days", { n: 30 })}</option>
              <option value={90}>{t("{n} days", { n: 90 })}</option>
            </select>
            <Button
              disabled={!backups.length}
              onClick={() =>
                setAsk({
                  title: t("Delete old backups?"),
                  text: t("You will no longer be able to undo past updates and uninstalls. Originals that installed mods still need are kept. This cannot be undone."),
                  go: t("Delete backups"),
                  run: async () => {
                    const n = await api.purge(0);
                    s.toast(tn(n, "1 backup deleted", "{n} backups deleted"));
                    await s.reload();
                  },
                })
              }
            >
              {t("Delete all")}
            </Button>
          </Line>
          {backups.map((b) => (
            <Line key={b.id} name={tr(b.label)} text={`${day(b.at)}, ${tn(b.files.length, "1 file", "{n} files")}`}>
              {b.record ? (
                <Button
                  disabled={s.boot.runner?.running}
                  onClick={() =>
                    setAsk({
                      title: t('Undo "{label}"?', { label: tr(b.label) }),
                      text: t("Palm puts these files back the way they were. What is there now is backed up first."),
                      go: t("Undo"),
                      run: async () => {
                        await api.restore(b.id);
                        s.toast(t("Put back"));
                        await s.reload();
                      },
                    })
                  }
                >
                  {t("Undo")}
                </Button>
              ) : (
                <small>{t("Originals. Uninstall the mod to put them back.")}</small>
              )}
            </Line>
          ))}
        </section>
        <ProfilePanel />
        <StoragePanel />
        </>
      )}

      {view === "agents" && <Agents save={save} />}

      {view === "about" && (
        <section className="panel">
          <h2>{t("GTA6 模组管理器")} {versionText(s.boot)}</h2>
          <dl className="facts">
            <div>
              <dt>{t("Author")}</dt>
              <dd>孤独的狼</dd>
            </div>
            <div>
              <dt>{t("Original project")}</dt>
              <dd>{t("Based on the open-source project Palm (its authors and contributors, Stefan Knaak (@corgan2222) among them). This build is an unofficial derivative by 孤独的狼, not a release of the original authors. MIT License.")}</dd>
            </div>
          </dl>
          <Line name={t("Update Palm automatically")} text={t("Checked when Palm starts. New versions come from Palm's own GitHub releases. A Palm two or more releases behind must be updated, even with this off.")}>
            <Button
              onClick={() =>
                void s.attempt(async () => {
                  const v = (await api.appUpdate())?.version ?? null;
                  s.setPalmUpdate(v);
                  s.toast(v ? t("Palm {version} is ready to install", { version: v }) : t("You have the newest version"));
                })
              }
            >
              {t("Check now")}
            </Button>
            <Switch on={set.autoUpdate} label={t("Update Palm automatically")} onChange={(v) => void save({ autoUpdate: v })} />
          </Line>
          <Line name="QQ 群" text="GTA6 模组管理器交流群：1140207081，欢迎反馈问题、建议与模组包投稿。">
            <kbd className="code">1140207081</kbd>
            <Button
              icon={<Copy size={15} />}
              onClick={() => void s.attempt(() => navigator.clipboard.writeText("1140207081"), t("Copied"))}
            >
              复制群号
            </Button>
          </Line>
          <Line name={t("Source code")} text={<span className="path">{OUR_REPO}</span>}>
            <Button icon={<ExternalLink size={15} />} onClick={() => void s.attempt(() => api.openUrl(OUR_REPO))}>
              {t("Source code")}
            </Button>
          </Line>
          <Line name={t("Original project source")} text={<span className="path">{PALM_REPO}</span>}>
            <Button icon={<ExternalLink size={15} />} onClick={() => void s.attempt(() => api.openUrl(PALM_REPO))}>
              {t("Original project source")}
            </Button>
          </Line>
          <Line name={t("Suggest a feature")} text={t("Tell the developers what this manager is missing or what should work better. Your suggestion and setup go into one report you can read before sending.")}>
            <Button icon={<Lightbulb size={15} />} onClick={() => s.suggest()}>
              {t("Suggest a feature")}
            </Button>
          </Line>
          <Line name="QQ 邮箱反馈" text="发送建议、问题或模组包投稿到 2582029488@qq.com，点击按钮会自动打开 QQ 邮箱写信页面。">
            <Button icon={<Mail size={15} />} onClick={() => void s.attempt(() => api.openUrl("https://mail.qq.com/cgi-bin/qm_share?t=qm_mailme&email=2582029488%40qq.com"))}>
              QQ 邮箱反馈
            </Button>
          </Line>
          <Line name={t("Report a problem")} text={t("Palm adds its log and your setup. You see all of it first, and nothing is sent without your yes.")}>
            <Button kind="main" icon={<Bug size={15} />} onClick={() => s.report()}>
              {t("Report a problem")}
            </Button>
          </Line>
          <Line
            name={t("Uninstall GTA6 Mod Manager")}
            text={t("Closes the manager and removes its program files, shortcuts and start-up entry. Mods installed in the game are not touched.")}
          >
            <Button kind="danger" icon={<Skull size={15} />} onClick={() => setUninstallAsk(true)}>
              {t("Uninstall")}
            </Button>
          </Line>
          <Line name={t("Send crash reports")} text={t("When the game or Palm crashes, Palm sends a report to its developer by itself. Off unless you said yes.")}>
            <Switch on={set.crashReports === true} label={t("Send crash reports")} onChange={(v) => void save({ crashReports: v })} />
          </Line>
          <MyReports onError={(e) => s.toast(e, true)} />
          <Line name={t("Log and diagnostics")} text={t("For reporting a problem. Your user folder name is left out of the diagnostics text.")}>
            <Button onClick={() => void api.log().then(setLog)}>{t("View log")}</Button>
            <Button
              icon={<Copy size={15} />}
              onClick={() => void s.attempt(async () => navigator.clipboard.writeText(await api.diagnostics()), t("Copied"))}
            >
              {t("Copy diagnostics")}
            </Button>
            <Button icon={<FolderOpen size={15} />} onClick={() => void s.attempt(() => api.reveal(s.boot.dataDir))}>
              {t("Data folder")}
            </Button>
          </Line>
          <h2>{t("Keyboard")}</h2>
          <dl className="facts">
            {KEYS.map(([k, what]) => (
              <div key={k}>
                <dt>
                  <kbd>{t(k)}</kbd>
                </dt>
                <dd>{t(what)}</dd>
              </div>
            ))}
          </dl>
          <p className="soft">{t("You can also drop a mod file anywhere on Palm to install it.")}</p>
        </section>
      )}

      <Restart />
      {log !== null && (
        <Modal wide title={t("Log")} onClose={() => setLog(null)}>
          <pre className="log">{log || t("Empty")}</pre>
        </Modal>
      )}
      {sourceForm && (
        <Modal
          title={t("Add a source")}
          onClose={() => setSourceForm(null)}
          foot={
            <>
              <Button onClick={() => setSourceForm(null)}>{t("Cancel")}</Button>
              <Button kind="main" disabled={!/^https:\/\/\S+$/.test(sourceForm.url.trim())} onClick={() => void addSource()}>
                {t("Add")}
              </Button>
            </>
          }
        >
          <label className="field">
            {t("Source name")}
            <input data-focus value={sourceForm.name} maxLength={40} onChange={(e) => setSourceForm({ ...sourceForm, name: e.target.value })} placeholder="Vre+" />
          </label>
          <label className="field">
            {t("Address of the JSON list")}
            <input value={sourceForm.url} spellCheck={false} onChange={(e) => setSourceForm({ ...sourceForm, url: e.target.value })} placeholder="https://example.com/mods.json" />
          </label>
          <p className="soft">{t("Nobody has reviewed a source you add yourself. Only add lists you trust: their names, texts and pictures are shown in Discover as written there.")}</p>
        </Modal>
      )}
      {uninstallAsk && (
        <Modal
          title={t("Uninstall GTA6 Mod Manager")}
          onClose={() => setUninstallAsk(false)}
          foot={
            <>
              <Button onClick={() => setUninstallAsk(false)}>{t("Cancel")}</Button>
              <Button kind="danger" onClick={() => void s.attempt(() => api.uninstallApp(uninstallData))}>
                {t("Uninstall")}
              </Button>
            </>
          }
        >
          <p className="soft">{t("Closes the manager and removes its program files, shortcuts and start-up entry. Mods installed in the game are not touched.")}</p>
          <Line name={t("Also delete settings, cache and the default Downloads folder")}>
            <Switch on={uninstallData} label={t("Also delete settings, cache and the default Downloads folder")} onChange={setUninstallData} />
          </Line>
        </Modal>
      )}
      {danger && (
        <Modal
          wide
          title={t("Turn off program blocking?")}
          onClose={() => setDanger(false)}
          foot={
            <>
              <Button
                kind="danger"
                onClick={() => {
                  setDanger(false);
                  void programs(true);
                }}
              >
                {t("Turn it off anyway")}
              </Button>
              <Button kind="main" data-focus onClick={() => setDanger(false)}>
                {t("Keep blocking on")}
              </Button>
            </>
          }
        >
          <div className="unsafe">
            <div className="unsafe-top">
              <i aria-hidden />
              <ShieldAlert size={54} strokeWidth={1.6} aria-hidden />
              <strong>{t("This is not safe")}</strong>
              <p>{t("You should not do this. It is strongly not recommended.")}</p>
            </div>
            <ul>
              <li>
                <Skull size={20} aria-hidden />
                <b>{t("It can do anything")}</b>
                <span>{t("A program (.exe) can steal passwords, delete your files or install a virus.")}</span>
              </li>
              <li>
                <EyeOff size={20} aria-hidden />
                <b>{t("Palm cannot check it")}</b>
                <span>{t("Nobody can promise it is safe. Good reviews and many downloads prove nothing.")}</span>
              </li>
              <li>
                <UserCheck size={20} aria-hidden />
                <b>{t("Only for authors you trust")}</b>
                <span>{t("This exists for the few mods that are programs and really are safe.")}</span>
              </li>
            </ul>
            <p>{t("Palm installs and updates these programs with their mods, but never starts one. You or the mod can, at your own risk.")}</p>
          </div>
        </Modal>
      )}
      {ask && (
        <Modal
          title={ask.title}
          locked={busy}
          onClose={() => setAsk(null)}
          foot={
            <>
              <Button disabled={busy} onClick={() => setAsk(null)}>
                {t("Cancel")}
              </Button>
              <Button
                kind="main"
                busy={busy}
                onClick={async () => {
                  setBusy(true);
                  const ok = await s.attempt(ask.run);
                  setBusy(false);
                  if (ok) setAsk(null);
                }}
              >
                {ask.go}
              </Button>
            </>
          }
        >
          <p>{ask.text}</p>
        </Modal>
      )}
    </>
  );
}
