import { api } from "./api";
import { Button, Link, Modal } from "./ui";
import { t } from "./i18n";
import qqGroupImage from "./assets/qq-group.jpg";

export const QQ_GROUP_URL = "https://qm.qq.com/q/DfbThya7B0";
export const QQ_GROUP_NUMBER = "1140207081";

/** First-start invitation to the user QQ group, shown once. */
export function QqGroupNote({ onClose }: { onClose: () => void }) {
  const join = () => {
    onClose();
    void api.openUrl(QQ_GROUP_URL);
  };
  return (
    <Modal
      wide
      title={t("Join the GTA6 Mod Manager QQ group")}
      onClose={onClose}
      foot={
        <>
          <Button onClick={onClose}>{t("Not now")}</Button>
          <Button kind="main" data-focus onClick={join}>
            {t("Join QQ group")}
          </Button>
        </>
      }
    >
      <div className="qq-group">
        <img src={qqGroupImage} alt={t("GTA6 Mod Manager QQ group image")} />
        <p>
          <b>{t("QQ group number: {number}", { number: QQ_GROUP_NUMBER })}</b>
        </p>
        <p>{t("Scan the QR code or click Join QQ group to join the community, get help and share mods.")}</p>
        <p className="soft">
          <Link url={QQ_GROUP_URL}>{QQ_GROUP_URL}</Link>
        </p>
      </div>
    </Modal>
  );
}
