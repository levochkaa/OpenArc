// OpenArc: a Boost's page colors, painted by Blink so pictures keep their own.

#include "third_party/blink/renderer/platform/graphics/openarc_boost_colors.h"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <optional>

#include "base/no_destructor.h"
#include "third_party/abseil-cpp/absl/base/attributes.h"
#include "third_party/blink/renderer/platform/graphics/graphics_context.h"
#include "third_party/blink/renderer/platform/wtf/text/string_to_number.h"

namespace blink {

namespace {

ABSL_CONST_INIT thread_local const OpenArcBoostColors* g_current = nullptr;

// hue-rotate(180deg) as CSS defines it. Each row adds up to 1.
constexpr float kHalfTurn[3][3] = {
    {-0.574f, 1.430f, 0.144f},
    {0.426f, 0.430f, 0.144f},
    {0.426f, 1.430f, -0.856f},
};

constexpr wtf_size_t kMaximumTintStops = 256;

float Clamped(float value) {
  if (!(value > 0)) {
    return 0;
  }
  return std::min(value, 1.f);
}

// An SVG `table` transfer function.
float Table(const Vector<float>& values, float value) {
  const wtf_size_t last = values.size() - 1;
  if (value >= 1) {
    return values[last];
  }
  const float position = value * last;
  const wtf_size_t index = static_cast<wtf_size_t>(position);
  return values[index] + (position - index) * (values[index + 1] - values[index]);
}

// Painting runs on the main thread, the only one that asks.
struct LastContent {
  String content;
  scoped_refptr<const OpenArcBoostColors> colors;
};

LastContent& Last() {
  static base::NoDestructor<LastContent> last;
  return *last;
}

}  // namespace

// static
scoped_refptr<const OpenArcBoostColors> OpenArcBoostColors::ForContent(
    const String& content) {
  LastContent& last = Last();
  if (content == last.content) {
    return last.colors;
  }

  scoped_refptr<OpenArcBoostColors> colors(new OpenArcBoostColors());
  Vector<float>* list = nullptr;
  float* number = nullptr;
  // Keys and numbers are apart by spaces; semicolons split the steps.
  String words = content;
  words.Replace(';', ' ');
  for (const String& token : words.SimplifyWhiteSpace().Split(' ')) {
    const std::optional<double> value = StringToDouble(token);
    if (value && std::isfinite(*value)) {
      if (list) {
        list->push_back(static_cast<float>(*value));
      } else if (number) {
        *number = static_cast<float>(*value);
        number = nullptr;
      }
      continue;
    }
    list = nullptr;
    number = nullptr;
    if (token == "invert") {
      colors->inverts_ = true;
    } else if (token == "red") {
      list = &colors->tint_[0];
    } else if (token == "green") {
      list = &colors->tint_[1];
    } else if (token == "blue") {
      list = &colors->tint_[2];
    } else if (token == "original") {
      number = &colors->original_;
    } else if (token == "contrast") {
      number = &colors->contrast_;
    } else if (token == "brightness") {
      number = &colors->brightness_;
    }
  }

  bool has_tint = true;
  for (const Vector<float>& channel : colors->tint_) {
    has_tint = has_tint && channel.size() >= 2 &&
               channel.size() <= kMaximumTintStops;
  }
  for (Vector<float>& channel : colors->tint_) {
    if (!has_tint) {
      channel.clear();
    }
    for (float& value : channel) {
      value = Clamped(value);
    }
  }
  colors->original_ = Clamped(colors->original_);
  colors->contrast_ = std::max(colors->contrast_, 0.f);
  colors->brightness_ = std::max(colors->brightness_, 0.f);

  scoped_refptr<const OpenArcBoostColors> result;
  if (!colors->IsOriginal()) {
    colors->MakeThemeFilters();
    result = std::move(colors);
  }
  last.content = content;
  last.colors = result;
  return result;
}

// static
const OpenArcBoostColors* OpenArcBoostColors::Current() {
  return g_current;
}

bool OpenArcBoostColors::IsOriginal() const {
  return !inverts_ && tint_[0].empty() && contrast_ == 1 && brightness_ == 1;
}

SkColor4f OpenArcBoostColors::Apply(const SkColor4f& color) const {
  float rgb[3] = {Clamped(color.fR), Clamped(color.fG), Clamped(color.fB)};
  if (inverts_) {
    const float inverted[3] = {1 - rgb[0], 1 - rgb[1], 1 - rgb[2]};
    for (int row = 0; row < 3; ++row) {
      rgb[row] = Clamped(kHalfTurn[row][0] * inverted[0] +
                         kHalfTurn[row][1] * inverted[1] +
                         kHalfTurn[row][2] * inverted[2]);
    }
  }
  ApplyAfterInversion(rgb);
  return {rgb[0], rgb[1], rgb[2], color.fA};
}

void OpenArcBoostColors::ApplyAfterInversion(float rgb[3]) const {
  if (!tint_[0].empty()) {
    const float lightness =
        Clamped(0.2126f * rgb[0] + 0.7152f * rgb[1] + 0.0722f * rgb[2]);
    for (int channel = 0; channel < 3; ++channel) {
      rgb[channel] =
          Clamped((1 - original_) * Table(tint_[channel], lightness) +
                  original_ * rgb[channel]);
    }
  }
  if (contrast_ != 1) {
    for (int channel = 0; channel < 3; ++channel) {
      rgb[channel] = Clamped((rgb[channel] - 0.5f) * contrast_ + 0.5f);
    }
  }
  if (brightness_ != 1) {
    for (int channel = 0; channel < 3; ++channel) {
      rgb[channel] = Clamped(rgb[channel] * brightness_);
    }
  }
}

void OpenArcBoostColors::MakeThemeFilters() {
  if (inverts_) {
    // 1 - x, then the half turn: since each of its rows adds up to 1, that is
    // 1 minus the half turn of x.
    float matrix[20] = {};
    for (int row = 0; row < 3; ++row) {
      for (int column = 0; column < 3; ++column) {
        matrix[row * 5 + column] = -kHalfTurn[row][column];
      }
      matrix[row * 5 + 4] = 1;
    }
    matrix[18] = 1;
    inversion_filter_ = cc::ColorFilter::MakeMatrix(matrix);
  }
  if (!tint_[0].empty() || contrast_ != 1 || brightness_ != 1) {
    // One table per channel, made from grays: exact for them, and the tint
    // reads a color's lightness, so close for the rest.
    uint8_t alpha[256];
    uint8_t tables[3][256];
    for (int index = 0; index < 256; ++index) {
      alpha[index] = static_cast<uint8_t>(index);
      const float gray = index / 255.f;
      float rgb[3] = {gray, gray, gray};
      ApplyAfterInversion(rgb);
      for (int channel = 0; channel < 3; ++channel) {
        tables[channel][index] =
            static_cast<uint8_t>(std::lround(rgb[channel] * 255));
      }
    }
    table_filter_ = cc::ColorFilter::MakeTableARGB(alpha, tables[0],
                                                   tables[1], tables[2]);
  }
}

OpenArcBoostColors::Scope::Scope(
    scoped_refptr<const OpenArcBoostColors> colors)
    : colors_(std::move(colors)), previous_(g_current) {
  g_current = colors_.get();
}

OpenArcBoostColors::Scope::~Scope() {
  g_current = previous_;
}

OpenArcBoostColors::ThemeLayer::ThemeLayer(GraphicsContext& context)
    : context_(context) {
  const OpenArcBoostColors* colors = Current();
  if (!colors) {
    return;
  }
  // The outer layer's filter runs last.
  if (colors->table_filter_) {
    context_.BeginLayer(colors->table_filter_);
    ++layers_;
  }
  if (colors->inversion_filter_) {
    context_.BeginLayer(colors->inversion_filter_);
    ++layers_;
  }
}

OpenArcBoostColors::ThemeLayer::~ThemeLayer() {
  for (; layers_ > 0; --layers_) {
    context_.EndLayer();
  }
}

}  // namespace blink
