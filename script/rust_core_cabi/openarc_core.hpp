// openarc_core.hpp: C++ helpers over openarc-core's C ABI (openarc_core_ffi.h, which UniFFI writes).
//
// Every exported function takes a RustCallStatus and returns its value lowered as UniFFI lowers it: numbers as
// themselves, a top-level string as a RustBuffer of UTF-8 bytes, records and lists as UniFFI's buffer format.
// These helpers cover numbers and strings; calls with records go through C++ bindings generated from the same
// metadata (docs/rust-core.md, Platforms).

#pragma once

#include <cstdint>
#include <stdexcept>
#include <string>
#include <string_view>

#include "openarc_core_ffi.h"

namespace openarc::core {

/// UniFFI's contract version these helpers and the header follow.
inline constexpr uint32_t kContractVersion = 33;

class Error : public std::runtime_error {
 public:
  explicit Error(const std::string& what) : std::runtime_error(what) {}
};

/// Calls `function(&status)` and throws when the core reports an error or a panic.
template <typename Function>
auto Call(Function function) {
  RustCallStatus status{};
  if constexpr (std::is_void_v<decltype(function(&status))>) {
    function(&status);
    if (status.code != 0) throw Error("openarc-core call failed");
  } else {
    auto value = function(&status);
    if (status.code != 0) throw Error("openarc-core call failed");
    return value;
  }
}

/// A string as the core takes it; the core frees the buffer.
inline RustBuffer StringBuffer(std::string_view text) {
  ForeignBytes bytes{static_cast<int32_t>(text.size()), reinterpret_cast<const uint8_t*>(text.data())};
  return Call([&](RustCallStatus* status) { return ffi_openarc_core_rustbuffer_from_bytes(bytes, status); });
}

/// A string the core returned, with its buffer freed.
inline std::string TakeString(RustBuffer buffer) {
  std::string text(reinterpret_cast<const char*>(buffer.data), static_cast<size_t>(buffer.len));
  Call([&](RustCallStatus* status) { ffi_openarc_core_rustbuffer_free(buffer, status); });
  return text;
}

/// Fails when the library was built for another UniFFI contract than this header.
inline void CheckContract() {
  if (ffi_openarc_core_uniffi_contract_version() != kContractVersion) {
    throw Error("openarc-core was built for another UniFFI contract version");
  }
}

}  // namespace openarc::core
