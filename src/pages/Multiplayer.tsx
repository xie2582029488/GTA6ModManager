// Multiplayer platforms hub: FasterMP is built in, other GTA 6 multiplayer projects found online can be
// picked by the player. Nothing is downloaded or launched from here; every button opens the official page.
import { useCallback, useEffect, useMemo, useState } from "react";
import { Check, CheckCircle2, Copy, ExternalLink, Gamepad2, Globe2, Info, Play, Radio, RefreshCw, Search, Server, ShieldAlert, Star, Users } from "lucide-react";
import { api, type MpLocal, type MpServer, type MpServerList } from "../api";
import { Button, Empty, Head, Modal, Switch, useStore } from "../ui";
import { useLiveText } from "../live";

type Platform = {
  id: string;
  name: string;
  vendor: string;
  status: string;
  statusKind: "ok" | "beta" | "warn" | "off";
  tagline: string;
  about: string;
  features: string[];
  requirements: string[];
  links: { label: string; url: string }[];
  caution?: string;
  core?: boolean;
};

const PLATFORMS: Platform[] = [
  {
    id: "fastermp",
    name: "FasterMP",
    vendor: "FasterMP 官方（fastermp.app）",
    status: "推荐 · 已内置",
    statusKind: "ok",
    tagline: "免费的 PC 端 GTA6 多人联机框架，带客户端、服务器浏览器和自建服务器工具。",
    about:
      "FasterMP 是当前活跃度最高的 GTA6 多人联机平台：官网显示数百名在线玩家与数百个服务器，支持角色扮演（Roleplay）、自由模式（Freeroam）与竞速（Racing），也可以只和朋友开私人房间。服务器主可编写 Luau 脚本自定义玩法。",
    features: [
      "公共服务器浏览器：游戏内按 F8 打开，Quick Play 快速匹配",
      "F3 选择载具 / 切换角色，N 长按语音，/race 发起竞速",
      "支持自建服务器（Friends 模式可只和朋友玩）",
      "Windows 官方启动器与 Linux（PengVIn）版本，免费",
    ],
    requirements: [
      "需要已安装 GTA6（Xbox 1.0.2.1 移植环境）与支持原生模组的启动器",
      "较新的 VODKA Continued 1.1.4 已内置 Multiplayer 标签，可直接安装 FasterMP 并选服",
      "使用 Tequila 等其他启动器时，请从官网下载页面获取官方 FasterMP 客户端",
    ],
    links: [
      { label: "打开 FasterMP 官网", url: "https://fastermp.app/" },
      { label: "下载页面", url: "https://fastermp.app/download" },
      { label: "浏览服务器", url: "https://fastermp.app/servers" },
      { label: "安装文档", url: "https://fastermp.app/docs/install" },
    ],
    core: true,
  },
  {
    id: "sixm",
    name: "SixM（PlaySixM）",
    vendor: "PlaySixM / sixm.win",
    status: "公开测试 · 早期",
    statusKind: "beta",
    tagline: "共享自由活动世界，自带账号、官方服务器与自建服务器，可通过 SixM Launcher 进入。",
    about:
      "PlaySixM 维护的另一款同名 GTA6 多人项目：提供共享自由活动世界、竞速、抢劫、房产等玩法，官方服务器约 64 人，也支持自建服务器。启动器与运行时仍处于公开测试，部分社区版本含加密代币相关功能，请自行判断。",
    features: ["共享自由活动世界与官方服务器", "支持自建专用服务器", "Windows 启动器（SixM Launcher）"],
    requirements: ["Windows 10/11 x64", "需要兼容的非官方 PC 运行环境（如 VODKA 等）"],
    links: [
      { label: "SixM 官网", url: "https://sixm.win/" },
      { label: "GitHub 发布页", url: "https://github.com/PlaySixM/launcher" },
      { label: "状态与校验信息", url: "https://gta6pcportstatus.com/projects/sixm/" },
    ],
    caution: "启动器未签名，且社区版本涉及加密代币功能；仅从官方渠道下载并核对 SHA-256。",
  },
  {
    id: "zexm",
    name: "ZexM（原 SixM，1LLUSION 团队）",
    vendor: "1LLUSION / getsixm.com",
    status: "公开 Beta",
    statusKind: "beta",
    tagline: "类似 FiveM 的角色扮演服务器平台：社区开服、Lua 脚本、角色与职业系统。",
    about:
      "此前以 SixM 名义宣传、后改名为 ZexM 的项目，目标是由社区搭建角色扮演服务器。测试版提供 Windows 启动器，但早期版本的自建服人数上限与稳定性仍有限；该项目与 PlaySixM 的 SixM 是两个不同团队。",
    features: ["社区角色扮演服务器", "Lua / HTML / CSS / JS 脚本与资源市场", "官方服务器与自建服务器"],
    requirements: ["Windows 10/11", "GeForce RTX 2070 / 16GB 内存级别或更高（官方最低要求）", "兼容的非官方 PC 运行环境"],
    links: [
      { label: "ZexM 官网", url: "https://getsixm.com/" },
      { label: "项目状态说明", url: "https://outsidergaming.com/sixm-trademark/" },
    ],
    caution: "安装包未做数字签名，Windows 可能弹出警告；测试版功能有限，请只从官网下载。",
  },
  {
    id: "vimp",
    name: "VI-MP",
    vendor: "VI-MP（GitHub 开源）",
    status: "发布版 v0.3.8 · 实验性",
    statusKind: "beta",
    tagline: "面向 PC 版 GTA6 1.0.2.1 的社区多人模组，支持专用服务器与 FiveM 风格资源。",
    about:
      "VI-MP 的思路接近 FiveM / alt:V：玩家加入专用服务器，服主可用 Lua、JavaScript、C# 编写资源；支持文字聊天、语音聊天、名牌、玩家列表和乘坐他人车辆。项目自称处于早期实验阶段，经过测试的运行时是 larp。",
    features: ["专用服务器 + 服务器浏览器", "Lua / JavaScript / C# 资源脚本", "文字与语音聊天、乘客座位同步"],
    requirements: ["Windows 10/11 x64", "GTA6 1.0.2.1", "larp 游戏层（也可尝试 VIctory / Raptor / Darner）"],
    links: [
      { label: "GitHub 仓库", url: "https://github.com/VI-MP/VI-MP" },
      { label: "下载 v0.3.8", url: "https://github.com/VI-MP/VI-MP/releases/tag/v0.3.8" },
    ],
    caution: "早期实验项目，服主自建服务器使用 7788 端口；安装前请备份存档。",
  },
  {
    id: "coop4",
    name: "4PlayersCoop",
    vendor: "vyksav（本地合作模组）",
    status: "本地同屏 · 2–4 人",
    statusKind: "ok",
    tagline: "不是在线联机：让 2–4 名玩家各用手柄/键鼠在同一块屏幕上玩 GTA6 剧情模式。",
    about:
      "适合本地沙发合作：每位玩家有自己的瞄准、装备与血量，可同乘一辆车（驾驶员控制镜头），支持友军伤害/无限弹药等选项。朋友不在身边时也可配合 Parsec 等串流工具远程加入。",
    features: ["2–4 人共享屏幕合作", "Xbox / PlayStation / 键鼠输入可同时使用", "剧情角色皮肤、共享驾驶、救起队友"],
    requirements: ["Windows 10/11 x64（支持 AVX2 的 CPU）", "VODKA 0.7.3", "GTA6 1.0.2.1", "每位玩家一个输入设备"],
    links: [{ label: "模组介绍与下载", url: "https://gta6help.com/zh/mods/4playerscoop/" }],
    caution: "仅适配 VODKA 0.7.3，更新前请备份 coop.ini；没有在线多人。",
  },
  {
    id: "vicem",
    name: "VICEM",
    vendor: "社区项目",
    status: "实验性 · 模拟后端",
    statusKind: "warn",
    tagline: "界面已可运行的 GTA6 多人启动器项目，但服务器和会话目前仍由模拟后端模拟。",
    about:
      "VICEM 目前更像早期界面原型：服务器列表与会话数据来自模拟后端，尚不能当作稳定的真实联机平台使用。收录它只是方便你了解生态，不建议现在投入使用。",
    features: ["启动器界面原型", "服务器 / 会话为模拟数据"],
    requirements: ["需要自己的 GTA6 副本"],
    links: [{ label: "项目收录信息", url: "https://gta6help.com/zh/mods/" }],
    caution: "当前不具备完整真实联机能力。",
  },
  {
    id: "revivedmp",
    name: "ReVIvedMP",
    vendor: "ReVIvedMP（已下架）",
    status: "无官方渠道 · 不建议",
    statusKind: "off",
    tagline: "早期开源多人模组（最多 64 人），2026-12-23 起 GitHub 项目页被 DMCA 封禁，无官方下载。",
    about:
      "ReVIvedMP 曾是基于 GTA6 Xbox 1.0.2.1 + larp 的开源多人模组，带 DLL、专用服务器和 ReVIvedMP Launcher。2026 年 12 月 23 日 GitHub 对其项目页进行了版权下架，目前没有可核验的官方渠道；最后版本号为 v0.1.173-l4.1.22。",
    features: ["曾支持自建服务器（最多 64 人）", "同步交通、行人、警察、车辆、时间与天气", "F8 游戏内传送/刷车菜单"],
    requirements: ["GTA6 Xbox 1.0.2.1 + larp 系列运行时"],
    links: [{ label: "项目历史说明", url: "https://gta6help.com/zh/mods/revivedmp/" }],
    caution: "GitHub 已被 DMCA 下架，无官方下载渠道；请勿运行来源不明的安装包。",
  },
];

