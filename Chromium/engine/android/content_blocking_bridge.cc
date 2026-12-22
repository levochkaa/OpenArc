#include <jni.h>

#include "openarc/embed_content_blocking.h"

// Must come after all headers that specialize FromJniType() / ToJniType().
#include "openarc/jni_headers/ContentBlockingBridge_jni.h"

namespace openarc {

static void JNI_ContentBlockingBridge_SetFilter(JNIEnv* env, int64_t filter) {
  embed::SetRequestFilter(reinterpret_cast<embed::RequestFilter>(static_cast<intptr_t>(filter)), nullptr);
}

}  // namespace openarc

DEFINE_JNI(ContentBlockingBridge)
