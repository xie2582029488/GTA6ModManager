import { useEffect, useState } from "react";
import { Check, ChevronDown, Languages } from "lucide-react";
import { api, type Probe } from "./api";
import { getTranslateEngine, setTranslateEngine } from "./live";
import { t } from "./i18n";
import { Button, Modal, useStore } from "./ui";

/** The engines in the order the core lists them; names show before the speed test comes back. */
const ENGINES: [string, string][] = [
  ["bing", "Bing"],
  ["bing_global", "Bing 全球"],
  ["caiyun", "彩云小译"],
  ["youdao", "有道"],
  ["mymemory", "MyMemory"],
  ["google", "Google"],
  ["sogou", "搜狗翻译"],
  ["baidu", "百度翻译"],
  ["alibaba", "阿里翻译"],
  ["iciba", "金山爱词霸"],
  ["iflyrec", "讯飞翻译"],
  ["reverso", "Reverso"],
  ["itranslate", "iTranslate"],
  ["lingvanex", "Lingvanex"],
];

const nameOf = (id: string) => (id === "auto" ? t("Auto") : ENGINES.find((e) => e[0] === id)?.[1] ?? id);

/** "切换翻译引擎" in a mod's description: auto (watches each engine's speed) or one engine to use first. */
export function EngineMenu() {
  const s = useStore();
  const [open, setOpen] = useState(false);
  const [picked, setPicked] = useState(getTranslateEngine());
  const [probes, setProbes] = useState<Probe[] | null>(null);
  const [round, setRound] = useState(0);

  // Every time the list opens (or "Test again" is pressed) all engines are timed at once.
  useEffect(() => {
    if (!open) return;
    let here = true;
    setProbes(null);
    api.translateProbe().then(
      (r) => here && setProbes(Array.isArray(r) ? r : []),
      () => here && setProbes([]),
    );
    return () => {
      here = false;
    };
  }, [open, round]);

  const choose = (id: string) => {
    setPicked(id);
    setTranslateEngine(id);
    void s.attempt(async () => {
      await api.saveSettings({ ...s.boot.settings, translateEngine: id });
      await s.reload();
    }, t("Translation engine switched to {name}", { name: nameOf(id) }));
  };

  const fastest = probes?.filter((p) => p.ok).sort((a, b) => a.ms - b.ms)[0];

  return (
    <>
      <Button
        kind="quiet"
        icon={<Languages size={15} />}
        title={t("Pick which machine translator is used, or let the fastest one answer")}
        onClick={() => {
          setPicked(getTranslateEngine());
          setRound((n) => n + 1);
          setOpen(true);
        }}
      >
        {t("Translation engine")}：<b className="engine-now">{nameOf(picked)}</b>
        <ChevronDown size={14} />
      </Button>
      {open && (
        <Modal
          title={t("Switch translation engine")}
          onClose={() => setOpen(false)}
          wide
          glass
          foot={
            <>
              <Button busy={probes === null} onClick={() => setRound((n) => n + 1)}>
                {t("Test again")}
              </Button>
              <Button kind="main" onClick={() => setOpen(false)}>
                {t("Done")}
              </Button>
            </>
          }
        >
          <p className="soft">
            {t("Auto watches how fast every engine answers and always uses the quickest one that answered. Pick one engine to always try it first.")}
          </p>
          <ul className="engine-list" role="listbox" aria-label={t("Translation engine")}>
            <li>
              <button
                type="button"
                role="option"
                aria-selected={picked === "auto"}
                className={picked === "auto" ? "engine-opt on" : "engine-opt"}
                onClick={() => choose("auto")}
              >
                <span className="engine-mark">{picked === "auto" && <Check size={15} />}</span>
                <span className="engine-name">
                  <b>{t("Auto (fastest)")}</b>
                  <small>{t("Watches every engine's speed and uses the quickest that answers.")}</small>
                </span>
                <span className="engine-ms">
                  {probes === null
                    ? t("Measuring…")
                    : fastest
                      ? t("Fastest: {name}, {s} s", { name: fastest.name, s: (fastest.ms / 1000).toFixed(2) })
                      : t("No engine answered")}
                </span>
              </button>
            </li>
            {ENGINES.map(([id, fallback]) => {
              const p = probes?.find((x) => x.id === id);
              const name = p?.name || fallback;
              return (
                <li key={id}>
                  <button
                    type="button"
                    role="option"
                    aria-selected={picked === id}
                    className={picked === id ? "engine-opt on" : "engine-opt"}
                    disabled={probes === null}
                    onClick={() => choose(id)}
                  >
                    <span className="engine-mark">{picked === id && <Check size={15} />}</span>
                    <span className="engine-name">
                      <b>{name}</b>
                    </span>
                    <span className={p && (!p.ok || p.note) ? "engine-ms bad" : "engine-ms"}>
                      {probes === null ? t("Measuring…") : p?.note ? p.note : !p || !p.ok ? t("No answer") : t("{s} s to answer", { s: (p.ms / 1000).toFixed(2) })}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
          <p className="soft">
            {t("The speed test asks every engine to translate a short greeting, so the times show how fast each one reaches you from this PC right now.")}
          </p>
        </Modal>
      )}
    </>
  );
}
