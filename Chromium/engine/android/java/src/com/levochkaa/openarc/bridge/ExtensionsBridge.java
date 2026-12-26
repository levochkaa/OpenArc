package com.levochkaa.openarc.bridge;

import org.jni_zero.CalledByNative;
import org.jni_zero.JNINamespace;
import org.jni_zero.JniType;
import org.jni_zero.NativeMethods;

import org.chromium.base.Callback;
import org.chromium.base.ThreadUtils;
import org.chromium.build.annotations.NullMarked;
import org.chromium.build.annotations.Nullable;
import org.chromium.chrome.browser.profiles.Profile;
import org.chromium.content_public.browser.WebContents;

/** A profile's extensions: what is installed, and what a person can do with it. The toolbar buttons are Chrome's own. */
@NullMarked
@JNINamespace("openarc")
public final class ExtensionsBridge {
    private final Profile mProfile;
    private final Runnable mOnChanged;

    /** Watches {@code profile}, a regular one, for the rest of the process. */
    public ExtensionsBridge(Profile profile, Runnable onChanged) {
        ThreadUtils.assertOnUiThread();
        mProfile = profile;
        mOnChanged = onChanged;
        ExtensionsBridgeJni.get().observe(this, profile);
    }

    /**
     * The installed extensions as a JSON array of objects: {@code id}, {@code name}, {@code version}, {@code
     * description}, {@code enabled}, {@code private}, {@code permissions}, {@code icon} (a file), {@code options} (an
     * address), {@code limited} (it runs only on {@code sites}), {@code sites} (hosts) and {@code userScripts} (whether
     * they are allowed). The last five may be missing.
     */
    public String list() {
        return ExtensionsBridgeJni.get().list(mProfile);
    }

    public void setEnabled(String id, boolean isEnabled) {
        ExtensionsBridgeJni.get().setEnabled(mProfile, id, isEnabled);
    }

    public void setAllowedInPrivate(String id, boolean isAllowed) {
        ExtensionsBridgeJni.get().setAllowedInPrivate(mProfile, id, isAllowed);
    }

    /** Whether the extension may run user scripts, for one whose {@code userScripts} is there. */
    public void setUserScriptsAllowed(String id, boolean isAllowed) {
        ExtensionsBridgeJni.get().setUserScriptsAllowed(mProfile, id, isAllowed);
    }

    /** Whether the extension runs only on the sites {@link #setSiteAllowed} named. It starts with none. */
    public void setLimited(String id, boolean isLimited) {
        ExtensionsBridgeJni.get().setLimited(mProfile, id, isLimited);
    }

    /** Lets a limited extension run on {@code host} and the sites under it, or no longer. */
    public void setSiteAllowed(String id, String host, boolean isAllowed) {
        ExtensionsBridgeJni.get().setSiteAllowed(mProfile, id, host, isAllowed);
    }

    public void uninstall(String id) {
        ExtensionsBridgeJni.get().uninstall(mProfile, id);
    }

    /** Fetches and installs newer versions; {@code onDone} runs when the store has answered. */
    public void checkForUpdates(Runnable onDone) {
        ExtensionsBridgeJni.get().checkForUpdates(mProfile, result -> onDone.run());
    }

    /**
     * Installs a .crx file, which asks for its permissions over {@code webContents}, or the folder of an unpacked
     * extension, which has to stay where it is.
     *
     * @param onDone gets null, or why it is not installed.
     */
    public void install(WebContents webContents, String path, Callback<@Nullable String> onDone) {
        ExtensionsBridgeJni.get().install(mProfile, webContents, path, onDone);
    }

    /** Lets a popup's page grow no higher than {@code height} dp: it scrolls then. Chrome gives every page 600. */
    public static void limitPopup(WebContents popup, int height) {
        ExtensionsBridgeJni.get().limitPopup(popup, height);
    }

    @CalledByNative
    private void onChanged() {
        mOnChanged.run();
    }

    @NativeMethods
    interface Natives {
        void observe(ExtensionsBridge bridge, @JniType("Profile*") Profile profile);

        @JniType("std::string")
        String list(@JniType("Profile*") Profile profile);

        void setEnabled(
                @JniType("Profile*") Profile profile,
                @JniType("std::string") String id,
                boolean isEnabled);

        void setAllowedInPrivate(
                @JniType("Profile*") Profile profile,
                @JniType("std::string") String id,
                boolean isAllowed);

        void setUserScriptsAllowed(
                @JniType("Profile*") Profile profile,
                @JniType("std::string") String id,
                boolean isAllowed);

        void setLimited(
                @JniType("Profile*") Profile profile,
                @JniType("std::string") String id,
                boolean isLimited);

        void setSiteAllowed(
                @JniType("Profile*") Profile profile,
                @JniType("std::string") String id,
                @JniType("std::string") String host,
                boolean isAllowed);

        void uninstall(@JniType("Profile*") Profile profile, @JniType("std::string") String id);

        void checkForUpdates(
                @JniType("Profile*") Profile profile, Callback<@Nullable String> onDone);

        void limitPopup(@JniType("content::WebContents*") WebContents popup, int height);

        void install(
                @JniType("Profile*") Profile profile,
                @JniType("content::WebContents*") WebContents webContents,
                @JniType("std::string") String path,
                Callback<@Nullable String> onDone);
    }
}
