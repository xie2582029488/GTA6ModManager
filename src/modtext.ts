// Chinese names and summaries of mods: by uid first (works for every source, also where the listing has no summary
// or two mods share one), then by the author's own summary: when that changes, the original shows.
// Anything neither table knows (other sites, other languages), and names the tables left in English, are translated
// on the spot in small batches, kept for the next start, and the lists redraw as soon as an answer arrives.
import { useSyncExternalStore } from "react";
import { language } from "./i18n";
import { api, type ModInfo } from "./api";
import { getTranslateEngine, liveOn, mostlyChinese, translatable } from "./live";

type Said = Pick<ModInfo, "name" | "summary"> & { uid?: string };

let zh: Record<string, string[]> = {};
/** Translations by uid: made for mods the table above does not know (other sites, other languages). */
let zhUid: Record<string, string[]> = {};
/** Loaded only for a Chinese Palm. */
export const loadModTexts = async () => {
  const [bySummary, byUid] = await Promise.all([import("./mods.zh.json"), import("./mods.zh.uid.json")]);
  zh = bySummary.default;
  zhUid = byUid.default;
};

// ---- Translations made on the spot ---------------------------------------------------------------

const STORE = "palm.modzh.live.v1";
const NAME_STORE = "palm.modzh.livename.v1";
/** How many mods (and names) may be remembered across starts. */
const KEEP = 3000;
const KEEP_NAMES = 1500;
/** How many may wait for a translator at once, and be asked for in one request. */
const WAITING = 300;
const PER_CALL = 16;
/** Longer than this is left as written: a list card shows a few lines, and huge texts always fail. */
const LONGEST = 2000;

/** The author's text as it was when the translation was asked for: uid + name + summary. */
const keyOf = (m: Said) => `${m.uid ?? ""}\u0001${m.name}\u0001${m.summary}`;

/** key -> [translated name, translated summary]. */
const live = new Map<string, [string, string]>();
/** The author's raw mod name -> its Chinese name, for mods whose table entry kept the English name. */
const liveName = new Map<string, string>();
const readStore = <T,>(key: string): T | null => {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null") as T | null;
  } catch {
    return null;
  }
};
const kept = readStore<Record<string, [string, string]>>(STORE);
if (kept) {
  for (const [k, v] of Object.entries(kept)) {
    if (!Array.isArray(v) || typeof v[0] !== "string" || typeof v[1] !== "string") continue;
    // Older versions kept the untranslated text when every engine failed; drop those so they are asked again.
    const parts = k.split("\u0001");
    const rawName = parts[1] ?? "";
    const rawSummary = parts.slice(2).join("\u0001");
    if (v[0] === rawName && v[1] === rawSummary) continue;
    live.set(k, [v[0], v[1]]);
  }
}
const keptNames = readStore<Record<string, string>>(NAME_STORE);
if (keptNames) {
  for (const [k, v] of Object.entries(keptNames)) if (typeof v === "string" && v && v !== k) liveName.set(k, v);
}

/** Failed attempts wait a little before being asked for again, instead of being remembered as untranslated forever. */
const RETRY_MS = 20_000;
const retryAt = new Map<string, number>();
let retryTimer: number | undefined;
const tryLater = () => {
  if (retryTimer) return;
  retryTimer = window.setTimeout(() => {
    retryTimer = undefined;
    publish();
  }, RETRY_MS);
};

/** Mods waiting for name + summary to be translated together, and names waiting on their own. */
const waiting = new Map<string, { name: string; summary: string }>();
const nameWaiting = new Set<string>();
let timer: number | undefined;
let saving: number | undefined;
let version = 0;
const listeners = new Set<() => void>();

const publish = () => {
  version++;
  listeners.forEach((f) => f());
};

const persist = () => {
  if (saving) return;
  saving = window.setTimeout(() => {
    saving = undefined;
    try {
      const all = [...live.entries()].slice(-KEEP);
      localStorage.setItem(STORE, JSON.stringify(Object.fromEntries(all)));
      const names = [...liveName.entries()].slice(-KEEP_NAMES);
      localStorage.setItem(NAME_STORE, JSON.stringify(Object.fromEntries(names)));
      // Let go of what could not be kept, so the memory does not grow for ever.
      if (live.size > KEEP * 2) {
        live.clear();
        all.forEach(([k, v]) => live.set(k, v));
      }
      if (liveName.size > KEEP_NAMES * 2) {
        liveName.clear();
        names.forEach(([k, v]) => liveName.set(k, v));
      }
    } catch {
      // A full or blocked storage only means the translations are made again next time.
    }
  }, 700);
};

const askable = (x: string) => translatable(x) && x.length <= LONGEST;

const schedule = (ms: number) => {
  if (!timer) timer = window.setTimeout(() => void flush(), ms);
};

