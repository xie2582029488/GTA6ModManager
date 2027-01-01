import { useEffect, useState } from "react";
import { ArrowUp, Check, Plus, RotateCcw, Trash2, Zap } from "lucide-react";
import { api, type MirrorTest, type Settings } from "../api";
import { Button, Restart, useStore } from "../ui";

const cleanMirror = (m: string) => {
  let s = m.trim();
  if (!s) return "";
  if (!/^https?:\/\//i.test(s)) s = `https://${s}`;
  if (!s.endsWith("/")) s += "/";
  return s;
};
const hostOf = (m: string) => {
  try {
    return new URL(m).host;
  } catch {
    return m;
  }
};

/** 设置 → 下载与网络：GitHub 加速镜像管理、测速、应用级代理。 */
export function NetworkSettings() {
  const s = useStore();
  const set = s.boot.settings;
  const defaults = s.boot.defaultMirrors?.length ? s.boot.defaultMirrors : (set.ghMirrors ?? []);
  const saved = set.ghMirrors?.length ? set.ghMirrors : defaults;
  const [mirrors, setMirrors] = useState<string[]>(saved);
  const [mode, setMode] = useState(set.networkMode ?? "auto");
  const [proxy, setProxy] = useState(set.proxyUrl ?? "");
  const [add, setAdd] = useState("");
  const [tests, setTests] = useState<MirrorTest[] | null>(null);
  const [testing, setTesting] = useState(false);
  const [busy, setBusy] = useState("");

  useEffect(() => {
    const next = s.boot.settings.ghMirrors?.length ? s.boot.settings.ghMirrors : defaults;
    setMirrors(next);
    setMode(s.boot.settings.networkMode ?? "auto");
    setProxy(s.boot.settings.proxyUrl ?? "");
  }, [s.boot.settings, s.boot.defaultMirrors]);

  const save = async (p: Partial<Settings>, done?: string) => {
    let ok = false;
    setBusy("save");
    ok = await s.attempt(async () => s.setBoot(await api.saveSettings({ ...s.boot.settings, ...p })), done);
    setBusy("");
    return ok;
  };

  const saveMirrors = async (list: string[], done?: string) => {
    const clean = list.map(cleanMirror).filter(Boolean);
    const unique = [...new Set(clean)];
    setMirrors(unique);
    setTests(null);
    return save({ ghMirrors: unique }, done);
  };

  const addMirror = async () => {
    const m = cleanMirror(add);
    if (!m) return;
    if (mirrors.includes(m)) {
      s.toast("这个镜像已经在列表里了", true);
      return;
    }
    if (await saveMirrors([...mirrors, m], "镜像已添加")) setAdd("");
  };

  const runTest = async () => {
    setTesting(true);
    try {
      const r = await api.testDownloadSources(mirrors);
      setTests(r);
      const ok = r.filter((x) => x.ok).length;
      s.toast(`测速完成：${ok}/${r.length} 条线路可用`);
    } catch (e) {
      s.toast(String(e), true);
    }
    setTesting(false);
  };

  const testFor = (base: string) => {
    if (!tests) return null;
    const i = tests.findIndex((x) => x.mirror && x.url.startsWith(base));
    return i >= 0 ? tests[i] : null;
  };
  const direct = tests?.find((x) => !x.mirror) ?? null;

  return (
    <>
      <section className="panel">
        <h2>GitHub 加速线路</h2>
        <p className="soft">
          下载 GitHub Release 文件时，默认会同时探测 github.com 直连与下面的镜像，哪条线路最先返回真实文件就走哪条。你可以增删、置顶镜像，或只走直连 / 只走镜像。
        </p>
        <div className="set">
          <div>
            <b>线路选择</b>
            <small>自动：直连与镜像同时测，最快者胜；仅直连：不使用镜像；仅用镜像：绝不直接连 github.com。</small>
          </div>
          <div className="row">
            <select value={mode} aria-label="线路选择" onChange={(e) => { const v = e.target.value; setMode(v); void save({ networkMode: v }, "线路选择已保存"); }}>
              <option value="auto">自动（直连 + 镜像择优）</option>
              <option value="direct">仅直连 github.com</option>
              <option value="mirror">仅用 GitHub 镜像</option>
            </select>
          </div>
        </div>

        <div className="mirror-toolbar">
          <Button kind="main" icon={<Zap size={15} />} busy={testing} disabled={!mirrors.length && mode === "mirror"} onClick={() => void runTest()}>
            一键测速
          </Button>
          <Button icon={<RotateCcw size={15} />} disabled={busy === "save"} onClick={() => void saveMirrors(defaults, "已恢复默认镜像")}>
            恢复默认
          </Button>
          {direct && (
            <span className={`mirror-test ${direct.ok ? "ok" : "bad"}`}>
              直连 {direct.ok ? `可用 · ${direct.ms} ms${direct.kbps ? ` · ${direct.kbps} KB/s` : ""}` : "不可用"}
            </span>
          )}
        </div>

        <div className="mirror-list">
          {mirrors.map((m, i) => {
            const r = testFor(m);
            return (
              <div className="mirror-row" key={m}>
                <span className="num">{i + 1}</span>
                <div className="mirror-name">
                  <b>{hostOf(m)}</b>
                  <small>{m}</small>
                </div>
                {r && (
                  <span className={`mirror-test ${r.ok ? "ok" : "bad"}`}>
                    {r.ok ? <Check size={13} /> : null}
                    {r.ok ? `${r.ms} ms · ${r.kbps} KB/s` : `不可用${r.ms ? ` · ${r.ms} ms` : ""}`}
                  </span>
                )}
                <Button kind="quiet" icon={<ArrowUp size={14} />} disabled={i === 0} title="置顶" aria-label="置顶" onClick={() => void saveMirrors([m, ...mirrors.filter((x) => x !== m)], "已置顶")} />
                <Button kind="quiet" icon={<Trash2 size={14} />} title="删除这个镜像" aria-label="删除这个镜像" onClick={() => void saveMirrors(mirrors.filter((x) => x !== m), "已删除镜像")} />
              </div>
            );
          })}
          {!mirrors.length && <p className="soft">镜像列表为空。可以恢复默认，或切到「仅直连」。</p>}
        </div>

        <div className="mirror-add">
          <input value={add} onChange={(e) => setAdd(e.target.value)} placeholder="https://你的镜像域名/  （也可以只填域名）" onKeyDown={(e) => e.key === "Enter" && void addMirror()} />
          <Button icon={<Plus size={15} />} disabled={!add.trim()} onClick={() => void addMirror()}>
            添加镜像
          </Button>
        </div>
        <p className="soft">镜像格式与 gh-proxy 相同：把完整 GitHub 地址接在镜像域名后面；测速会用 ViceHook 的发布文件试下载 128 KB 来比较延迟与速度。</p>
      </section>

      <section className="panel">
        <h2>应用代理</h2>
        <p className="soft">代理会用于下载、模组来源读取、实时翻译、图片加载与内置 AI 助手。支持 http://、https://、socks5://、socks5h://；留空表示直连（不走代理）。</p>
        <div className="mirror-add">
          <input value={proxy} onChange={(e) => setProxy(e.target.value)} placeholder="例如 http://127.0.0.1:7890 或 socks5://127.0.0.1:1080" spellCheck={false} />
          <Button kind="main" disabled={busy === "save"} onClick={() => void save({ proxyUrl: proxy.trim() }, "代理设置已保存")}>
            保存代理
          </Button>
          {proxy && (
            <Button kind="quiet" onClick={() => { setProxy(""); void save({ proxyUrl: "" }, "已关闭代理"); }}>
              清空
            </Button>
          )}
        </div>
        <p className="soft">代理设置保存后需要重启管理器才会对所有请求生效。</p>
        <Restart />
      </section>
    </>
  );
}
