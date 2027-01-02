// "Suggest a feature": one short form. It goes to the same inbox as a problem report, without logs or lists.
import { useState } from "react";
import { Check, Send } from "lucide-react";
import { api, type Sent } from "../api";
import { Button, Modal, useStore } from "../ui";
import { t, tr } from "../i18n";
import { ideaIssueUrl, ISSUES_URL } from "../repo";

export function Suggest({ onClose }: { onClose: () => void }) {
  const s = useStore();
  // One key for the whole form, so an idea sent twice is stored once.
  const [key] = useState(() => crypto.randomUUID());
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [sent, setSent] = useState<Sent | null>(null);

  const send = async () => {
    setBusy(true);
    setError("");
    try {
      const made = await api.reportMake({ key, title, category: "idea", description, steps: "", expected: "", actual: "", frequency: "once", error: "" }, []);
      const done = await api.reportSend(made);
      setSent(done);
      // Keep the local record and open a pre-filled GitHub Issue on OUR repository.
      await api.openUrl(ideaIssueUrl(title.trim(), description.trim(), made.version));
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };

  if (sent)
    return (
      <Modal key="sent" title={t("Suggest a feature")} onClose={onClose} glass foot={<Button kind="main" onClick={onClose}>{t("Done")}</Button>}>
        <div className="report-done" role="status">
          <Check size={34} aria-hidden />
          <h3>已在浏览器打开 GitHub 建议页面</h3>
          <p>
            编号 <b className="log">{sent.id}</b>
          </p>
          <p className="soft">请在打开的 GitHub 页面登录并点击 <b>Submit new issue</b> 提交给作者「孤独的狼」。如果浏览器没有自动打开，可点下方按钮手动打开。</p>
          <Button icon={<Send size={15} />} onClick={() => void api.openUrl(ideaIssueUrl(title.trim(), description.trim(), s.boot?.version ?? ""))}>
            重新打开 GitHub 建议页面
          </Button>
        </div>
      </Modal>
    );

  return (
    <Modal
      key="write"
      glass
      title={t("Suggest a feature")}
      onClose={onClose}
      locked={busy}
      foot={
        <>
          <Button disabled={busy} onClick={onClose}>{t("Cancel")}</Button>
          <Button kind="main" icon={<Send size={15} />} busy={busy} disabled={!title.trim()} onClick={() => void send()}>
            在 GitHub 提交建议
          </Button>
        </>
      }
    >
      <p className="soft">建议会发到作者「孤独的狼」的 GitHub 仓库 Issues（{ISSUES_URL}），不会发给原项目 Palm。</p>
      <label className="field">
        {t("What is your idea?")}
        <input data-focus maxLength={140} value={title} placeholder={t("In one sentence")} disabled={busy} onChange={(e) => setTitle(e.target.value)} />
      </label>
      <label className="field">
        {t("How would it work, and what would it help with? (optional)")}
        <textarea rows={5} maxLength={4000} value={description} disabled={busy} onChange={(e) => setDescription(e.target.value)} />
      </label>
      <p className="soft">点击提交后会打开 GitHub 新建 Issue 页面，内容已自动填好，确认后点 Submit new issue 即可；本机同时保留一份反馈记录。</p>
      {error && <p className="bad-text" role="alert">{tr(error)}</p>}
    </Modal>
  );
}
