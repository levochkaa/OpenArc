import { rich, useSite } from "../i18n/site";
import { email, TextPage, useMarks } from "./TextPage";

export function PrivacyPage() {
  const { t } = useSite();
  const marks = useMarks();
  return (
    <TextPage title={t("Privacy Policy")} effective="2027-01-02">
      <p>
        {rich(t(`OpenArc is an open-source browser created by Lev Poznyakov. This policy covers the OpenArc apps for Mac,
            Windows, Linux, iPhone, iPad and Android, the sync and update service at api.openarcbrowser.app, and this
            website. Questions and requests go to {email}.`, { email }), marks)}
      </p>

      <h2>{t("Without an account")}</h2>
      <p>
        {t(`Your Spaces, tabs, history, passwords and website data stay on your device. The app shows no ads and sends
            no crash reports. On Android, OpenArc keeps no passwords: the password manager you turned on
            in the system does.`)}
      </p>
      <p>
        {t(`Websites you visit, the search engine you choose and the extensions you install receive information under
            their own terms, as in any browser.`)}
      </p>

      <h2>{t("Anonymous Usage Count")}</h2>
      <p>
        {t(`Once a day, when you use the app, it tells api.openarcbrowser.app that it was used: the system, the app's
            version, the week you installed it, and whether this is the first time this week, this month or at all.
            This has no ID and nothing about you, your account or the pages you visit, and the server only adds it to
            totals. Like any web request, it reveals your IP address, but the server does not write it down. The count
            is on from the start, and you can turn it off in the app's privacy settings.`)}
      </p>

      <h2>{t("With a sync account")}</h2>
      <p>
        {t("Signing in to sync is optional. When you do, our server stores:")}
      </p>
      <ul>
        <li>
          {t(`How you signed in: the provider (Apple, Google, GitHub or an email code), the account ID the provider
              gives us, your email address and whether the provider verified it. We do not store your name or photo.
              For Sign in with Apple, we also keep a token from Apple that lets us end OpenArc's access to your Apple
              Account when you delete your account.`)}
        </li>
        <li>
          {t("Your devices: the name and kind of each device you sign in on, and when it last synced.")}
        </li>
        <li>
          {t(`What you sync: Spaces with their names, icons and order; tabs with their addresses, titles, icon
              addresses, custom titles, folders, pinned state, order and last use; on a computer, Boosts with their
              site, name, CSS, JavaScript, hidden elements, styling and whether each is on; the site searches you add,
              with their name, keyword, address and color; and the records that merge changes between devices,
              including markers that keep deleted items deleted.`)}
        </li>
      </ul>
      <p>
        {t(`Browsing history, passwords, cookies and website data are not synced. Synced data travels over HTTPS but
            is not end-to-end encrypted: our server keeps it so that your other devices can download it.`)}
      </p>
      <p>
        {t(`Signing in with an email code sends your address to the email delivery service that sends the code. The
            code is stored hashed and expires after ten minutes. If two sign-in methods report the same verified email
            address, they open the same account.`)}
      </p>

      <h2>{t("Shared links")}</h2>
      <p>
        {t(`Signed in, you can share a Space, a folder or a quote as a link. Our server then stores what you chose to
            share: the Space or folder name, its icon and colors, and each tab's title, address and icon; or the
            quoted text with the page's title, address and icon. Anyone with the link can see it, and its page names
            no account. Shared pages load nothing from other sites.`)}
      </p>
      <p>
        {t(`Your links are listed in the app's settings, where you can remove each one. A removed link stops working
            at once, though pages already open or cached for up to a minute may still show it. Links are deleted with
            your account.`)}
      </p>

      <h2>{t("Google user data")}</h2>
      <p>
        {rich(t(`When you sign in with Google, OpenArc receives your Google account ID, your email address and whether
            Google verified it, and uses them only to sign you in and to recognize your account. OpenArc's use of
            information received from Google APIs adheres to the <google>Google API Services User Data
            Policy</google>, including the Limited Use requirements.`), marks)}
      </p>

      <h2>{t("Updates")}</h2>
      <p>
        {t(`To check for updates, the app for Mac, Windows and Linux asks api.openarcbrowser.app for the latest
            version and downloads updates through it from DigitalOcean or GitHub. Like any web request, this reveals your IP address
            and the app's version. Choosing the Beta channel adds that choice to the request. The Microsoft Store
            updates the app you install from it, and the App Store updates the iPhone and iPad app; neither asks our
            server for updates.`)}
      </p>
      <p>
        {t(`The Android app you install from a file asks api.openarcbrowser.app a few times a day whether a newer
            version is out, and tells you. It downloads nothing until you tap Update, and then gets the file through
            the same address from DigitalOcean or GitHub, as this website does. An early beta asks api.github.com instead. Google Play
            updates the copies you install from it, and those ask nobody.`)}
      </p>

      <h2>{t("Ad blocker")}</h2>
      <p>
        {t(`The ad blocker is on by default, and you can turn off each of its lists in the app's settings. The app
            comes with filter lists and downloads fresh copies from easylist.to and secure.fanboy.co.nz about every
            four days, and a regional list from easylist-downloads.adblockplus.org if your system's languages include
            Russian, Ukrainian, Belarusian, Kazakh, Tatar or Uzbek. Like any web request, this reveals your IP address
            to those sites. The lists are stored on your device, and blocking happens there: no record of the pages
            you visit leaves it.`)}
      </p>
      <p>
        {t(`The Android app also offers lists by AdGuard, uBlock Origin, HaGeZi and Steven Black. It refreshes the
            ones that are on every day from GitHub (raw.githubusercontent.com). The first beta gets AdGuard's from
            filters.adtidy.org instead.`)}
      </p>

      <h2>{t("Dangerous sites")}</h2>
      <p>
        {t(`On Android, and on a computer with the Chromium engine, OpenArc warns about phishing and malware with
            Google Safe Browsing. It downloads Google's lists and checks addresses on your device. When an address
            looks like one on a list, the engine sends Google a part of its hash, a short code made from the address,
            to be sure. Google does not get the address itself.`)}
      </p>

      <h2>{t("Search suggestions")}</h2>
      <p>
        {t(`While Google is your search engine, what you type in the search field goes to Google as you type, and
            Google sends suggestions back. With another search engine, or in a private window or tab, nothing is sent
            until you search. On a computer you can turn suggestions off in the app's settings.`)}
      </p>

      <h2>{t("Chat")}</h2>
      <p>
        {t(`Chat, the assistant in the app for Mac, Windows and Linux, is optional: it works only after you download
            it and sign in with ChatGPT. Your messages, and the pages and files the assistant reads to answer them,
            then go from your computer to OpenAI under your own ChatGPT account and OpenAI's terms. They do not pass
            through our server.`)}
      </p>
      <p>
        {t("Chat and page summaries on Android use the model you choose:")}
      </p>
      <ul>
        <li>
          {t(`ChatGPT, after you sign in with your own account. OpenAI receives your messages and, when you ask about
              a page, its title, address and text. It also receives a random ID made for this installation.`)}
        </li>
        <li>
          {t("Gemini, with your own Google AI Studio key. Google receives the same messages and page text.")}
        </li>
        <li>
          {t(`Gemini Nano, on phones that have it. It runs on the phone, and the text stays there. Private tabs and
              private chats use only this model.`)}
        </li>
      </ul>
      <p>
        {t(`The app talks to OpenAI and Google directly, under their terms, and asks both not to store the answers.
            Chats are kept on your phone and are not synced.`)}
      </p>

      <h2>{t("Reports you send")}</h2>
      <p>
        {t(`On Android you can report an answer of the assistant. The report holds the answer, the model's name, the
            app's version, your reason and your comment, and the app shows them before you send. It leaves out your
            question and the page's address. On a computer you can report a problem in your own words and attach a log
            of the session.`)}
      </p>
      <p>
        {t(`Reports go through our server to our support mailbox by the email delivery service. They carry no account,
            and we use them only to look into what you reported.`)}{" "}
        {t("If you add your email address, we use it only to answer your report.")}
      </p>

      <h2>{t("The Android app")}</h2>
      <p>
        {t("On your device, the Android app stores:")}
      </p>
      <ul>
        <li>
          {t(`Your Spaces, tabs and archive, each tab's back and forward history, and small pictures of open tabs.`)}
        </li>
        <li>
          {t(`Browsing history, cookies, cached files and website data. Clear Data in the app's settings deletes them.`)}
        </li>
        <li>
          {t(`Site icons, which it requests from the sites themselves, filter lists, extensions, settings and chats.`)}
        </li>
        <li>
          {t("Your sync sign-in, ChatGPT sign-in and API keys, encrypted with a key from Android's Keystore.")}
        </li>
      </ul>
      <p>
        {t(`Downloads go to the phone's Downloads folder. Private tabs are not saved, archived or synced, and their
            cookies go when you close the last one. The app is left out of Android's cloud backups and transfers to a
            new phone.`)}
      </p>
      <p>
        {t("Some features use other services:")}
      </p>
      <ul>
        <li>
          {t(`Passwords and passkeys: the password manager you chose in Android's settings offers, fills and saves
              them under its own terms.`)}
        </li>
        <li>
          {t(`Translation: Google's ML Kit translates on your phone, and the page's text stays there. After you agree,
              it downloads a model for each language from Google. ML Kit registers an ID of its own for this
              installation with Google. We removed the part of it that sends usage statistics.`)}
        </li>
        <li>
          {t(`Voice input: Android's speech recognition turns speech into text on the phone where it can. Otherwise
              the recording goes to the phone's speech service, often Google's. If you add your own OpenAI key,
              recordings go to OpenAI instead. OpenArc never saves them.`)}
        </li>
        <li>
          {t(`Extensions: they come from the Chrome Web Store, and OpenArc asks Google about once a day whether the
              ones you installed have updates.`)}
        </li>
        <li>
          {t(`Chromium, the engine: at the first launch it asks Google for the time and for updates to its components,
              and opens a connection to your search engine.`)}
        </li>
      </ul>
      <p>
        {t("Websites get your camera, microphone or location only after you allow it for that site.")}
      </p>

      <h2>{t("Who processes your data")}</h2>
      <p>
        {t(`The sync service and its database run on a server we rent from DigitalOcean. Apple, Google and GitHub
            handle sign-in under their own policies, an email delivery service sends sign-in codes, and GitHub and DigitalOcean host
            app downloads. We do not sell your data or share it for advertising.`)}
      </p>

      <h2>{t("How long we keep it")}</h2>
      <p>
        {t(`Account and sync data, and links you shared, stay until you remove them or delete your account. Records of
            sign-ins in progress and of email codes are deleted within two hours after they expire.`)}
      </p>

      <h2>{t("Your choices")}</h2>
      <p>
        {t("You can use OpenArc without an account, and sign out at any time.")}
      </p>
      <p>
        {t(`To delete your account, choose Delete Account in Settings › Accounts on a computer, or in Account & Sync
            on iPhone, iPad and Android. Our server deletes the account and everything synced with it right away, and
            your other devices stop syncing. If you signed in with Apple, we also ask Apple to end OpenArc's access.
            Spaces, tabs and website data on your devices stay there until you remove them; the app offers to clear
            them when you delete the account.`)}
      </p>
      <p>
        {rich(t(`To get a copy of your data, or to delete an account you can no longer sign in to, write to {email} from
            the email address of your account; we complete these requests within 30 days.`, { email }), marks)}
      </p>

      <h2>{t("Children")}</h2>
      <p>
        {t(`OpenArc's sync service is not meant for children under 13, and we do not knowingly hold their data.`)}
      </p>

      <h2>{t("This website")}</h2>
      <p>
        {t(`These pages run on the same server. They set no cookies and use no analytics. When you choose a language,
            your browser remembers it on your device.`)}
      </p>

      <h2>{t("Changes")}</h2>
      <p>
        {t(`When this policy changes, this page shows the new version and its date. Changes that affect data we
            already hold are also announced in the release notes.`)}
      </p>
    </TextPage>
  );
}
