// The keyboard on the Key bindings page. It stands by itself: the page hands it the keys and gets back which one to change.
import { useEffect, useState } from "react";
import { ChevronDown, ChevronUp, Pencil } from "lucide-react";
import { api, type Board, type KeyUse, type ModKeys } from "../api";
import { inGame, type Kind as Does } from "../controls";
import { isOn, parts, print, spots, type Cap, type Spot } from "../keyboard";
import { keyLabel } from "./Loaders";
import { en, locale, t } from "../i18n";

type Kind = "mod" | "loader" | "runner" | Does;
const OWNERS = ["mod", "loader", "runner"];
type Use = { full: string; held: string; key: string; kind: Kind; who: string; what: string; mod?: ModKeys; use?: KeyUse };

const MOUSE: Record<string, string> = {
  Mouse1: en("Left mouse button"),
  Mouse2: en("Right mouse button"),
  Mouse3: en("Middle mouse button"),
  WheelUp: en("Mouse wheel up"),
  WheelDown: en("Mouse wheel down"),
  Mouse4: en("Mouse button 4"),
  Mouse5: en("Mouse button 5"),
};

/** Keys a little taller than wide leave room for two lines under the letter. */
const TALL = 1.18;
const SIGNS: Record<string, string> = { Up: "↑", Down: "↓", Left: "←", Right: "→" };

/** Windows virtual-key codes for the named keys drawn on the board (letters and digits come from the layout). */
const NAMED_VK: Record<string, number> = {
  Esc: 0x1b, Tab: 0x09, Backspace: 0x08, Enter: 0x0d, Space: 0x20, Insert: 0x2d, Delete: 0x2e, Home: 0x24, End: 0x23,
  "Page Up": 0x21, "Page Down": 0x22, Pause: 0x13, "Caps Lock": 0x14, Shift: 0x10, Ctrl: 0x11, Alt: 0x12,
  Up: 0x26, Down: 0x28, Left: 0x25, Right: 0x27, "Num Lock": 0x90, "Num /": 0x6f, "Num *": 0x6a, "Num -": 0x6d,
  "Num +": 0x6b, "Num .": 0x6e, "Num Enter": 0x0d,
};
function vkFor(spot: Spot, caps: Cap[]): number | undefined {
  if (!spot.name) return caps.find((c) => c.scan === spot.scan)?.vk;
  if (NAMED_VK[spot.name] !== undefined) return NAMED_VK[spot.name];
  const f = /^F(\d{1,2})$/.exec(spot.name);
  if (f) return 0x70 + Number(f[1]) - 1;
  const num = /^Num ([0-9])$/.exec(spot.name);
  if (num) return 0x60 + Number(num[1]);
  return undefined;
}

/** Keys that do something right now. A mod's own menu keys and switched-off parts take no place here. */
const live = (all: ModKeys[]): Use[] =>
  all
    .filter((m) => m.on)
    .flatMap((m) => {
      const uses = m.keys.filter((k) => !k.off && !k.inside && k.key);
      return uses.map((k): Use => {
        const kind = m.uid === "runner" ? "runner" : k.origin === "loader" ? "loader" : "mod";
        return { full: k.key, ...parts(k.key), kind, who: m.name, what: kind === "mod" ? k.action : t(k.action), mod: m, use: k };
      });
    });

/** Palm's own key in the game, so the keyboard and the deck show it like any other. */
export const own = (now: { on: boolean; key: string } | null): ModKeys[] =>
  now?.on ? [{ uid: "palm", name: "Palm", record: null, on: true, idleFile: null, keys: [{ key: now.key, action: t("Show or hide the key list"), origin: "text", file: null, path: null, editable: false, off: false, inside: false, pad: false, can: false, back: false }] }] : [];

