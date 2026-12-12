// Picture in Picture on Windows and Linux: Chrome plays the video in its own window, and the GPUI shell draws the
// controls over it, as the Mac app does (docs/picture-in-picture.md). Chrome's window reports its state through
// openarc_engine_hooks.h's g_picture_in_picture_state; the shell gets it as oa_chrome_more_events'
// picture_in_picture_state and answers with pip_command, moving and sizing the window with pip_set_frame.
// A shell that takes none (an older one) leaves Chrome's own controls.
#ifndef OPENARC_EMBED_PICTURE_IN_PICTURE_H_
#define OPENARC_EMBED_PICTURE_IN_PICTURE_H_

#include <stdint.h>

#include "openarc/openarc_embed.h"

namespace openarc::embed {

// Sets the hooks. Called before Chrome starts.
void InstallPictureInPicture();

void PictureInPictureCommand(uint64_t window, const char* command, double value);
bool PictureInPictureFrames(uint64_t window, double* frame, double* work_area);
void SetPictureInPictureFrame(uint64_t window, double x, double y, double width, double height);

}  // namespace openarc::embed

#endif  // OPENARC_EMBED_PICTURE_IN_PICTURE_H_
