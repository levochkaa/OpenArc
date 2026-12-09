// OpenArc's Chrome engine on Windows and Linux, run by the GPUI shell (openarc_embed.h).
#ifndef OPENARC_EMBED_MAIN_H_
#define OPENARC_EMBED_MAIN_H_

namespace openarc {

// Called by ChromeMain once the command line is known (Chromium/engine/patches/embed-hooks.patch). In the browser
// process of a launch with --openarc-shell=<library>, adds OpenArc's start-up part, which loads the shell once the
// browser has started.
void PrepareEmbedding();

}  // namespace openarc

#endif  // OPENARC_EMBED_MAIN_H_
