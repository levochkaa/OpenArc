// OpenArc: a Boost's page colors, painted by Blink so pictures keep their own.

#ifndef THIRD_PARTY_BLINK_RENDERER_PLATFORM_GRAPHICS_OPENARC_BOOST_COLORS_H_
#define THIRD_PARTY_BLINK_RENDERER_PLATFORM_GRAPHICS_OPENARC_BOOST_COLORS_H_

#include "base/memory/ref_counted.h"
#include "base/memory/scoped_refptr.h"
#include "cc/paint/color_filter.h"
#include "third_party/blink/renderer/platform/platform_export.h"
#include "third_party/blink/renderer/platform/wtf/allocator/allocator.h"
#include "third_party/blink/renderer/platform/wtf/text/wtf_string.h"
#include "third_party/blink/renderer/platform/wtf/vector.h"
#include "third_party/skia/include/core/SkColor.h"
#include "third_party/skia/include/core/SkRefCnt.h"

namespace blink {

class GraphicsContext;

// The page colors of an OpenArc Boost. While a document that has them paints,
// every color Blink paints goes through them: backgrounds, borders, text,
// shadows, gradients and SVG shapes. Pictures, video and canvases keep their
// own colors.
//
// A page asks for them with
//   <meta id="openarc-boost-colors" name="openarc-boost-colors" content="...">
// whose content is a list of keys, each followed by its numbers:
//   invert                     lightness inverted, hues kept
//   red|green|blue v0 ... vN   the tint: the color's lightness mapped onto
//                              these values, one table per channel
//   original o                 how much of the color stays under the tint
//   contrast c, brightness b   as the CSS filter functions
// The steps run in that order, in sRGB, as the CSS filter
// `invert(1) hue-rotate(180deg) url(#tint) contrast(c) brightness(b)` does.
class PLATFORM_EXPORT OpenArcBoostColors final
    : public base::RefCounted<OpenArcBoostColors> {
 public:
  static constexpr char kMetaName[] = "openarc-boost-colors";
  // Set on the meta element by an engine that paints its colors, so the
  // page's script leaves its CSS filter out.
  static constexpr char kPaintedAttribute[] = "data-openarc-painted";

  // The colors a meta's content names, nullptr when it names no change. The
  // last one is kept, so a page painted again parses nothing.
  static scoped_refptr<const OpenArcBoostColors> ForContent(
      const String& content);

  // The colors of the document this thread paints now, if it has any.
  static const OpenArcBoostColors* Current();

  SkColor4f Apply(const SkColor4f& color) const;

  // Makes `colors` the current ones until it ends.
  class PLATFORM_EXPORT Scope {
    STACK_ALLOCATED();

   public:
    explicit Scope(scoped_refptr<const OpenArcBoostColors> colors);
    Scope(const Scope&) = delete;
    Scope& operator=(const Scope&) = delete;
    ~Scope();

   private:
    scoped_refptr<const OpenArcBoostColors> colors_;
    const OpenArcBoostColors* previous_;
  };

  // Layers for what the platform's theme paints straight onto the canvas
  // (form controls): their pixels go through the colors. Exact for grays,
  // close for the rest.
  class PLATFORM_EXPORT ThemeLayer {
    STACK_ALLOCATED();

   public:
    explicit ThemeLayer(GraphicsContext& context);
    ThemeLayer(const ThemeLayer&) = delete;
    ThemeLayer& operator=(const ThemeLayer&) = delete;
    ~ThemeLayer();

   private:
    GraphicsContext& context_;
    int layers_ = 0;
  };

 private:
  friend class base::RefCounted<OpenArcBoostColors>;

  OpenArcBoostColors() = default;
  ~OpenArcBoostColors() = default;

  bool IsOriginal() const;
  // The steps after the inversion, on a color in 0...1.
  void ApplyAfterInversion(float rgb[3]) const;
  void MakeThemeFilters();

  bool inverts_ = false;
  Vector<float> tint_[3];
  float original_ = 0;
  float contrast_ = 1;
  float brightness_ = 1;

  sk_sp<cc::ColorFilter> inversion_filter_;
  sk_sp<cc::ColorFilter> table_filter_;
};

}  // namespace blink

#endif  // THIRD_PARTY_BLINK_RENDERER_PLATFORM_GRAPHICS_OPENARC_BOOST_COLORS_H_
