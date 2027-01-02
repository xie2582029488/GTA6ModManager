import { useEffect, useMemo, useRef, useState } from "react";
import { Copy, Download, Pencil, Search, Share2, Upload, Wand2 } from "lucide-react";
import { api, VICEHOOK, type KeyUse, type ModKeys } from "../api";
import { Button, Head, Modal, Switch, useStore } from "../ui";
import { fields, setValue } from "../ini";
import { keyCode, keyText, codeName } from "../keyname";
import { Options } from "./Installed";
import { KeyPicker, Keyboard, own, mouseName } from "./Keyboard";
import { keyLabel } from "./Loaders";
import { StreamDeck } from "./StreamDeck";
import { t, tn, tr } from "../i18n";
import { said, useModTextTick } from "../modtext";
import { useLiveMany } from "../live";

const isMouseKey = (v: string) => /^(Mouse[1-5]|Wheel(Up|Down))$/i.test(v.trim());
const canonMouse = (v: string) => {
  const s = v.trim();
  const m = /^mouse([1-5])$/i.exec(s);
  if (m) return `Mouse${m[1]}`;
  const w = /^wheel(up|down)$/i.exec(s);
  if (w) return `Wheel${w[1][0].toUpperCase()}${w[1].slice(1).toLowerCase()}`;
  return v;
};
const keyShow = (v: string) => (isMouseKey(v) ? mouseName(canonMouse(v)) : keyLabel(v));

/** Mod name in Chinese for the key list, dialogs and clash warnings. */
function shownModName(s: ReturnType<typeof useStore>, m: ModKeys): string {
  if (m.uid === "runner") return m.name === "Runner" || m.name === "runner" ? "启动器" : m.name;
  if (m.uid === "palm") return "GTA6 模组管理器";
  if (m.uid.startsWith("game:")) return m.name;
  const info = s.catalogue?.mods.find((x) => x.uid === m.uid) ?? s.installed.find((i) => i.record.info.uid === m.uid)?.record.info;
  if (info) return said(info).name;
  return said({ uid: m.uid, name: m.name, summary: "" }).name;
}

const from = (k: KeyUse) =>
  k.file ? t("from {file}", { file: k.file }) : k.origin === "loader" ? t("menu of the loader") : k.origin === "runner" ? t("built into the runner") : t("from the description");

/** Xbox and PlayStation name of each button. Mods write the Xbox one. */
const PADS: Record<string, string> = { A: "✕", B: "○", X: "□", Y: "△", LB: "L1", RB: "R1", LT: "L2", RT: "R2", LS: "L3", RS: "R3", View: "Create", Menu: "Options", Up: "↑", Down: "↓", Left: "←", Right: "→" };
const onPlayStation = (key: string) => key.replace(/^Pad /, "").split("+").map((b) => PADS[b] ?? b).sort((a, b) => Number(/[↑↓←→]/.test(a)) - Number(/[↑↓←→]/.test(b))).join("+");
/** A button the way this file writes it: `DPAD_UP` where it does so, else `UP`. */
const padWord = (b: string, seen: string) => (/^(Up|Down|Left|Right)$/.test(b) ? (/dpad_/i.exec(seen)?.[0] ?? "") : "").toUpperCase() + b.toUpperCase();

