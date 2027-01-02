import { useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Download, FolderOpen, RefreshCw, Trash2, Upload } from "lucide-react";
import { api, size, type StorageUse } from "../api";
import { Button, useStore } from "../ui";

/** 设置 → 备份：个人资料包导出 / 导入。 */
export function ProfilePanel() {
  const s = useStore();
  const [busy, setBusy] = useState("");

  const exportBundle = async () => {
    let path: string | null = null;
    try {
      path = await save({ defaultPath: `gta6-profile-${new Date().toISOString().slice(0, 10)}.json`, filters: [{ name: "GTA6 个人资料包", extensions: ["json"] }] });
    } catch (e) {
      s.toast(String(e), true);
      return;
    }
    if (!path) return;
    setBusy("export");
    await s.attempt(async () => {
      await api.profileExport(path!);
    }, "个人资料包已导出");
    setBusy("");
  };

  const importBundle = async () => {
    let picked: string | string[] | null = null;
    try {
      picked = await open({ multiple: false, filters: [{ name: "GTA6 个人资料包", extensions: ["json"] }] });
    } catch (e) {
      s.toast(String(e), true);
      return;
    }
    if (!picked || Array.isArray(picked)) return;
    setBusy("import");
    await s.attempt(async () => {
      const r = await api.profileImport(picked as string);
      await s.reload();
      void s.refreshCatalogue(false);
      s.toast(`导入完成：设置 ${r.settings} 项、配置档 ${r.presets} 个、术语 ${r.glossary} 条、手工译文 ${r.overrides} 条`);
    });
    setBusy("");
  };

  return (
    <section className="panel">
      <h2>个人资料包</h2>
      <p className="soft">
        把你在本机的偏好与积累打包成一个 JSON 文件，换电脑或重装后一键恢复。包含：设置与外观、模组来源（自定义来源 / 开关）、收藏与列表、备注、配置档、加载顺序、健康度自评、翻译术语表与手工译文、网络与 AI 配置（不含 API Key）。<b>不包含</b>游戏目录 / 启动器路径、已安装模组、下载文件和 GitHub 登录凭据。
      </p>
      <div className="row">
        <Button kind="main" icon={<Download size={15} />} busy={busy === "export"} onClick={() => void exportBundle()}>
          导出个人资料包
        </Button>
        <Button icon={<Upload size={15} />} busy={busy === "import"} onClick={() => void importBundle()}>
          导入个人资料包
        </Button>
      </div>
      <p className="soft">导入时同名配置档会被资料包里的版本覆盖，其它配置档保留；本机的游戏目录、启动器与 API Key 始终保留本机设置。</p>
    </section>
  );
}

/** 设置 → 备份：存储占用统计与安全清理。 */
export function StoragePanel() {
  const s = useStore();
  const [uses, setUses] = useState<StorageUse[] | null>(null);
  const [busy, setBusy] = useState("");
  const load = () => void api.storageUsage().then(setUses, () => setUses([]));
  useEffect(load, [s.tick]);

  const clear = async (u: StorageUse) => {
    setBusy(u.id);
    await s.attempt(async () => {
      const freed = await api.storageClear(u.id);
      s.toast(`已清理「${u.label}」，释放 ${size(freed)}`);
      load();
    });
    setBusy("");
  };

  const total = (uses ?? []).reduce((n, u) => n + u.bytes, 0);
  return (
    <section className="panel">
      <div className="row storage-head">
        <div>
          <h2>存储占用</h2>
          <p className="soft">共占用 {size(total)}。备份、图片与来源缓存、翻译缓存/术语表、报告草稿和运行日志默认都保存在 GTA6ModManager.exe 同目录的 Data 文件夹下；清理只删除可再生成的缓存，备份与下载文件请自行确认后处理。</p>
        </div>
        <Button kind="quiet" icon={<RefreshCw size={14} />} onClick={load}>
          重新统计
        </Button>
      </div>
      <div className="storage-list">
        {(uses ?? []).map((u) => (
          <div className="storage-row" key={u.id}>
            <div className="storage-name">
              <b>{u.label}</b>
              <small>
                {size(u.bytes)} · {u.files} 个文件 · <span className="path">{u.path}</span>
              </small>
            </div>
            <div className="row">
              {u.clearable ? (
                <Button kind="quiet" icon={<Trash2 size={14} />} busy={busy === u.id} disabled={u.bytes === 0} onClick={() => void clear(u)}>
                  清理
                </Button>
              ) : (
                <Button kind="quiet" icon={<FolderOpen size={14} />} onClick={() => void s.attempt(() => api.reveal(u.path))}>
                  打开位置
                </Button>
              )}
            </div>
          </div>
        ))}
        {!uses && <p className="soft">正在统计…</p>}
      </div>
    </section>
  );
}
