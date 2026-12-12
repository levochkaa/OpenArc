// Copyright 2013 The Chromium Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "services/preferences/tracked/pref_hash_filter.h"

#include <stdint.h>

#include <algorithm>
#include <memory>
#include <utility>

#include "base/base64.h"
#include "base/check_is_test.h"
#include "base/check_op.h"
#include "base/functional/bind.h"
#include "base/hash/hash.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/metrics/histogram_functions.h"
#include "base/metrics/histogram_macros.h"
#include "base/no_destructor.h"
#include "base/notreached.h"
#include "base/strings/strcat.h"
#include "base/strings/string_split.h"
#include "base/strings/string_number_conversions.h"
#include "base/time/time.h"
#include "base/values.h"
#include "build/branding_buildflags.h"
#include "build/build_config.h"
#include "components/os_crypt/async/browser/os_crypt_async.h"
#include "components/os_crypt/async/common/encryptor.h"
#include "components/pref_registry/pref_registry_syncable.h"
#include "components/prefs/pref_service.h"
#include "components/prefs/pref_store.h"
#include "crypto/aes_cbc.h"
#include "services/preferences/public/cpp/tracked/pref_names.h"
#include "services/preferences/public/cpp/tracked/tracked_preference_histogram_names.h"
#include "services/preferences/tracked/dictionary_hash_store_contents.h"
#include "services/preferences/tracked/features.h"
#include "services/preferences/tracked/pref_hash_store_transaction.h"
#include "services/preferences/tracked/tracked_atomic_preference.h"
#include "services/preferences/tracked/tracked_split_preference.h"

namespace {

// OpenArc: on a new Mac (Migration Assistant, a restore, a copied data
// directory) the machine id changes, every legacy HMAC fails in the first,
// synchronous pass, and that pass removed every extension for good before the
// encrypted hash, which the migrated Safe Storage key still verifies, was read.
// What the first pass resets that carries an encrypted hash is set aside here,
// in the protected store's own file, as pending; the second pass, once the key
// arrives, marks it verified or drops it into the reset list; the next launch's
// first pass puts a verified value back, and a later second pass checks the
// restored value against its encrypted hash again, strictly.
constexpr char kAwaitingSafeStorageKey[] = "openarc_awaiting_safe_storage";
constexpr char kEncryptedHashSuffix[] = "_encrypted_hash";
constexpr char kProtectedHashesPath[] = "protection.macs.";
constexpr char kAwaitingValueKey[] = "value";
constexpr char kAwaitingHashKey[] = "hash";
constexpr char kAwaitingHmacKey[] = "hmac";
constexpr char kAwaitingStateKey[] = "state";
constexpr char kStateVerified[] = "verified";
constexpr char kStateRestored[] = "restored";
constexpr char kAwaitingAtomicKey[] = "";

struct AwaitingFields {
  const base::Value* value = nullptr;
  const std::string* encrypted_hash = nullptr;
  const std::string* hmac = nullptr;
  const std::string* state = nullptr;
};

AwaitingFields FieldsOf(const base::Value& entry) {
  const base::DictValue* fields = entry.GetIfDict();
  if (!fields) {
    return {};
  }
  return {fields->Find(kAwaitingValueKey), fields->FindString(kAwaitingHashKey),
          fields->FindString(kAwaitingHmacKey),
          fields->FindString(kAwaitingStateKey)};
}

constexpr char kKeychainKeyTag[] = "v10";
constexpr auto kPublicFallbackKey = std::to_array<uint8_t>(
    {0xd0, 0xd0, 0xec, 0x9c, 0x7d, 0x77, 0xd4, 0x3a, 0xc5, 0x41, 0x87, 0xfa,
     0x48, 0x18, 0xd1, 0x7f});
constexpr std::array<uint8_t, crypto::aes_cbc::kBlockSize> kFixedCbcIv{
    ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ',
    ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ',
};

bool OpensWithPublicFallbackKey(base::span<const uint8_t> sealed,
                                const std::string& plaintext) {
  const std::string_view tag(kKeychainKeyTag);
  if (sealed.size() < tag.size()) {
    return false;
  }
  std::optional<std::vector<uint8_t>> opened = crypto::aes_cbc::Decrypt(
      kPublicFallbackKey, kFixedCbcIv, sealed.subspan(tag.size()));
  return opened && std::ranges::equal(*opened, base::as_byte_span(plaintext));
}

constexpr char kFirstInstallTimeKey[] = "first_install_time";

bool SameRestoredEntry(const base::Value& current,
                       const base::Value& restored) {
  const base::DictValue* restored_dict = restored.GetIfDict();
  if (!restored_dict) {
    return current == restored;
  }
  const base::DictValue* current_dict = current.GetIfDict();
  const std::string* current_install =
      current_dict ? current_dict->FindString(kFirstInstallTimeKey) : nullptr;
  const std::string* restored_install =
      restored_dict->FindString(kFirstInstallTimeKey);
  if (!current_install || current_install->empty() || !restored_install ||
      restored_install->empty()) {
    return true;
  }
  return *current_install == *restored_install;
}

bool DictPathUsable(const base::DictValue& root, std::string_view dotted_path) {
  const base::DictValue* node = &root;
  for (std::string_view segment : base::SplitStringPiece(
           dotted_path, ".", base::KEEP_WHITESPACE, base::SPLIT_WANT_ALL)) {
    const base::Value* child = node->Find(segment);
    if (!child) {
      return true;
    }
    node = child->GetIfDict();
    if (!node) {
      return false;
    }
  }
  return true;
}

std::string_view ParentPath(std::string_view dotted_path) {
  const size_t last_dot = dotted_path.rfind('.');
  return last_dot == std::string_view::npos ? std::string_view()
                                            : dotted_path.substr(0, last_dot);
}

bool InState(const AwaitingFields& fields, std::string_view state) {
  return fields.state && *fields.state == state;
}

base::DictValue RestoredRecord(base::Value value,
                               const std::string& encrypted_hash) {
  return base::DictValue()
      .Set(kAwaitingStateKey, kStateRestored)
      .Set(kAwaitingValueKey, std::move(value))
      .Set(kAwaitingHashKey, encrypted_hash);
}

void AppendOnce(base::ListValue& list, std::string entry) {
  if (!list.contains(entry)) {
    list.Append(std::move(entry));
  }
}

std::vector<const char*>* GetDeprecatedPrefs() {
  // Add deprecated previously tracked preferences below for them to be cleaned
  // up from both the pref files and the hash store.
  static base::NoDestructor<std::vector<const char*>> prefs({
#if BUILDFLAG(IS_WIN)
      // TODO(crbug.com/40265803): Remove after Oct 2024
      "software_reporter.prompt_version",
      "software_reporter.prompt_seed",
      "settings_reset_prompt.prompt_wave",
      "settings_reset_prompt.last_triggered_for_default_search",
      "settings_reset_prompt.last_triggered_for_startup_urls",
      "settings_reset_prompt.last_triggered_for_homepage",
      "software_reporter.reporting",
      // Also delete the now empty dictionaries.
      "software_reporter",
      "settings_reset_prompt",
      // Added Aug'24. Remove after Aug'25.
      "google.services.last_account_id",
#endif
#if BUILDFLAG(IS_WIN) && BUILDFLAG(GOOGLE_CHROME_BRANDING)
      // Deprecated 05/2025. Remove after 05/2026.
      "module_blocklist_cache_md5_digest",
#endif
  });

  return prefs.get();
}

void CleanupDeprecatedTrackedPreferences(
    base::DictValue& pref_store_contents,
    PrefHashStoreTransaction* hash_store_transaction) {
  for (const char* key : *GetDeprecatedPrefs()) {
    pref_store_contents.RemoveByDottedPath(key);
    hash_store_transaction->ClearAuthenticators(key);
  }
}

const char* GetValueTypeString(base::Value::Type type) {
  using Type = base::Value::Type;
  switch (type) {
    case Type::NONE:
      return "None";
    case Type::BOOLEAN:
      return "Boolean";
    case Type::INTEGER:
      return "Integer";
    case Type::DOUBLE:
      return "Double";
    case Type::STRING:
      return "String";
    case Type::BINARY:
      return "Binary";
    case Type::DICT:
      return "Dictionary";
    case Type::LIST:
      return "List";
  }
  return "Unknown";
}

}  // namespace