async function flush() {
  timer = undefined;
  if (!liveOn()) {
    waiting.clear();
    nameWaiting.clear();
    return;
  }
  const batch: { k: string; name: string; summary: string }[] = [];
  for (const [k, v] of waiting) {
    if (batch.length >= PER_CALL) break;
    batch.push({ k, ...v });
    waiting.delete(k);
  }
  for (const raw of nameWaiting) {
    if (batch.length >= PER_CALL) break;
    nameWaiting.delete(raw);
    batch.push({ k: `\u0002${raw}`, name: raw, summary: "" });
  }
  if (!batch.length) return;
  const texts: string[] = [];
  const at = new Map<string, number>();
  const want = (x: string) => {
    if (!askable(x) || at.has(x)) return;
    at.set(x, texts.length);
    texts.push(x);
  };
  for (const p of batch) {
    want(p.name);
    if (p.summary && p.summary !== p.name) want(p.summary);
  }
  let got: Awaited<ReturnType<typeof api.translateMany>> = [];
  if (texts.length) got = await api.translateMany(texts, getTranslateEngine()).catch(() => []);
  let changed = false;
  for (const p of batch) {
    const tr = (x: string) => {
      const i = at.get(x);
      const r = i === undefined ? undefined : got?.[i];
      return r && r.text && r.text.trim() ? r.text : null;
    };
    if (!p.summary) {
      // A name on its own: the table already has the summary.
      const name = tr(p.name);
      if (name) {
        liveName.set(p.name, name);
        if (name !== p.name) changed = true;
      } else {
        retryAt.set(`n:${p.name}`, Date.now() + RETRY_MS);
        tryLater();
      }
      continue;
    }
    const name = tr(p.name);
    const summary = p.summary === p.name ? name : tr(p.summary);
    const needSummary = p.summary !== p.name && askable(p.summary);
    if (name || summary) {
      if (needSummary && !summary) {
        // Show the translated name now, but ask for the whole pair again later so the summary is not left behind.
        if (name && name !== p.name) {
          liveName.set(p.name, name);
          changed = true;
        }
        retryAt.set(p.k, Date.now() + RETRY_MS);
        tryLater();
        continue;
      }
      const finalName = name ?? p.name;
      const finalSummary = p.summary === p.name ? (name ?? p.summary) : (summary ?? p.summary);
      live.set(p.k, [finalName, finalSummary]);
      if (finalName !== p.name || finalSummary !== p.summary) changed = true;
    } else {
      retryAt.set(p.k, Date.now() + RETRY_MS);
      tryLater();
    }
  }
  persist();
  if (changed) publish();
  if ((waiting.size || nameWaiting.size) && !timer) schedule(80);
}

function enqueue(m: Said) {
  if (!liveOn()) return;
  if (waiting.size >= WAITING) return;
  const k = keyOf(m);
  if (live.has(k) || waiting.has(k)) return;
  if ((retryAt.get(k) ?? 0) > Date.now()) return;
  if (!askable(m.name) && !askable(m.summary)) return;
  waiting.set(k, { name: m.name, summary: m.summary });
  schedule(140);
}

function enqueueName(raw: string) {
  if (!liveOn()) return;
  if (liveName.has(raw) || nameWaiting.has(raw)) return;
  if (nameWaiting.size >= WAITING) return;
  if ((retryAt.get(`n:${raw}`) ?? 0) > Date.now()) return;
  if (!askable(raw)) return;
  nameWaiting.add(raw);
  schedule(140);
}

const subscribe = (f: () => void) => {
  listeners.add(f);
  return () => void listeners.delete(f);
};
/** Call once in the app root: redraws the lists when a spot translation arrives. */
export const useModTextTick = () => useSyncExternalStore(subscribe, () => version, () => 0);

/** A mod's name and summary in Palm's language where there is a translation, else as the author wrote them. */
export const said = (m: Said): { name: string; summary: string } => {
  if (language() !== "zh") return m;
  const hit = (m.uid ? zhUid[m.uid] : undefined) ?? zh[m.summary];
  if (hit) {
    const summary = hit[1] || m.summary;
    const tabled = hit[0] || m.name;
    // Some table entries are brand names kept in English (VodkaVR, AirPods Max): let a translator try too.
    if (!mostlyChinese(tabled) && translatable(m.name)) {
      const made = liveName.get(m.name);
      if (made) return { name: made, summary };
      enqueueName(m.name);
    }
    return { name: tabled, summary };
  }
  const made = live.get(keyOf(m));
  if (made) return { name: made[0], summary: made[1] };
  // A mod without a summary is asked for by name only; its answer lives in `liveName`.
  const justName = liveName.get(m.name);
  if (justName) return { name: justName, summary: m.summary };
  enqueue(m);
  return { name: m.name, summary: m.summary };
};

/** The name for lists: the translation with the author's own name behind it, so both can be recognised. */
export const named = (m: Said) => {
  const { name } = said(m);
  return name === m.name ? name : `${name} (${m.name})`;
};
