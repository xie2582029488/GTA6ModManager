import { useState } from "react";
import { api, type Made } from "../api";
import { Button, Modal } from "../ui";
import { t, tr } from "../i18n";
import { crashDraft, FILES } from "./Report";

/** Asked once: whether Palm may send crash reports by itself. Settings, About Palm changes the answer. */
export function CrashReports({ onAnswer }: { onAnswer: (yes: boolean) => void }) {
  const [made, setMade] = useState<Made | null>(null);
  const [error, setError] = useState("");
  return (
    <Modal
      title={t("Help fix crashes?")}
      glass
      locked
      onClose={() => onAnswer(false)}
      foot={
        <>
          <Button onClick={() => onAnswer(false)}>{t("No thanks")}</Button>
          <Button onClick={() => onAnswer(true)}>{t("Yes, send crash reports")}</Button>
        </>
      }
    >
      <div className="report-step">
        <p>游戏或 GTA6 模组管理器崩溃时，可以在本机自动生成崩溃报告，并打开作者「孤独的狼」的 GitHub 仓库 Issue 页面提交（不会发给原项目 Palm）。未经过你确认，任何内容都不会提交。</p>
        <p>报告包含崩溃记录、管理器与 VISE 日志、已装模组与启动器、Windows 版本、内存、管理器设置和文件夹路径；能识别出的用户名、邮箱和密码会被去掉。存档、截图和模组文件不会被上传。</p>
        <p>崩溃报告提交到 GitHub Issues（{`https://github.com/xie2582029488/GTA6ModManager/issues`}），由作者「孤独的狼」查看；你可以随时在 设置 → 关于 GTA6 模组管理器 里修改选择。</p>
        <details onToggle={(e) => e.currentTarget.open && !made && void api.reportMake(crashDraft("The game crashed"), []).then(setMade, (x) => setError(String(x)))}>
          <summary>{t("Show an example report")}</summary>
          <p className="soft">{t("Made from this PC just now. It is not sent.")}</p>
          {error && <p className="bad-text" role="alert">{tr(error)}</p>}
          <ul className="report-files shown">
            {Object.entries(made?.files ?? {}).map(([name, body]) => (
              <li key={name}>
                <details>
                  <summary>
                    <b>{name}</b> <small>{t(FILES[name] ?? name)}</small>
                  </summary>
                  <pre className="log snippet" tabIndex={0} aria-label={name}>
                    {body}
                  </pre>
                </details>
              </li>
            ))}
          </ul>
        </details>
      </div>
    </Modal>
  );
}