using PrefTrackingStrategy =
    prefs::mojom::TrackedPreferenceMetadata::PrefTrackingStrategy;
using ValueState =
    prefs::mojom::TrackedPreferenceValidationDelegate::ValueState;

PrefHashFilter::PrefHashFilter(
    std::unique_ptr<PrefHashStore> pref_hash_store,
    StoreContentsPair external_validation_hash_store_pair,
    const std::vector<prefs::mojom::TrackedPreferenceMetadataPtr>&
        tracked_preferences,
    mojo::PendingRemote<prefs::mojom::ResetOnLoadObserver>
        reset_on_load_observer,
    scoped_refptr<base::RefCountedData<
        mojo::Remote<prefs::mojom::TrackedPreferenceValidationDelegate>>>
        delegate,
    size_t reporting_ids_count,
    os_crypt_async::OSCryptAsync* os_crypt)
    : pref_hash_store_(std::move(pref_hash_store)),
      external_validation_hash_store_pair_(
          external_validation_hash_store_pair.first
              ? std::make_optional(
                    std::move(external_validation_hash_store_pair))
              : std::nullopt),
      reset_on_load_observer_(std::move(reset_on_load_observer)),
      delegate_(std::move(delegate)),
      reporting_ids_count_(reporting_ids_count),
      deferred_task_runner_(
          base::MakeRefCounted<base::DeferredSequencedTaskRunner>(
              base::SequencedTaskRunner::GetCurrentDefault())),
      encrypted_hashing_enabled_(
          base::FeatureList::IsEnabled(tracked::kEncryptedPrefHashing)),
      revalidates_with_encryptor_(encrypted_hashing_enabled_ && os_crypt) {
  // For base::UmaHistogramExactLinear, number of tracked histograms must 100 or
  // below.
  CHECK_LE(reporting_ids_count_, 100u);
  DCHECK(pref_hash_store_);
  DCHECK_GE(reporting_ids_count, tracked_preferences.size());
  // Verify that, if |external_validation_hash_store_pair_| is present, both its
  // items are non-null.
  DCHECK(!external_validation_hash_store_pair_.has_value() ||
         (external_validation_hash_store_pair_->first &&
          external_validation_hash_store_pair_->second));

  if (encrypted_hashing_enabled_ && os_crypt) {
    os_crypt->GetInstance(
        base::BindOnce(&InterceptablePrefFilter::OnEncryptorReceived,
                       weak_ptr_factory_.GetWeakPtr()));
  }
  prefs::mojom::TrackedPreferenceValidationDelegate* delegate_ptr =
      (delegate_ ? delegate_->data.get() : nullptr);
  for (size_t i = 0; i < tracked_preferences.size(); ++i) {
    const prefs::mojom::TrackedPreferenceMetadata& metadata =
        *tracked_preferences[i];

    std::unique_ptr<TrackedPreference> tracked_preference;
    switch (metadata.strategy) {
      case PrefTrackingStrategy::ATOMIC:
        tracked_preference = std::make_unique<TrackedAtomicPreference>(
            metadata.name, metadata.reporting_id, reporting_ids_count,
            metadata.enforcement_level, metadata.value_type, delegate_ptr);
        break;
      case PrefTrackingStrategy::SPLIT:
        tracked_preference = std::make_unique<TrackedSplitPreference>(
            metadata.name, metadata.reporting_id, reporting_ids_count,
            metadata.enforcement_level, metadata.value_type, delegate_ptr);
        break;
    }
    DCHECK(tracked_preference);

    bool is_new = tracked_paths_
                      .insert(std::make_pair(metadata.name,
                                             std::move(tracked_preference)))
                      .second;
    DCHECK(is_new);
  }
}

