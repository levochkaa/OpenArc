// Copyright 2014 The Chromium Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef THIRD_PARTY_BLINK_RENDERER_CORE_PAINT_FRAME_PAINTER_H_
#define THIRD_PARTY_BLINK_RENDERER_CORE_PAINT_FRAME_PAINTER_H_

#include "base/memory/scoped_refptr.h"
#include "third_party/blink/renderer/core/core_export.h"
#include "third_party/blink/renderer/core/paint/paint_flags.h"
#include "third_party/blink/renderer/platform/wtf/allocator/allocator.h"

namespace blink {

class Document;
class GraphicsContext;
class LocalFrame;
class LocalFrameView;
class OpenArcBoostColors;

class FramePainter {
  STACK_ALLOCATED();

 public:
  // Returns true if `frame` has a local parent frame with the same HTML origin
  // (ignoring `document.domain` and `universal_access_`) and the same non-empty
  // agent cluster ID (ignoring `cross_agent_cluster_access_`).
  static bool CanPaintSubframeForReadBack(const LocalFrame&);

  explicit FramePainter(const LocalFrameView& frame_view)
      : frame_view_(&frame_view) {}
  FramePainter(const FramePainter&) = delete;
  FramePainter& operator=(const FramePainter&) = delete;

  void Paint(GraphicsContext&, PaintFlags);

  // OpenArc: the Boost colors a document's meta element asks for, nullptr
  // when it has none. Only the document's own: its frames keep their colors.
  CORE_EXPORT static scoped_refptr<const OpenArcBoostColors> BoostColorsOf(
      const Document& document);
  // Paints the document again with the colors of its meta element.
  CORE_EXPORT static void BoostColorsChanged(Document& document);

 private:
  const LocalFrameView& GetFrameView();

  const LocalFrameView* frame_view_;
  static bool in_paint_contents_;
};

}  // namespace blink

#endif  // THIRD_PARTY_BLINK_RENDERER_CORE_PAINT_FRAME_PAINTER_H_