/** The same full keyboard (with number pad) used to pick a new key for one binding. */
export function KeyPicker({ value, onPick }: { value: string; onPick: (key: string, vk?: number) => void }) {
  const [board, setBoard] = useState<Board | null>(null);
  const [tag, setTag] = useState("");
  useEffect(() => {
    void api.keyboard().then(setBoard, () => {});
  }, []);
  if (!board?.layouts.length) return <p className="soft">正在读取键盘布局…</p>;
  const layout = board.layouts.find((l) => l.tag === tag) ?? board.layouts[0];
  const caps: Cap[] = layout.caps;
  const { keys, width, height } = spots(caps, true);
  const country = new Intl.DisplayNames([locale()], { type: "language" });
  const base = parts(value).key;
  return (
    <div className="keypicker">
      <div className="row key-legend">
        <span className="soft">点击下方键盘上的按键即可选择新按键；按 Esc 设为空白按键（不绑定任何键）</span>
        {board.layouts.length > 1 && (
          <label>
            {t("Keyboard layout")}{" "}
            <select value={layout.tag} onChange={(e) => setTag(e.target.value)}>
              {board.layouts.map((l) => (
                <option key={l.tag} value={l.tag}>
                  {country.of(l.tag) ?? l.tag}
                </option>
              ))}
            </select>
          </label>
        )}
      </div>
      <div className="keys-board picker">
        <div className="cut">
          <div className="caps" style={{ aspectRatio: `${width} / ${height * TALL}`, minWidth: width * 48 }}>
            {keys.map((k) => {
              const { main, side } = print(k, caps);
              const name = SIGNS[main] ?? keyLabel(main);
              const c = k.name ? undefined : caps.find((x) => x.scan === k.scan);
              const key = k.name ?? c?.name ?? main;
              const active = !!base && isOn(k, caps, base);
              const id = `${k.name ?? k.scan}${k.twin ? "r" : ""}`;
              return (
                <button
                  key={id}
                  type="button"
                  className={`cap picker-cap${active ? " active" : ""}`}
                  style={{ left: `${(k.x / width) * 100}%`, top: `${(k.y / height) * 100}%`, width: `${(k.w / width) * 100}%`, height: `${(k.h / height) * 100}%` }}
                  aria-pressed={active}
                  title={key}
                  onClick={(e) => {
                    e.preventDefault();
                    onPick(key, vkFor(k, caps));
                  }}
                >
                  <b>
                    {name} {side && <i>{side}</i>}
                  </b>
                </button>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
}

/** Each key with who takes it, on the keyboard the user has: its form and its letters follow the Windows layout. */
export function Keyboard({ all, shared, canEdit, onEdit }: { all: ModKeys[]; shared: string[]; canEdit: (u: KeyUse, m: ModKeys) => boolean; onEdit: (m: ModKeys, u: KeyUse) => void }) {
  const [board, setBoard] = useState<Board | null>(null);
  const [tag, setTag] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [whole, setWhole] = useState(false);
  // The layout may change while Palm is open, as with Win+Space.
  useEffect(() => {
    const read = () => void api.keyboard().then(setBoard, () => {});
    read();
    window.addEventListener("focus", read);
    return () => window.removeEventListener("focus", read);
  }, [all]);
  if (!board?.layouts.length) return null;
  const layout = board.layouts.find((l) => l.tag === tag) ?? board.layouts[0];
  const caps: Cap[] = layout.caps;
  // Names are said for the layout in use. On another one the same key may print something else.
  const here = (key: string) => {
    const vk = layout === board.layouts[0] ? undefined : board.layouts[0].caps.find((c) => [c.name, c.base, c.shift].includes(key))?.vk;
    return caps.find((c) => vk && c.vk === vk)?.name ?? key;
  };
  const uses = [...live(all), ...inGame(board.game).map(({ key, kind, label }): Use => ({ full: key, ...parts(key), kind, who: t("The game"), what: t(label) }))].map((u) => ({ ...u, key: here(u.key) }));
  // The number pad on the right is always drawn so every key can be inspected and picked.
  const { keys, width, height } = spots(caps, true);
  const country = new Intl.DisplayNames([locale()], { type: "language" });
  const short = (u: Use) => (u.held ? `${keyLabel(u.held)}+ ` : "") + (u.kind === "mod" ? u.who : u.what);
  const label = (k: string) => (MOUSE[k] ? t(MOUSE[k]) : keyLabel(k));
  const shown = open === null ? [] : uses.filter((u) => u.key === open || keys.some((s) => isOn(s, caps, open) && isOn(s, caps, u.key)));
  const beside = Object.entries(MOUSE).map(([id, name]) => [id, t(name)] as [string, string]);
  const mouse = beside.map(([id, name]) => ({ id, name, uses: uses.filter((u) => u.key === id) })).filter((m) => m.uses.length);
  const paint = (id: string) => (mouse.find((m) => m.id === id) ? `k-${mouse.find((m) => m.id === id)!.uses[0].kind}` : "");
  const names: Record<Kind, string> = { move: t("Movement"), act: t("Actions"), fight: t("Combat"), drive: t("Vehicle"), view: t("Camera"), menus: t("Menus"), mod: t("Mods"), loader: t("Loaders"), runner: t("Runner") };
  return (
    <section className="part board">
      <h2>{t("Keyboard")}</h2>
      <div className="row key-legend">
        <span className="k-on">{t("In use")}</span>
        <span className="k-free">{t("Free")}</span>
        {(Object.keys(names) as Kind[])
          .filter((k) => uses.some((u) => u.kind === k))
          .map((k) => (
            <span key={k} className={`k-${k}`}>
              {names[k]}
            </span>
          ))}
        {shared.length > 0 && <span className="k-twice">{t("Several mods")}</span>}
        {board.layouts.length > 1 ? (
          <label>
            {t("Keyboard layout")}{" "}
            <select value={layout.tag} onChange={(e) => setTag(e.target.value)}>
              {board.layouts.map((l) => (
                <option key={l.tag} value={l.tag}>
                  {country.of(l.tag) ?? l.tag}
                </option>
              ))}
            </select>
          </label>
        ) : (
          <small>{country.of(layout.tag) ?? layout.tag}</small>
        )}
      </div>
      <div className={whole ? "keys-board" : "keys-board folded"}>
        {/* Folded, the board ends below its third row of letters and digits and fades out there. */}
        <div className="cut" inert={!whole} style={whole ? undefined : { aspectRatio: `${width} / ${4.3 * TALL}` }}>
        <div className="caps" style={{ aspectRatio: `${width} / ${height * TALL}`, minWidth: whole ? width * 48 : undefined }}>
          {keys.map((k) => {
            const on = uses.filter((u) => isOn(k, caps, u.key));
            const { main, side } = print(k, caps);
            // The sign Shift types there, such as `?` on ß, is printed when that is what a mod's key is called.
            const sign = caps.find((c) => c.scan === k.scan && c.shift !== main && on.some((u) => u.key === c.shift))?.shift;
            const name = SIGNS[main] ?? keyLabel(main);
            const twice = on.some((u) => OWNERS.includes(u.kind) && shared.includes(u.full));
            const style = { left: `${(k.x / width) * 100}%`, top: `${(k.y / height) * 100}%`, width: `${(k.w / width) * 100}%`, height: `${(k.h / height) * 100}%` };
            const face = (
              <>
                <b>
                  {name} {(side || sign) && <i>{[side, sign].filter(Boolean).join(" ")}</i>}
                </b>
                {on[0] && <span>{short(on[0])}</span>}
                {on.length > 1 && <em>+{on.length - 1}</em>}
              </>
            );
            const id = `${k.name ?? k.scan}${k.twin ? "r" : ""}`;
            const editable = on.filter((u) => u.mod && u.use && canEdit(u.use, u.mod));
            return on.length ? (
              <button
                key={id}
                type="button"
                className={`cap ${twice ? "k-twice" : `k-${on[0].kind}`}`}
                style={style}
                aria-pressed={shown.includes(on[0])}
                title={`${on.map((u) => `${label(u.full)}: ${OWNERS.includes(u.kind) ? `${u.who}: ` : ""}${u.what}`).join("\n")}\n双击修改按键`}
                onClick={(e) => {
                  if (e.detail > 1) return;
                  setOpen(shown.includes(on[0]) ? null : on[0].key);
                }}
                onDoubleClick={(e) => {
                  e.preventDefault();
                  if (editable.length === 1) onEdit(editable[0].mod!, editable[0].use!);
                  else setOpen(on[0].key);
                }}
              >
                {face}
              </button>
            ) : (
              <div key={id} className="cap" style={style}>
                {face}
              </div>
            );
          })}
        </div>
        </div>
        <button type="button" className="unfold" aria-expanded={whole} onClick={() => setWhole(!whole)}>
          <span>
            {whole ? <ChevronUp size={16} aria-hidden /> : <ChevronDown size={16} aria-hidden />} {whole ? t("Show less") : t("Show the whole keyboard")}
          </span>
        </button>
      </div>
      {whole && mouse.length > 0 && (
        <div className="mouse">
          <svg viewBox="0 0 60 84" aria-hidden>
            <rect x="2" y="2" width="56" height="80" rx="27" className="body" />
            <path d="M28 2.2A27 27 0 0 0 2 29v5h26z" className={paint("Mouse1")} />
            <path d="M32 2.2A27 27 0 0 1 58 29v5H32z" className={paint("Mouse2")} />
            <rect x="25" y="10" width="10" height="20" rx="5" className={`wheel ${paint("WheelUp") || paint("WheelDown") || paint("Mouse3")}`} />
          </svg>
          <ul>
            {mouse.map((m) => (
              <li key={m.id} className={`k-${m.uses[0].kind}`}>
                <b>{m.name}</b> {m.uses.map((u) => (u.held ? `${keyLabel(u.held)}+ ` : "") + u.what).join(", ")}
              </li>
            ))}
          </ul>
        </div>
      )}
      {shown.length > 0 ? (
        <ul className="picked" aria-live="polite">
          {shown.map((u, i) => (
            <li key={i}>
              <kbd>{label(u.full)}</kbd>
              <span>
                <b>{u.who}</b> {u.what}
              </span>
              {u.mod && u.use && canEdit(u.use, u.mod) && (
                <button type="button" className="icon" title={t("Change this key")} aria-label={t("Change the key for {option}", { option: u.what })} onClick={() => onEdit(u.mod!, u.use!)}>
                  <Pencil size={15} />
                </button>
              )}
            </li>
          ))}
        </ul>
      ) : whole ? (
        <p className="soft">{board.game.length ? t("Click a key to see everything on it. The game's keys come from JF PC Native Controls.") : t("Click a key to see everything on it.")}</p>
      ) : null}
    </section>
  );
}