const STORE_KEY = "palm.mp.added.v1";
const readAdded = (): string[] => {
  try {
    const v = JSON.parse(localStorage.getItem(STORE_KEY) ?? "null");
    if (Array.isArray(v)) return v.filter((x) => typeof x === "string");
  } catch {
    // ignore
  }
  return ["fastermp"];
};
const saveAdded = (ids: string[]) => {
  try {
    localStorage.setItem(STORE_KEY, JSON.stringify(ids));
  } catch {
    // ignore
  }
};

const links = (p: Platform) => (
  <div className="mp-links">
    {p.links.map((l) => (
      <Button key={l.url} icon={<ExternalLink size={14} />} onClick={() => void api.openUrl(l.url)}>
        {l.label}
      </Button>
    ))}
  </div>
);

const TAG_LABEL: Record<string, string> = {
  roleplay: "角色扮演",
  rp: "角色扮演",
  freeroam: "自由模式",
  sandbox: "自由模式",
  racing: "竞速",
  race: "竞速",
  zh: "中文",
  cn: "中文",
  chinese: "中文",
  russian: "俄语",
  arabic: "阿拉伯语",
  spanish: "西班牙语",
  portuguese: "葡萄牙语",
  german: "德语",
  french: "法语",
  polish: "波兰语",
  turkish: "土耳其语",
  japanese: "日语",
  korean: "韩语",
  jobs: "职业",
  police: "警察",
  economy: "经济",
  voice: "语音",
  custom: "自定义",
  pvp: "PVP",
};