PrefHashFilter::~PrefHashFilter() {
  // Ensure new values for all |changed_paths_| have been flushed to
  // |pref_hash_store_| already.
  DCHECK(changed_paths_.empty());
}

void PrefHashFilter::SetPrefService(PrefService* pref_service) {
  DCHECK_CALLED_ON_VALID_SEQUENCE(sequence_checker_);
  if (pref_service_) {
    CHECK_IS_TEST();
  }
  pref_service_ = pref_service;
}

void PrefHashFilter::SetMigratedPaths(
    base::span<const std::string> migrated_paths) {
  DCHECK_CALLED_ON_VALID_SEQUENCE(sequence_checker_);
  migrated_paths_.assign(migrated_paths.begin(), migrated_paths.end());
}

// static
void PrefHashFilter::RegisterProfilePrefs(
    user_prefs::PrefRegistrySyncable* registry) {
  // See GetResetTime for why this is a StringPref and not Int64Pref.
  registry->RegisterStringPref(
      user_prefs::kPreferenceResetTime,
      base::NumberToString(base::Time().ToInternalValue()));
  // TODO(crbug.com/454827188): Use delegate to handle event messaging instead
  // of using this pref, kTrackedPreferencesReset.
  registry->RegisterListPref(user_prefs::kTrackedPreferencesReset);
  // Register the preference to trigger a flush to disk.
  // It's a string preference to store a timestamp.
  registry->RegisterStringPref(
      user_prefs::kScheduleToFlushToDisk,
      base::NumberToString(base::Time().ToInternalValue()));
}

// static
base::Time PrefHashFilter::GetResetTime(PrefService* user_prefs) {
  // Provide our own implementation (identical to the PrefService::GetInt64) in
  // order to ensure it remains consistent with the way we store this value
  // (which we do via a PrefStore, preventing us from reusing
  // PrefService::SetInt64).
  int64_t internal_value = base::Time().ToInternalValue();
  if (!base::StringToInt64(
          user_prefs->GetString(user_prefs::kPreferenceResetTime),
          &internal_value)) {
    // Somehow the value stored on disk is not a valid int64_t.
    NOTREACHED();
  }
  return base::Time::FromInternalValue(internal_value);
}

// static
void PrefHashFilter::ClearResetTime(PrefService* user_prefs) {
  user_prefs->ClearPref(user_prefs::kPreferenceResetTime);
}

// static
void PrefHashFilter::SetResetTimeForTesting(PrefService* user_prefs,
                                            base::Time time) {
  user_prefs->SetString(user_prefs::kPreferenceResetTime,
                        base::NumberToString(time.ToInternalValue()));
}

void PrefHashFilter::Initialize(base::DictValue& pref_store_contents) {
  DCHECK_CALLED_ON_VALID_SEQUENCE(sequence_checker_);
  DictionaryHashStoreContents dictionary_contents(pref_store_contents);
  std::unique_ptr<PrefHashStoreTransaction> hash_store_transaction(
      pref_hash_store_->BeginTransaction(&dictionary_contents));
  for (const auto& [path, pref] : tracked_paths_) {
    const base::Value* value = pref_store_contents.FindByDottedPath(path);
    // Initialize calls the 2-arg compatibility overload of
    // TrackedPreference::OnNewValue. Because at this point, the encryptor is
    // highly likely not ready yet.
    pref->OnNewValue(value, hash_store_transaction.get());
  }
}

// Marks |path| has having changed if it is part of |tracked_paths_|. A new hash
// will be stored for it the next time FilterSerializeData() is invoked.
void PrefHashFilter::FilterUpdate(std::string_view path) {
  auto it = tracked_paths_.find(path);
  if (it != tracked_paths_.end()) {
    changed_paths_.insert(std::make_pair(path, it->second.get()));
  }
}

void PrefHashFilter::OnEncryptorReceived(
    scoped_refptr<os_crypt_async::Encryptor> encryptor) {
  DCHECK_CALLED_ON_VALID_SEQUENCE(sequence_checker_);
  CHECK(encrypted_hashing_enabled_ && deferred_task_runner_);
  encryptor_ = encryptor;
  deferred_task_runner_->Start();
}

// Updates the stored hashes for |changed_paths_| before serializing data to
// disk. This is required as storing the hash everytime a pref's value changes
// is too expensive (see perf regression @ http://crbug.com/331273).
PrefFilter::OnWriteCallbackPair PrefHashFilter::FilterSerializeData(
    base::DictValue& pref_store_contents) {
  DCHECK_CALLED_ON_VALID_SEQUENCE(sequence_checker_);
  PrefFilter::OnWriteCallbackPair callback_pair =
      GetOnWriteSynchronousCallbacks(pref_store_contents);

  if (awaiting_safe_storage_.empty()) {
    pref_store_contents.Remove(kAwaitingSafeStorageKey);
  } else {
    pref_store_contents.Set(kAwaitingSafeStorageKey,
                            awaiting_safe_storage_.Clone());
  }

  if (!changed_paths_.empty()) {
    DictionaryHashStoreContents dictionary_contents(pref_store_contents);
    std::unique_ptr<PrefHashStoreTransaction> hash_store_transaction(
        pref_hash_store_->BeginTransaction(&dictionary_contents, encryptor_));

    std::unique_ptr<PrefHashStoreTransaction>
        external_validation_hash_store_transaction;
    if (external_validation_hash_store_pair_) {
      external_validation_hash_store_transaction =
          external_validation_hash_store_pair_->first->BeginTransaction(
              external_validation_hash_store_pair_->second.get(), encryptor_);
    }

    const os_crypt_async::Encryptor* current_encryptor_ptr = encryptor_.get();
    auto process_paths = [&](const auto& paths_container) {
      for (const auto& [path, preference] : paths_container) {
        const base::Value* value = pref_store_contents.FindByDottedPath(path);
        preference->OnNewValue(value, hash_store_transaction.get(),
                               current_encryptor_ptr);
      }
    };
    // If the encryptor is available, we must re-hash all tracked preferences to
    // ensure they have an encrypted hash. This is the fallback step for
    // profiles that were created before this feature was enabled.
    if (encryptor_) {
      process_paths(tracked_paths_);
    } else {
      // If the feature is disabled/encryptor is not available, clear any
      // existing encrypted hashes.
      for (const auto& [tracked_path, _] : tracked_paths_) {
        hash_store_transaction->ClearEncryptedHash(tracked_path);
      }
      // If the encryptor isn't available, fall back to the old behavior of only
      // processing paths that have changed.
      process_paths(changed_paths_);
    }
    // The earlier call to `process_paths` may not have iterated through just
    // `changed_paths_`, so emit metrics for changed paths separately.
    RecordPrefValueChanges();

    changed_paths_.clear();
  }

  return callback_pair;
}

