// Community modpacks: what the interface knows about them, and installing one mod after the other.
import { useCallback, useRef, useState } from "react";
import { api, VICEHOOK, VISE, type Boot, type PackOpen, type PackProgram, type PackRunner, type Scan } from "./api";
import type { Target } from "./install";
import { en, t, tn } from "./i18n";

/** The runners a pack can be made for. As in modpacks/worker.js. */
export const PACK_RUNNERS = ["Vodka", "Shadder", "LMB", "Suspect", "Vodka Continued", "Tequila", "CNF"];

export const INTENSITY: Record<string, { name: string; about: string; bars: number }> = {
  light: { name: en("Lightweight"), about: en("Hardly any effect on performance. Fine for every PC that runs the game."), bars: 1 },
  moderate: { name: en("Moderate"), about: en("A few frames less. Most PCs handle it well."), bars: 2 },
  heavy: { name: en("Heavy"), about: en("Clearly more work for graphics card, processor or memory."), bars: 3 },
  "very-heavy": { name: en("Very Heavy"), about: en("For strong PCs only. Expect a big drop in frames."), bars: 4 },
};

/** What a program is for, going by its name. */
export const KIND: Record<PackProgram["kind"], string> = {
  setup: en("Going by its name, it installs something on your PC. Palm leaves setup programs out."),
  runtime: en("Going by its name, it installs parts of Windows that programs need, such as .NET."),
  updater: en("Going by its name, it looks for updates by itself."),
  converter: en("Going by its name, it converts or unpacks files for the mod."),
  settings: en("Going by its name, it changes the mod's settings."),
  launcher: en("Going by its name, it starts something else."),
  unknown: en("Its name does not say what it does."),
};
/** Whether the mod needs it, going by where it lies. */
export const PLACE: Record<PackProgram["place"], string> = {
  alone: en("The mod is this program. Without it, nothing is left of the mod."),
  inside: en("It lies among the mod's files, so the mod probably needs it."),
  beside: en("It lies apart from the mod's files. The mod probably works without starting it."),
};

/** The programs somebody has to decide about. */
export const toDecide = (x: Scan | undefined) => x?.programs.filter((p) => !p.left_out) ?? [];

/** Does a pack fit the runner in use, as far as a list can say. Null: Palm cannot tell, or no runner is set up. */
export const suits = (r: PackRunner, b: Boot): boolean | null => {
  const now = b.runner;
  if (!now) return null;
  const known = !now.custom && PACK_RUNNERS.includes(now.name);
  if (r.kind === "universal") return known || null;
  if (r.kind === "custom") return known ? false : null;
  return known && now.name === r.name;
};

export type PackState = "wait" | "busy" | "ok" | "left" | "failed";
export type PackRun = { id: string; name: string; mods: Record<string, PackState>; over: boolean };
/** What the user decided on the pack's page. */
export type Picks = { /** Mods whose program may come along. */ allow: string[]; /** Mods that come without theirs. */ without: string[]; skip: string[]; /** Records of mods no longer in the pack. */ remove: string[]; scans: Record<string, Scan> };

const isLoader = (uid: string) => uid === VISE || uid === VICEHOOK;

/** Lives in the app, so an install goes on while the user looks at other pages. */
export function usePacks(install: (t: Target, asked?: boolean) => Promise<boolean>, toast: (text: string, bad?: boolean) => void, reload: () => Promise<void>, runnerDir: string | undefined, listed: (uid: string) => boolean) {
  const [run, setRun] = useState<PackRun | null>(null);
  const busy = useRef(false);
  const dir = useRef(runnerDir);
  dir.current = runnerDir;
  const list = useRef(listed);
  list.current = listed;

  const start = useCallback(
    async ({ pack, steps }: PackOpen, picks: Picks) => {
      if (busy.current) return;
      busy.current = true;
      const where = dir.current;
      const mark = (uid: string, state: PackState) => setRun((r) => r && { ...r, mods: { ...r.mods, [uid]: state } });
      const open = steps.filter((x) => ["install", "update"].includes(x.act));
      const left = open.filter((x) => picks.skip.includes(x.uid) || picks.scans[x.uid]?.state === "gone").map((x) => x.uid);
      // The loaders first: the others are checked against them.
      const todo = open.filter((x) => !left.includes(x.uid)).sort((a, b) => Number(isLoader(b.uid)) - Number(isLoader(a.uid)));
      setRun({ id: pack.id, name: pack.name, over: false, mods: Object.fromEntries(open.map((x) => [x.uid, left.includes(x.uid) ? "left" : "wait"])) });
      const added: string[] = [];
      const missing = [...left, ...steps.filter((x) => x.act === "gone").map((x) => x.uid)];
      try {
        for (const x of todo) {
          const mod = pack.mods.find((m) => m.uid === x.uid)!;
          let ok = false;
          // Another runner was chosen meanwhile: the rest was not meant for that one.
          if (dir.current === where) {
            mark(x.uid, "busy");
            try {
              // A repository that is on no list here comes in the way "Add a mod by link" does it, with the same checks.
              if (!list.current(x.uid) && x.uid.startsWith("github:")) {
                const got = await api.addLink(`https://github.com/${x.uid.slice(7)}`);
                if (got.uid !== x.uid) throw new Error(t("This mod is now somewhere else. Palm does not follow it by itself."));
              }
              if (picks.allow.includes(x.uid) || picks.without.includes(x.uid)) await api.allowProgram(x.uid, undefined, picks.without.includes(x.uid));
              ok = await install({ key: x.uid, name: mod.name, tag: mod.version ? (picks.scans[x.uid]?.version ?? mod.version) : undefined }, true);
            } catch (e) {
              toast(`${mod.name}: ${e instanceof Error ? e.message : String(e)}`, true);
            }
          }
          mark(x.uid, ok ? "ok" : "failed");
          if (!ok) missing.push(x.uid);
          else if (x.act === "install") added.push(x.uid);
        }
        if (dir.current !== where) return toast(t("The runner was changed, so Palm stopped installing {name}.", { name: pack.name }), true);
        for (const id of picks.remove) await api.uninstall(id, false).catch((e) => toast(String(e), true));
        await api.packDone(pack.id, pack.name, pack.version, added, missing);
        if (missing.length) toast(tn(missing.length, "{name} is installed, but 1 mod is missing", "{name} is installed, but {n} mods are missing", { name: pack.name }), true);
        else toast(t("{name} is installed", { name: pack.name }));
      } catch (e) {
        toast(String(e), true);
      } finally {
        busy.current = false;
        setRun((r) => r && { ...r, over: true });
        await reload();
      }
    },
    [install, toast, reload],
  );
  return { run, start };
}
