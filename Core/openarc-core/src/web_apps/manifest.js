// What a page offers for installing it as an app: the document's address, its link icons, its web app manifest's
// address and the manifest's fields, as JSON. Waits up to 5 s for the manifest.
(async () => {
  const links = Array.from(document.querySelectorAll('link[rel]'));
  const documentIcons = links.map((link) => ({
    href: link.href || null,
    rel: link.rel || null,
    sizes: link.sizes ? link.sizes.value : null,
    type: link.type || null
  }));
  const manifestLink = links.find((link) =>
    (link.rel || '').toLowerCase().split(/\s+/).includes('manifest'));
  const manifestURL = manifestLink && manifestLink.href
    ? manifestLink.href
    : null;
  let manifest = null;

  if (manifestURL) {
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 5000);
    try {
      const usesCredentials =
        (manifestLink.crossOrigin || '').toLowerCase() === 'use-credentials';
      const response = await fetch(manifestURL, {
        credentials: usesCredentials ? 'include' : 'same-origin',
        signal: controller.signal
      });
      if (response.ok) {
        const rawManifest = await response.json();
        if (rawManifest && typeof rawManifest === 'object' && !Array.isArray(rawManifest)) {
          manifest = {
            id: typeof rawManifest.id === 'string' ? rawManifest.id : null,
            name: typeof rawManifest.name === 'string' ? rawManifest.name : null,
            short_name: typeof rawManifest.short_name === 'string'
              ? rawManifest.short_name
              : null,
            description: typeof rawManifest.description === 'string'
              ? rawManifest.description
              : null,
            start_url: typeof rawManifest.start_url === 'string'
              ? rawManifest.start_url
              : null,
            scope: typeof rawManifest.scope === 'string' ? rawManifest.scope : null,
            display: typeof rawManifest.display === 'string'
              ? rawManifest.display
              : null,
            display_override: Array.isArray(rawManifest.display_override)
              ? rawManifest.display_override.filter((value) => typeof value === 'string')
              : null,
            theme_color: typeof rawManifest.theme_color === 'string'
              ? rawManifest.theme_color
              : null,
            background_color: typeof rawManifest.background_color === 'string'
              ? rawManifest.background_color
              : null,
            icons: Array.isArray(rawManifest.icons)
              ? rawManifest.icons.filter((icon) => icon && typeof icon === 'object')
                  .map((icon) => ({
                    src: typeof icon.src === 'string' ? icon.src : null,
                    type: typeof icon.type === 'string' ? icon.type : null,
                    sizes: typeof icon.sizes === 'string' ? icon.sizes : null,
                    purpose: typeof icon.purpose === 'string' ? icon.purpose : null
                  }))
              : null
          };
        }
      }
    } catch (_) {
      manifest = null;
    } finally {
      clearTimeout(timeout);
    }
  }

  return JSON.stringify({
    documentURL: document.URL,
    documentIcons,
    manifestURL,
    manifest
  });
})()