void PrefHashFilter::OnStoreDeletionFromDisk() {
  if (external_validation_hash_store_pair_) {
    external_validation_hash_store_pair_->second.get()->Reset();

    // The PrefStore will attempt to write preferences even if it's marked for
    // deletion. Clear the external store pair to avoid re-writing to the
    // external store.
    external_validation_hash_store_pair_.reset();
  }
}

void PrefHashFilter::FinalizeFilterOnLoad(
    PostFilterOnLoadCallback post_filter_on_load_callback,
    base::DictValue pref_store_contents,
    bool prefs_altered) {
  DCHECK_CALLED_ON_VALID_SEQUENCE(sequence_checker_);
  std::set<std::string> reset_paths;
  bool did_reset = false;
  std::optional<base::DictValue> contents_before_checks;
  if (std::optional<base::Value> kept =
          pref_store_contents.Extract(kAwaitingSafeStorageKey)) {
    prefs_altered = true;
    if (revalidates_with_encryptor_ && kept->is_dict()) {
      awaiting_safe_storage_ = std::move(kept->GetDict());
    }
  }
  if (revalidates_with_encryptor_) {
    contents_before_checks = pref_store_contents.Clone();
  }

  // Perform the initial synchronous validation pass (without the encryptor).
  // This validates the super MAC and all individual preference MACs.
  {
    DictionaryHashStoreContents dictionary_contents(pref_store_contents);
    std::unique_ptr<PrefHashStoreTransaction> hash_store_transaction(
        pref_hash_store_->BeginTransaction(&dictionary_contents));

    std::unique_ptr<PrefHashStoreTransaction>
        external_validation_hash_store_transaction;
    if (external_validation_hash_store_pair_) {
      external_validation_hash_store_transaction =
          external_validation_hash_store_pair_->first->BeginTransaction(
              external_validation_hash_store_pair_->second.get());
    }

    CleanupDeprecatedTrackedPreferences(pref_store_contents,
                                        hash_store_transaction.get());

    for (const auto& [path, pref] : tracked_paths_) {
      if (pref->EnforceAndReport(
              pref_store_contents, hash_store_transaction.get(),
              external_validation_hash_store_transaction.get())) {
        did_reset = true;
        reset_paths.insert(path);
        prefs_altered = true;
      }
    }
    if (revalidates_with_encryptor_ &&
        RestoreVerifiedForThisMachine(pref_store_contents,
                                      hash_store_transaction.get())) {
      prefs_altered = true;
    }
    if (hash_store_transaction->StampSuperHmac()) {
      prefs_altered = true;
    }
  }

  if (did_reset && contents_before_checks) {
    SetAsideForSafeStorage(*contents_before_checks, pref_store_contents,
                           reset_paths);
  }
  if (!awaiting_safe_storage_.empty()) {
    pref_store_contents.Set(kAwaitingSafeStorageKey,
                            awaiting_safe_storage_.Clone());
    prefs_altered = true;
  }

  if (did_reset) {
    pref_store_contents.SetByDottedPath(
        user_prefs::kPreferenceResetTime,
        base::NumberToString(base::Time::Now().ToInternalValue()));
    FilterUpdate(user_prefs::kPreferenceResetTime);

    // Treat the setting of the reset time as a reset itself, so the async
    // validation will skip it. This prevents the "double reset" side effect.
    reset_paths.insert(user_prefs::kPreferenceResetTime);

    if (reset_on_load_observer_) {
      reset_on_load_observer_->OnResetOnLoad();
    }
  }
  reset_on_load_observer_.reset();

  // The PrefService initialization is asynchronous. Post a task to
  // patch the live PrefService with the resets found in the
  // sync pass.
  base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE,
      base::BindOnce(
          &PrefHashFilter::UpdateTrackedPreferencesResetListInPrefStore,
          weak_ptr_factory_.GetWeakPtr(), CloneResetList(pref_store_contents)));

  // If encrypted hashing is on, post a deferred task to re-validate with the
  // encryptor once it's available. Pass a copy of the relevant parts of the
  // pref store contents so the task operates on the exact state at load time.
  // Also pass the list of prefs already reset by the synchronous validation.
  if (encrypted_hashing_enabled_) {
    deferred_task_runner_->PostTask(
        FROM_HERE,
        base::BindOnce(&PrefHashFilter::DeferredEncryptorRevalidation,
                       weak_ptr_factory_.GetWeakPtr(),
                       CopyContentsForRevalidation(pref_store_contents),
                       std::move(reset_paths)));
  } else {
    // No deferred task will be posted, so validation is complete.
    // Log metrics now.
    MaybeRecordTrackedPreferenceResetCount(pref_store_contents);

    // If the feature is disabled, and we have a test callback, run it now
    // as no deferred task will be posted.
    if (on_deferred_revalidation_complete_for_testing_) {
      std::move(on_deferred_revalidation_complete_for_testing_).Run();
    }
  }

  // Immediately call the callback with the original pref_store_contents to
  // allow startup to proceed without waiting for the encryptor.
  std::move(post_filter_on_load_callback)
      .Run(std::move(pref_store_contents), prefs_altered);
}

