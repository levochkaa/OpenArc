// OpenArc's hooks into Chrome's autofill (Chromium/engine in the OpenArc repository). OpenArc's layer sets them
// before ChromeMain runs; Chrome never does.
#ifndef COMPONENTS_AUTOFILL_CORE_BROWSER_OPENARC_AUTOFILL_HOOKS_H_
#define COMPONENTS_AUTOFILL_CORE_BROWSER_OPENARC_AUTOFILL_HOOKS_H_

namespace openarc {

// True while Chrome neither keeps nor suggests typed field values
// (chrome/browser/ui/autofill/chrome_autofill_client.cc, autocomplete_history_manager.cc).
inline bool g_form_history_off = false;

// True while Chrome neither suggests nor saves addresses and cards: OpenArc finds those forms itself and fills them
// from its own store, as on CEF (chrome/browser/ui/autofill/chrome_autofill_client.cc,
// payments/chrome_payments_autofill_client.cc).
inline bool g_addresses_and_cards_off = false;

}  // namespace openarc

#endif  // COMPONENTS_AUTOFILL_CORE_BROWSER_OPENARC_AUTOFILL_HOOKS_H_
