//! What opens another Chromium browser's saved passwords and cookies on this system, for the import
//! (`ui::settings::import`): the keychain item's secret on macOS, DPAPI's answer for the key in `Local State` on
//! Windows, and the secret the browser keeps in the Secret Service or KWallet on Linux. The core opens the values
//! (`openarc_core::import::sealed`).

use openarc_core::import::{CoreImportSource, sealed::ChromiumKeys};

/// The keys for `source`'s profiles in `directories` (one browser seals every profile alike); `None` when there is
/// nothing to open them with. macOS and Linux may ask the person first: the keychain, or the keyring to unlock.
pub async fn chromium_keys(source: CoreImportSource, directories: &[String]) -> Option<ChromiumKeys> {
    #[cfg(target_os = "macos")]
    {
        let _ = directories;
        let service = source.keychain_service()?;
        let password = openarc_native::settings::keychain_data(service, "")?;
        Some(ChromiumKeys::Mac(openarc_core::import::import_chromium_key(password)))
    }
    #[cfg(windows)]
    {
        let _ = source;
        let key = directories.iter().find_map(|directory| {
            openarc_core::import::sealed::windows_key_blob(std::path::Path::new(directory))
                .and_then(|blob| openarc_native::settings::dpapi_unprotect(&blob))
        });
        if key.is_none() {
            log::warn!("cannot open the browser's key in Local State");
        }
        Some(ChromiumKeys::Windows { key, unprotect: std::sync::Arc::new(openarc_native::settings::dpapi_unprotect) })
    }
    #[cfg(target_os = "linux")]
    {
        let _ = directories;
        let entries = source.linux_keyring_entries();
        let mut secrets = secret_service_secrets(&entries).await;
        if secrets.is_empty() {
            secrets = kwallet_secrets(&entries).await;
        }
        Some(ChromiumKeys::Linux { v11: openarc_core::import::sealed::linux_keys(&secrets) })
    }
}

/// Linux: the secrets of the Secret Service's items for these entries, in the entries' order: an item with the
/// entry's label, or one Chromium's own schema keeps for the entry's application. Asked over D-Bus: in a Flatpak
/// `oo7::Keyring` is a file of the app's own, which holds no other browser's secret.
#[cfg(target_os = "linux")]
async fn secret_service_secrets(entries: &[openarc_core::import::sealed::LinuxKeyringEntry]) -> Vec<Vec<u8>> {
    let found = async {
        let service = oo7::dbus::Service::new().await?;
        let keyring = service.default_collection().await?;
        // A locked keyring asks the person to unlock it, as the browser itself would.
        if let Err(error) = keyring.unlock(None).await {
            log::warn!("the keyring stays locked: {error:#}");
        }
        let mut labelled = Vec::new();
        for item in keyring.items().await? {
            let (Ok(label), Ok(attributes)) = (item.label().await, item.attributes().await) else { continue };
            labelled.push((label, attributes, item));
        }
        let mut secrets = Vec::new();
        for entry in entries {
            for (label, attributes, item) in &labelled {
                let chromium_schema = attributes
                    .get("xdg:schema")
                    .is_some_and(|schema| schema.starts_with("chrome_libsecret_os_crypt_password"));
                let matches = *label == entry.label
                    || (chromium_schema && attributes.get("application") == Some(&entry.application));
                if matches && let Ok(secret) = item.secret().await {
                    let secret = secret.as_bytes().to_vec();
                    if !secrets.contains(&secret) {
                        secrets.push(secret);
                    }
                }
            }
        }
        anyhow::Ok(secrets)
    };
    found.await.unwrap_or_else(|error| {
        log::warn!("cannot read the browser's secret from the Secret Service: {error:#}");
        Vec::new()
    })
}

/// Linux: the secrets KWallet keeps for these entries in the network wallet, which Chromium uses on KDE: each
/// entry's label is the key in its folder. KWallet may ask the person to open the wallet.
#[cfg(target_os = "linux")]
async fn kwallet_secrets(entries: &[openarc_core::import::sealed::LinuxKeyringEntry]) -> Vec<Vec<u8>> {
    const APP: &str = "OpenArc";
    const INTERFACE: &str = "org.kde.KWallet";
    let found = async {
        let connection = zbus::Connection::session().await?;
        for (service, path) in
            [("org.kde.kwalletd6", "/modules/kwalletd6"), ("org.kde.kwalletd5", "/modules/kwalletd5")]
        {
            let destination = Some(service);
            let Ok(reply) = connection.call_method(destination, path, Some(INTERFACE), "networkWallet", &()).await
            else {
                continue;
            };
            let wallet: String = reply.body().deserialize()?;
            let reply = connection
                .call_method(destination, path, Some(INTERFACE), "open", &(wallet.as_str(), 0i64, APP))
                .await?;
            let handle: i32 = reply.body().deserialize()?;
            if handle < 0 {
                continue;
            }
            let mut secrets = Vec::new();
            for entry in entries {
                let body = (handle, entry.kwallet_folder.as_str(), entry.label.as_str(), APP);
                let reply = connection.call_method(destination, path, Some(INTERFACE), "readPassword", &body).await;
                if let Ok(reply) = reply
                    && let Ok(secret) = reply.body().deserialize::<String>()
                    && !secret.is_empty()
                    && !secrets.contains(&secret.as_bytes().to_vec())
                {
                    secrets.push(secret.into_bytes());
                }
            }
            let _ = connection.call_method(destination, path, Some(INTERFACE), "close", &(handle, false, APP)).await;
            return anyhow::Ok(secrets);
        }
        anyhow::Ok(Vec::new())
    };
    found.await.unwrap_or_else(|error| {
        log::warn!("cannot read the browser's secret from KWallet: {error:#}");
        Vec::new()
    })
}