void PrefHashFilter::DeferredEncryptorRevalidation(
    base::DictValue pref_store_contents_at_load,
    const std::set<std::string>& already_reset_paths) {
  DCHECK_CALLED_ON_VALID_SEQUENCE(sequence_checker_);
  CHECK(encryptor_);

  // The transaction operates on our cloned dictionary from load time.
  DictionaryHashStoreContents dictionary_contents(pref_store_contents_at_load);
  std::unique_ptr<PrefHashStoreTransaction> transaction(
      pref_hash_store_->BeginTransaction(&dictionary_contents, encryptor_));
  // This is the first transaction after load that has access to the encryptor,
  // so record the result of verifying the super encrypted hash here (once per
  // load) rather than on every transaction.
  transaction->RecordSuperEncryptedHashResult();

  // Schedule a write to disk by updating a tracked preference. This is done to
  // ensure the newly computed encrypted hashes are flushed to the pref store.
  // This value will be replaced by another reset time stamp if there are any
  // reset prefs.
  std::string_view pref_to_write(user_prefs::kScheduleToFlushToDisk);

  // First pass: Validate and reset any tampered preferences.
  for (const auto& [path, preference] : tracked_paths_) {
    // Skip re-validating any preference that was already reset during the
    // synchronous pass.
    if (already_reset_paths.count(path)) {
      continue;
    }
    const PrefService::Preference* pref = pref_service_->FindPreference(path);
    if (!pref) {
      continue;
    }

    const base::Value* value_at_load =
        pref_store_contents_at_load.FindByDottedPath(path);
    if (value_at_load && value_at_load->type() != pref->GetType()) {
      const std::string histogram_name =
          base::StrCat({"Settings.TrackedPreferences.TypeMismatch.Combination.",
                        GetValueTypeString(pref->GetType()), "To",
                        GetValueTypeString(value_at_load->type())});
      base::UmaHistogramExactLinear(
          histogram_name, preference->GetReportingId(), reporting_ids_count_);
      continue;
    }

    // Preferences migrated on first run (from initial preferences) were
    // seeded before the encryptor was available and therefore lack encrypted
    // hashes. Initialize their encrypted hashes directly so that they are
    // properly anchored in os_crypt without relying on legacy HMAC fallback.
    // |migrated_paths_| is only set by TrackedPreferencesMigrator when this
    // process seeded Preferences from initial_preferences and Secure
    // Preferences was empty. Otherwise this would sign attacker-controlled
    // values (https://crbug.com/574078135).
    if (std::ranges::contains(migrated_paths_, path)) {
      preference->OnNewValue(value_at_load, transaction.get(),
                             encryptor_.get());
    }

    if (preference->EnforceAndReport(
            pref_store_contents_at_load, transaction.get(),
            nullptr /* external_tx */, encryptor_.get())) {
      // The preference was invalid. Update the *live* preference with the
      // corrected value from the in-memory `pref_store_contents_at_load`
      // dictionary, which `EnforceAndReport` has already modified.
      const base::Value* corrected_value =
          pref_store_contents_at_load.FindByDottedPath(path);
      if (corrected_value) {
        pref_service_->Set(path, corrected_value->Clone());
      } else {
        // If the corrected value is null (meaning the whole preference was
        // corrupt and removed), then clear the live pref.
        pref_service_->ClearPref(path);
      }
      pref_to_write = user_prefs::kPreferenceResetTime;
    }
  }

  // If any preferences were reset, the `kTrackedPreferencesReset` list in
  // `pref_store_contents_at_load` has been updated. Propagate this change to
  // the live PrefService to ensure it's persisted.
  if (pref_to_write == user_prefs::kPreferenceResetTime) {
    UpdateTrackedPreferencesResetListInPrefStore(
        CloneResetList(pref_store_contents_at_load));
  }

  VerifyAwaitingSafeStorage();

  // This is the final validation pass. Log metrics if we haven't already.
  MaybeRecordTrackedPreferenceResetCount(pref_store_contents_at_load);

  pref_service_->SetString(
      pref_to_write, base::NumberToString(base::Time::Now().ToInternalValue()));
  migrated_paths_.clear();
  if (on_deferred_revalidation_complete_for_testing_) {
    std::move(on_deferred_revalidation_complete_for_testing_).Run();
  }
}

base::WeakPtr<InterceptablePrefFilter> PrefHashFilter::AsWeakPtr() {
  return weak_ptr_factory_.GetWeakPtr();
}

base::DictValue PrefHashFilter::CopyContentsForRevalidation(
    const base::DictValue& pref_store_contents) const {
  base::DictValue copy;
  for (const auto& [path, _] : tracked_paths_) {
    if (const base::Value* value = pref_store_contents.FindByDottedPath(path)) {
      copy.SetByDottedPath(path, value->Clone());
    }
  }
  DictionaryHashStoreContents::CopyContents(pref_store_contents, copy);
  // The reset list uses a non-dotted key, to match TrackedPreference.
  if (std::optional<base::ListValue> reset_list =
          CloneResetList(pref_store_contents)) {
    copy.Set(user_prefs::kTrackedPreferencesReset, std::move(*reset_list));
  }
  return copy;
}

// static
std::optional<base::ListValue> PrefHashFilter::CloneResetList(
    const base::DictValue& pref_store_contents) {
  const base::ListValue* reset_list =
      pref_store_contents.FindList(user_prefs::kTrackedPreferencesReset);
  if (!reset_list) {
    return std::nullopt;
  }
  return reset_list->Clone();
}

