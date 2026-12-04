// Copyright 2025 The Chromium Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "components/os_crypt/common/keychain_password_mac.h"

#import <Security/Security.h>

#include "base/apple/bridging.h"
#include "base/apple/osstatus_logging.h"
#include "base/apple/scoped_cftyperef.h"
#include "base/base64.h"
#include "base/containers/span.h"
#include "base/metrics/histogram_functions.h"
#include "base/no_destructor.h"
#include "base/rand_util.h"
#include "base/strings/string_view_util.h"
#include "base/strings/sys_string_conversions.h"
#include "build/branding_buildflags.h"
#include "crypto/apple/keychain_util.h"
#include "crypto/apple/keychain_v2.h"
#include "third_party/abseil-cpp/absl/cleanup/cleanup.h"

using crypto::apple::KeychainV2;

#if defined(ALLOW_RUNTIME_CONFIGURABLE_KEY_STORAGE)
using KeychainNameContainerType = base::NoDestructor<std::string>;
#else
using KeychainNameContainerType = const base::NoDestructor<std::string>;
#endif

namespace {

// These two strings ARE indeed user facing.  But they are used to access
// the encryption keyword.  So as to not lose encrypted data when system
// locale changes we DO NOT LOCALIZE.
#if BUILDFLAG(GOOGLE_CHROME_BRANDING)
const char kDefaultServiceName[] = "Chrome Safe Storage";
const char kDefaultAccountName[] = "Chrome";
#else
const char kDefaultServiceName[] = "Chromium Safe Storage";
const char kDefaultAccountName[] = "Chromium";
#endif

// These values are persisted to logs. Entries should not be renumbered and
// numeric values should never be reused.
enum class FindGenericPasswordResult {
  kPasswordFound = 0,
  kPasswordNotFound = 1,
  kErrorOccurred = 2,
  kMaxValue = kErrorOccurred,
};

// Generates a random password and adds it to the Keychain.  The added password
// is returned from the function.  If an error occurs, an empty password is
// returned.
std::string AddRandomPasswordToKeychain(KeychainV2& keychain,
                                        const std::string& service_name,
                                        const std::string& account_name) {
  // Generate a password with 128 bits of randomness.
  const int kBytes = 128 / 8;
  std::string password = base::Base64Encode(base::RandBytesAsVector(kBytes));

  // OpenArc: add only, never update. KeychainV2::AddGenericPassword looks the
  // item up again and overwrites it when it is there by then, so an item that
  // was briefly invisible at login got a new key and every saved cookie and
  // password stopped decrypting. An item that appeared meanwhile is read back.
  NSDictionary* attributes = @{
    base::apple::CFToNSPtrCast(kSecClass) :
        base::apple::CFToNSPtrCast(kSecClassGenericPassword),
    base::apple::CFToNSPtrCast(kSecAttrService) :
        base::SysUTF8ToNSString(service_name),
    base::apple::CFToNSPtrCast(kSecAttrAccount) :
        base::SysUTF8ToNSString(account_name),
    base::apple::CFToNSPtrCast(kSecAttrAccessible) :
        base::apple::CFToNSPtrCast(
            crypto::apple::GetKeychainAccessibilityAttribute()),
    base::apple::CFToNSPtrCast(kSecValueData) :
        [NSData dataWithBytes:password.data() length:password.size()],
  };
  OSStatus error = keychain.ItemAdd(
      base::apple::NSToCFPtrCast(attributes), /*result=*/nullptr);

  if (error == errSecDuplicateItem) {
    auto existing = keychain.FindGenericPassword(service_name, account_name);
    if (!existing.has_value()) {
      OSSTATUS_LOG(ERROR, existing.error()) << "Keychain read-back failed";
      return std::string();
    }
    return std::string(base::as_string_view(*existing));
  }

  if (error != noErr) {
    OSSTATUS_DLOG(ERROR, error) << "Keychain add failed";
    return std::string();
  }

  return password;
}

}  // namespace

// OpenArc: set by BrowserProcessImpl before it makes the key providers. While
// unset, a missing item is created as in Chromium.
bool (*g_openarc_safe_storage_key_may_be_created)() = nullptr;
void (*g_openarc_safe_storage_key_found)() = nullptr;

// static
KeychainPassword::KeychainNameType& KeychainPassword::GetServiceName() {
  static KeychainNameContainerType service_name(kDefaultServiceName);
  return *service_name;
}

// static
KeychainPassword::KeychainNameType& KeychainPassword::GetAccountName() {
  static KeychainNameContainerType account_name(kDefaultAccountName);
  return *account_name;
}

KeychainPassword::KeychainPassword(KeychainV2& keychain)
    : keychain_(keychain) {}

KeychainPassword::~KeychainPassword() = default;

std::string KeychainPassword::GetPassword() const {
  FindGenericPasswordResult uma_result;
  absl::Cleanup log_uma_result = [&uma_result] {
    base::UmaHistogramEnumeration("OSCrypt.Mac.FindGenericPasswordResult",
                                  uma_result);
  };

  auto password =
      keychain_->FindGenericPassword(GetServiceName(), GetAccountName());

  if (password.has_value()) {
    uma_result = FindGenericPasswordResult::kPasswordFound;
    if (g_openarc_safe_storage_key_found) {
      g_openarc_safe_storage_key_found();
    }
    return std::string(base::as_string_view(*password));
  }

  if (password.error() == errSecItemNotFound) {
    uma_result = FindGenericPasswordResult::kPasswordNotFound;
    // OpenArc: a profile that already holds encrypted data gets no new key
    // while the item is missing: the key is reported unavailable, and Chromium
    // keeps the data it can't decrypt instead of replacing the key under it.
    if (g_openarc_safe_storage_key_may_be_created &&
        !g_openarc_safe_storage_key_may_be_created()) {
      LOG(ERROR) << "Safe Storage key not found; not replacing it";
      return std::string();
    }
    return AddRandomPasswordToKeychain(*keychain_, GetServiceName(),
                                       GetAccountName());
  }

  OSSTATUS_LOG(ERROR, password.error()) << "Keychain lookup failed";
  uma_result = FindGenericPasswordResult::kErrorOccurred;
  base::UmaHistogramSparse("OSCrypt.Mac.FindGenericPasswordError",
                           password.error());
  return std::string();
}
