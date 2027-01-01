package com.levochkaa.openarc.bridge;

import org.jni_zero.CalledByNative;
import org.jni_zero.JNINamespace;
import org.jni_zero.JniType;
import org.jni_zero.NativeMethods;

import org.chromium.base.Callback;
import org.chromium.base.ThreadUtils;
import org.chromium.build.annotations.NullMarked;
import org.chromium.build.annotations.Nullable;
import org.chromium.content_public.browser.WebContents;

/**
 * The browser's own scripts in a page. They run in a world of their own: they see the page's document but the page
 * cannot reach them, their variables or the channel they report on.
 */
@NullMarked
@JNINamespace("openarc")
public final class PageBridge {
    /** The object the scripts post messages to. */
    public static final String CHANNEL = "openArcPageTools";

    /** Called on the main thread. */
    public interface Client {
        /** A script in the page's main document posted {@code message}. */
        void onMessage(String message);

        /**
         * A document of the page starts, its scripts not run yet.
         *
         * @param url the document's address.
         * @param pageUrl the address of the page it is in, the same one for the page's own document.
         * @return a script to run in it, or null.
         */
        @Nullable String onDocument(String url, String pageUrl, boolean isMainFrame);

        /** Two fingers zoom the page: neither its script nor {@code touch-action} kept them. */
        default void onPinch() {}
    }

    private final Client mClient;

    private PageBridge(Client client) {
        mClient = client;
    }

    /** Connects a page, for as long as {@code webContents} lives. A second client replaces the first. */
    public static void connect(WebContents webContents, Client client) {
        ThreadUtils.assertOnUiThread();
        PageBridgeJni.get().connect(new PageBridge(client), webContents);
    }

    /** Runs {@code script} in the page's main document; the answer is its value as JSON, or null when there is none. */
    public static void evaluate(
            WebContents webContents, String script, Callback<@Nullable String> onResult) {
        ThreadUtils.assertOnUiThread();
        PageBridgeJni.get().evaluate(webContents, script, onResult);
    }

    /**
     * Puts the playing video, in whichever frame, over the whole page, or back where it was. A page that has something
     * in fullscreen by itself is left as it is.
     */
    public static void showVideoAlone(WebContents webContents, boolean isAlone) {
        ThreadUtils.assertOnUiThread();
        PageBridgeJni.get().showVideoAlone(webContents, isAlone);
    }

    /** Whether Chromium's own warning, such as Safe Browsing's, stands in the page's place. */
    public static boolean showsWarning(WebContents webContents) {
        ThreadUtils.assertOnUiThread();
        return PageBridgeJni.get().showsWarning(webContents);
    }

    /**
     * What the server sent when the page failed over its certificate, as JSON: the certificate's {@code names} and
     * {@code issuer}, and the {@code addresses} the browser's DNS had for the site. Nothing is asked of the network. Null
     * when the page has no certificate.
     */
    public static void describeCertificate(
            WebContents webContents, Callback<@Nullable String> onResult) {
        ThreadUtils.assertOnUiThread();
        PageBridgeJni.get().describeCertificate(webContents, onResult);
    }

    /**
     * Ends the page's process and keeps its tab with its history; the page loads again when it shows. False when
     * the page is on screen or would lose something, such as sound, a call or a form a person has filled in.
     */
    public static boolean sleep(WebContents webContents) {
        ThreadUtils.assertOnUiThread();
        return PageBridgeJni.get().sleep(webContents);
    }

    /**
     * Whether a site that asks for the device's model gets none, and for its Android version the one in every user
     * agent. It counts for the pages that are open too.
     */
    public static void setDeviceHidden(boolean isHidden) {
        ThreadUtils.assertOnUiThread();
        PageBridgeJni.get().setDeviceHidden(isHidden);
    }

    /** Whether a flick carries a page half as far, from the next one on, and flicks in a row do not add up. */
    public static void setSmoothScrolling(boolean isOn) {
        ThreadUtils.assertOnUiThread();
        PageBridgeJni.get().setSmoothScrolling(isOn);
    }

    /** Copies the picture at a point of the page, in dp. */
    public static void copyImage(WebContents webContents, int x, int y) {
        ThreadUtils.assertOnUiThread();
        PageBridgeJni.get().copyImage(webContents, x, y);
    }

    /**
     * Downloads {@code url} with the page's cookies.
     *
     * @param referrer the page's address, or an empty string.
     * @param name a name for the file, or an empty string.
     */
    public static void download(
            WebContents webContents, String url, String referrer, String name) {
        ThreadUtils.assertOnUiThread();
        PageBridgeJni.get().download(webContents, url, referrer, name);
    }

    @CalledByNative
    private void onMessage(@JniType("std::string") String message) {
        mClient.onMessage(message);
    }

    @CalledByNative
    private void onPinch() {
        mClient.onPinch();
    }

    @CalledByNative
    private @JniType("std::u16string") String onDocument(
            @JniType("std::string") String url,
            @JniType("std::string") String pageUrl,
            boolean isMainFrame) {
        String script = mClient.onDocument(url, pageUrl, isMainFrame);
        return script == null ? "" : script;
    }

    @NativeMethods
    interface Natives {
        void connect(PageBridge bridge, @JniType("content::WebContents*") WebContents webContents);

        void evaluate(
                @JniType("content::WebContents*") WebContents webContents,
                @JniType("std::u16string") String script,
                Callback<@Nullable String> onResult);

        void showVideoAlone(
                @JniType("content::WebContents*") WebContents webContents, boolean isAlone);

        boolean showsWarning(@JniType("content::WebContents*") WebContents webContents);

        void describeCertificate(
                @JniType("content::WebContents*") WebContents webContents,
                Callback<@Nullable String> onResult);

        boolean sleep(@JniType("content::WebContents*") WebContents webContents);

        void setDeviceHidden(boolean isHidden);

        void setSmoothScrolling(boolean isOn);

        void copyImage(@JniType("content::WebContents*") WebContents webContents, int x, int y);

        void download(
                @JniType("content::WebContents*") WebContents webContents,
                @JniType("std::string") String url,
                @JniType("std::string") String referrer,
                @JniType("std::u16string") String name);
    }
}