void PrefHashFilter::UpdateTrackedPreferencesResetListInPrefStore(
    std::optional<base::ListValue> reset_list) {
  DCHECK_CALLED_ON_VALID_SEQUENCE(sequence_checker_);
  // This task should only run after PrefService is created.
  if (!pref_service_) {
    // This path is hit by ProfilePrefStoreManagerTest, which reads the
    // store before a PrefService is associated with the filter.
    CHECK_IS_TEST();
    return;
  }

  if (reset_list) {
    pref_service_->SetList(user_prefs::kTrackedPreferencesReset,
                           std::move(*reset_list));
  } else {
    pref_service_->ClearPref(user_prefs::kTrackedPreferencesReset);
  }
}

void PrefHashFilter::SetAsideForSafeStorage(
    const base::DictValue& contents_before_checks,
    base::DictValue& pref_store_contents,
    const std::set<std::string>& reset_paths) {
  base::ListValue* reset_list =
      pref_store_contents.FindList(user_prefs::kTrackedPreferencesReset);
  for (const std::string& path : reset_paths) {
    const auto tracked = tracked_paths_.find(path);
    if (tracked == tracked_paths_.end()) {
      continue;
    }
    const std::string stored_hash_path =
        base::StrCat({kProtectedHashesPath, path, kEncryptedHashSuffix});
    base::DictValue entries;
    if (tracked->second->GetType() == TrackedPreferenceType::SPLIT) {
      const base::DictValue* before =
          contents_before_checks.FindDictByDottedPath(path);
      const base::DictValue* after =
          pref_store_contents.FindDictByDottedPath(path);
      const base::DictValue* encrypted_hashes =
          contents_before_checks.FindDictByDottedPath(stored_hash_path);
      if (!before || !encrypted_hashes) {
        continue;
      }
      for (const auto [key, value] : *before) {
        const std::string* hash = encrypted_hashes->FindString(key);
        if (!hash || (after && after->contains(key))) {
          continue;
        }
        entries.Set(key, base::DictValue()
                             .Set(kAwaitingValueKey, value.Clone())
                             .Set(kAwaitingHashKey, *hash));
        if (reset_list) {
          reset_list->EraseValue(base::Value(base::StrCat({path, ".", key})));
        }
      }
    } else {
      const base::Value* before = contents_before_checks.FindByDottedPath(path);
      const base::Value* after = pref_store_contents.FindByDottedPath(path);
      const std::string* hash =
          contents_before_checks.FindStringByDottedPath(stored_hash_path);
      if (!before || !hash || (after && *after == *before)) {
        continue;
      }
      entries.Set(kAwaitingAtomicKey,
                  base::DictValue()
                      .Set(kAwaitingValueKey, before->Clone())
                      .Set(kAwaitingHashKey, *hash));
      if (reset_list) {
        reset_list->EraseValue(base::Value(path));
      }
    }
    if (entries.empty()) {
      continue;
    }
    base::DictValue* kept = awaiting_safe_storage_.EnsureDict(path);
    for (auto [key, entry] : entries) {
      kept->Set(key, std::move(entry));
    }
  }
}

bool PrefHashFilter::RestoreVerifiedForThisMachine(
    base::DictValue& pref_store_contents,
    PrefHashStoreTransaction* transaction) {
  bool changed = false;
  base::ListValue* reset_list = nullptr;
  const auto list_reset = [&](std::string entry) {
    if (!reset_list) {
      reset_list =
          pref_store_contents.EnsureList(user_prefs::kTrackedPreferencesReset);
    }
    AppendOnce(*reset_list, std::move(entry));
  };
  for (const auto& [path, preference] : tracked_paths_) {
    base::DictValue* entries = awaiting_safe_storage_.FindDict(path);
    if (!entries) {
      continue;
    }
    const std::string hash_path = base::StrCat({path, kEncryptedHashSuffix});
    const bool split = preference->GetType() == TrackedPreferenceType::SPLIT;
    std::vector<std::string> dropped;
    std::vector<std::string> demoted;
    std::vector<std::pair<std::string, base::Value>> restored;
    for (const auto [key, entry] : *entries) {
      const AwaitingFields fields = FieldsOf(entry);
      if (!InState(fields, kStateVerified)) {
        continue;
      }
      const std::string reported_path =
          split ? base::StrCat({path, ".", key}) : path;
      if (!fields.value || !fields.encrypted_hash || !fields.hmac) {
        dropped.push_back(key);
        list_reset(reported_path);
        continue;
      }
      if (pref_hash_store_->ComputeHmac(reported_path, fields.value) !=
          *fields.hmac) {
        demoted.push_back(key);
        continue;
      }
      const std::string hmac_path = base::StrCat({kProtectedHashesPath, path});
      const std::string stored_hash_path =
          base::StrCat({kProtectedHashesPath, path, kEncryptedHashSuffix});
      if (!split) {
        if (pref_store_contents.FindByDottedPath(path)) {
          dropped.push_back(key);
          continue;
        }
        if (!DictPathUsable(pref_store_contents, ParentPath(path)) ||
            !DictPathUsable(pref_store_contents, ParentPath(hmac_path)) ||
            !DictPathUsable(pref_store_contents,
                            ParentPath(stored_hash_path)) ||
            !pref_store_contents.SetByDottedPath(path, fields.value->Clone())) {
          continue;
        }
        DictionaryHashStoreContents(pref_store_contents)
            .SetAtomicPrefAuthenticator(hash_path, *fields.encrypted_hash);
        transaction->StoreHmac(path,
                               pref_store_contents.FindByDottedPath(path));
        restored.emplace_back(key, RestoredRecord(fields.value->Clone(),
                                                  *fields.encrypted_hash));
        continue;
      }
      if (!DictPathUsable(pref_store_contents, path) ||
          !DictPathUsable(pref_store_contents, hmac_path) ||
          !DictPathUsable(pref_store_contents, stored_hash_path)) {
        continue;
      }
      base::DictValue* live = pref_store_contents.FindDictByDottedPath(path);
      if (live && live->contains(key)) {
        dropped.push_back(key);
        continue;
      }
      if (!live) {
        base::Value* created =
            pref_store_contents.SetByDottedPath(path, base::DictValue());
        if (!created || !created->is_dict()) {
          continue;
        }
        live = &created->GetDict();
      }
      live->Set(key, fields.value->Clone());
      DictionaryHashStoreContents(pref_store_contents)
          .SetSplitPrefAuthenticator(hash_path, key, *fields.encrypted_hash);
      restored.emplace_back(key, RestoredRecord(fields.value->Clone(),
                                                *fields.encrypted_hash));
    }
    if (split && !restored.empty()) {
      transaction->StoreSplitHmac(
          path, pref_store_contents.FindDictByDottedPath(path));
    }
    for (const std::string& key : dropped) {
      entries->Remove(key);
    }
    for (const std::string& key : demoted) {
      base::DictValue* record = entries->FindDict(key);
      record->Remove(kAwaitingStateKey);
      record->Remove(kAwaitingHmacKey);
    }
    for (auto& [key, record] : restored) {
      entries->Set(key, std::move(record));
    }
    if (entries->empty()) {
      awaiting_safe_storage_.Remove(path);
    }
    changed = changed || !dropped.empty() || !demoted.empty() ||
              !restored.empty();
  }
  return changed;
}