const tagLabel = (t: string) => TAG_LABEL[t] ?? (/^build-\d+$/.test(t) ? `Build ${t.slice(6)}` : /^build-/.test(t) ? "" : t);
const serverKinds = (s: MpServer) => {
  const hay = `${s.name} ${s.description} ${s.tags.join(" ")}`.toLowerCase();
  const tags = new Set(s.tags);
  return {
    rp: tags.has("roleplay") || tags.has("rp") || /roleplay|\brp\b/.test(hay),
    free: tags.has("freeroam") || tags.has("sandbox") || /freeroam|sandbox/.test(hay),
    race: tags.has("racing") || tags.has("race") || /racing|\brace\b/.test(hay),
    zh: tags.has("zh") || tags.has("cn") || tags.has("chinese") || /[\u4e00-\u9fff]/.test(hay) || /中文|中国|华语|华夏/.test(hay),
  };
};

const FAV_KEY = "palm.mp.favs.v1";
const serverId = (it: MpServer) => `${it.join}\u0001${it.name}`;
const readFavs = (): string[] => {
  try {
    const v = JSON.parse(localStorage.getItem(FAV_KEY) ?? "null");
    if (Array.isArray(v)) return v.filter((x) => typeof x === "string");
  } catch {
    // ignore
  }
  return [];
};
const saveFavs = (ids: string[]) => {
  try {
    localStorage.setItem(FAV_KEY, JSON.stringify(ids));
  } catch {
    // ignore
  }
};

