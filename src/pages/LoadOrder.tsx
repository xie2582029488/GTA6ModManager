import { useCallback, useEffect, useRef, useState } from "react";
import { AlertTriangle, ArrowDown, ArrowUp, GripVertical, RefreshCw, Wrench } from "lucide-react";
import { api, type LoadGraph, type LoadNode } from "../api";
import { t } from "../i18n";
import { Button, useStore } from "../ui";
import { said, useModTextTick } from "../modtext";

/** "加载顺序与依赖图": drag mods into the order they load in, see dependencies, fix prerequisites and loops. */
export function LoadOrder() {
  useModTextTick();
  const s = useStore();
  const [graph, setGraph] = useState<LoadGraph | null>(null);
  const [busy, setBusy] = useState("");
  const drag = useRef<string | null>(null);
  const [over, setOver] = useState<string | null>(null);

  const nameOf = (n: Pick<LoadNode, "name" | "uid">): string => {
    const listed = s.catalogue?.mods.find((x) => x.uid === n.uid) ?? s.installed.find((x) => x.record.info.uid === n.uid)?.record.info;
    if (listed) return said(listed).name;
    return said({ uid: n.uid, name: n.name, summary: "" }).name;
  };

  const load = useCallback(async () => {
    setGraph(await api.loadOrder().catch(() => null));
  }, []);
  useEffect(() => {
    void load();
  }, [load, s.tick]);

  const byId = (id: string) => graph?.nodes.find((n) => n.id === id);
  const names = (ids: string[]) => ids.map((id) => { const n = byId(id); return n ? nameOf(n) : id; });
  const byName = (raw: string) => { const n = graph?.nodes.find((x) => x.name === raw); return n ? nameOf(n) : raw; };

  const save = async (ids: string[]) => {
    await s.attempt(async () => setGraph(await api.loadOrderSet(ids)));
  };
  const move = (id: string, to: number) => {
    if (!graph) return;
    const ids = graph.nodes.map((n) => n.id);
    const from = ids.indexOf(id);
    if (from < 0 || to < 0 || to >= ids.length || from === to) return;
    ids.splice(to, 0, ...ids.splice(from, 1));
    void save(ids);
  };
  const dropOn = (targetId: string) => {
    setOver(null);
    if (!graph || !drag.current || drag.current === targetId) return;
    const ids = graph.nodes.map((n) => n.id);
    const from = ids.indexOf(drag.current), to = ids.indexOf(targetId);
    if (from < 0 || to < 0) return;
    ids.splice(to, 0, ...ids.splice(from, 1));
    drag.current = null;
    void save(ids);
  };

  const run = async (what: "auto" | "fix") => {
    if (!graph) return;
    if (what === "fix" && !graph.fixable.length) return;
    setBusy(what);
    await s.attempt(
      async () => {
        const next = what === "auto" ? await api.loadOrderAuto() : await api.loadOrderFix();
        setGraph(next);
        if (what === "fix") await s.reload();
      },
      what === "auto" ? t("Sorted by dependencies") : t("Prerequisites switched on and order sorted"),
    );
    setBusy("");
  };

  if (!graph) {
    return (
      <div className="load-order">
        <p className="soft">{s.boot.runner ? t("Reading the load order…") : t("Set up a runner first, then its mods can be ordered here.")}</p>
        <Button icon={<RefreshCw size={15} />} onClick={() => void load()}>
          {t("Check again")}
        </Button>
      </div>
    );
  }

  return (
    <div className="load-order">
      <p className="soft">
        {t("Drag a mod by its handle, or use the arrows, to set the order they load in. Dependencies come from each mod's install record: a mod that needs another one loads after it.")}
      </p>
      {graph.cycles.length > 0 && (
        <div className="order-alert bad" role="alert">
          <AlertTriangle size={16} aria-hidden />
          <div>
            <b>{t("Dependency loop")}</b>
            <small>{graph.cycles.map((c) => [...c, c[0]].map(byName).join(" → ")).join("；")}</small>
            <small>{t("A loop cannot be ordered: one of these mods must be switched off or fixed by its author.")}</small>
          </div>
        </div>
      )}
      {graph.missing.length > 0 && (
        <div className="order-alert warn">
          <AlertTriangle size={16} aria-hidden />
          <div>
            <b>{t("Missing prerequisites")}</b>
            <small>{graph.missing.map(([who, what]) => t("{mod} needs {need}", { mod: byName(who), need: what })).join("；")}</small>
          </div>
        </div>
      )}
      {graph.disabledDeps.length > 0 && (
        <div className="order-alert warn">
          <AlertTriangle size={16} aria-hidden />
          <div>
            <b>{t("Prerequisites switched off")}</b>
            <small>{graph.disabledDeps.map(([who, what]) => t("{mod} needs {need}", { mod: byName(who), need: what })).join("；")}</small>
          </div>
        </div>
      )}
      <div className="row">
        <Button icon={<Wrench size={15} />} busy={busy === "fix"} disabled={!graph.fixable.length || !!busy || s.boot.runner?.running} onClick={() => void run("fix")}>
          {graph.fixable.length ? t("Switch on prerequisites ({n})", { n: graph.fixable.length }) : t("All prerequisites are on")}
        </Button>
        <Button icon={<RefreshCw size={15} />} busy={busy === "auto"} disabled={!graph.nodes.length || !!busy} onClick={() => void run("auto")}>
          {t("Sort by dependencies")}
        </Button>
      </div>
      {graph.nodes.length === 0 ? (
        <p className="soft">{t("No mod is installed in this runner yet.")}</p>
      ) : (
        <ol className="order-list">
          {graph.nodes.map((n, i) => (
            <OrderRow
              key={n.id}
              n={n}
              shown={nameOf(n)}
              i={i}
              total={graph.nodes.length}
              over={over === n.id}
              deps={names(n.deps)}
              dependents={names(n.dependents)}
              onUp={() => move(n.id, i - 1)}
              onDown={() => move(n.id, i + 1)}
              onDragStart={() => (drag.current = n.id)}
              onDragOver={() => setOver(n.id)}
              onDrop={() => dropOn(n.id)}
              onDragEnd={() => {
                drag.current = null;
                setOver(null);
              }}
            />
          ))}
        </ol>
      )}
    </div>
  );
}

