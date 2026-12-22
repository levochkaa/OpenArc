(() => {
  const logo = '__ICON__';
  const version = __VERSION__;
  const settings = location.host === 'settings';
  const brand = text => text.replace(/Chromium|Google Chrome/g, 'OpenArc');
  const title = () => {
    if (settings && location.pathname === '/help' && brand(document.title) !== document.title)
      document.title = brand(document.title);
  };
  function update(el) {
    if (el.matches('img#product-logo, img#productLogo') && el.src !== logo) {
      const size = el.getBoundingClientRect();
      // The About page normally gets its intrinsic size from the engine's 1x/2x logo.
      if (el.id === 'productLogo') {
        el.style.width = el.style.height = '40px';
      } else if (size.width && size.height) {
        el.style.width = size.width + 'px';
        el.style.height = size.height + 'px';
      }
      el.style.objectFit = 'contain';
      if (el.parentElement?.tagName === 'PICTURE')
        el.parentElement.querySelectorAll('source').forEach(source => source.remove());
      el.removeAttribute('srcset');
      el.src = logo;
      el.alt = 'OpenArc';
    }
    if (!settings) return;
    if (el.matches('#about-menu .menu-label, .product-title, #footerProductTitle')) {
      const name = el.matches('#about-menu .menu-label') ? brand(el.textContent) : ('OpenArc ' + version).trim();
      if (name !== el.textContent) el.textContent = name;
    }
    if (el.matches('settings-section[page-title]')) {
      const text = el.getAttribute('page-title');
      if (brand(text) !== text) el.setAttribute('page-title', brand(text));
    }
    // Keep the engine's own version, help destination, licence and credits intact.
    if (el.matches('#updateStatusMessage ~ .secondary:not(a)') && !el.textContent.includes('Chromium'))
      el.prepend('Chromium · ');
  }
  // Settings lazy-loads sections into nested shadow roots. Observe each root
  // once instead of walking every element twice a second for the life of a tab.
  const seen = new WeakSet();
  const observer = new MutationObserver(records => {
    for (const record of records) {
      for (const node of record.addedNodes) {
        if (node.nodeType === 1) visit(node);
        else if (node.parentElement) update(node.parentElement);
      }
    }
    title();
  });
  function watch(root) {
    if (!root || seen.has(root)) return;
    seen.add(root);
    observer.observe(root, {childList: true, subtree: true});
    root.querySelectorAll('*').forEach(inspect);
  }
  function inspect(el) {
    update(el);
    if (el.shadowRoot) watch(el.shadowRoot);
    else if (el.localName.startsWith('settings-') && !customElements.get(el.localName))
      customElements.whenDefined(el.localName).then(() => watch(el.shadowRoot));
  }
  function visit(el) {
    inspect(el);
    el.querySelectorAll('*').forEach(inspect);
  }
  watch(document);
  title();
})();