/** Server detail dialog: live-translates the name and description, shows full tags/stats and copy/favorite actions. */
function ServerDetail({ server, onClose, fav, onFav }: { server: MpServer; onClose: () => void; fav: boolean; onFav: () => void }) {
  const s = useStore();
  const nm = useLiveText(server.name);
  const ds = useLiveText(server.description);
  const labels = server.tags.map(tagLabel).filter(Boolean).slice(0, 12);
  return (
    <Modal
      title="服务器详情"
      onClose={onClose}
      glass
      wide
      foot={
        <>
          <Button icon={<ExternalLink size={14} />} onClick={() => void api.openUrl("https://fastermp.app/servers")}>
            在官网查看
          </Button>
          <Button kind="main" onClick={onClose}>
            关闭
          </Button>
        </>
      }
    >
      <div className="mps-detail">
        <div className="mps-detail-head">
          <div>
            <h3>{nm.shown || server.name}</h3>
            {nm.shown && nm.shown !== server.name && <small className="soft">原名：{server.name}</small>}
          </div>
          <button type="button" className={`mps-fav big ${fav ? "on" : ""}`} onClick={onFav} title={fav ? "取消收藏" : "收藏服务器"} aria-pressed={fav}>
            <Star size={18} fill={fav ? "currentColor" : "none"} />
          </button>
        </div>
        <div className="mps-detail-stats">
          <span>
            <b>{server.players}</b> 在线玩家
          </span>
          <span>
            <b>{server.maxPlayers > 0 ? server.maxPlayers : "?"}</b> 最大玩家
          </span>
          {server.version != null && (
            <span>
              <b>v{server.version}</b> 协议版本
            </span>
          )}
        </div>
        {!!labels.length && (
          <div className="mps-detail-tags">
            {labels.map((l) => (
              <i key={l} className="mps-tag">
                {l}
              </i>
            ))}
          </div>
        )}
        <div className="mps-detail-desc">
          <b>服务器简介</b>
          <p>{ds.shown || "该服务器没有提供简介。"}</p>
          {ds.state === "busy" && <small className="soft">简介正在自动翻译为中文…</small>}
          {ds.shown && ds.shown !== server.description && (
            <details>
              <summary className="soft">查看原文</summary>
              <p className="soft">{server.description}</p>
            </details>
          )}
        </div>
        <div className="mps-detail-join">
          <span className="soft">加入地址</span>
          <code>{server.join || "未公开地址"}</code>
          <Button icon={<Copy size={14} />} disabled={!server.join} onClick={() => void s.attempt(() => navigator.clipboard.writeText(server.join), `已复制服务器地址：${server.join}`)}>
            复制地址
          </Button>
        </div>
        <p className="soft mps-note">
          <Info size={14} aria-hidden /> 进入服务器需要已安装 FasterMP 客户端；复制地址后可在游戏内按 F8 打开服务器浏览器按地址加入。
        </p>
      </div>
    </Modal>
  );
}

