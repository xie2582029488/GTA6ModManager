// The keyboard + mouse on the Key bindings page. It stands by itself: the page hands it the keys and gets back which one to change.
import { useEffect, useRef, useState, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent } from "react";
import { ChevronDown, ChevronUp, Pencil } from "lucide-react";
import { api, type Board, type KeyUse, type ModKeys } from "../api";
import { inGame, type Kind as Does } from "../controls";
import { isOn, parts, print, spots, type Cap, type Spot } from "../keyboard";
import { keyLabel } from "./Loaders";
import { en, locale, t } from "../i18n";
import { useStore } from "../ui";
import { said, useModTextTick } from "../modtext";
import { useLiveMany } from "../live";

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
const MOUSE_ORDER = ["Mouse1", "Mouse2", "Mouse3", "Mouse4", "Mouse5", "WheelUp", "WheelDown"];
const MOUSE_ZH: Record<string, string> = {
  Mouse1: "鼠标左键",
  Mouse2: "鼠标右键",
  Mouse3: "鼠标中键（滚轮按下）",
  Mouse4: "鼠标侧键 4（后退）",
  Mouse5: "鼠标侧键 5（前进）",
  WheelUp: "滚轮向上",
  WheelDown: "滚轮向下",
};
export const mouseName = (id: string) => (locale() === "zh" ? MOUSE_ZH[id] ?? MOUSE[id] ?? id : t(MOUSE[id] ?? id));
const canonMouse = (v: string) => {
  const s = v.trim();
  const m = /^mouse([1-5])$/i.exec(s);
  if (m) return `Mouse${m[1]}`;
  const w = /^wheel(up|down)$/i.exec(s);
  if (w) return `Wheel${w[1][0].toUpperCase()}${w[1].slice(1).toLowerCase()}`;
  return s;
};
const sameId = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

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

/** SVG mouse with left/right/middle, wheel up/down and two side buttons (Mouse4 / Mouse5). */
function MouseSvg({
  onPick,
  onPress,
  onMove,
  onUp,
  onCancel,
  active,
  colorOf,
}: {
  onPick?: (id: string) => void;
  onPress?: (id: string, e: ReactPointerEvent<SVGElement>) => void;
  onMove?: (e: ReactPointerEvent<SVGElement>) => void;
  onUp?: (e: ReactPointerEvent<SVGElement>) => void;
  onCancel?: () => void;
  active?: string | null;
  colorOf?: (id: string) => string;
}) {
  const zone = (id: string) => ({
    "data-key": id,
    className: `mouse-zone ${colorOf?.(id) ?? ""} ${active && sameId(active, id) ? "active" : ""}`,
    onClick: (e: ReactMouseEvent<SVGElement>) => {
      e.preventDefault();
      e.stopPropagation();
      onPick?.(id);
    },
    onPointerDown: (e: ReactPointerEvent<SVGElement>) => onPress?.(id, e),
    onPointerMove: (e: ReactPointerEvent<SVGElement>) => onMove?.(e),
    onPointerUp: (e: ReactPointerEvent<SVGElement>) => onUp?.(e),
    onPointerCancel: () => onCancel?.(),
  });
  return (
    <svg viewBox="0 0 116 100" className="mouse-svg" role="group" aria-label="鼠标按键（含侧键）">
      <rect x="30" y="2" width="56" height="94" rx="28" className="mouse-body" />
      <path d="M58 2.2A28 28 0 0 0 30 30v13h28z" {...zone("Mouse1")} />
      <path d="M58 2.2A28 28 0 0 1 86 30v13H58z" {...zone("Mouse2")} />
      <rect x="53" y="10" width="10" height="12" rx="5" {...zone("WheelUp")} />
      <rect x="53" y="23" width="10" height="9" rx="3" {...zone("Mouse3")} />
      <rect x="53" y="33" width="10" height="10" rx="5" {...zone("WheelDown")} />
      <rect x="12" y="25" width="15" height="19" rx="6" {...zone("Mouse5")} />
      <rect x="12" y="47" width="15" height="19" rx="6" {...zone("Mouse4")} />
      <text x="19.5" y="38" className="mouse-mark" textAnchor="middle">5</text>
      <text x="19.5" y="60" className="mouse-mark" textAnchor="middle">4</text>
    </svg>
  );
}

