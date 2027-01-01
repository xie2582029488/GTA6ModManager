// Local mod health: a "稳定 / 实验" label computed from what is known on this PC — how new a
// listing is, early version numbers, wording like beta or WIP, local crash reports and the user's
// own experience. No community backend is needed; the votes stay in the settings on this PC.
import type { Installed, ModInfo } from "./api";
import { t } from "./i18n";

export type HealthTag = { label: "stable" | "beta"; why: string };

const WEEK = 7 * 86400_000;
const OLD = 14 * 86400_000;
const EARLY = /(^|[^a-z])(alpha|beta|rc|dev|nightly|experimental|preview|pre[-.]?\d)/i;
const WORDS = /(\bbeta\b|\balpha\b|experimental|\bwip\b|work in progress|测试版|实验性|抢先体验|early access)/i;

/** The label for a mod, or null when nothing speaks for or against it. */
export function healthOf(
  m: Pick<ModInfo, "uid" | "name" | "summary" | "version" | "listed">,
  installed: Installed | undefined,
  votes: Record<string, string> | undefined,
  community?: { stable: number; slow: number; crash: number },
): HealthTag | null {
  const vote = votes?.[m.uid];
  if (vote === "crash") return { label: "beta", why: t("You reported a crash on this PC.") };
  if (vote === "slow") return { label: "beta", why: t("You reported a lower frame rate on this PC.") };
  // The crash history Palm keeps reaches the installed list as a finding of the mod's own check.
  if (installed?.health.findings.some((f) => /crash the game/i.test(f.title))) {
    return { label: "beta", why: t("Reported to crash the game for some players.") };
  }
  // Community summary (voluntary, kept on this PC after a sync or import).
  const cn = community ? community.stable + community.slow + community.crash : 0;
  if (community && cn >= 3) {
    const pct = (x: number) => Math.round((x / cn) * 100);
    if (pct(community.crash) >= 20) return { label: "beta", why: `社区反馈：${pct(community.crash)}% 的玩家报告崩溃（${cn} 人反馈）。` };
    if (pct(community.slow) >= 40) return { label: "beta", why: `社区反馈：${pct(community.slow)}% 的玩家反馈帧率下降（${cn} 人反馈）。` };
  }
  const ver = (m.version ?? "").trim().replace(/^v/i, "");
  if (ver && EARLY.test(ver)) return { label: "beta", why: t("It is an early version ({v}).", { v: m.version ?? ver }) };
  if (ver && /^0\./.test(ver)) return { label: "beta", why: t("It is an early version ({v}).", { v: m.version ?? ver }) };
  if (WORDS.test(`${m.name} ${m.summary}`)) return { label: "beta", why: t("Described as a test or work in progress.") };
  const listed = m.listed ? Date.parse(m.listed) : NaN;
  if (Number.isFinite(listed) && Date.now() - listed < WEEK) return { label: "beta", why: t("Listed less than a week ago.") };
  if (vote === "stable") return { label: "stable", why: t("You marked it as stable on this PC.") };
  if (community && cn >= 3) {
    const pct = (x: number) => Math.round((x / cn) * 100);
    if (pct(community.stable) >= 70) return { label: "stable", why: `社区反馈稳定：${pct(community.stable)}% 的玩家运行稳定（${cn} 人反馈）。` };
  }
  if (Number.isFinite(listed) && Date.now() - listed > OLD && (!ver || !ver.startsWith("0."))) {
    return { label: "stable", why: t("Listed for a while with no known problems here.") };
  }
  return null;
}

/** The short name on the badge. */
export const healthName = (tag: HealthTag) => (tag.label === "stable" ? t("Stable") : t("Experimental"));