/** Live preview of FasterMP's public server list. */
function ServerList() {
  const s = useStore();
  const [data, setData] = useState<MpServerList | null>(null);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const [q, setQ] = useState("");
  const [kind, setKind] = useState<"all" | "rp" | "free" | "race" | "zh">("all");
  const [sort, setSort] = useState<"players" | "slots" | "new" | "name">("players");
  const [showAll, setShowAll] = useState(false);
  const [favs, setFavs] = useState<string[]>(readFavs);
  const [onlyFav, setOnlyFav] = useState(false);
  const [onlyZh, setOnlyZh] = useState(false);
  const [onlyOnline, setOnlyOnline] = useState(false);
  const [detail, setDetail] = useState<MpServer | null>(null);
  const [local, setLocal] = useState<MpLocal | null>(null);
  const [launching, setLaunching] = useState(false);

  const runnerDir = s.boot.runner?.dir ?? null;
  const gameDir = s.boot.settings.gameDir ?? null;

  const load = useCallback(async (quiet = false) => {
    if (!quiet) setBusy(true);
    try {
      const got = await api.mpServers();
      setData(got);
      setErr("");
    } catch (e) {
      setErr(String(e));
    }
    if (!quiet) setBusy(false);
  }, []);

  useEffect(() => {
    void load();
    void api.mpLocal(runnerDir, gameDir).then(setLocal, () => setLocal(null));
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void load(true);
    }, 60000);
    return () => window.clearInterval(timer);
  }, [load, runnerDir, gameDir]);

  const toggleFav = (it: MpServer) => {
    const id = serverId(it);
    setFavs((was) => {
      const next = was.includes(id) ? was.filter((x) => x !== id) : [...was, id];
      saveFavs(next);
      return next;
    });
  };

  const launch = async () => {
    if (launching) return;
    setLaunching(true);
    await s.attempt(() => api.mpLaunchFastermp(runnerDir, gameDir), "已启动 FasterMP 客户端");
    setLaunching(false);
  };

  const items = useMemo(() => {
    if (!data) return [];
    const needle = q.trim().toLowerCase();
    const filtered = data.items.filter((it) => {
      if (needle && !`${it.name} ${it.description} ${it.tags.join(" ")} ${it.join}`.toLowerCase().includes(needle)) return false;
      if (onlyFav && !favs.includes(serverId(it))) return false;
      if (onlyZh && !serverKinds(it).zh) return false;
      if (onlyOnline && it.players <= 0) return false;
      if (kind === "all") return true;
      return serverKinds(it)[kind];
    });
    const scored = [...filtered];
    if (sort === "players") scored.sort((a, b) => b.players - a.players || b.maxPlayers - a.maxPlayers);
    else if (sort === "slots") scored.sort((a, b) => (b.maxPlayers - b.players) - (a.maxPlayers - a.players) || b.players - a.players);
    else if (sort === "new") scored.sort((a, b) => (b.since ?? 0) - (a.since ?? 0) || b.players - a.players);
    else scored.sort((a, b) => a.name.localeCompare(b.name, "zh-CN"));
    return scored;
  }, [data, q, kind, sort, favs, onlyFav, onlyZh, onlyOnline]);

  // Virtual-ish pagination for the full list: show 8 in preview, 30 more per "load more" click.
  const [pageSize, setPageSize] = useState(8);
  const limit = showAll ? pageSize : 8;
  const preview = items.slice(0, limit);
  const updated = data ? new Date(data.fetchedAt * 1000).toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" }) : "";

  return (
    <section className="part mps">
      <div className="mps-head">
        <h2>
          <Server size={18} /> FasterMP 服务器列表 <em className="mps-live">实时预览</em>
        </h2>
        <div className="mps-stats">
          {data ? (
            <>
              <span>
                <b>{data.players}</b> 在线玩家
              </span>
              <span>
                <b>{data.servers}</b> 服务器
              </span>
              <span className="soft">{updated} 更新 · 每 60 秒自动刷新</span>
            </>
          ) : (
            <span className="soft">{busy ? "正在获取服务器列表…" : "等待获取服务器列表"}</span>
          )}
          <Button icon={<RefreshCw size={15} />} busy={busy} onClick={() => void load()}>
            刷新
          </Button>
        </div>
      </div>

      <div className={`mps-local ${local?.installed ? "ok" : ""}`}>
        {local?.installed ? (
          <>
            <CheckCircle2 size={16} aria-hidden />
            <span>
              已检测到 FasterMP 客户端：<code title={local.path ?? ""}>{local.path}</code>
            </span>
            <div className="mp-links">
              <Button icon={<ExternalLink size={14} />} onClick={() => local.path && void s.attempt(() => api.reveal(local.path!), "已在文件管理器中定位")}>
                打开所在目录
              </Button>
              <Button kind="main" icon={<Play size={14} />} busy={launching} onClick={() => void launch()}>
                启动 FasterMP
              </Button>
            </div>
          </>
        ) : (
          <>
            <Info size={16} aria-hidden />
            <span>
              未在启动器或游戏目录检测到 FasterMP 客户端（FasterMP.exe）。{local?.searched.length ? `已搜索：${local.searched.join("、")}` : "可先设置启动器目录。"}
            </span>
            <Button icon={<ExternalLink size={14} />} onClick={() => void api.openUrl("https://fastermp.app/download")}>
              去官网下载
            </Button>
          </>
        )}
      </div>

      <p className="soft mps-intro">
        直接读取 FasterMP 官方公开 API 的服务器列表预览：共 {data?.items.length ?? "…"} 个服务器参与排序，按在线人数从高到低显示前 8 个；可以搜索、筛选类型、收藏服务器、查看翻译后的详情并分页展开更多。
      </p>

      <div className="mps-controls">
        <label className="mps-search">
          <Search size={15} aria-hidden />
          <input value={q} onChange={(e) => setQ(e.target.value)} placeholder="搜索服务器名称、简介、标签或地址" aria-label="搜索 FasterMP 服务器" />
          {q && (
            <button type="button" className="mps-clear" onClick={() => setQ("")} aria-label="清空搜索">
              ×
            </button>
          )}
        </label>
        <div className="mps-kinds" role="tablist" aria-label="服务器类型">
          {(
            [
              ["all", "全部"],
              ["rp", "角色扮演"],
              ["free", "自由模式"],
              ["race", "竞速"],
              ["zh", "中文"],
            ] as const
          ).map(([id, label]) => (
            <button key={id} type="button" role="tab" aria-selected={kind === id} className={`mps-kind ${kind === id ? "on" : ""}`} onClick={() => setKind(id)}>
              {label}
            </button>
          ))}
        </div>
        <select className="mps-sort" value={sort} onChange={(e) => setSort(e.target.value as typeof sort)} aria-label="服务器排序">
          <option value="players">按在线玩家排序</option>
          <option value="slots">按剩余空位排序</option>
          <option value="new">按最新收录排序</option>
          <option value="name">按名称排序</option>
        </select>
      </div>

      <div className="mps-toggles">
        <button type="button" className={`mps-toggle ${onlyOnline ? "on" : ""}`} aria-pressed={onlyOnline} onClick={() => setOnlyOnline((v) => !v)}>
          只看有玩家
        </button>
        <button type="button" className={`mps-toggle ${onlyZh ? "on" : ""}`} aria-pressed={onlyZh} onClick={() => setOnlyZh((v) => !v)}>
          只看中文
        </button>
        <button type="button" className={`mps-toggle ${onlyFav ? "on" : ""}`} aria-pressed={onlyFav} onClick={() => setOnlyFav((v) => !v)}>
          <Star size={13} fill={onlyFav ? "currentColor" : "none"} /> 只看收藏（{favs.length}）
        </button>
        {(q || kind !== "all" || onlyOnline || onlyZh || onlyFav) && (
          <button type="button" className="mps-toggle clear" onClick={() => (setQ(""), setKind("all"), setOnlyOnline(false), setOnlyZh(false), setOnlyFav(false))}>
            清除全部筛选
          </button>
        )}
      </div>

      {err && (
        <p className="mps-warn" role="alert">
          {data ? `刷新失败，当前显示上次获取的结果：${err}` : `获取服务器列表失败：${err}`}
        </p>
      )}

      {!data && !err ? (
        <p className="mps-loading">
          <RefreshCw size={15} className="spin" aria-hidden /> 正在从 fastermp.app 获取服务器列表…
        </p>
      ) : data && items.length === 0 ? (
        <Empty title="没有匹配的服务器" text={q || kind !== "all" || onlyFav || onlyZh || onlyOnline ? "换个关键词或筛选条件再试试。" : "FasterMP 当前没有公开服务器。"} />
      ) : (
        <div className="mps-list">
          {preview.map((it, i) => {
            const labels = it.tags.map(tagLabel).filter(Boolean).slice(0, 5);
            const fav = favs.includes(serverId(it));
            return (
              <article key={`${it.join}-${it.name}-${i}`} className="mps-row">
                <span className="mps-main">
                  <span className="mps-name-line">
                    <button type="button" className="mps-name-btn" title="查看服务器详情与翻译简介" onClick={() => setDetail(it)}>
                      {it.name}
                    </button>
                    {it.version != null && <i className="mps-ver">v{it.version}</i>}
                    {labels.map((l) => (
                      <i key={l} className="mps-tag">
                        {l}
                      </i>
                    ))}
                  </span>
                  {it.description && <span className="mps-desc">{it.description}</span>}
                </span>
                <div className="mps-count" title="在线玩家 / 最大玩家数">
                  <b>{it.players}</b>
                  <small>/ {it.maxPlayers > 0 ? it.maxPlayers : "?"}</small>
                </div>
                <div className="mps-addr">
                  <div className="mps-addr-top">
                    <button type="button" className={`mps-fav ${fav ? "on" : ""}`} onClick={() => toggleFav(it)} title={fav ? "取消收藏" : "收藏服务器"} aria-label={fav ? "取消收藏" : "收藏服务器"} aria-pressed={fav}>
                      <Star size={14} fill={fav ? "currentColor" : "none"} />
                    </button>
                    <code title={it.join}>{it.join || "未公开地址"}</code>
                  </div>
                  <div className="mp-links">
                    <Button onClick={() => setDetail(it)}>详情</Button>
                    <Button icon={<Copy size={14} />} disabled={!it.join} onClick={() => void s.attempt(() => navigator.clipboard.writeText(it.join), `已复制服务器地址：${it.join}`)}>
                      复制地址
                    </Button>
                  </div>
                </div>
              </article>
            );
          })}
        </div>
      )}

      {data && (
        <div className="mps-more">
          <span className="soft">
            显示 {preview.length} / {items.length} 个服务器{showAll && items.length > limit ? `（已加载 ${limit} 个）` : ""}
          </span>
          <div className="mp-links">
            {items.length > 8 && (
              <Button
                onClick={() => {
                  if (!showAll) {
                    setShowAll(true);
                    setPageSize(38);
                  } else if (pageSize < items.length) {
                    setPageSize((n) => n + 30);
                  } else {
                    setShowAll(false);
                  }
                }}
              >
                {!showAll ? `展开更多（共 ${items.length} 个）` : pageSize < items.length ? `再加载 30 个（已显示 ${preview.length}）` : "收起为预览"}
              </Button>
            )}
            <Button icon={<ExternalLink size={14} />} onClick={() => void api.openUrl("https://fastermp.app/servers")}>
              在官网查看完整列表
            </Button>
          </div>
        </div>
      )}

      <p className="soft mps-note">
        <Info size={14} aria-hidden /> 进入服务器需要先安装 FasterMP 客户端（见上方本机检测与下方平台卡片）；服务器名称与简介来自官方接口，包含多国语言原文，点击服务器名称可在详情里查看自动翻译。点击「复制地址」后可在游戏内 F8 服务器浏览器按地址加入。
      </p>

      {detail && <ServerDetail server={detail} onClose={() => setDetail(null)} fav={favs.includes(serverId(detail))} onFav={() => toggleFav(detail)} />}
    </section>
  );
}

