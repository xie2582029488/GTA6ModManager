// Chinese names and summaries of mods: by uid first (works for every source, also where the listing has no summary
// or two mods share one), then by the author's own summary: when that changes, the original shows.
import { language } from "./i18n";
import type { ModInfo } from "./api";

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

/** A mod's name and summary in Palm's language where there is a translation, else as the author wrote them. */
export const said = (m: Said): { name: string; summary: string } => {
  if (language() !== "zh") return m;
  const hit = (m.uid ? zhUid[m.uid] : undefined) ?? zh[m.summary];
  return hit ? { name: hit[0]!, summary: hit[1] || m.summary } : { name: m.name, summary: m.summary };
};

/** The name for lists: the translation with the author's own name behind it, so both can be recognised. */
export const named = (m: Said) => {
  const { name } = said(m);
  return name === m.name ? name : `${name} (${m.name})`;
};
