import { useEffect, useState } from "react";
import { Play, Undo2 } from "lucide-react";
import { api, type Hunt as State } from "../api";
import { Button, Modal, playLabel, useStore } from "../ui";
import { t, tn } from "../i18n";

/** The search that is open in this runner; null for none. */
export function useHunt() {
  const s = useStore();
  const [now, setNow] = useState<State | null>(null);
  useEffect(() => void api.hunt().then(setNow, () => setNow(null)), [s.tick]);
  return now;
}

/** Palm switches part of the mods on, the user plays and says how it went, until one mod is left. */
export function Hunt({ onClose }: { onClose: () => void }) {
  const s = useStore();
  const h = useHunt();
  const [busy, setBusy] = useState("");
  const running = s.boot.runner?.running;
  const act = async (a: Parameters<typeof api.huntAction>[0], done?: string) => {
    setBusy(a);
    const ok = await s.attempt(() => api.huntAction(a), done);
    await s.reload();
    setBusy("");
    return ok;
  };
  const end = (a: "stop" | "done", done: string) => void act(a, done).then((ok) => ok && onClose());
  const stop = !!busy || running;
  const back = t("Your mods are back as they were");
  const names = h?.found.join(", ") ?? "";
  const undo = h && (h.run > 1 || h.state !== "try") && (
    <Button kind="quiet" icon={<Undo2 size={15} />} disabled={stop} onClick={() => void act("undo")}>
      {t("Undo my last answer")}
    </Button>
  );
  return (
    <Modal
      glass
      title={t("Find the mod that crashes the game")}
      onClose={onClose}
      foot={
        !h ? (
          <Button kind="main" busy={busy === "start"} disabled={stop} onClick={() => void act("start")}>
            {t("Start the search")}
          </Button>
        ) : h.state === "try" ? (
          <>
            {undo}
            <Button disabled={stop} busy={busy === "stop"} onClick={() => end("stop", back)}>
              {t("Stop and put my mods back")}
            </Button>
          </>
        ) : h.state === "found" ? (
          <>
            {undo}
            <Button disabled={stop} busy={busy === "stop"} onClick={() => end("stop", back)}>
              {t("Turn it back on")}
            </Button>
            <Button kind="main" disabled={stop} busy={busy === "done"} onClick={() => end("done", t("{name} is off", { name: names }))}>
              {t("Leave it off")}
            </Button>
          </>
        ) : (
          <>
            {undo}
            <Button kind="main" disabled={stop} busy={busy === "stop"} onClick={() => end("stop", back)}>
              {t("Turn my mods back on")}
            </Button>
          </>
        )
      }
    >
      <div className="hunt" aria-live="polite">
        {running && <p className="note">{t("The game is running. Come back here once it has closed.")}</p>}
        {!h && (
          <>
            <p>{t("Does the game crash with your mods? Palm turns part of them on, you play, and you say whether it crashed. After a few rounds one mod is left.")}</p>
            <p className="soft">{t("With 30 mods that takes 6 starts of the game at most. You can stop at any time, also tomorrow: Palm remembers where you were and puts every mod back as it was.")}</p>
          </>
        )}
        {h?.state === "try" && (
          <>
            <p>
              <b>{t("Try {n}", { n: h.run })}</b> <span className="soft">· {h.left > 1 ? t("{n} at most until Palm knows", { n: h.left }) : t("The last one")}</span>
            </p>
            <ol>
              <li>
                {h.on.length
                  ? tn(h.on.length, "1 of your mods is on for this try. Start the game.", "{n} of your mods are on for this try. Start the game.")
                  : t("All your mods are off for this try, to see whether the game crashes without them. Start the game.")}
              </li>
              <li>{t("Do what made it crash before. Play a little longer than it took then.")}</li>
              <li>{t("Close the game and say how it went.")}</li>
            </ol>
            <div className="row">
              {!s.boot.runner?.custom && (
                <Button icon={<Play size={15} fill="currentColor" />} busy={s.starting} disabled={stop} onClick={() => s.playGame()}>
                  {playLabel(s.boot)}
                </Button>
              )}
              <Button kind="main" busy={busy === "ran"} disabled={stop} onClick={() => void act("ran")}>
                {t("It ran fine")}
              </Button>
              <Button kind="danger" busy={busy === "crashed"} disabled={stop} onClick={() => void act("crashed")}>
                {t("It crashed")}
              </Button>
            </div>
            {h.on.length > 0 && (
              <details>
                <summary>{t("Which mods are on")}</summary>
                <p className="soft">{h.on.join(", ")}</p>
              </details>
            )}
          </>
        )}
        {h?.state === "found" && (
          <>
            <p>
              <b>{h.found.length > 1 ? t("These belong together, and the game crashes with them: {names}", { names }) : t("The game crashes with {names}", { names })}</b>
            </p>
            <p>{t("The game ran without it and crashed once it was on. It is off now and the others are back on.")}</p>
            <p className="soft">{t("Look for an update of it, or tell its author. If the game still crashes now and then, search again: there may be a second one.")}</p>
          </>
        )}
        {h?.state === "none" && (
          <>
            <p>
              <b>{t("It is none of these mods")}</b>
            </p>
            <p>{t("The game also crashed with all of them off. The cause is probably the runner, the game files, or something that stayed on.")}</p>
          </>
        )}
        {h && h.fixed.length > 0 && <p className="soft">{t("On all the time, so not tested: {names}.", { names: h.fixed.join(", ") })}</p>}
      </div>
    </Modal>
  );
}
