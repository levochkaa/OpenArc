#include "Browser/BrowserSchemeHandlers.h"

#import <Foundation/Foundation.h>

#include <string>
#include <vector>

// The core's C ABI: the header declares C functions without extern "C".
extern "C" {
#include "Core/Generated/openarc_coreFFI.h"
}

namespace browser {

namespace {

// The core's strings cross its C ABI as buffers of UTF-8 bytes. A call it
// hands a buffer to frees it; a buffer it returns is ours to free.
RustBuffer CoreString(const std::string& text) {
  RustCallStatus status{};
  ForeignBytes bytes{static_cast<int32_t>(text.size()),
                     reinterpret_cast<const uint8_t*>(text.data())};
  return ffi_openarc_core_rustbuffer_from_bytes(bytes, &status);
}

std::string TakeCoreString(RustBuffer buffer) {
  std::string text(reinterpret_cast<const char*>(buffer.data),
                   static_cast<size_t>(buffer.len));
  RustCallStatus status{};
  ffi_openarc_core_rustbuffer_free(buffer, &status);
  return text;
}

struct SchemePage {
  std::string host;
  std::string html;
  int status_code;
};

}  // namespace

std::string OpenArcSchemePageHTML(const std::string& host, int* status_code) {
  // A host's page never changes, so each thread keeps the few it served: a
  // lookup costs what comparing the hosts here did.
  thread_local std::vector<SchemePage> pages;
  for (const SchemePage& page : pages) {
    if (page.host == host) {
      *status_code = page.status_code;
      return page.html;
    }
  }
  // The Rust core (web::internal_pages) picks the page: an Easel's or a
  // note's tab shows an empty page the window draws over; other hosts are
  // not found.
  RustCallStatus status{};
  *status_code = uniffi_openarc_core_fn_func_core_app_scheme_page_status(
      CoreString(host), &status);
  RustCallStatus html_status{};
  std::string html =
      TakeCoreString(uniffi_openarc_core_fn_func_core_app_scheme_page_html(
          CoreString(host), &html_status));
  if (pages.size() < 8) {
    pages.push_back({host, html, *status_code});
  }
  return html;
}

}  // namespace browser
