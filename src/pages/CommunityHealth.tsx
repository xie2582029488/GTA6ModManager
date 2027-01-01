import { useEffect, useMemo, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Copy, Download, RefreshCw, Upload } from "lucide-react";
import { api, ago, type CommunityHealth } from "../api";
import { Button, useStore } from "../ui";

/** Shared by the settings panel and the mod details page: load the stored community summary. */
export function useCommunityHealth(): CommunityHealth | null {
  const s = useStore();
  const [health, setHealth] = useState<CommunityHealth | null>(null);
  useEffect(() => void api.communityHealthGet().then(setHealth, () => {}), [s.tick]);
  return health;
}

export const rates = (st: { stable: number; slow: number; crash: number }) => {
  const n = st.stable + st.slow + st.crash;
  const pct = (x: number) => (n ? Math.round((x / n) * 100) : 0);
  return { n, stable: pct(st.stable), slow: pct(st.slow), crash: pct(st.crash) };
};

/** 设置 → 社区健康度：同步 / 导入汇总、导出自己的自评贡献。 */
export function CommunityHealthSettings() {
  const s = useStore();
  const set = s.boot.settings;
  const [url, setUrl] = useState(set.communityHealthUrl ?? "");
  const [health, setHealth] = useState<CommunityHealth | null>(null);
  const [busy, setBusy] = useState("");
  const load = () => void api.communityHealthGet().then(setHealth, () => {});
  useEffect(load, [s.tick]);
  useEffect(() => setUrl(s.boot.settings.communityHealthUrl ?? ""), [s.boot.settings.communityHealthUrl]);

  const localVotes = Object.keys(set.healthVotes ?? {}).length;

  const sync = async () => {
    setBusy("sync");
    await s.attempt(async () => {
      const clean = url.trim();
      if ((set.communityHealthUrl ?? "") !== clean) s.setBoot(await api.saveSettings({ ...set, communityHealthUrl: clean }));
      const h = await api.communityHealthSync(clean);
      setHealth(h);
      const mods = Object.keys(h.mods ?? {}).length;
      s.toast(mods ? `同步成功，社区汇总覆盖 ${mods} 个模组` : "同步成功，但汇总里暂时还没有模组数据");
    });
    setBusy("");
  };

  const importFile = async () => {
    const picked = await open({ multiple: false, filters: [{ name: "社区健康度汇总 JSON", extensions: ["json"] }] });
    if (!picked || Array.isArray(picked)) return;
    setBusy("import");
    await s.attempt(async () => {
      const h = await api.communityHealthImport(picked);
      setHealth(h);
      s.toast(`已导入汇总，共 ${Object.keys(h.mods ?? {}).length} 个模组`);
    });
    setBusy("");
  };

  const copyContribution = async () => {
    await s.attempt(async () => {
      const text = await api.communityContribution();
      await navigator.clipboard.writeText(text);
    }, "已复制你的贡献 JSON，可以把它贴到汇总仓库或发给维护者");
  };

  const saveContribution = async () => {
    const path = await save({ defaultPath: "gta6-community-contribution.json", filters: [{ name: "JSON", extensions: ["json"] }] });
    if (!path) return;
    await s.attempt(() => api.communityContributionSave(path), "贡献文件已保存");
  };

  const rows = useMemo(() => {
    const mods = Object.entries(health?.mods ?? {}).map(([uid, st]) => ({ uid, st, ...rates(st) }));
    return mods.sort((a, b) => b.n - a.n).slice(0, 30);
  }, [health]);
  const nameOf = (uid: string) => s.catalogue?.mods.find((m) => m.uid === uid)?.name ?? uid;

  return (
    <>
      <section className="panel">
        <h2>社区健康度汇总</h2>
        <p className="soft">
          「稳定 / 实验」标签除了参考本机情况，还会参考社区里大家自愿分享的「运行稳定 / 帧率下降 / 导致崩溃」统计。本程序不会自动上传任何数据；只有你点「复制 / 保存我的贡献」时，才会生成一份仅包含模组 uid 与三档评价的匿名 JSON（不含用户名、路径或密钥）。你可以把汇总 JSON 放到 GitHub 仓库、网盘或自建的小服务上，再把地址填在下面。
        </p>
        <div className="set">
          <div>
            <b>社区汇总地址</b>
            <small>一个返回 <code>{`{ "mods": { "模组uid": { "stable": 12, "slow": 3, "crash": 1 } } }`}</code> 的 JSON 地址（http/https）。</small>
          </div>
          <div className="row net-url">
            <input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://…/community-health.json" spellCheck={false} />
            <Button kind="main" icon={<RefreshCw size={15} />} busy={busy === "sync"} onClick={() => void sync()}>
              保存并同步
            </Button>
          </div>
        </div>
        <div className="row">
          <Button icon={<Upload size={15} />} busy={busy === "import"} onClick={() => void importFile()}>
            导入汇总文件
          </Button>
          <span className="soft">上次同步：{health?.updated ? ago(health.updated) : "尚未同步"}</span>
        </div>
      </section>

      <section className="panel">
        <h2>我的自评贡献</h2>
        <p className="soft">本机已填写 {localVotes} 条健康度自评（在模组详情页点「运行稳定 / 帧率下降 / 导致崩溃」）。</p>
        <div className="row">
          <Button icon={<Copy size={15} />} disabled={!localVotes} onClick={() => void copyContribution()}>
            复制我的贡献 JSON
          </Button>
          <Button icon={<Download size={15} />} disabled={!localVotes} onClick={() => void saveContribution()}>
            保存为文件
          </Button>
        </div>
      </section>

      <section className="panel">
        <h2>当前汇总</h2>
        {!rows.length ? (
          <p className="soft">还没有社区汇总数据。同步或导入一个汇总文件后，这里会列出各模组的社区稳定率，模组详情页也会显示对应统计。</p>
        ) : (
          <div className="community-list">
            {rows.map((r) => (
              <div className="community-row" key={r.uid}>
                <b title={r.uid}>{nameOf(r.uid)}</b>
                <span>稳定 {r.stable}%</span>
                <span>帧率下降 {r.slow}%</span>
                <span className={r.crash >= 15 ? "bad-text" : ""}>崩溃 {r.crash}%</span>
                <small>{r.n} 人反馈</small>
              </div>
            ))}
          </div>
        )}
      </section>
    </>
  );
}
