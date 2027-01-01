import { useCallback, useEffect, useState } from "react";
import { BookmarkPlus, Copy, Play, Share2, Trash2, Upload } from "lucide-react";
import { api, type PresetInfo } from "../api";
import { t } from "../i18n";
import { Button, useStore } from "../ui";

/** "配置档 (Preset)": save the enabled mods, their load order, key bindings and graphics settings as one
 * named preset; switch to it in one click and share it as a code. */
export function Presets() {
  const s = useStore();
  const [list, setList] = useState<PresetInfo[]>([]);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState("");
  const [code, setCode] = useState<{ name: string; text: string } | null>(null);
  const [importText, setImportText] = useState("");
  const [confirming, setConfirming] = useState("");
  const [loaded, setLoaded] = useState(false);

  const load = useCallback(async () => {
    const rows = await api.presetsList().catch(() => []);
    setList(rows);
    setLoaded(true);
  }, []);
  useEffect(() => {
    void load();
  }, [load, s.tick]);

  const save = async () => {
    const wanted = name.trim();
    if (!wanted) return;
    setBusy("save");
    await s.attempt(async () => {
      await api.presetSave(wanted);
      setName("");
      await load();
    }, t("Preset saved"));
    setBusy("");
  };

  const apply = async (p: PresetInfo) => {
    setBusy(`apply:${p.name}`);
    await s.attempt(async () => {
      const r = await api.presetApply(p.name);
      await s.reload();
      await load();
      const notes: string[] = [t("Preset \"{name}\" applied: {n} mod files on", { name: p.name, n: r.on })];
      if (r.files.length) notes.push(t("Settings written: {list}", { list: r.files.join("、") }));
      if (r.skipped.length) notes.push(t("Skipped here: {list}", { list: r.skipped.join("、") }));
      if (r.missingMods.length) notes.push(t("Mods not installed here: {n}", { n: r.missingMods.length }));
      s.toast(notes.join("；"), r.missingMods.length > 0 || r.skipped.length > 0);
    });
    setBusy("");
  };

  const share = async (p: PresetInfo) => {
    setBusy(`share:${p.name}`);
    await s.attempt(async () => setCode({ name: p.name, text: await api.presetShare(p.name) }));
    setBusy("");
  };

  const remove = async (p: PresetInfo) => {
    setBusy(`del:${p.name}`);
    await s.attempt(async () => {
      await api.presetDelete(p.name);
      if (code?.name === p.name) setCode(null);
      await load();
    });
    setConfirming("");
    setBusy("");
  };

  const importCode = async () => {
    const text = importText.trim();
    if (!text) return;
    setBusy("import");
    await s.attempt(async () => {
      const info = await api.presetImport(text);
      setImportText("");
      await load();
      s.toast(t("Imported preset \"{name}\"", { name: info.name }));
    });
    setBusy("");
  };

  const copy = (text: string) => void s.attempt(() => navigator.clipboard.writeText(text), t("Copied"));

  return (
    <div className="presets">
      <p className="soft">
        {t("A preset remembers which mods are on, their load order, the game's key bindings (bindings.ini) and the graphics settings (Tequila settings.ini). Switch between them in one click, for example 帧率优先, 画质优先 or 剧情.")}
      </p>
      <div className="preset-save">
        <input value={name} maxLength={40} onChange={(e) => setName(e.target.value)} placeholder={t("Name of the new preset, e.g. Frame rate first")} aria-label={t("Name of the new preset")} onKeyDown={(e) => e.key === "Enter" && void save()} />
        <Button kind="main" icon={<BookmarkPlus size={15} />} busy={busy === "save"} disabled={!name.trim() || !!busy || !!s.boot.runner?.running} onClick={() => void save()}>
          {t("Save what is on now")}
        </Button>
      </div>
      {s.boot.runner?.running && <p className="soft">{t("Close the game first: mods can only be switched while it is closed.")}</p>}
      {loaded && list.length === 0 && <p className="soft">{t("No preset yet. Set your mods up the way you like them and save them here.")}</p>}
      <ul className="preset-list">
        {list.map((p) => (
          <li key={p.name}>
            <div className="preset-what">
              <b>{p.name}</b>
              <small>
                {t("{n} mods", { n: p.mods })}
                {p.files.length > 0 ? ` · ${t("settings: {list}", { list: p.files.join("、") })}` : ""}
                {p.order > 0 ? ` · ${t("load order saved")}` : ""}
                {p.vise ? ` · VISE` : ""}
              </small>
              {p.modNames.length > 0 && <small className="preset-mods">{p.modNames.slice(0, 5).join("、")}{p.modNames.length > 5 ? " …" : ""}</small>}
            </div>
            <div className="row">
              <Button kind="main" icon={<Play size={14} />} busy={busy === `apply:${p.name}`} disabled={!!busy || !!s.boot.runner?.running} onClick={() => void apply(p)}>
                {t("Apply")}
              </Button>
              <Button icon={<Share2 size={14} />} busy={busy === `share:${p.name}`} disabled={!!busy} onClick={() => void share(p)}>
                {t("Share code")}
              </Button>
              {confirming === p.name ? (
                <Button kind="danger" busy={busy === `del:${p.name}`} onClick={() => void remove(p)}>
                  {t("Delete for sure")}
                </Button>
              ) : (
                <Button kind="quiet" icon={<Trash2 size={14} />} disabled={!!busy} onClick={() => setConfirming(p.name)}>
                  {t("Delete")}
                </Button>
              )}
            </div>
          </li>
        ))}
      </ul>
      {code && (
        <div className="preset-code">
          <div className="row">
            <b>{t("Share code for \"{name}\"", { name: code.name })}</b>
            <Button icon={<Copy size={14} />} onClick={() => copy(code.text)}>
              {t("Copy code")}
            </Button>
          </div>
          <textarea readOnly value={code.text} rows={3} aria-label={t("Share code")} onFocus={(e) => e.currentTarget.select()} />
          <small>{t("Send this code to a friend: in Presets they paste it under Import share code. Mods they do not have are named in a note; key and graphics settings are written on their PC.")}</small>
        </div>
      )}
      <div className="preset-import">
        <b>{t("Import share code")}</b>
        <textarea value={importText} onChange={(e) => setImportText(e.target.value)} rows={2} placeholder="G6P1.…" aria-label={t("Import share code")} />
        <Button icon={<Upload size={14} />} busy={busy === "import"} disabled={!importText.trim() || !!busy} onClick={() => void importCode()}>
          {t("Import")}
        </Button>
      </div>
    </div>
  );
}