/** Keys that do something right now. A mod's own menu keys and switched-off parts take no place here. */
const live = (all: ModKeys[], nameOf: (m: ModKeys) => string): Use[] =>
  all
    .filter((m) => m.on)
    .flatMap((m) => {
      const uses = m.keys.filter((k) => !k.off && !k.inside && k.key);
      return uses.map((k): Use => {
        const kind = m.uid === "runner" ? "runner" : k.origin === "loader" ? "loader" : "mod";
        return { full: k.key, ...parts(k.key), kind, who: nameOf(m), what: kind === "mod" ? k.action : t(k.action), mod: m, use: k };
      });
    });

/** Palm's own key in the game, so the keyboard and the deck show it like any other. */
export const own = (now: { on: boolean; key: string } | null): ModKeys[] =>
  now?.on ? [{ uid: "palm", name: "GTA6 模组管理器", record: null, on: true, idleFile: null, keys: [{ key: now.key, action: t("Show or hide the key list"), origin: "text", file: null, path: null, editable: false, off: false, inside: false, pad: false, can: false, back: false }] }] : [];

/** The same full keyboard + mouse (with number pad and side buttons) used to pick a new key for one binding. */
export function KeyPicker({ value, onPick }: { value: string; onPick: (key: string, vk?: number) => void }) {
  const [board, setBoard] = useState<Board | null>(null);
  const [tag, setTag] = useState("");
  const [drag, setDrag] = useState<{ from: string; over: string | null } | null>(null);
  const [panning, setPanning] = useState(false);
  const cut = useRef<HTMLDivElement>(null);
  const pan = useRef<{ x: number; left: number } | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const press = useRef<{ key: string; vk?: number; x: number; y: number } | null>(null);
  const dragging = useRef<{ key: string; vk?: number; over: string | null } | null>(null);
  const suppress = useRef(false);
  const vkMap = useRef<Record<string, number | undefined>>({});
  const pickRef = useRef(onPick);
  pickRef.current = onPick;
  useEffect(() => {
    void api.keyboard().then(setBoard, () => {});
  }, []);
  useEffect(() => {
    const move = (e: PointerEvent) => {
      if (dragging.current) {
        const el = document.elementFromPoint(e.clientX, e.clientY) as Element | null;
        const key = el?.closest("[data-key]")?.getAttribute("data-key");
        if (key && key !== dragging.current.over) {
          dragging.current.over = key;
          setDrag({ from: dragging.current.key, over: key });
        }
      } else if (press.current && Math.hypot(e.clientX - press.current.x, e.clientY - press.current.y) > 8) {
        window.clearTimeout(timer.current);
        press.current = null;
      }
    };
    const up = () => {
      window.clearTimeout(timer.current);
      const d = dragging.current;
      dragging.current = null;
      press.current = null;
      if (d) {
        const target = d.over ?? d.key;
        setDrag(null);
        suppress.current = true;
        window.setTimeout(() => (suppress.current = false), 80);
        pickRef.current(target, vkMap.current[target] ?? (target === d.key ? d.vk : undefined));
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
    };
  }, []);
  if (!board?.layouts.length) return <p className="soft">正在读取键盘布局…</p>;
  const layout = board.layouts.find((l) => l.tag === tag) ?? board.layouts[0];
  const caps: Cap[] = layout.caps;
  const { keys, width, height } = spots(caps, true);
  const country = new Intl.DisplayNames([locale()], { type: "language" });
  const baseRaw = parts(value).key;
  const base = /^(Mouse[1-5]|Wheel(Up|Down))$/i.test(baseRaw) ? canonMouse(baseRaw) : baseRaw;
  const start = (key: string, vk: number | undefined, e: ReactPointerEvent) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    press.current = { key, vk, x: e.clientX, y: e.clientY };
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      dragging.current = { key, vk, over: key };
      setDrag({ from: key, over: key });
    }, 420);
  };
  return (
    <div className="keypicker">
      <div className="row key-legend">
        <span className="soft">点击键盘或鼠标按键即可选择；长按某个按键并拖到目标按键松手也可选择；按 Esc 设为空白按键（不绑定任何键）；按住空白处左右拖动可平移整块键盘</span>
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
        <div
          className={`cut${panning ? " panning" : ""}`}
          ref={cut}
          onDragStart={(e) => e.preventDefault()}
          onPointerDown={(e) => {
            if ((e.target as Element).closest("[data-key]")) return;
            if (e.button !== 0) return;
            pan.current = { x: e.clientX, left: cut.current?.scrollLeft ?? 0 };
            setPanning(true);
            cut.current?.setPointerCapture(e.pointerId);
          }}
          onPointerMove={(e) => {
            if (pan.current && cut.current) {
              cut.current.scrollLeft = pan.current.left - (e.clientX - pan.current.x);
            }
          }}
          onPointerUp={() => {
            pan.current = null;
            setPanning(false);
          }}
          onPointerCancel={() => {
            pan.current = null;
            setPanning(false);
          }}
        >
          <div className="caps" style={{ aspectRatio: `${width} / ${height * TALL}`, minWidth: width * 48 }}>
            {keys.map((k) => {
              const { main, side } = print(k, caps);
              const name = SIGNS[main] ?? keyLabel(main);
              const c = k.name ? undefined : caps.find((x) => x.scan === k.scan);
              const key = k.name ?? c?.name ?? main;
              const vk = vkFor(k, caps);
              vkMap.current[key] = vk;
              const active = !!base && isOn(k, caps, base);
              const id = `${k.name ?? k.scan}${k.twin ? "r" : ""}`;
              const over = drag?.over === key;
              return (
                <button
                  key={id}
                  type="button"
                  data-key={key}
                  className={`cap picker-cap${active ? " active" : ""}${over ? " drag-over" : ""}${drag?.from === key ? " drag-from" : ""}`}
                  style={{ left: `${(k.x / width) * 100}%`, top: `${(k.y / height) * 100}%`, width: `${(k.w / width) * 100}%`, height: `${(k.h / height) * 100}%` }}
                  aria-pressed={active}
                  title={key}
                  onPointerDown={(e) => start(key, vk, e)}
                  onClick={(e) => {
                    e.preventDefault();
                    if (suppress.current) return;
                    onPick(key, vk);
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
      <div className="keypicker-mouse">
        <MouseSvg
          onPick={(id) => !suppress.current && onPick(id)}
          onPress={(id, e) => start(id, undefined, e)}
          active={base}
          colorOf={(id) => (drag?.over && sameId(drag.over, id) ? "drag-over" : drag?.from && sameId(drag.from, id) ? "drag-from" : "")}
        />
        <div className="mouse-chips" role="group" aria-label="鼠标按键">
          {MOUSE_ORDER.map((id) => (
            <button
              key={id}
              type="button"
              data-key={id}
              className={`${sameId(base, id) ? "active" : ""}${drag?.over && sameId(drag.over, id) ? " drag-over" : ""}${drag?.from && sameId(drag.from, id) ? " drag-from" : ""}`}
              aria-pressed={sameId(base, id)}
              onPointerDown={(e) => start(id, undefined, e)}
              onClick={(e) => {
                e.preventDefault();
                if (suppress.current) return;
                onPick(id);
              }}
            >
              {mouseName(id)}
            </button>
          ))}
        </div>
        {drag && <p className="soft">长按拖动中：松开在目标按键或鼠标按键上即可选择（当前目标：{MOUSE[drag.over ?? drag.from] ? mouseName(drag.over ?? drag.from) : (drag.over ?? drag.from)}）</p>}
      </div>
    </div>
  );
}

/** Each key with who takes it, on the keyboard the user has: its form and its letters follow the Windows layout. */
export function Keyboard({
  all,
  shared,
  canEdit,
  onEdit,
  onRebind,
}: {
  all: ModKeys[];
  shared: string[];
  canEdit: (u: KeyUse, m: ModKeys) => boolean;
  onEdit: (m: ModKeys, u: KeyUse) => void;
  /** Long-press a key and drop it on another key: change that binding to the target key directly. */
  onRebind?: (m: ModKeys, u: KeyUse, key: string, vk?: number) => Promise<boolean> | void;
}) {
  useModTextTick();
  const s = useStore();
  const [board, setBoard] = useState<Board | null>(null);
  const [tag, setTag] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [whole, setWhole] = useState(false);
  const [dragView, setDragView] = useState<{ from: string; over: string | null; editable: boolean } | null>(null);
  const [panning, setPanning] = useState(false);
  const cut = useRef<HTMLDivElement>(null);
  const pan = useRef<{ x: number; left: number } | null>(null);
  const hold = useRef<{ timer: number; list: Use[]; x: number; y: number } | null>(null);
  const dragRef = useRef<{ list: Use[]; from: string; over: string | null } | null>(null);
  const suppress = useRef(false);
  // The action names written by mod authors are translated live and cached, same as the key list.
  const actionWords = useLiveMany([...new Set(all.flatMap((m) => m.keys.filter((k) => !k.pad && (k.origin === "settings" || k.origin === "text")).map((k) => k.action)))]);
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
  // Mod names follow the Chinese translation tables and live translation, same as the rest of the app.
  const nameOf = (m: ModKeys) => {
    if (m.uid === "runner" || m.uid === "palm" || m.uid.startsWith("game:")) return m.name === "Palm" ? "GTA6 模组管理器" : m.name;
    const listed = s.catalogue?.mods.find((x) => x.uid === m.uid) ?? s.installed.find((i) => i.record.info.uid === m.uid)?.record.info;
    if (listed) return said(listed).name;
    return said({ uid: m.uid, name: m.name, summary: "" }).name;
  };
  const uses = [...live(all, nameOf), ...inGame(board.game).map(({ key, kind, label }): Use => ({ full: key, ...parts(key), kind, who: t("The game"), what: t(label) }))]
    .map((u) => ({ ...u, key: here(u.key), ...(u.kind === "mod" && u.use ? { what: actionWords[u.use.action] ?? u.what } : {}) }));
  // The number pad on the right is always drawn so every key can be inspected and picked.
  const { keys, width, height } = spots(caps, true);
  const country = new Intl.DisplayNames([locale()], { type: "language" });
  const short = (u: Use) => (u.held ? `${keyLabel(u.held)}+ ` : "") + (u.kind === "mod" ? u.who : u.what);
  const label = (k: string) => (MOUSE[k] ? mouseName(k) : /^(Mouse[1-5]|Wheel(Up|Down))$/i.test(k) ? mouseName(canonMouse(k)) : keyLabel(k));
  const shown = open === null ? [] : uses.filter((u) => u.key === open || keys.some((s) => isOn(s, caps, open) && isOn(s, caps, u.key)));
  const mouse = MOUSE_ORDER.map((id) => ({ id, name: mouseName(id), uses: uses.filter((u) => u.key === id) }));
  const paint = (id: string) => (mouse.find((m) => m.id === id && m.uses.length) ? `k-${mouse.find((m) => m.id === id)!.uses[0].kind}` : "");
  const names: Record<Kind, string> = { move: t("Movement"), act: t("Actions"), fight: t("Combat"), drive: t("Vehicle"), view: t("Camera"), menus: t("Menus"), mod: t("Mods"), loader: t("Loaders"), runner: t("Runner") };
  const editOf = (list: Use[]) => list.filter((u) => u.mod && u.use && canEdit(u.use, u.mod));
  const openEdit = (list: Use[]) => {
    const editable = editOf(list);
    if (editable.length === 1) onEdit(editable[0].mod!, editable[0].use!);
    else if (list[0]) setOpen(list[0].key);
  };
  const beginPress = (list: Use[], from: string, e: ReactPointerEvent) => {
    if (e.button !== 0 || !list.length) return;
    e.stopPropagation();
    try {
      (e.currentTarget as Element).setPointerCapture(e.pointerId);
    } catch {
      /* ignore */
    }
    if (hold.current) window.clearTimeout(hold.current.timer);
    hold.current = {
      timer: window.setTimeout(() => {
        hold.current = null;
        dragRef.current = { list, from, over: null };
        setDragView({ from, over: null, editable: editOf(list).length > 0 });
        suppress.current = true;
      }, 420),
      list,
      x: e.clientX,
      y: e.clientY,
    };
  };
  const movePress = (e: ReactPointerEvent) => {
    const h = hold.current;
    if (h && Math.hypot(e.clientX - h.x, e.clientY - h.y) > 10) {
      window.clearTimeout(h.timer);
      hold.current = null;
    }
    const d = dragRef.current;
    if (d) {
      const el = document.elementFromPoint(e.clientX, e.clientY) as Element | null;
      const over = el?.closest("[data-key]")?.getAttribute("data-key") ?? null;
      if (over !== d.over) {
        d.over = over;
        setDragView({ from: d.from, over, editable: editOf(d.list).length > 0 });
      }
    }
  };
  const endPress = (e: ReactPointerEvent) => {
    if (hold.current) {
      window.clearTimeout(hold.current.timer);
      hold.current = null;
    }
    const d = dragRef.current;
    if (!d) return;
    dragRef.current = null;
    setDragView(null);
    const el = document.elementFromPoint(e.clientX, e.clientY) as Element | null;
    const target = el?.closest("[data-key]")?.getAttribute("data-key") ?? d.over;
    suppress.current = true;
    window.setTimeout(() => (suppress.current = false), 320);
    const editable = editOf(d.list);
    if (target && !sameId(target, d.from)) {
      if (editable.length === 1 && onRebind) {
        const vk = NAMED_VK[target] ?? caps.find((c) => [c.name, c.base, c.shift].includes(target))?.vk;
        void onRebind(editable[0].mod!, editable[0].use!, target, vk);
      } else openEdit(d.list);
    } else {
      openEdit(d.list);
    }
  };
  const cancelPress = () => {
    if (hold.current) {
      window.clearTimeout(hold.current.timer);
      hold.current = null;
    }
    if (dragRef.current) {
      dragRef.current = null;
      setDragView(null);
    }
  };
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
      <p className="soft">单击按键或鼠标按钮查看占用；双击打开修改按键；长按已绑定的按键 420ms 后拖到另一个按键松手即可直接改键（例如 F2 拖到 F3 改为 F3）；在空白处按住左右拖动可平移整块键盘。</p>
      <div className={whole ? "keys-board" : "keys-board folded"}>
        {/* Folded, the board ends below its third row of letters and digits and fades out there. */}
        <div
          className={`cut${panning ? " panning" : ""}`}
          ref={cut}
          style={whole ? { aspectRatio: `${width} / ${height * TALL}` } : { aspectRatio: `${width} / ${4.3 * TALL}` }}
          onDragStart={(e) => e.preventDefault()}
          onPointerDown={(e) => {
            if ((e.target as Element).closest("[data-key]")) return;
            if (e.button !== 0) return;
            pan.current = { x: e.clientX, left: cut.current?.scrollLeft ?? 0 };
            setPanning(true);
            cut.current?.setPointerCapture(e.pointerId);
          }}
          onPointerMove={(e) => {
            if (pan.current && cut.current) cut.current.scrollLeft = pan.current.left - (e.clientX - pan.current.x);
          }}
          onPointerUp={() => {
            pan.current = null;
            setPanning(false);
          }}
          onPointerCancel={() => {
            pan.current = null;
            setPanning(false);
          }}
        >
          <div className="caps" style={{ aspectRatio: `${width} / ${height * TALL}`, minWidth: width * 48 }}>
            {keys.map((k) => {
              const on = uses.filter((u) => isOn(k, caps, u.key));
              const { main, side } = print(k, caps);
              // The sign Shift types there, such as `?` on ß, is printed when that is what a mod's key is called.
              const sign = caps.find((c) => c.scan === k.scan && c.shift !== main && on.some((u) => u.key === c.shift))?.shift;
              const name = SIGNS[main] ?? keyLabel(main);
              const c = k.name ? undefined : caps.find((x) => x.scan === k.scan);
              const keyName = k.name ?? c?.name ?? main;
              const twice = on.some((u) => OWNERS.includes(u.kind) && shared.includes(u.full));
              const style = { left: `${(k.x / width) * 100}%`, top: `${(k.y / height) * 100}%`, width: `${(k.w / width) * 100}%`, height: `${(k.h / height) * 100}%` };
              const dropClass = `${dragView?.over === keyName ? " drag-over" : ""}${dragView?.from === keyName ? " drag-from" : ""}`;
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
              return on.length ? (
                <button
                  key={id}
                  type="button"
                  data-key={keyName}
                  className={`cap ${twice ? "k-twice" : `k-${on[0].kind}`}${dropClass}`}
                  style={style}
                  aria-pressed={shown.includes(on[0])}
                  title={`${on.map((u) => `${label(u.full)}: ${OWNERS.includes(u.kind) ? `${u.who}: ` : ""}${u.what}`).join("\n")}\n单击查看；双击打开修改按键；长按拖到其他按键可直接改键`}
                  onPointerDown={(e) => beginPress(on, keyName, e)}
                  onPointerMove={movePress}
                  onPointerUp={endPress}
                  onPointerCancel={cancelPress}
                  onClick={(e) => {
                    if (suppress.current || e.detail > 1) return;
                    if (!whole) {
                      setWhole(true);
                      return;
                    }
                    setOpen(shown.includes(on[0]) ? null : on[0].key);
                  }}
                  onDoubleClick={(e) => {
                    e.preventDefault();
                    openEdit(on);
                  }}
                >
                  {face}
                </button>
              ) : (
                <div key={id} data-key={keyName} className={`cap${dropClass}`} style={style}>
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
      {whole && (
        <div className="mouse">
          <MouseSvg
            active={open}
            colorOf={(id) => `${paint(id)} ${dragView?.over && sameId(dragView.over, id) ? "drag-over" : dragView?.from && sameId(dragView.from, id) ? "drag-from" : ""}`}
            onPick={(id) => {
              const list = uses.filter((u) => u.key === id);
              if (list.length) setOpen(shown.some((u) => u.key === id) ? null : id);
              else setOpen(id);
            }}
          />
          <div className="mouse-side">
            <div className="mouse-chips" role="group" aria-label="鼠标按键">
              {mouse.map((m) => (
                <button
                  key={m.id}
                  type="button"
                  data-key={m.id}
                  className={`${m.uses.length ? `k-${m.uses[0].kind}` : ""} ${open === m.id ? "active" : ""}${dragView?.over === m.id ? " drag-over" : ""}${dragView?.from === m.id ? " drag-from" : ""}`}
                  aria-pressed={open === m.id}
                  title={m.uses.length ? m.uses.map((u) => `${u.who}: ${u.what}`).join("\n") : "未绑定按键"}
                  onPointerDown={(e) => beginPress(m.uses, m.id, e)}
                  onPointerMove={movePress}
                  onPointerUp={endPress}
                  onPointerCancel={cancelPress}
                  onClick={() => {
                    if (suppress.current) return;
                    if (open === m.id) setOpen(null);
                    else if (m.uses.length) setOpen(m.id);
                  }}
                  onDoubleClick={(e) => {
                    e.preventDefault();
                    openEdit(m.uses);
                  }}
                >
                  {m.name} {m.uses.length > 0 && <i>· {m.uses.length}</i>}
                </button>
              ))}
            </div>
            <ul>
              {mouse.filter((m) => m.uses.length).map((m) => (
                <li key={m.id} className={`k-${m.uses[0].kind}`}>
                  <b>{m.name}</b> {m.uses.map((u) => (u.held ? `${keyLabel(u.held)}+ ` : "") + `${u.kind === "mod" ? `${u.who}: ` : ""}${u.what}`).join(", ")}
                </li>
              ))}
            </ul>
          </div>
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
      ) : open && MOUSE[open] ? (
        <p className="soft">{mouseName(open)}：未绑定按键。需要设置鼠标按键时，请用绑定项的铅笔按钮打开「修改按键」并在鼠标按键上选择。</p>
      ) : whole ? (
        <p className="soft">{board.game.length ? t("Click a key to see everything on it. The game's keys come from JF PC Native Controls.") : t("Click a key to see everything on it.")}</p>
      ) : null}
    </section>
  );
}
