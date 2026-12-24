import { rich, useSite } from "../i18n/site";
import { email, TextPage, useMarks } from "./TextPage";

export function SupportPage() {
  const { t } = useSite();
  const marks = useMarks();
  return (
    <TextPage title={t("Support")}>
      <p>
        {rich(t(`Write to {email} with questions, problems and requests about OpenArc for Mac, Windows, Linux, iPhone, iPad
            and Android. Say which device and app version you use; Settings shows the version.`, { email }), marks)}
      </p>

      <h2>{t("Sync")}</h2>
      <p>
        {t(`Sync is optional. Sign in from Account on iPad, or from Settings on a computer, iPhone or Android, with
            the same method on each device. Spaces and tabs sync; browsing history, passwords and website data stay on
            each device.`)}
      </p>

      <h2>{t("Installing on Android")}</h2>
      <p>
        {rich(t(`Get the APK from the <download>download page</download> and open it. The first beta cannot update itself:
            install the newest APK over it from your file manager.`), marks)}
      </p>

      <h2>{t("Saving passwords on Android")}</h2>
      <p>
        {t(`OpenArc for Android does not store passwords. The password manager you choose in Android's settings saves
            and fills them. If you are not asked to save a sign-in, turn one on:`)}
      </p>
      <ol>
        <li>
          {t("Open your phone's Settings app and search for “Autofill”.")}
        </li>
        <li>
          {t("Open the autofill service setting. Its name differs between phones.")}
        </li>
        <li>
          {t("Choose Google or another password manager you have installed.")}
        </li>
        <li>
          {t("Go back to OpenArc, reload the page and sign in.")}
        </li>
      </ol>

      <h2>{t("Passkeys on Android")}</h2>
      <p>
        {t(`A site may refuse your passkey in OpenArc. Password managers on Android give a website's passkeys only to
            browsers they have approved, and yours may not have approved OpenArc yet. Until it does, sign in to that
            site with a password.`)}
      </p>

      <h2 id="delete-account">{t("Deleting your account")}</h2>
      <p>
        {rich(t(`Choose Delete Account in Settings › Accounts on a computer, or in Account & Sync on iPhone, iPad and
            Android. The account and everything synced with it are deleted right away, and your other devices stop
            syncing. Spaces and tabs stay on each device. If you can no longer sign in, write to {email} from the
            email address of your account, and we delete it within 30 days.`, { email }), marks)}
      </p>

      <h2>{t("Privacy")}</h2>
      <p>
        {rich(t("The <privacy>Privacy Policy</privacy> lists what OpenArc stores and why."), marks)}
      </p>
    </TextPage>
  );
}
