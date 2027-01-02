import { useState } from "react";
import { Switch } from "../ui";
import { t } from "../i18n";
import { fields, flip, NO, setValue, YES, type Field } from "../ini";
import { useLiveMany } from "../live";

export { fields };

/** One value as typed. The line around it is remembered from the start: read again after each key, a space or ";" would be lost. */
function Value({ field, text, onChange }: { field: Field; text: string; onChange: (now: string) => void }) {
  const [first] = useState(field);
  const [value, setVal] = useState(field.value);
  return (
    <input
      value={value}
      spellCheck={false}
      aria-label={field.name}
      onChange={(e) => {
        setVal(e.target.value);
        onChange(setValue(text, first, e.target.value));
      }}
    />
  );
}

/** A settings file as a form: one row per option, grouped by section. Unknown lines stay untouched. */
export function IniForm({ text, onChange }: { text: string; onChange: (now: string) => void }) {
  const all = fields(text);
  const [switches] = useState(() => all.filter((f) => [...YES, ...NO].includes(f.value.toLowerCase())).map((f) => f.line));
  const sections = [...new Set(all.map((f) => f.section))];
  // Translate the mod's own option names, section titles and hints on screen; the settings file keys/values stay untouched.
  const words = useLiveMany([...sections, ...all.flatMap((f) => [f.name, f.hint ?? ""])].filter(Boolean));
  const said = (x: string) => words[x] ?? x;
  return (
    <div className="ini">
      {sections.map((sec) => (
        <section key={sec}>
          {sec && <h3 title={sec}>{said(sec)}</h3>}
          {all
            .filter((f) => f.section === sec)
            .map((f) => {
              const low = f.value.toLowerCase();
              // By the value the file came with, so typing "on" does not turn the box into a switch midway.
              const bool = switches.includes(f.line);
              const name = said(f.name);
              const hint = f.hint ? said(f.hint) : "";
              return (
                <label key={f.line} className="opt">
                  <span>
                    <b title={f.name}>{name}</b>
                    {name !== f.name && <em className="opt-orig">{f.name}</em>}
                    {f.hint && <small title={f.hint}>{hint}</small>}
                  </span>
                  {bool ? (
                    <Switch on={YES.includes(low)} label={name} onChange={(on) => onChange(setValue(text, f, flip(f.value, on)))} />
                  ) : (
                    <Value field={f} text={text} onChange={onChange} />
                  )}
                </label>
              );
            })}
        </section>
      ))}
      <p className="soft">{t("Comments and lines Palm does not understand stay as they are.")}</p>
    </div>
  );
}
