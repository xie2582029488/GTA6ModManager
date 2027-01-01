// Live translation of author-written text and of check findings into Chinese, on the spot.
// The core tries Bing, Caiyun, Youdao, MyMemory and Google one after the next (or the engine picked
// in the mod page) and keeps what it got on disk; here the answer is kept for the session too. While it is on its way — and when every
// translator fails — the original text is what is shown, so nothing ever goes blank.
import { useEffect, useState } from "react";
import { api, type Translation } from "./api";
import { language } from "./i18n";

/** Is most of this already Chinese? Then there is nothing to translate. */
export function mostlyChinese(text: string) {
  const cjk = (text.match(/[\u3400-\u9fff\uf900-\ufaff]/g) ?? []).length;
  const latin = (text.match(/[A-Za-z\u00C0-\u024F\u0370-\u04FF]/g) ?? []).length;
  return cjk > latin;
}

/** Could the live translators do something with this text? */
export function translatable(text: string | null | undefined): text is string {
  if (!text) return false;
  const t = text.trim();
  if (t.length < 2 || mostlyChinese(t)) return false;
  return (t.match(/[A-Za-z\u00C0-\u024F\u0370-\u04FF]/g) ?? []).length >= 3;
}

/** Live translation is for a Chinese interface; English and German readers get the text as written. */
export const liveOn = () => language() === "zh";

/** The translator picked in the mod page: "auto" (the quickest that answered) or an engine id. */
let engine = "auto";
export const setTranslateEngine = (id?: string | null) => {
  engine = id && id !== "" ? id : "auto";
};
export const getTranslateEngine = () => engine;

type Done = Translation | "failed";

const single = new Map<string, Done>();
const inflight = new Map<string, Promise<Done>>();

function ask(text: string): Promise<Done> {
  const done = single.get(text);
  if (done) return Promise.resolve(done);
  const going = inflight.get(text);
  if (going) return going;
  const p = api
    .translateText(text, engine)
    .then((r): Done => {
      const out: Done = r && r.text && r.text.trim() ? r : "failed";
      single.set(text, out);
      return out;
    })
    .catch((): Done => {
      single.set(text, "failed");
      return "failed";
    })
    .finally(() => inflight.delete(text));
  inflight.set(text, p);
  return p;
}

export type LiveState = "off" | "busy" | "done" | "failed";

/** One long text, translated when a Chinese reader opens it. `shown` is the original until a translation arrives. */
export function useLiveText(source: string | null | undefined) {
  const text = source ?? "";
  const want = liveOn() && translatable(text);
  const [state, setState] = useState<LiveState>(want ? "busy" : "off");
  const [got, setGot] = useState<{ src: string; text: string; engine: string } | null>(null);
  useEffect(() => {
    if (!want) {
      setState("off");
      setGot(null);
      return;
    }
    const known = single.get(text);
    if (known) {
      if (known === "failed") {
        setState("failed");
        setGot(null);
      } else {
        setState("done");
        setGot({ src: text, text: known.text, engine: known.engine });
      }
      return;
    }
    let here = true;
    setState("busy");
    setGot(null);
    void ask(text).then((r) => {
      if (!here) return;
      if (r === "failed") {
        setState("failed");
        setGot(null);
      } else {
        setState("done");
        setGot({ src: text, text: r.text, engine: r.engine });
      }
    });
    return () => {
      here = false;
    };
  }, [text, want]);
  const hit = got && got.src === text && state === "done" ? got : null;
  return { shown: hit ? hit.text : text, state: hit ? "done" : state, engine: hit?.engine ?? "", translated: !!hit && hit.text !== text };
}

/** Short texts for a list of findings: the map holds only those a translator managed to answer. */
const many = new Map<string, string | null>();

export function useLiveMany(texts: string[]): Record<string, string> {
  const keyText = texts.join("\u0001");
  const [out, setOut] = useState<Record<string, string>>({});
  useEffect(() => {
    if (!liveOn()) return;
    const want = texts.filter((x) => translatable(x));
    if (!want.length) return;
    const have: Record<string, string> = {};
    for (const x of want) {
      const v = many.get(x);
      if (v) have[x] = v;
    }
    if (Object.keys(have).length) setOut((old) => ({ ...old, ...have }));
    const missing = want.filter((x) => !many.has(x));
    if (!missing.length) return;
    let here = true;
    api
      .translateMany(missing, engine)
      .then((res) => {
        if (!Array.isArray(res)) return;
        missing.forEach((src, i) => {
          const r = res[i];
          many.set(src, r && r.text && r.text.trim() ? r.text : null);
        });
        if (!here) return;
        const add: Record<string, string> = {};
        missing.forEach((src, i) => {
          const r = res[i];
          if (r && r.text && r.text.trim()) add[src] = r.text;
        });
        if (Object.keys(add).length) setOut((old) => ({ ...old, ...add }));
      })
      .catch(() => {});
    return () => {
      here = false;
    };
    // `keyText` carries the contents of `texts`; the array itself is new on every render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [keyText]);
  return out;
}