function OrderRow({
  n,
  shown,
  i,
  total,
  over,
  deps,
  dependents,
  onUp,
  onDown,
  onDragStart,
  onDragOver,
  onDrop,
  onDragEnd,
}: {
  n: LoadNode;
  shown: string;
  i: number;
  total: number;
  over: boolean;
  deps: string[];
  dependents: string[];
  onUp: () => void;
  onDown: () => void;
  onDragStart: () => void;
  onDragOver: () => void;
  onDrop: () => void;
  onDragEnd: () => void;
}) {
  return (
    <li
      className={`order-row ${over ? "over" : ""} ${n.enabled ? "" : "off"}`}
      draggable
      onDragStart={(e) => {
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setData("text/plain", n.id);
        onDragStart();
      }}
      onDragOver={(e) => {
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
        onDragOver();
      }}
      onDrop={(e) => {
        e.preventDefault();
        onDrop();
      }}
      onDragEnd={onDragEnd}
    >
      <span className="order-handle" title={t("Drag to reorder")} aria-hidden>
        <GripVertical size={16} />
      </span>
      <span className="order-no">{i + 1}</span>
      <div className="order-what">
        <b title={n.name}>
          {shown}
          {n.version && <small> {n.version}</small>}
        </b>
        <small>
          <span className={n.enabled ? "pf-tag ok" : "pf-tag"}>{n.enabled ? t("Enabled") : t("Disabled")}</span>
          {n.kind === "file" && <span className="pf-tag">{t("Not managed")}</span>}
          {deps.length > 0 && <span> {t("Loads after: {list}", { list: deps.join("、") })}</span>}
          {dependents.length > 0 && <span> · {t("Needed by: {list}", { list: dependents.join("、") })}</span>}
          {n.missing.length > 0 && <span className="missing"> · {t("Missing: {list}", { list: n.missing.join("、") })}</span>}
        </small>
      </div>
      <div className="order-move">
        <button type="button" className="icon" aria-label={t("Move up")} title={t("Move up")} disabled={i === 0} onClick={onUp}>
          <ArrowUp size={15} />
        </button>
        <button type="button" className="icon" aria-label={t("Move down")} title={t("Move down")} disabled={i >= total - 1} onClick={onDown}>
          <ArrowDown size={15} />
        </button>
      </div>
    </li>
  );
}
