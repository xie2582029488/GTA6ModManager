import { useState } from "react";
import { ListChecks, Trash2 } from "lucide-react";
import { api, day, type Backup } from "../api";
import { Button, Empty, Modal, useStore } from "../ui";
import { t, tn, tr } from "../i18n";

/** Backups tab of the mod list: see every backed-up set and delete selected backup files. */
export function BackupsPanel({ backups, onChanged }: { backups: Backup[]; onChanged: () => Promise<void> | void }) {
  const s = useStore();
  const [pick, setPick] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const [ask, setAsk] = useState(false);
  const [busy, setBusy] = useState(false);
  const live = new Set(backups.map((b) => b.id));
  const chosen = new Set([...selected].filter((id) => live.has(id)));
  const all = backups.length > 0 && backups.every((b) => chosen.has(b.id));
  const toggle = (id: string) =>
    setSelected((was) => {
      const next = new Set(was);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  const toggleAll = () => setSelected(all ? new Set() : new Set(backups.map((b) => b.id)));
  const remove = () => {
    setBusy(true);
    void s
      .attempt(async () => {
        const n = await api.deleteBackups([...chosen]);
        s.toast(tn(n, "1 backup deleted", "{n} backups deleted"));
        setSelected(new Set());
        setAsk(false);
        await onChanged();
        await s.reload();
      })
      .finally(() => setBusy(false));
  };
  return (
    <>
      <p className="soft">{t("Backups are copies of files kept before a mod updates or is uninstalled. They can be restored or deleted here.")}</p>
      {backups.length > 0 && (
        <div className="row sel-bar">
          <Button
            icon={<ListChecks size={15} />}
            aria-pressed={pick}
            onClick={() => {
              setPick(!pick);
              setSelected(new Set());
            }}
          >
            {pick ? t("Done") : t("Multi-select")}
          </Button>
          {pick && (
            <>
              <Button kind="quiet" onClick={toggleAll}>
                {all ? t("Select none") : t("Select all")}
              </Button>
              <span className="soft">{t("{n} selected", { n: chosen.size })}</span>
              <Button kind="danger" icon={<Trash2 size={15} />} disabled={!chosen.size || busy} onClick={() => setAsk(true)}>
                {t("Delete files")}
              </Button>
            </>
          )}
        </div>
      )}
      {!backups.length ? (
        <Empty title={t("No backups yet")} text={t("Backups are copies of files kept before a mod updates or is uninstalled. They can be restored or deleted here.")} />
      ) : (
        <ul className="mods">
          {backups.map((b) => (
            <li key={b.id} className="mod">
              <div className="line">
                {pick && (
                  <input
                    type="checkbox"
                    className="pick"
                    checked={chosen.has(b.id)}
                    onChange={() => toggle(b.id)}
                    aria-label={t("Select {name}", { name: tr(b.label) })}
                  />
                )}
                <div className="who">
                  <b>{tr(b.label)}</b>
                  <small>
                    {day(b.at)}, {tn(b.files.length, "1 file", "{n} files")}
                  </small>
                  <details>
                    <summary>{t("Files in this backup")}</summary>
                    <ul className="paths">
                      {b.files.map((f) => (
                        <li key={f.target}>
                          <code>{f.target}</code>
                        </li>
                      ))}
                    </ul>
                  </details>
                </div>
              </div>
            </li>
          ))}
        </ul>
      )}
      {ask && (
        <Modal
          title={t("Delete selected backup files?")}
          onClose={() => setAsk(false)}
          locked={busy}
          foot={
            <>
              <Button disabled={busy} onClick={() => setAsk(false)}>
                {t("Cancel")}
              </Button>
              <Button kind="danger" busy={busy} disabled={busy} onClick={remove}>
                {t("Delete files")}
              </Button>
            </>
          }
        >
          <p>{t("This permanently deletes the selected backup files. Those updates and uninstalls can no longer be undone.")}</p>
          <p className="soft">{tn(chosen.size, "1 backup selected.", "{n} backups selected.")}</p>
        </Modal>
      )}
    </>
  );
}
