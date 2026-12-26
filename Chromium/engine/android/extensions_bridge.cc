#include "openarc/extensions_bridge.h"

#include <memory>
#include <optional>
#include <set>
#include <string>
#include <utility>

#include "base/android/callback_android.h"
#include "base/android/jni_string.h"
#include "base/files/file_path.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/json/json_writer.h"
#include "base/strings/utf_string_conversions.h"
#include "base/values.h"
#include "chrome/browser/extensions/extension_install_prompt.h"
#include "chrome/browser/extensions/extension_util.h"
#include "chrome/browser/extensions/updater/extension_updater.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/common/pref_names.h"
#include "components/prefs/pref_service.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/browser/web_contents.h"
#include "extensions/browser/crx_installer.h"
#include "extensions/browser/disable_reason.h"
#include "extensions/browser/extension_file_task_runner.h"
#include "extensions/browser/extension_install_prompt_client.h"
#include "extensions/browser/extension_registrar.h"
#include "extensions/browser/extension_system.h"
#include "extensions/browser/extension_util.h"
#include "extensions/browser/install/crx_install_error.h"
#include "extensions/browser/install_prompt_data.h"
#include "extensions/browser/permissions/scripting_permissions_modifier.h"
#include "extensions/browser/permissions_manager.h"
#include "extensions/browser/uninstall_reason.h"
#include "extensions/browser/unpacked_installer.h"
#include "extensions/browser/user_script_manager.h"
#include "extensions/common/extension.h"
#include "extensions/common/file_util.h"
#include "extensions/common/icons/extension_icon_set.h"
#include "extensions/common/manifest.h"
#include "extensions/common/manifest_handlers/description_info.h"
#include "extensions/common/manifest_handlers/icons_handler.h"
#include "extensions/common/manifest_handlers/options_page_info.h"
#include "extensions/common/mojom/manifest.mojom-shared.h"
#include "extensions/common/permissions/permission_message.h"
#include "extensions/common/permissions/permission_set.h"
#include "extensions/common/permissions/permissions_data.h"
#include "extensions/common/url_pattern.h"
#include "ui/gfx/geometry/size.h"
#include "url/gurl.h"

// Must come after all headers that specialize FromJniType() / ToJniType().
#include "openarc/jni_headers/ExtensionsBridge_jni.h"

