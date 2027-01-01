import Markdown, { type Components } from "react-markdown";
import { day } from "../api";
import { CHANGELOG } from "../changelog";
import { Link, Modal, useStore } from "../ui";
import { t } from "../i18n";

/** Links open in the browser, never in the manager's own window. */
const parts: Components = { a: ({ href, children }) => (href?.startsWith("https://") ? <Link url={href}>{children}</Link> : <span>{children}</span>) };

/** 更新日志：本软件自己的更新记录（src/changelog.ts），当前版本在最前，旧版本折叠。 */
export function Notes({ onClose }: { onClose: () => void }) {
  const s = useStore();
  const now = CHANGELOG.find((c) => c.version === s.boot.version) ?? CHANGELOG[0];
  const rest = CHANGELOG.filter((c) => c !== now);
  return (
    <Modal glass wide title={t("What's new in Palm {version}", { version: s.boot.version })} onClose={onClose}>
      <div className="notes">
        {now ? (
          <article>
            <small>{day(now.date)}</small>
            <Markdown components={parts}>{now.notes}</Markdown>
          </article>
        ) : (
          <p className="soft">{t("No notes for this version yet.")}</p>
        )}
        {rest.length > 0 && <h3>{t("Earlier versions")}</h3>}
        {rest.map((r) => (
          <details key={r.version}>
            <summary>
              {r.version}
              {r.date && <small> · {day(r.date)}</small>}
            </summary>
            <Markdown components={parts}>{r.notes || t("No notes.")}</Markdown>
          </details>
        ))}
      </div>
    </Modal>
  );
}
