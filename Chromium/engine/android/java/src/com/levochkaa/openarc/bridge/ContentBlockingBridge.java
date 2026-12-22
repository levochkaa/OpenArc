package com.levochkaa.openarc.bridge;

import org.jni_zero.JNINamespace;
import org.jni_zero.NativeMethods;

import org.chromium.build.annotations.NullMarked;

/** The blocker in front of the network. The rules are in the core's library, which the engine calls directly. */
@NullMarked
@JNINamespace("openarc")
public final class ContentBlockingBridge {
    private ContentBlockingBridge() {}

    /**
     * Asks {@code filter} about each request a page makes, from now on.
     *
     * @param filter the address of a C function: {@code bool (void* context, const char* url, const char* sourceUrl,
     *     const char* documentUrl, int64_t resourceType)}, called on the engine's threads. Zero blocks nothing.
     */
    public static void setFilter(long filter) {
        ContentBlockingBridgeJni.get().setFilter(filter);
    }

    @NativeMethods
    interface Natives {
        void setFilter(long filter);
    }
}
