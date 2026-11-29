// check.cpp: calls openarc-core through its C ABI, as the Chromium fork's C++ will.

#include <cstdio>
#include <cstdlib>
#include <string>

#include "openarc_core.hpp"

namespace core = openarc::core;

static void Expect(bool condition, const char* what) {
  if (!condition) {
    std::fprintf(stderr, "FAIL: %s\n", what);
    std::exit(1);
  }
}

int main() {
  core::CheckContract();

  uint32_t maximum = core::Call(
      [](RustCallStatus* status) { return uniffi_openarc_core_fn_func_core_agent_maximum_length(status); });
  Expect(maximum == 120000, "a number");

  std::string normalized = core::TakeString(core::Call([](RustCallStatus* status) {
    return uniffi_openarc_core_fn_func_core_search_normalized(core::StringBuffer("Caf\xC3\xA9"), status);
  }));
  Expect(normalized == "cafe", "a string");

  std::string diff = core::TakeString(core::Call([](RustCallStatus* status) {
    return uniffi_openarc_core_fn_func_core_agent_diff(core::StringBuffer("a\nb"), core::StringBuffer("a\nc"),
                                                       status);
  }));
  Expect(diff == "  a\n- b\n+ c", "two strings");

  std::puts("C++ calls openarc-core through its C ABI: OK");
  return 0;
}