PrefHashFilter::SafeStorageVerdict PrefHashFilter::CheckWithSafeStorage(
    const std::string& path,
    const std::string* key,
    const base::Value& value,
    const std::string& encrypted_hash) const {
  std::optional<std::vector<uint8_t>> sealed =
      base::Base64Decode(encrypted_hash);
  if (!sealed ||
      !std::string_view(reinterpret_cast<const char*>(sealed->data()),
                        sealed->size())
           .starts_with(kKeychainKeyTag)) {
    return SafeStorageVerdict::kRejected;
  }
  os_crypt_async::Encryptor::DecryptFlags flags;
  std::optional<std::string> opened = encryptor_->DecryptData(*sealed, &flags);
  if (!opened) {
    return flags.temporarily_unavailable ? SafeStorageVerdict::kUnavailable
                                         : SafeStorageVerdict::kRejected;
  }
  if (OpensWithPublicFallbackKey(*sealed, *opened)) {
    return SafeStorageVerdict::kRejected;
  }
  return VerifiedBySafeStorage(path, key, value, encrypted_hash)
             ? SafeStorageVerdict::kVerified
             : SafeStorageVerdict::kRejected;
}

bool PrefHashFilter::VerifiedBySafeStorage(
    const std::string& path,
    const std::string* key,
    const base::Value& value,
    const std::string& encrypted_hash) const {
  base::DictValue storage;
  DictionaryHashStoreContents hashes(storage);
  const std::string hash_path = base::StrCat({path, kEncryptedHashSuffix});
  if (key) {
    hashes.SetSplitPrefAuthenticator(hash_path, *key, encrypted_hash);
  } else {
    hashes.SetAtomicPrefAuthenticator(hash_path, encrypted_hash);
  }
  std::unique_ptr<PrefHashStoreTransaction> transaction(
      pref_hash_store_->BeginTransaction(&hashes, encryptor_));
  if (!key) {
    return transaction->CheckValue(path, &value) ==
           ValueState::UNCHANGED_ENCRYPTED;
  }
  base::DictValue entry;
  entry.Set(*key, value.Clone());
  std::vector<std::string> invalid_keys;
  return transaction->CheckSplitValue(path, &entry, &invalid_keys) ==
         ValueState::UNCHANGED_ENCRYPTED;
}

void PrefHashFilter::VerifyAwaitingSafeStorage() {
  DCHECK_CALLED_ON_VALID_SEQUENCE(sequence_checker_);
  CHECK(encryptor_);
  if (awaiting_safe_storage_.empty() ||
      !encryptor_->IsDecryptionAvailable()) {
    return;
  }
  base::ListValue reset_list =
      pref_service_->GetList(user_prefs::kTrackedPreferencesReset).Clone();
  const size_t resets_before = reset_list.size();
  for (const auto& [path, preference] : tracked_paths_) {
    base::DictValue* entries = awaiting_safe_storage_.FindDict(path);
    if (!entries) {
      continue;
    }
    const bool split = preference->GetType() == TrackedPreferenceType::SPLIT;
    const PrefService::Preference* pref = pref_service_->FindPreference(path);
    std::optional<base::DictValue> live;
    if (split && pref && pref->GetValue()->is_dict()) {
      live = pref->GetValue()->GetDict().Clone();
    }
    bool live_changed = false;
    std::vector<std::string> settled;
    for (auto [key, entry] : *entries) {
      const AwaitingFields fields = FieldsOf(entry);
      const std::string reported_path =
          split ? base::StrCat({path, ".", key}) : path;
      const std::string* split_key = split ? &key : nullptr;
      if (InState(fields, kStateVerified)) {
        continue;
      }
      if (InState(fields, kStateRestored)) {
        if (!fields.value || !fields.encrypted_hash) {
          settled.push_back(key);
          continue;
        }
        const SafeStorageVerdict verdict = CheckWithSafeStorage(
            path, split_key, *fields.value, *fields.encrypted_hash);
        if (verdict == SafeStorageVerdict::kUnavailable) {
          continue;
        }
        settled.push_back(key);
        if (verdict == SafeStorageVerdict::kRejected) {
          const base::Value* current =
              split ? (live ? live->Find(key) : nullptr)
                    : (pref && pref->HasUserSetting() ? pref->GetValue()
                                                      : nullptr);
          if (!current || !SameRestoredEntry(*current, *fields.value)) {
            continue;
          }
          AppendOnce(reset_list, reported_path);
          if (split) {
            live->Remove(key);
            live_changed = true;
          } else {
            pref_service_->ClearPref(path);
          }
        }
        continue;
      }
      if (!fields.value || !fields.encrypted_hash) {
        settled.push_back(key);
        AppendOnce(reset_list, reported_path);
        continue;
      }
      const SafeStorageVerdict verdict = CheckWithSafeStorage(
          path, split_key, *fields.value, *fields.encrypted_hash);
      if (verdict == SafeStorageVerdict::kUnavailable) {
        continue;
      }
      if (verdict == SafeStorageVerdict::kRejected) {
        settled.push_back(key);
        AppendOnce(reset_list, reported_path);
        continue;
      }
      const std::string hmac =
          pref_hash_store_->ComputeHmac(reported_path, fields.value);
      entry.GetDict().Set(kAwaitingStateKey, kStateVerified);
      entry.GetDict().Set(kAwaitingHmacKey, hmac);
    }
    if (live_changed) {
      pref_service_->SetDict(path, std::move(*live));
    }
    for (const std::string& key : settled) {
      entries->Remove(key);
    }
    if (entries->empty()) {
      awaiting_safe_storage_.Remove(path);
    }
  }
  if (reset_list.size() != resets_before) {
    pref_service_->SetList(user_prefs::kTrackedPreferencesReset,
                           std::move(reset_list));
  }
}