/** Formats a key picked on the on-screen keyboard the way the settings file already writes its keys. */
function stylePicked(picked: string, old: string, vk?: number): string {
  // Mouse buttons keep their standard names (Mouse1..Mouse5, WheelUp/WheelDown) whatever the old format was.
  if (/^(Mouse\d|Wheel(Up|Down))$/i.test(picked)) return picked;
  const was = old.trim().replace(/^["']|["']$/g, "");
  const last = was.split("+").pop()!.trim();
  if (/^\d{2,3}$/.test(was) && vk) return String(vk);
  if (/^0x[0-9a-f]+$/i.test(last) && vk) return "0x" + vk.toString(16).toUpperCase().padStart(2, "0");
  if (/^VK_/i.test(last)) return picked.length === 1 ? picked : `VK_${picked.toUpperCase().replace(/[^A-Z0-9]/g, "")}`;
  if (last.length > 1 && last === last.toUpperCase() && !/^F\d+$/.test(last)) return picked.toUpperCase();
  return picked;
}

/** Change one key in the mod's own settings file: press the new key, or type it. Only that line changes. */
function KeyEdit({ mod, use, onClose }: { mod: ModKeys; use: KeyUse; onClose: () => void }) {
  const s = useStore();
  const [was, setWas] = useState<string | null>(null);
  // The menu's own file calls the key that opens it `open`.
  const option = use.origin === "loader" ? "open" : use.action;
  const [value, setVal] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    api.readOptions(mod.record!, use.path!).then(
      (text) => {
        setWas(text);
        setVal(fields(text.replace(/\r\n/g, "\n")).find((f) => f.name === option)?.value ?? "");
      },
      (e) => setError(String(e)),
    );
  }, [mod.record, use.path, option]);
  const unix = was?.replace(/\r\n/g, "\n") ?? "";
  // Two sections may each have an option of this name; Palm cannot tell which one is meant, so it changes neither.
  const named = fields(unix).filter((f) => f.name === option);
  const field = named.length === 1 ? named[0] : undefined;
  // A file may keep the key as a number, 119 for F8. That number says nothing to people: they see the key.
  const coded = !use.pad && !!field && codeName(field.value) !== null;
  const shown = (v: string) => (use.pad ? null : codeName(v)) ?? v;
  const label = (v: string) => (coded ? keyLabel(shown(v)) : v);
  const display = (v: string) => (isMouseKey(v) ? mouseName(canonMouse(v)) : coded ? keyLabel(shown(v)) : v);
  // The option name and hint written by the mod author are translated live and cached, like mod descriptions.
  const words = useLiveMany([use.action, field?.hint ?? ""]);
  const actionZh = words[use.action] ?? use.action;
  const hintZh = field?.hint ? words[field.hint] ?? field.hint : "";
  const save = async () => {
    if (!field) return;
    await commit(value.trim());
  };
  const commit = async (next: string) => {
    if (!field) return;
    setBusy(true);
    try {
      const now = setValue(unix, field, next);
      await api.writeOptions(mod.record!, use.path!, was!, was!.includes("\r\n") ? now.replace(/\n/g, "\r\n") : now);
      s.toast(t("{name} saved", { name: use.file ?? "" }));
      onClose();
      await s.reload();
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };
  return (
    <Modal
      title={t("Key for {option} in {name}", { option: actionZh, name: shownModName(s, mod) })}
      onClose={onClose}
      locked={busy}
      dirty={!!field && value !== field.value}
      wide
      glass
      onEscape={() => {
        if (field && !busy) void commit("none");
      }}
      foot={
        <>
          <Button onClick={onClose} disabled={busy}>
            {t("Cancel")}
          </Button>
          <Button kind="main" busy={busy} disabled={!field || !value.trim() || value.trim() === field.value} onClick={save}>
            {t("Save")}
          </Button>
        </>
      }
    >
      {error && (
        <p className="bad-text" role="alert">
          {tr(error)}
        </p>
      )}
      {was !== null && !field && (
        <p className="bad-text">
          {named.length ? t("This file has several options of this name. Open Mod settings to change the right one.") : t("Palm no longer finds this option in the file. Open Mod settings instead.")}
        </p>
      )}
      {field && (
        <>
          <label className="field">
            {use.pad ? t("Choose the controller buttons to hold together") : coded ? t("Press the new key here") : t("Press the new key here, or type it")}
            <input
              autoFocus
              className="keybox"
              value={display(value)}
              readOnly={coded}
              spellCheck={false}
              onChange={(e) => setVal(e.target.value)}
              onKeyDown={(e) => {
                if (use.pad) return;
                // Editing keys and Escape keep their meaning; everything that names a key is taken as the key.
                if (["Backspace", "Tab", "Escape", "Enter", "ArrowLeft", "ArrowRight"].includes(e.key)) return;
                const key = keyText(e, field.value);
                if (!key) return;
                e.preventDefault();
                setVal(key);
              }}
            />
          </label>
          {!use.pad && (
            <div className="keyedit-picker">
              <KeyPicker
                value={label(value)}
                onPick={(picked, vk) => {
                  if (busy) return;
                  void commit(picked ? stylePicked(picked, field.value, vk) : "none");
                }}
              />
              <p className="soft">点击键盘上的按键会立即保存为该键；按 Esc 设为空白按键（写入 none）。也可以在上面的输入框里直接输入组合键后点「保存」。</p>
            </div>
          )}
          {use.pad && (
            <div className="padkeys" role="group" aria-label={t("Controller buttons")}>
              {Object.entries(PADS).map(([b, ps]) => {
                const word = padWord(b, `${field.hint} ${field.value}`);
                const held = value.split("+").map((v) => v.trim().toUpperCase()).filter((v) => v && v !== "NONE");
                const on = held.includes(word);
                return (
                  <button key={b} type="button" aria-pressed={on} onClick={() => setVal((on ? held.filter((v) => v !== word) : [...held, word]).join("+"))}>
                    <b>{b}</b> <small>{ps}</small>
                  </button>
                );
              })}
            </div>
          )}
          {field.hint && <p className="soft" title={field.hint}>{t("The file says: {hint}", { hint: hintZh })}</p>}
          <p className="soft">{t("Now: {value}. Palm writes the key the way this file already writes it and changes only this line. Most mods read it when the game starts.", { value: display(field.value) })}</p>
          {!use.pad && !/^\d+$/.test(field.value) && <p className="soft">{t("Hold Ctrl, Shift or Alt with the key for a combination such as Alt+F11. Not every mod reads combinations: its own notes say.")}</p>}
        </>
      )}
    </Modal>
  );
}

/** ViceHook's own keys have no line in its settings until one is chosen, so Palm writes it by name. */
const ofHook = (m: ModKeys, k: KeyUse) => m.uid === VICEHOOK && k.origin === "loader" && k.action !== "ViceMenu";
/** Saved by a mod's script, not a line in a settings file. */
const ofScript = (k: KeyUse) => k.origin === "settings" && !!k.path?.toLowerCase().endsWith(".json");
const why = (k: KeyUse) => (ofScript(k) ? "该按键标记为「仅限游戏内」，由脚本保存在游戏内模组菜单中修改，管理器不提供修改" : k.origin === "loader" ? t("Switch it at the loader under Your mods") : k.origin === "text" ? "该按键仅见于模组说明，无法在管理器中修改；如需修改请在游戏内模组自己的菜单中操作" : k.origin === "runner" ? "点击铅笔修改启动器按键" : t("This key is built into the runner and cannot be changed"));
/** The runner's keys are the game's own controls; they are not switched off here. */
const canSwitch = (m: ModKeys, k: KeyUse) => k.can && !!m.record && m.uid !== "runner";
const canEdit = (k: KeyUse, m: ModKeys) => !(k.origin === "text" || ofScript(k)) && (k.editable || ofHook(m, k) || (!k.pad && (!!k.key || !!k.blank)));

function HookEdit({ use, onClose }: { use: KeyUse; onClose: () => void }) {
  const s = useStore();
  const [error, setError] = useState("");
  return (
    <Modal title={t("Key for {option} in {name}", { option: t(use.action), name: "ViceHook" })} onClose={onClose} foot={<Button onClick={onClose}>{t("Cancel")}</Button>}>
      {error && (
        <p className="bad-text" role="alert">
          {tr(error)}
        </p>
      )}
      <label className="field">
        {t("Press the new key here")}
        <input
          autoFocus
          readOnly
          className="keybox"
          value={keyLabel(use.key)}
          onKeyDown={(e) => {
            const key = keyCode(e);
            if (e.key === "Escape" || e.key === "Tab" || e.repeat || key === null) return;
            e.preventDefault();
            api.hookKey(use.action, key).then(
              () => {
                s.toast(t("{name} saved", { name: "ViceHook.ini" }));
                onClose();
                void s.reload();
              },
              (x) => setError(String(x)),
            );
          }}
        />
      </label>
      <p className="soft">{t("One key, without Ctrl, Shift or Alt. ViceHook reads it when the game starts. To switch it off, use its switch at ViceHook under Your mods.")}</p>
    </Modal>
  );
}

/** The built-in shortcuts of the runner: the manager keeps a custom binding (blank or another key) for them. */
function RunnerKeyEdit({ mod, use, onClose }: { mod: ModKeys; use: KeyUse; onClose: () => void }) {
  const s = useStore();
  const [busy, setBusy] = useState(false);
  const apply = async (key: string | null) => {
    if (busy) return;
    setBusy(true);
    const done = await s.attempt(
      () => api.keyOverride("runner", use.action, key),
      key === null ? "已恢复默认按键" : key === "" ? "已设为空白按键" : `已设置为 ${keyLabel(key)}`,
    );
    if (done) {
      onClose();
      await s.reload();
    }
    setBusy(false);
  };
  return (
    <Modal
      title={`修改启动器快捷键：${mod.name} · ${t(use.action)}`}
      onClose={onClose}
      locked={busy}
      wide
      glass
      onEscape={() => void apply("")}
      foot={
        <>
          <Button onClick={() => void apply("")} disabled={busy}>
            设为空白按键 (Esc)
          </Button>
          <Button onClick={() => void apply(null)} disabled={busy}>
            恢复默认
          </Button>
          <Button kind="main" onClick={onClose} disabled={busy}>
            {t("Close")}
          </Button>
        </>
      }
    >
      <p className="soft">
        当前按键：<kbd>{use.blank ? "空白" : use.key ? keyLabel(use.key) : "未设置"}</kbd>。点击下方模拟键盘上的按键即可修改为对应按键；按 Esc 设为空白按键（不绑定任何键）。
      </p>
      <KeyPicker
        value={use.key}
        onPick={(key) => {
          if (!busy) void apply(key);
        }}
      />
    </Modal>
  );
}

/** Keys marked "only in game" (JSON script settings) are written straight into the script's saved JSON so they take effect in the game. */
function ScriptKeyEdit({ mod, use, onClose }: { mod: ModKeys; use: KeyUse; onClose: () => void }) {
  const s = useStore();
  const [busy, setBusy] = useState(false);
  const apply = async (key: string, blank: boolean) => {
    if (busy || !mod.record || !use.path || !use.id) return;
    setBusy(true);
    const picked = isMouseKey(key) ? canonMouse(key) : key;
    const done = await s.attempt(
      () => api.keyScriptWrite(mod.record!, use.path!, use.id!, picked, blank, use.action, use.file),
      blank ? "已设为空白按键（已写入脚本保存的配置）" : `已设置为 ${keyShow(picked)}（已写入脚本保存的配置）`,
    );
    if (done) {
      onClose();
      await s.reload();
    }
    setBusy(false);
  };
  return (
    <Modal
      title={`修改按键：${shownModName(s, mod)} · ${use.action}`}
      onClose={onClose}
      locked={busy}
      wide
      glass
      onEscape={() => void apply("", true)}
      foot={
        <>
          <Button disabled={busy} onClick={() => void apply("", true)}>
            设为空白按键 (Esc)
          </Button>
          <Button kind="main" disabled={busy} onClick={onClose}>
            {t("Close")}
          </Button>
        </>
      }
    >
      <p className="soft">
        当前按键：<kbd>{use.blank ? "空白" : use.key ? keyShow(use.key) : "未设置"}</kbd>。该按键由模组脚本保存在 JSON 配置中（{from(use)}），
        修改会直接写入这份配置，重启游戏或重新加载模组后生效；若脚本没有提供该按键选项，会提示无法写入。
      </p>
      <KeyPicker
        value={use.blank ? "" : isMouseKey(use.key) ? canonMouse(use.key) : use.key}
        onPick={(key) => {
          if (!busy && key) void apply(key, false);
        }}
      />
    </Modal>
  );
}

/** Keys named only in a mod's description have no settings line to write; the manager can only keep an override for its own views. */
function OverrideKeyEdit({ mod, use, onClose }: { mod: ModKeys; use: KeyUse; onClose: () => void }) {
  const s = useStore();
  const [busy, setBusy] = useState(false);
  const apply = async (key: string | null) => {
    if (busy) return;
    setBusy(true);
    const picked = key === null ? null : key === "" ? "" : isMouseKey(key) ? canonMouse(key) : key;
    const done = await s.attempt(
      () => api.keyOverride(mod.uid, use.action, picked, use.file),
      picked === null ? "已恢复管理器显示" : picked === "" ? "已保存管理器覆盖：空白按键（不改变游戏内按键）" : `已保存管理器覆盖：${keyShow(picked)}（不改变游戏内按键）`,
    );
    if (done) {
      onClose();
      await s.reload();
    }
    setBusy(false);
  };
  const title = `修改按键：${shownModName(s, mod)} · ${use.action}`;
  return (
    <Modal
      title={title}
      onClose={onClose}
      locked={busy}
      wide
      glass
      onEscape={() => void apply("")}
      foot={
        <>
          <Button disabled={busy} onClick={() => void apply(null)}>
            恢复原按键
          </Button>
          <Button disabled={busy} onClick={() => void apply("")}>
            设为空白按键 (Esc)
          </Button>
          <Button kind="main" disabled={busy} onClick={onClose}>
            {t("Close")}
          </Button>
        </>
      }
    >
      <p className="soft">
        当前按键：<kbd>{use.blank ? "空白" : use.key ? keyShow(use.key) : "未设置"}</kbd>。该按键只出现在模组说明中（{from(use)}），模组没有提供可写入的按键配置，
        管理器无法改变它在游戏里的实际按键；这里的修改只覆盖管理器中的显示（按键总览、快捷键渲染与冲突检测），不会改变游戏内按键。请在游戏内菜单或其启动器菜单中修改。
      </p>
      <KeyPicker
        value={use.blank ? "" : isMouseKey(use.key) ? canonMouse(use.key) : use.key}
        onPick={(key) => {
          if (!busy) void apply(key);
        }}
      />
    </Modal>
  );
}

/** How many keys of one mod show before the rest is asked for. */
const MOST = 12;
const showMore = (n: number) => tn(n, "Show 1 more key", "Show {n} more keys");

/** How one installed mod is called up in the game: its keys, for the mod's own page. */
export function ModUse({ uid }: { uid: string }) {
  const s = useStore();
  const [all, setAll] = useState<ModKeys[] | null>(null);
  useEffect(() => void api.keybindings().then(setAll, () => setAll(null)), [uid, s.tick]);
  useModTextTick();
  const keys = all?.find((m) => m.uid === uid)?.keys.filter((k) => k.key && !k.off && !k.inside).slice(0, MOST) ?? [];
  const words = useLiveMany(keys.map((k) => k.action));
  if (!all) return null;
  return (
    <section>
      <h3>{t("Use it in the game")}</h3>
      {keys.length ? (
        <ul className="keys-list">
          <li>
            <ul className="uses plain">
              {keys.map((k) => (
                <li key={k.key + k.action}>
                  <kbd>{keyShow(k.key)}</kbd>
                  <span title={k.action}>{k.origin === "loader" ? t(k.action) : words[k.action] ?? k.action}</span>
                </li>
              ))}
            </ul>
          </li>
        </ul>
      ) : (
        <p className="soft">{t("Palm found no key for this mod. Its description may say how to use it; some mods work without a key.")}</p>
      )}
      <Button kind="quiet" onClick={() => s.go("keys")}>
        {t("Key bindings")}
      </Button>
    </section>
  );
}

/** The keys two switched-on mods both state. A loader's menu that is off does not count. */
function clashes(all: ModKeys[], nameOf: (m: ModKeys) => string): { key: string; names: string[] }[] {
  const uses = all.filter((m) => m.on).flatMap((m) => [...new Set(m.keys.filter((k) => k.key && !k.off && !k.inside).map((k) => k.key))].map((key) => ({ key, name: nameOf(m) })));
  return [...new Set(uses.map((u) => u.key))].map((key) => ({ key, names: uses.filter((u) => u.key === key).map((u) => u.name) })).filter((c) => c.names.length > 1);
}

type Shown = { on: boolean; key: string };

/** Shows the same list in the game, through a small script Palm keeps in VISE's scripts folder. */
function InGame({ all, now, setNow }: { all: ModKeys[]; now: Shown | null; setNow: (now: Shown | null) => void }) {
  const s = useStore();
  const [asking, setAsking] = useState(false);
  if (!s.boot.runner) return null;
  const name = t("Show in the game");
  const change = (on?: boolean, key?: number) => void s.attempt(async () => (setNow(await api.keysInGame(on, key)), await s.reload()));
  const taken = now ? all.filter((m) => m.on && m.keys.some((k) => !k.off && !k.inside && k.key === now.key)).map((m) => shownModName(s, m)) : [];
  return (
    <div className="part keys-game">
      <div>
        <b>{name}</b>
        <small>
          {now
            ? t("Press {key} in the game to show or hide this list. The game shows this key once after it starts. Palm keeps it up to date while it is open and when you start the game from here.", { key: keyLabel(now.key) })
            : t("This needs VISE with its script part. Install VISE under Foundations first.")}
        </small>
        {now && taken.length > 0 && <small className="warn-text">{t("{key} is also used by {names}.", { key: keyLabel(now.key), names: taken.join(", ") })}</small>}
        {/^[A-Z0-9]$/.test(now?.key ?? "") && <small className="warn-text">{t("The game itself may use letters and digits.")}</small>}
      </div>
      {now && (
        <Button
          title={t("Change this key")}
          onClick={() => setAsking(!asking)}
          onBlur={() => setAsking(false)}
          onKeyDown={(e) => {
            if (!asking) return;
            e.preventDefault();
            // The key that opened this may still be held; Ctrl, Shift and Alt wait for the key they go with.
            const key = e.repeat ? null : keyCode(e);
            if (key === null) return;
            setAsking(false);
            if (key !== 0x1b) change(undefined, key);
          }}
        >
          {asking ? (
            t("Press a key, also with Ctrl, Shift or Alt")
          ) : (
            <>
              <kbd>{keyLabel(now.key)}</kbd> <Pencil size={15} aria-hidden />
            </>
          )}
        </Button>
      )}
      <Switch on={!!now?.on} disabled={!now} label={name} onChange={(v) => change(v)} />
    </div>
  );
}

/** The page: opened from the main menu, under Search. */
export function KeysPage() {
  return (
    <>
      <Head title={t("Key bindings")} text={t("Which key opens what, and keys two mods share.")} />
      <Keys />
    </>
  );
}

/** Which mod uses which key. Read from each installed mod, so a new mod shows up by itself. */
function Keys() {
  useModTextTick();
  const s = useStore();
  const modName = (m: ModKeys) => shownModName(s, m);
  const [all, setAll] = useState<ModKeys[] | null>(null);
  const [edit, setEdit] = useState<{ mod: ModKeys; use: KeyUse } | null>(null);
  const [file, setFile] = useState<{ mod: ModKeys; path: string } | null>(null);
  const [now, setNow] = useState<Shown | null>(null);
  useEffect(() => void api.keysInGame().then(setNow, () => setNow(null)), [s.tick]);
  // A mod that is the game's controls names a hundred keys; the first ones show until the rest is asked for.
  const [whole, setWhole] = useState<string[]>([]);
  const [withOff, setWithOff] = useState(false);
  const [query, setQuery] = useState("");
  const [onlyClash, setOnlyClash] = useState(false);
  const [onlyEditable, setOnlyEditable] = useState(false);
  const [fixing, setFixing] = useState(false);
  const [schemeOpen, setSchemeOpen] = useState(false);
  const [schemeCode, setSchemeCode] = useState("");
  const [schemeImportText, setSchemeImportText] = useState("");
  const [schemeBusy, setSchemeBusy] = useState<"" | "export" | "import">("");
  // One switched here stays in the list until the page is left, so the switch does not vanish under the mouse.
  const [touched, setTouched] = useState<string[]>([]);
  const mark = (m: ModKeys, k: KeyUse) => `${m.uid}|${k.path}|${k.action}`;
  const clicks = useRef(0);
  const queue = useRef(Promise.resolve());
  const touch = (m: ModKeys, uses: KeyUse[]) => setTouched((was) => [...was, ...uses.map((k) => mark(m, k))]);
  // A mod's description comes from the catalogue, which Discover loads; here it is asked for when it is not there yet.
  useEffect(() => {
    if (!s.catalogue && !s.loading) void s.refreshCatalogue(false);
  }, [s.catalogue, s.loading]);
  useEffect(() => void api.keybindings().then(setAll, () => setAll([])), [s.tick, s.catalogue]);
  const liveActions = useMemo(
    () => [...new Set((all ?? []).flatMap((m) => m.keys.filter((k) => k.origin === "text" || (k.origin === "settings" && !k.pad)).map((k) => k.action)))],
    [all],
  );
  const actionWords = useLiveMany(liveActions);
  const actionText = (k: KeyUse) => (k.origin === "text" || (k.origin !== "loader" && !k.pad) ? actionWords[k.action] ?? t(k.action) : t(k.action));
  if (!all) return <p className="soft">{t("Reading the keys of your mods.")}</p>;
  // A key two switched-on mods state is the one thing worth pointing at.
  const shared = clashes(all, modName);
  const twice = shared.map((c) => c.key);
  const running = s.boot.runner?.running;
  // What is switched off does nothing in the game, so it shows only when asked for.
  const active = all.filter((m) => m.on).map((m) => ({ ...m, keys: m.keys.filter((k) => !k.off || touched.includes(mark(m, k))) })).filter((m) => m.keys.length || m.idleFile);
  const count = (list: ModKeys[]) => list.reduce((n, m) => n + m.keys.length, 0);
  const idle = count(all) - count(active);
  const list = withOff ? all : active;
  const q = query.trim().toLowerCase();
  const isConflict = (k: KeyUse) => !!k.key && !k.off && !k.inside && twice.includes(k.key);
  const visible = list
    .map((m) => {
      const modHit = !q || m.name.toLowerCase().includes(q) || modName(m).toLowerCase().includes(q);
      const keys = m.keys.filter((k) => {
        if (onlyClash && !isConflict(k)) return false;
        if (onlyEditable && !canEdit(k, m)) return false;
        if (modHit) return true;
        return `${k.key} ${keyLabel(k.key)} ${k.action} ${t(k.action)} ${actionText(k)}`.toLowerCase().includes(q);
      });
      return { m, keys };
    })
    .filter((x) => x.keys.length > 0);
  const totalShown = visible.reduce((n, x) => n + x.keys.length, 0);
  // The keyboard and the Stream Deck know keys only, not controller buttons or an empty option.
  const pressable = all.map((m) => ({ ...m, keys: m.keys.filter((k) => k.key && !k.pad) }));
  // The switch moves at once and the file is written behind it, one click after the other. Then the list
  // is read again: it says what the files really hold, also when a change failed.
  const flip = (m: ModKeys, uses: KeyUse[], on: boolean, write: () => Promise<void>) => {
    const mine = uses.map((k) => mark(m, k));
    touch(m, uses);
    setAll((was) => was && was.map((x) => (x.uid !== m.uid ? x : { ...x, keys: x.keys.map((k) => (mine.includes(mark(x, k)) ? { ...k, off: !on, back: true } : k)) })));
    const turn = ++clicks.current;
    queue.current = queue.current.then(async () => {
      await s.attempt(write);
      const now = turn === clicks.current ? await api.keybindings().catch(() => null) : null;
      if (now && turn === clicks.current) setAll(now);
    });
  };
  const turn = (m: ModKeys, uses: KeyUse[], on: boolean) => flip(m, uses, on, () => api.switchKeys(m.record!, uses, on));
  const loose = (m: ModKeys) => m.keys.filter((k) => canSwitch(m, k) && !k.off && !k.inside);
  // Drag a long-pressed key of the shortcut keyboard onto another key: write the new key right away.
  const rebind = async (m: ModKeys, k: KeyUse, picked: string, vk?: number): Promise<boolean> => {
    if (m.uid === "runner" && k.origin === "runner") {
      const done = await s.attempt(() => api.keyOverride("runner", k.action, picked), `已修改按键：${keyShow(picked)}`);
      if (done) await s.reload();
      return done;
    }
    if (ofScript(k) && k.id && k.path && m.record) {
      const done = await s.attempt(
        () => api.keyScriptWrite(m.record!, k.path!, k.id!, picked, picked === "", k.action, k.file),
        `已修改按键：${keyShow(picked)}`,
      );
      if (done) await s.reload();
      return done;
    }
    if (k.editable && k.path && m.record) {
      const done = await s.attempt(async () => {
        const option = k.origin === "loader" ? "open" : k.action;
        const was = await api.readOptions(m.record!, k.path!);
        const unix = was.replace(/\r\n/g, "\n");
        const field = fields(unix).find((f) => f.name === option);
        if (!field) throw new Error("文件里没有找到这个按键配置项，无法直接写入");
        const now = setValue(unix, field, stylePicked(picked, field.value, vk));
        await api.writeOptions(m.record!, k.path!, was, was.includes("\r\n") ? now.replace(/\n/g, "\r\n") : now);
      }, `已修改按键：${keyShow(picked)}`);
      if (done) await s.reload();
      return done;
    }
    const done = await s.attempt(() => api.keyOverride(m.uid, k.action, picked, k.file), `已修改按键：${keyShow(picked)}`);
    if (done) await s.reload();
    return done;
  };

  // ---- Conflict plans: recommend free keys and move only editable ("可修改") uses. ----
  type KeyUseRef = { m: ModKeys; k: KeyUse };
  type Move = KeyUseRef & { to: string };
  type Plan = { key: string; names: string[]; moves: Move[]; unfixable: boolean };
  const usedKeys = new Set<string>();
  const grouped = new Map<string, KeyUseRef[]>();
  for (const m of all) {
    if (!m.on) continue;
    for (const k of m.keys) {
      if (!k.key || k.off || k.inside) continue;
      usedKeys.add(k.key.toUpperCase());
      const list = grouped.get(k.key) ?? [];
      list.push({ m, k });
      grouped.set(k.key, list);
    }
  }
  const freePool = [
    "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
    "Insert", "Home", "End", "PageUp", "PageDown", "Delete",
    "Numpad0", "Numpad1", "Numpad2", "Numpad3", "Numpad4", "Numpad5", "Numpad6", "Numpad7", "Numpad8", "Numpad9",
  ].filter((x) => !usedKeys.has(x.toUpperCase()));
  const conflictPlans: Plan[] = [];
  for (const [key, list] of grouped) {
    const modUids = [...new Set(list.map((x) => x.m.uid))];
    if (modUids.length <= 1) continue;
    const editable = list.filter((x) => canEdit(x.k, x.m));
    const readonly = list.filter((x) => !canEdit(x.k, x.m));
    const movable = readonly.length > 0 ? editable : editable.slice(1);
    const moves: Move[] = [];
    let unfixable = movable.length === 0;
    for (const x of movable) {
      const to = freePool.shift();
      if (!to) {
        unfixable = true;
        break;
      }
      moves.push({ ...x, to });
    }
    const names = [...new Set(list.map((x) => modName(x.m)))];
    conflictPlans.push({ key, names, moves, unfixable });
  }
  const fixablePlans = conflictPlans.filter((p) => !p.unfixable && p.moves.length > 0);

  const applyPlan = async (plan: Plan, quiet = false) => {
    let ok = 0;
    for (const mv of plan.moves) {
      if (await rebind(mv.m, mv.k, mv.to)) ok++;
    }
    if (!quiet) s.toast(ok === plan.moves.length ? `已修复 ${keyLabel(plan.key)} 冲突：${ok} 个按键已改为推荐空闲键` : `已修复 ${ok}/${plan.moves.length} 个冲突按键，其余未能写入`);
    return ok;
  };
  const fixOne = async (plan: Plan) => {
    if (fixing || running || plan.unfixable) return;
    setFixing(true);
    await applyPlan(plan);
    setAll(await api.keybindings().catch(() => all));
    setFixing(false);
  };
  const fixAll = async () => {
    if (fixing || running || !fixablePlans.length) return;
    setFixing(true);
    let total = 0;
    let expected = 0;
    for (const plan of fixablePlans) {
      expected += plan.moves.length;
      total += await applyPlan(plan, true);
    }
    setAll(await api.keybindings().catch(() => all));
    setFixing(false);
    s.toast(total === expected ? `已一键修复全部 ${fixablePlans.length} 组冲突，共改键 ${total} 个` : `已修复 ${total}/${expected} 个冲突按键，其余未能写入`, total !== expected);
  };

  const exportScheme = async () => {
    if (schemeBusy) return;
    setSchemeBusy("export");
    await s.attempt(async () => {
      const code = await api.keysSchemeExport();
      setSchemeCode(code);
      setSchemeOpen(true);
      await navigator.clipboard.writeText(code).catch(() => {});
    }, "已生成并复制按键方案分享码");
    setSchemeBusy("");
  };
  const importScheme = async () => {
    if (schemeBusy || !schemeImportText.trim()) return;
    setSchemeBusy("import");
    await s.attempt(async () => {
      const n = await api.keysSchemeImport(schemeImportText.trim());
      setAll(await api.keybindings());
      await s.reload();
      setSchemeOpen(false);
      setSchemeImportText("");
      s.toast(`已导入 ${n} 项按键方案设置（管理器覆盖/启动器按键）`);
    });
    setSchemeBusy("");
  };

  return (
    <>
      <InGame all={all} now={now} setNow={setNow} />
      <section className="part">
      <h2>{t("All keys")}</h2>
      <p className="soft">{t("Palm reads keys from each mod's settings file, from the menus VISE and ViceHook bring, and from what a mod's description says. A key that is fixed inside a mod and named nowhere stays unknown.")}</p>
      {twice.length > 0 && (
        <section>
          <h3>{t("On one key")}</h3>
          {shared.map((c) => (
            <p key={c.key} className="warn-text">
              {t("{key}: {names}", { key: keyLabel(c.key), names: c.names.join(", ") })}
            </p>
          ))}
        </section>
      )}
      <p className="soft">{t("The switch takes a key or controller button away from a mod; the rest of the mod keeps working. Palm remembers it for switching it on again. It counts from the next start of the game.")}</p>
      {running && <p className="soft">{t("Close the game to change keys.")}</p>}
      {idle > 0 && (
        <Button onClick={() => setWithOff(!withOff)}>{withOff ? t("Hide keys that are switched off") : tn(idle, "Show 1 key that is switched off", "Show {n} keys that are switched off")}</Button>
      )}
      <div className="keys-tools">
        <label className="keys-search">
          <Search size={15} aria-hidden />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="搜索模组、按键或功能…"
            aria-label="搜索快捷键"
            spellCheck={false}
          />
        </label>
        <Button kind={onlyClash ? "main" : "plain"} onClick={() => setOnlyClash(!onlyClash)}>
          {onlyClash ? "仅显示冲突键" : "显示冲突键"}{twice.length > 0 ? ` (${twice.length})` : ""}
        </Button>
        <Button kind={onlyEditable ? "main" : "plain"} onClick={() => setOnlyEditable(!onlyEditable)}>
          {onlyEditable ? "仅显示可修改按键" : "只看可修改按键"}
        </Button>
        <Button icon={<Share2 size={15} />} busy={schemeBusy === "export"} onClick={() => void exportScheme()}>
          导出按键方案
        </Button>
        <Button icon={<Download size={15} />} onClick={() => setSchemeOpen(true)}>
          导入按键方案
        </Button>
        <small className="soft">显示 {totalShown} 个快捷键</small>
      </div>
      {conflictPlans.length > 0 && (
        <section className="keys-fix" aria-label="按键冲突修复">
          <div className="keys-fix-head">
            <div>
              <b>
                <Wand2 size={15} aria-hidden /> 冲突推荐空闲键
              </b>
              <small className="soft">只自动修改可修改按键；仅限游戏内的按键保持只读。空闲键优先级：F1–F12 → Insert/Home/End/PageUp/PageDown/Delete → 小键盘 0–9。</small>
            </div>
            <Button kind="main" icon={<Wand2 size={15} />} busy={fixing} disabled={running || !fixablePlans.length} onClick={() => void fixAll()}>
              一键修复全部冲突（{fixablePlans.reduce((n, p) => n + p.moves.length, 0)} 个按键）
            </Button>
          </div>
          <ul className="keys-fix-list">
            {conflictPlans.map((p) => (
              <li key={p.key} className={p.unfixable ? "unfixable" : ""}>
                <div>
                  <kbd>{keyLabel(p.key)}</kbd>
                  <span title={p.names.join("、")}>{p.names.join(" / ")}</span>
                  {p.unfixable ? (
                    <small className="warn-text">{p.moves.length === 0 ? "冲突按键均为仅限游戏内/不可修改，无法自动改键，请在游戏内模组菜单中调整。" : "空闲键不足，无法自动修复。"}</small>
                  ) : (
                    <small className="soft">
                      推荐：{p.moves.map((mv) => `${modName(mv.m)}「${t(mv.k.action)}」→ ${keyLabel(mv.to)}`).join("；")}
                    </small>
                  )}
                </div>
                {!p.unfixable && (
                  <Button busy={fixing} disabled={running || fixing} onClick={() => void fixOne(p)}>
                    修复本组
                  </Button>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}
      {visible.length ? (
        <ul className="keys-list">
          {visible.map(({ m, keys }) => {
            const firstList = keys.filter((k) => !k.inside).slice(0, MOST);
            const shownKeys = whole.includes(m.uid) ? keys : firstList;
            return (
            <li key={m.uid} className={m.on ? "" : "dim"}>
              <div className="who">
                <button type="button" title={m.name} onClick={() => (m.uid === "runner" ? s.go("runners") : m.uid.startsWith("game:") ? s.go("installed", "game") : s.openMod(m.uid))}>
                  {modName(m)}
                </button>
                {!m.on && <small> {t("off")}</small>}
                {m.on && loose(m).length > 1 && (
                  <button type="button" className="all-off" disabled={running} onClick={() => turn(m, loose(m), false)}>
                    {t("Switch all off")}
                  </button>
                )}
                {m.idleFile && (
                  <small className="idle">
                    {t("Keyboard and mouse controls are off, so the keys in {file} do nothing.", { file: m.idleFile.replace(/^.*[\\/]/, "") })}{" "}
                    <button type="button" className="src-link" title={m.idleFile} onClick={() => setFile({ mod: m, path: m.idleFile! })}>
                      {t("Open {file}", { file: m.idleFile.replace(/^.*[\\/]/, "") })}
                    </button>
                  </small>
                )}
              </div>
              <ul className="uses">
                {shownKeys.map((k) => (
                  <li key={k.action} className={`${m.on && isConflict(k) ? "clash" : ""} ${k.off || k.inside ? "dim" : ""}`}>
                    <kbd>{k.blank ? "空白" : k.key ? keyShow(k.key) : k.off ? "–" : "?"}</kbd>
                    <span title={k.action}>
                      {actionText(k)}
                      {!k.key && !k.blank && !k.off && ` (${t("empty: the mod may use its own default")})`}
                      {k.blank && " (已设为空白按键)"}
                      {k.pad && k.key && <span className="ps"> · PlayStation: {onPlayStation(k.key)}</span>}
                      {k.off ? ` (${t("off")})` : k.inside && ` (${t("only inside the mod")})`}
                    </span>
                    {k.path && m.record ? (
                      <button type="button" className="src-link" title={k.path} onClick={() => setFile({ mod: m, path: k.path! })}>
                        {from(k)}
                      </button>
                    ) : k.origin === "text" ? (
                      <button type="button" className="src-link" title={t("Open the mod's description")} onClick={() => s.openMod(m.uid)}>
                        {from(k)}
                      </button>
                    ) : (
                      <small>{from(k)}</small>
                    )}
                    <button
                      type="button"
                      className="icon"
                      disabled={!canEdit(k, m) || running}
                      title={canEdit(k, m) ? (!k.editable && !ofHook(m, k) && m.uid !== "runner" ? "修改管理器显示覆盖（不改变游戏内按键）" : t("Change this key")) : k.origin === "text" || ofScript(k) ? why(k) : k.origin === "loader" ? t("Change this key in the menu itself") : m.uid === "runner" ? "点击铅笔修改启动器按键" : t("Palm found this key in the description, not in a settings file, so it cannot change it")}
                      aria-label={t("Change the key for {option}", { option: k.action })}
                      onClick={() => setEdit({ mod: m, use: k })}
                    >
                      <Pencil size={15} />
                    </button>
                    {canSwitch(m, k) ? (
                      // Palm does not know a key that was already off when it came: then it asks for one.
                      <Switch on={!k.off} disabled={running} label={t("{option} in {name}", { option: k.action, name: modName(m) })} onChange={(on) => (on && !k.back ? setEdit({ mod: m, use: k }) : turn(m, [k], on))} />
                    ) : ofHook(m, k) ? (
                      <Switch on={!k.off} disabled={running} label={t("{option} in {name}", { option: t(k.action), name: modName(m) })} onChange={(on) => flip(m, [k], on, () => api.hookKeys(on, k.action))} />
                    ) : k.origin === "text" || ofScript(k) ? (
                      <span className="keys-readonly-act">
                        <i className="no-switch" title={why(k)}>
                          {t("only in game")}
                        </i>
                        <button
                          type="button"
                          className="src-link"
                          title="打开该模组页面；仅限游戏内的按键请在游戏内模组自己的菜单中修改"
                          onClick={() => (m.uid === "runner" ? s.go("runners") : s.openMod(m.uid))}
                        >
                          去模组菜单修改
                        </button>
                      </span>
                    ) : (
                      <i className="no-switch" title={why(k)}>
                        {k.origin === "runner" ? "可修改" : ""}
                      </i>
                    )}
                  </li>
                ))}
                {keys.length > firstList.length && (
                  <li>
                    <button type="button" className="src-link" aria-expanded={whole.includes(m.uid)} onClick={() => setWhole(whole.includes(m.uid) ? whole.filter((u) => u !== m.uid) : [...whole, m.uid])}>
                      {whole.includes(m.uid) ? t("Show fewer keys") : showMore(keys.length - firstList.length)}
                    </button>
                  </li>
                )}
              </ul>
            </li>
            );
          })}
        </ul>
      ) : (
        query || onlyClash || onlyEditable ? <p className="soft">没有匹配的快捷键。</p> : !all.length && <p className="soft">{t("No installed mod names a key.")}</p>
      )}
      </section>
      <Keyboard
        all={[...pressable, ...own(now)]}
        shared={twice}
        canEdit={(k, m) => canEdit(k, m) && !running}
        onEdit={(mod, use) => setEdit({ mod, use })}
        onRebind={(mod, use, key, vk) => rebind(mod, use, key, vk)}
      />
      <StreamDeck all={[...pressable, ...own(now)]} />
      {edit && (
        edit.mod.uid === "runner" && edit.use.origin === "runner" ? (
          <RunnerKeyEdit mod={edit.mod} use={edit.use} onClose={() => setEdit(null)} />
        ) : ofHook(edit.mod, edit.use) ? (
          <HookEdit use={edit.use} onClose={() => setEdit(null)} />
        ) : ofScript(edit.use) && edit.use.id && edit.use.path ? (
          <ScriptKeyEdit mod={edit.mod} use={edit.use} onClose={() => setEdit(null)} />
        ) : edit.use.editable ? (
          <KeyEdit mod={edit.mod} use={edit.use} onClose={() => setEdit(null)} />
        ) : (
          <OverrideKeyEdit mod={edit.mod} use={edit.use} onClose={() => setEdit(null)} />
        )
      )}
      {file && (
        <Options
          id={file.mod.record!}
          name={modName(file.mod)}
          paths={[file.path]}
          onClose={() => {
            setFile(null);
            void s.reload();
          }}
        />
      )}
      {schemeOpen && (
        <Modal
          title="按键方案分享码"
          onClose={schemeBusy ? () => {} : () => setSchemeOpen(false)}
          locked={!!schemeBusy}
          wide
          glass
          foot={
            <>
              <Button disabled={!!schemeBusy} onClick={() => setSchemeOpen(false)}>
                关闭
              </Button>
              <Button kind="main" icon={<Upload size={15} />} busy={schemeBusy === "import"} disabled={!!schemeBusy || !schemeImportText.trim()} onClick={() => void importScheme()}>
                导入分享码
              </Button>
            </>
          }
        >
          <div className="keys-scheme">
            <div>
              <b>导出当前按键方案</b>
              <p className="soft">
                分享码包含启动器按键与「管理器按键覆盖」等可移植设置，不含模组文件与游戏内模组配置；导入后会合并到本机覆盖，仅影响管理器显示/启动器按键。
              </p>
              <div className="keys-scheme-code">
                <textarea readOnly value={schemeCode} rows={3} placeholder="点击下方「生成并复制」获取分享码" spellCheck={false} />
                <Button
                  icon={<Copy size={15} />}
                  disabled={!schemeCode}
                  onClick={() => void s.attempt(() => navigator.clipboard.writeText(schemeCode), "已复制按键方案分享码")}
                >
                  复制分享码
                </Button>
                <Button
                  busy={schemeBusy === "export"}
                  onClick={() => {
                    if (schemeBusy) return;
                    setSchemeBusy("export");
                    void s.attempt(async () => {
                      const code = await api.keysSchemeExport();
                      setSchemeCode(code);
                      await navigator.clipboard.writeText(code).catch(() => {});
                    }, "已生成并复制按键方案分享码").then(() => setSchemeBusy(""));
                  }}
                >
                  生成并复制
                </Button>
              </div>
            </div>
            <div>
              <b>导入分享码</b>
              <p className="soft">把别人分享的 G6K1: 开头分享码粘贴到这里；导入会合并覆盖，之后可在按键列表核对结果。</p>
              <textarea value={schemeImportText} onChange={(e) => setSchemeImportText(e.target.value)} rows={3} placeholder="粘贴 G6K1:... 分享码" spellCheck={false} />
            </div>
          </div>
        </Modal>
      )}
    </>
  );
}
