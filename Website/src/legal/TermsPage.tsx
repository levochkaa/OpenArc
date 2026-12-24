import { rich, useSite } from "../i18n/site";
import { email, TextPage, useMarks } from "./TextPage";

export function TermsPage() {
  const { t } = useSite();
  const marks = useMarks();
  return (
    <TextPage title={t("Terms of Use")} effective="2026-12-24">
      <p>
        {rich(t(`These terms cover the OpenArc apps for Mac, Windows, Linux, iPhone, iPad and Android, the sync, sharing
            and update service at api.openarcbrowser.app, and this website. OpenArc is an open-source project created
            by Lev Poznyakov. By using OpenArc you agree to these terms. Questions go to {email}.`, { email }), marks)}
      </p>

      <h2>{t("The software")}</h2>
      <p>
        {t(`OpenArc's source code is available under the MIT License, which governs copying, changing and distributing
            it. The apps we publish are free.`)}
      </p>
      <p>
        {t(`If you got OpenArc from the App Store, Apple's Licensed Application End User License Agreement applies to
            that copy as well. These terms are between you and us, not Apple: Apple is not responsible for the app,
            its support or any claim about it.`)}
      </p>
      <p>
        {t(`The Android app is a beta. We publish it as an APK file on this website and on GitHub, not on Google Play.
            It tells you when a new version is out and installs it when you choose to: to get fixes, keep it up to
            date.`)}
      </p>

      <h2>{t("The sync service")}</h2>
      <p>
        {t(`Signing in to sync is optional and free. To keep it working for everyone, do not use it to break the law,
            to store or spread content you have no right to, to probe or overload the service, or to reach other
            people's accounts. We may limit or close accounts that do. You are responsible for what you sync and for
            keeping access to your sign-in accounts safe.`)}
      </p>
      <p>
        {rich(t(`You can delete your account at any time in the app's settings; the server then deletes everything synced
            with it. We may change or stop the sync service. When practical, we will announce its end at least 30 days
            ahead, so you can keep using OpenArc without it. How we handle your data is described in the
            <privacy>Privacy Policy</privacy>.`), marks)}
      </p>

      <h2>{t("Shared links")}</h2>
      <p>
        {rich(t(`A Space, folder or quote you share becomes a public page: anyone with its link can see it and add it to
            their own OpenArc. Share only what you have the right to share, and nothing unlawful, deceptive or
            harmful, such as links to malware or phishing. You can remove your links in the app at any time. We may
            remove a link that breaks these terms or that the law requires us to remove. To report a link, write to
            {email} with its address.`, { email }), marks)}
      </p>

      <h2>{t("Other services")}</h2>
      <p>
        {t(`Signing in uses Apple, Google, GitHub or an email delivery service, each under its own terms. GitHub hosts
            app downloads. The ad blocker's filter lists are made by the EasyList authors and licensed under Creative
            Commons Attribution-ShareAlike; the extra lists on Android, by AdGuard, uBlock Origin, HaGeZi and Steven
            Black, have their own licenses. Chat, translation and voice input use OpenAI's or Google's services under
            their terms. Google's terms let only people aged 18 or older use Gemini, both with your own API key and as
            the model on your device. Websites you visit and extensions you install are governed by their own terms,
            not ours.`)}
      </p>

      <h2>{t("No warranty")}</h2>
      <p>
        {t(`OpenArc and its service are provided as is, without warranties of any kind, to the extent the law allows.
            Keep copies of anything you cannot afford to lose.`)}
      </p>

      <h2>{t("Limitation of liability")}</h2>
      <p>
        {t(`To the extent the law allows, we are not liable for indirect or consequential damages, or for lost data,
            profits or opportunities, arising from your use of OpenArc or its service. Consumer rights that the law of
            your country does not let a contract remove stay in effect.`)}
      </p>

      <h2>{t("Names")}</h2>
      <p>
        {t(`The MIT License covers the code, not the OpenArc name. OpenArc is an independent project, not affiliated
            with, endorsed by or sponsored by The Browser Company of New York, Inc. Arc is a trademark of its owner.`)}
      </p>

      <h2>{t("Changes")}</h2>
      <p>
        {t(`When these terms change, this page shows the new version and its date. If you keep using OpenArc after a
            change, the new terms apply.`)}
      </p>
    </TextPage>
  );
}