// static
void PrefHashFilter::ClearFromExternalStore(
    HashStoreContents* external_validation_hash_store_contents,
    const base::DictValue* changed_paths_and_macs) {
  DCHECK(changed_paths_and_macs);
  DCHECK(!changed_paths_and_macs->empty());

  for (const auto [changed_path, _] : *changed_paths_and_macs) {
    external_validation_hash_store_contents->RemoveAuthenticator(changed_path);
  }
}

// static
void PrefHashFilter::FlushToExternalStore(
    std::unique_ptr<HashStoreContents> external_validation_hash_store_contents,
    std::unique_ptr<base::DictValue> changed_paths_and_macs,
    bool write_success) {
  DCHECK(changed_paths_and_macs);
  DCHECK(!changed_paths_and_macs->empty());
  DCHECK(external_validation_hash_store_contents);
  if (!write_success) {
    return;
  }

  for (const auto [changed_path, auth_data] : *changed_paths_and_macs) {
    if (auth_data.is_dict()) {
      const base::DictValue& split_values = auth_data.GetDict();
      for (const auto [split_path, split_authenticator_value] : split_values) {
        const std::string* split_authenticator =
            split_authenticator_value.GetIfString();
        bool is_string = !!split_authenticator;
        DCHECK(is_string);

        external_validation_hash_store_contents->SetSplitPrefAuthenticator(
            changed_path, split_path, *split_authenticator);
      }
    } else {
      DCHECK(auth_data.is_string());
      external_validation_hash_store_contents->SetAtomicPrefAuthenticator(
          changed_path, auth_data.GetString());
    }
  }
}

PrefFilter::OnWriteCallbackPair PrefHashFilter::GetOnWriteSynchronousCallbacks(
    base::DictValue& pref_store_contents) {
  DCHECK_CALLED_ON_VALID_SEQUENCE(sequence_checker_);
  if (changed_paths_.empty() || !external_validation_hash_store_pair_) {
    return std::make_pair(base::OnceClosure(),
                          base::OnceCallback<void(bool success)>());
  }

  auto changed_paths_macs = std::make_unique<base::DictValue>();

  for (const auto& [changed_path, changed_preference] : changed_paths_) {
    switch (changed_preference->GetType()) {
      case TrackedPreferenceType::ATOMIC: {
        const base::Value* new_value =
            pref_store_contents.FindByDottedPath(changed_path);
        changed_paths_macs->Set(
            changed_path,
            external_validation_hash_store_pair_->first->ComputeHmac(
                changed_path, new_value));
        break;
      }
      case TrackedPreferenceType::SPLIT: {
        const base::DictValue* dict =
            pref_store_contents.FindDictByDottedPath(changed_path);
        changed_paths_macs->Set(
            changed_path,
            external_validation_hash_store_pair_->first->ComputeSplitHmacs(
                changed_path, dict));
        break;
      }
    }
  }

  DCHECK(external_validation_hash_store_pair_->second->IsCopyable())
      << "External HashStoreContents must be copyable as it needs to be used "
         "off-thread";

  std::unique_ptr<HashStoreContents> hash_store_contents_copy =
      external_validation_hash_store_pair_->second->MakeCopy();

  // We can use raw pointers for the first callback instead of making more
  // copies as it will be executed in sequence before the second callback,
  // which owns the pointers.
  HashStoreContents* raw_contents = hash_store_contents_copy.get();
  base::DictValue* raw_changed_paths_macs = changed_paths_macs.get();

  return std::make_pair(
      base::BindOnce(&ClearFromExternalStore, base::Unretained(raw_contents),
                     base::Unretained(raw_changed_paths_macs)),
      base::BindOnce(&FlushToExternalStore, std::move(hash_store_contents_copy),
                     std::move(changed_paths_macs)));
}

void PrefHashFilter::SetOnDeferredRevalidationCompleteForTesting(
    base::OnceClosure callback) {
  DCHECK_CALLED_ON_VALID_SEQUENCE(sequence_checker_);
  on_deferred_revalidation_complete_for_testing_ = std::move(callback);
}

void PrefHashFilter::MaybeRecordTrackedPreferenceResetCount(
    const base::DictValue& pref_store_contents) {
  if (reset_metric_recorded_) {
    return;
  }
  const base::ListValue* reset_list =
      pref_store_contents.FindList(user_prefs::kTrackedPreferencesReset);
  UMA_HISTOGRAM_COUNTS_100("Settings.TrackedPreferenceResets.Count",
                           reset_list ? reset_list->size() : 0);
  reset_metric_recorded_ = true;
}

void PrefHashFilter::RecordPrefValueChanges() const {
  for (const auto& [path, preference] : changed_paths_) {
    UMA_HISTOGRAM_EXACT_LINEAR(
        user_prefs::tracked::kTrackedPrefHistogramNewValueSerialized,
        preference->GetReportingId(), reporting_ids_count_);
  }
}

// static
void PrefHashFilter::SetDeprecatedPrefsForTesting(
    const std::vector<const char*>& deprecated_prefs) {
  *GetDeprecatedPrefs() = deprecated_prefs;
}
