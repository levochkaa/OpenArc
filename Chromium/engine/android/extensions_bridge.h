// A profile's extensions for the app's own screens (ExtensionsBridge.java).
#ifndef OPENARC_EXTENSIONS_BRIDGE_H_
#define OPENARC_EXTENSIONS_BRIDGE_H_

#include "base/android/scoped_java_ref.h"
#include "base/scoped_observation.h"
#include "extensions/browser/extension_registry.h"
#include "extensions/browser/extension_registry_observer.h"

namespace openarc {

// Tells the app that something about the installed extensions changed. Lives until the profile's registry goes.
class ExtensionsObserver : public extensions::ExtensionRegistryObserver {
 public:
  ExtensionsObserver(const base::android::JavaRef<jobject>& bridge, extensions::ExtensionRegistry* registry);
  ExtensionsObserver(const ExtensionsObserver&) = delete;
  ExtensionsObserver& operator=(const ExtensionsObserver&) = delete;
  ~ExtensionsObserver() override;

  // extensions::ExtensionRegistryObserver:
  void OnExtensionLoaded(content::BrowserContext* context, const extensions::Extension* extension) override;
  void OnExtensionUnloaded(content::BrowserContext* context,
                           const extensions::Extension* extension,
                           extensions::UnloadedExtensionReason reason) override;
  void OnExtensionInstalled(content::BrowserContext* context,
                            const extensions::Extension* extension,
                            bool is_update) override;
  void OnExtensionUninstalled(content::BrowserContext* context,
                              const extensions::Extension* extension,
                              extensions::UninstallReason reason) override;
  void OnShutdown(extensions::ExtensionRegistry* registry) override;

 private:
  void NotifyChanged();

  base::android::ScopedJavaGlobalRef<jobject> bridge_;
  base::ScopedObservation<extensions::ExtensionRegistry, extensions::ExtensionRegistryObserver> observation_{this};
};

}  // namespace openarc

#endif  // OPENARC_EXTENSIONS_BRIDGE_H_