export function Multiplayer() {
  const [added, setAdded] = useState<string[]>(readAdded);

  const toggle = (id: string, on: boolean) => {
    setAdded((was) => {
      const next = on ? [...new Set([...was, id])] : was.filter((x) => x !== id);
      const withCore = [...new Set(["fastermp", ...next])];
      saveAdded(withCore);
      return withCore;
    });
  };

  const chosen = PLATFORMS.filter((p) => p.id === "fastermp" || added.includes(p.id));
  const candidates = PLATFORMS.filter((p) => p.id !== "fastermp");

  return (
    <>
      <Head
        title="多人联机"
        text="GTA6 目前没有官方线上模式。这里汇总可用的第三方多人联机平台：FasterMP 已内置推荐，其余平台来自全网调研，你可以在下方自行勾选加入常用列表（只保存你的选择，不会自动下载或运行任何程序）。"
      >
        <span className="mp-chip">
          <Users size={15} /> 已选 {chosen.length} 个平台
        </span>
      </Head>

      <ServerList />

      <section className="part">
        <h2>
          <Check size={18} /> 已添加的平台
        </h2>
        <div className="mp-grid">
          {chosen.map((p) => (
            <article key={p.id} className={`mp-card mp-${p.statusKind}`}>
              <header>
                <div>
                  <h3>
                    {p.name} {p.core && <em className="mp-core">推荐 · 内置</em>}
                  </h3>
                  <small className="soft">{p.vendor}</small>
                </div>
                <i className={`mp-badge ${p.statusKind}`}>{p.status}</i>
              </header>
              <p className="mp-tagline">{p.tagline}</p>
              <p className="soft">{p.about}</p>
              <div className="mp-cols">
                <div>
                  <b>
                    <Radio size={14} /> 主要功能
                  </b>
                  <ul>
                    {p.features.map((f) => (
                      <li key={f}>{f}</li>
                    ))}
                  </ul>
                </div>
                <div>
                  <b>
                    <Server size={14} /> 使用条件
                  </b>
                  <ul>
                    {p.requirements.map((f) => (
                      <li key={f}>{f}</li>
                    ))}
                  </ul>
                </div>
              </div>
              {p.caution && (
                <p className="mp-caution">
                  <ShieldAlert size={14} aria-hidden /> {p.caution}
                </p>
              )}
              {links(p)}
            </article>
          ))}
        </div>
      </section>

      <section className="part">
        <h2>
          <Globe2 size={18} /> 候选平台（全网搜索，由你挑选）
        </h2>
        <p className="soft">
          勾选表示把它加入上面的「已添加的平台」列表；取消勾选只会从列表移除，不会卸载任何文件。所有平台均为第三方非官方项目，涉及非官方 PC 运行环境，
          请自行评估账号、存档与安全风险并只从官方渠道下载。
        </p>
        <div className="mp-grid">
          {candidates.map((p) => {
            const on = added.includes(p.id);
            const disabled = p.id === "revivedmp" || p.id === "vicem";
            return (
              <article key={p.id} className={`mp-card mp-${p.statusKind} ${on ? "on" : ""}`}>
                <header>
                  <div>
                    <h3>{p.name}</h3>
                    <small className="soft">{p.vendor}</small>
                  </div>
                  <i className={`mp-badge ${p.statusKind}`}>{p.status}</i>
                </header>
                <p className="mp-tagline">{p.tagline}</p>
                <p className="soft">{p.about}</p>
                <div className="mp-cols">
                  <div>
                    <b>
                      <Gamepad2 size={14} /> 特点
                    </b>
                    <ul>
                      {p.features.map((f) => (
                        <li key={f}>{f}</li>
                      ))}
                    </ul>
                  </div>
                  <div>
                    <b>
                      <Server size={14} /> 要求
                    </b>
                    <ul>
                      {p.requirements.map((f) => (
                        <li key={f}>{f}</li>
                      ))}
                    </ul>
                  </div>
                </div>
                {p.caution && (
                  <p className="mp-caution">
                    <ShieldAlert size={14} aria-hidden /> {p.caution}
                  </p>
                )}
                <div className="mp-add">
                  {disabled ? (
                    <span className="soft">
                      <Info size={14} aria-hidden /> 暂无可用官方渠道 / 尚不可用，不可勾选
                    </span>
                  ) : (
                    <>
                      <span className="soft">{on ? "已加入常用列表" : "勾选后加入上方列表"}</span>
                      <Switch on={on} label={`添加 ${p.name}`} onChange={(v) => toggle(p.id, v)} />
                    </>
                  )}
                </div>
                {links(p)}
              </article>
            );
          })}
        </div>
      </section>

      <p className="soft mp-foot">
        <Info size={14} aria-hidden /> 以上信息整理自各平台官网、GitHub 与公开报道（2027-01-02 核对）。第三方项目可能随时更新或因版权投诉下线，请以官方页面为准；本页不提供任何第三方安装包下载镜像。
      </p>
    </>
  );
}