namespace openarc {

namespace {

using extensions::Extension;
using extensions::ExtensionRegistry;

// The largest a list shows an icon, in pixels.
constexpr int kIconSize = 128;

// The extensions a person installed; Chrome's own are none of their business.
const Extension* FindExtension(Profile* profile, const std::string& id) {
  const Extension* extension = ExtensionRegistry::Get(profile)->GetInstalledExtension(id);
  return extension && !extensions::Manifest::IsComponentLocation(extension->location()) ? extension : nullptr;
}

std::string IconPath(const Extension& extension) {
  auto icon = extensions::IconsInfo::GetIconResource(&extension, kIconSize, ExtensionIconSet::Match::kBigger);
  if (icon.empty()) {
    icon = extensions::IconsInfo::GetIconResource(&extension, kIconSize, ExtensionIconSet::Match::kSmaller);
  }
  return icon.empty() ? std::string() : extension.path().Append(icon.relative_path()).AsUTF8Unsafe();
}

// The sites a person let the extension run on, when they keep it from the others.
base::ListValue AllowedSites(const Extension& extension, const extensions::PermissionsManager& manager) {
  base::ListValue sites;
  std::set<std::string> hosts;
  for (const URLPattern& pattern : manager.GetRuntimePermissionsFromPrefs(extension)->explicit_hosts()) {
    if (!pattern.host().empty() && hosts.insert(std::string(pattern.host())).second) {
      sites.Append(pattern.host());
    }
  }
  return sites;
}

base::DictValue Describe(const Extension& extension, Profile* profile) {
  base::ListValue permissions;
  for (const auto& message : extension.permissions_data()->GetPermissionMessages()) {
    permissions.Append(message.message());
  }
  auto item = base::DictValue()
                  .Set("id", extension.id())
                  .Set("name", extension.name())
                  .Set("version", extension.VersionString())
                  .Set("description", extensions::DescriptionInfo::GetDescription(extension))
                  .Set("enabled", ExtensionRegistry::Get(profile)->enabled_extensions().Contains(extension.id()))
                  .Set("private", extensions::util::IsIncognitoEnabled(extension.id(), profile))
                  .Set("permissions", std::move(permissions));
  if (std::string icon = IconPath(extension); !icon.empty()) {
    item.Set("icon", std::move(icon));
  }
  if (const GURL& options = extensions::OptionsPageInfo::GetOptionsPage(&extension); options.is_valid()) {
    item.Set("options", options.spec());
  }
  if (extensions::Manifest::IsUnpackedLocation(extension.location())) {
    item.Set("folder", extension.path().AsUTF8Unsafe());
  }
  if (const auto* manager = extensions::PermissionsManager::Get(profile); manager->CanAffectExtension(extension)) {
    item.Set("limited", manager->HasWithheldHostPermissions(extension));
    item.Set("sites", AllowedSites(extension, *manager));
  }
  if (extensions::UserScriptManager::IsUserScriptsAPIPermissionAvailable(extension)) {
    item.Set("userScripts",
             extensions::ExtensionSystem::Get(profile)->user_script_manager()->AreUserScriptsAllowed(extension));
  }
  return item;
}

}  // namespace

ExtensionsObserver::ExtensionsObserver(const base::android::JavaRef<jobject>& bridge, ExtensionRegistry* registry)
    : bridge_(bridge) {
  observation_.Observe(registry);
}

ExtensionsObserver::~ExtensionsObserver() = default;

void ExtensionsObserver::OnExtensionLoaded(content::BrowserContext* context, const Extension* extension) {
  NotifyChanged();
}

void ExtensionsObserver::OnExtensionUnloaded(content::BrowserContext* context,
                                             const Extension* extension,
                                             extensions::UnloadedExtensionReason reason) {
  NotifyChanged();
}

void ExtensionsObserver::OnExtensionInstalled(content::BrowserContext* context,
                                              const Extension* extension,
                                              bool is_update) {
  NotifyChanged();
}

void ExtensionsObserver::OnExtensionUninstalled(content::BrowserContext* context,
                                                const Extension* extension,
                                                extensions::UninstallReason reason) {
  NotifyChanged();
}

void ExtensionsObserver::OnShutdown(ExtensionRegistry* registry) {
  delete this;
}

void ExtensionsObserver::NotifyChanged() {
  Java_ExtensionsBridge_onChanged(base::android::AttachCurrentThread(), bridge_);
}

static void JNI_ExtensionsBridge_Observe(JNIEnv* env,
                                         const base::android::JavaRef<jobject>& bridge,
                                         Profile* profile) {
  // Deletes itself with the registry.
  new ExtensionsObserver(bridge, ExtensionRegistry::Get(profile));
}

static std::string JNI_ExtensionsBridge_List(JNIEnv* env, Profile* profile) {
  base::ListValue list;
  const auto installed = ExtensionRegistry::Get(profile)->GenerateInstalledExtensionsSet(
      ExtensionRegistry::ENABLED | ExtensionRegistry::DISABLED | ExtensionRegistry::TERMINATED);
  for (const auto& extension : installed) {
    if (FindExtension(profile, extension->id())) {
      list.Append(Describe(*extension, profile));
    }
  }
  return base::WriteJson(list).value_or("[]");
}

static void JNI_ExtensionsBridge_LimitPopup(JNIEnv* env, content::WebContents* popup, jint height) {
  // Chrome's own limits, in extension_action_popup_contents.cc, with another height.
  if (content::RenderWidgetHostView* view = popup->GetRenderWidgetHostView()) {
    view->EnableAutoResize(gfx::Size(25, 25), gfx::Size(800, height));
  }
}

static void JNI_ExtensionsBridge_SetEnabled(JNIEnv* env, Profile* profile, const std::string& id, bool enabled) {
  if (!FindExtension(profile, id)) {
    return;
  }
  auto* registrar = extensions::ExtensionRegistrar::Get(profile);
  if (enabled) {
    registrar->EnableExtension(id);
  } else {
    registrar->DisableExtension(id, {extensions::disable_reason::DISABLE_USER_ACTION});
  }
}

static void JNI_ExtensionsBridge_SetAllowedInPrivate(JNIEnv* env,
                                                     Profile* profile,
                                                     const std::string& id,
                                                     bool allowed) {
  if (FindExtension(profile, id)) {
    extensions::util::SetIsIncognitoEnabled(id, profile, allowed);
  }
}

static void JNI_ExtensionsBridge_SetUserScriptsAllowed(JNIEnv* env,
                                                       Profile* profile,
                                                       const std::string& id,
                                                       bool allowed) {
  if (FindExtension(profile, id)) {
    extensions::ExtensionSystem::Get(profile)->user_script_manager()->SetUserScriptPrefEnabled(id, allowed);
  }
}

static void JNI_ExtensionsBridge_SetLimited(JNIEnv* env, Profile* profile, const std::string& id, bool limited) {
  const Extension* extension = FindExtension(profile, id);
  if (extension && extensions::PermissionsManager::Get(profile)->CanAffectExtension(*extension)) {
    extensions::ScriptingPermissionsModifier(profile, extension).SetWithholdHostPermissions(limited);
  }
}

static void JNI_ExtensionsBridge_SetSiteAllowed(JNIEnv* env,
                                                Profile* profile,
                                                const std::string& id,
                                                const std::string& host,
                                                bool allowed) {
  const Extension* extension = FindExtension(profile, id);
  if (!extension || !extensions::PermissionsManager::Get(profile)->CanAffectExtension(*extension)) {
    return;
  }
  // The site and what is under it.
  URLPattern pattern(Extension::kValidHostPermissionSchemes);
  if (pattern.Parse("*://*." + host + "/*") != URLPattern::ParseResult::kSuccess) {
    return;
  }
  extensions::ScriptingPermissionsModifier modifier(profile, extension);
  if (allowed) {
    modifier.GrantHostPermission(pattern, base::DoNothing());
  } else {
    modifier.RemoveHostPermissions(pattern, base::DoNothing());
  }
}

static void JNI_ExtensionsBridge_Uninstall(JNIEnv* env, Profile* profile, const std::string& id) {
  if (FindExtension(profile, id)) {
    std::u16string error;
    extensions::ExtensionRegistrar::Get(profile)->UninstallExtension(
        id, extensions::UNINSTALL_REASON_USER_INITIATED, &error);
  }
}

static void JNI_ExtensionsBridge_CheckForUpdates(JNIEnv* env,
                                                 Profile* profile,
                                                 const base::android::JavaRef<jobject>& on_done) {
  base::android::ScopedJavaGlobalRef<jobject> callback(on_done);
  extensions::ExtensionUpdater::CheckParams params;
  params.install_immediately = true;
  params.fetch_priority = extensions::DownloadFetchPriority::kForeground;
  params.callback = base::BindOnce(
      [](const base::android::ScopedJavaGlobalRef<jobject>& callback) {
        base::android::RunOptionalStringCallbackAndroid(callback, std::nullopt);
      },
      std::move(callback));
  extensions::ExtensionUpdater::Get(profile)->CheckNow(std::move(params));
}

namespace {

struct Unpacked {
  scoped_refptr<Extension> extension;
  std::u16string error;
};

Unpacked ReadUnpacked(const base::FilePath& folder) {
  Unpacked read;
  read.extension = extensions::file_util::LoadExtension(
      folder, extensions::mojom::ManifestLocation::kUnpacked,
      Extension::FOLLOW_SYMLINKS_ANYWHERE | Extension::REQUIRE_MODERN_MANIFEST_VERSION, &read.error);
  return read;
}

void AddUnpacked(Profile* profile,
                 const base::FilePath& folder,
                 base::android::ScopedJavaGlobalRef<jobject> callback) {
  // Chrome runs unpacked extensions only for developers.
  profile->GetPrefs()->SetBoolean(prefs::kExtensionsUIDeveloperMode, true);
  auto installer = extensions::UnpackedInstaller::Create(profile);
  installer->set_be_noisy_on_failure(false);
  installer->set_completion_callback(base::BindOnce(
      [](const base::android::ScopedJavaGlobalRef<jobject>& callback, const Extension* extension,
         const base::FilePath&, const std::u16string& error) {
        base::android::RunOptionalStringCallbackAndroid(
            callback, extension ? std::nullopt : std::make_optional(base::UTF16ToUTF8(error)));
      },
      std::move(callback)));
  installer->Load(folder);
}

// An empty reason says that the person answered no.
void AskAboutUnpacked(base::WeakPtr<Profile> profile,
                      base::WeakPtr<content::WebContents> web_contents,
                      const base::FilePath& folder,
                      base::android::ScopedJavaGlobalRef<jobject> callback,
                      Unpacked read) {
  if (!read.extension || !profile || !web_contents) {
    base::android::RunOptionalStringCallbackAndroid(callback, base::UTF16ToUTF8(read.error));
    return;
  }
  auto prompt = std::make_unique<ExtensionInstallPrompt>(
      web_contents.get(),
      std::make_unique<extensions::InstallPromptData>(extensions::InstallPromptData::INSTALL_PROMPT));
  ExtensionInstallPrompt* asking = prompt.get();
  asking->ShowInstallDialog(
      base::BindOnce(
          [](std::unique_ptr<ExtensionInstallPrompt>, base::WeakPtr<Profile> profile, const base::FilePath& folder,
             base::android::ScopedJavaGlobalRef<jobject> callback,
             extensions::ExtensionInstallPromptClient::DoneCallbackPayload payload) {
            using Result = extensions::ExtensionInstallPromptClient::Result;
            const bool is_allowed = payload.result == Result::ACCEPTED ||
                                    payload.result == Result::ACCEPTED_WITH_WITHHELD_PERMISSIONS;
            if (!is_allowed || !profile) {
              base::android::RunOptionalStringCallbackAndroid(callback, std::string());
              return;
            }
            AddUnpacked(profile.get(), folder, std::move(callback));
          },
          std::move(prompt), profile, folder, std::move(callback)),
      read.extension.get(), nullptr);
}

}  // namespace

static void JNI_ExtensionsBridge_Install(JNIEnv* env,
                                         Profile* profile,
                                         content::WebContents* web_contents,
                                         const std::string& path,
                                         const base::android::JavaRef<jobject>& on_done) {
  base::android::ScopedJavaGlobalRef<jobject> callback(on_done);
  const base::FilePath file(path);
  if (file.MatchesExtension(".crx")) {
    auto installer = extensions::CrxInstaller::Create(profile, std::make_unique<ExtensionInstallPrompt>(
        web_contents, std::make_unique<extensions::InstallPromptData>(extensions::InstallPromptData::UNSET_PROMPT_TYPE)));
    installer->set_error_on_unsupported_requirements(true);
    installer->set_off_store_install_allow_reason(
        extensions::CrxInstaller::OffStoreInstallAllowedFromSettingsPage);
    installer->AddInstallerCallback(base::BindOnce(
        [](const base::android::ScopedJavaGlobalRef<jobject>& callback,
           const std::optional<extensions::CrxInstallError>& error) {
          base::android::RunOptionalStringCallbackAndroid(
              callback, error ? std::make_optional(base::UTF16ToUTF8(error->message())) : std::nullopt);
        },
        std::move(callback)));
    installer->InstallCrx(file);
    return;
  }
  // Chrome adds an unpacked extension without a word, for its developer. This one came in an archive.
  extensions::GetExtensionFileTaskRunner()->PostTaskAndReplyWithResult(
      FROM_HERE, base::BindOnce(&ReadUnpacked, file),
      base::BindOnce(&AskAboutUnpacked, profile->GetWeakPtr(), web_contents->GetWeakPtr(), file, std::move(callback)));
}

}  // namespace openarc

DEFINE_JNI(ExtensionsBridge)
