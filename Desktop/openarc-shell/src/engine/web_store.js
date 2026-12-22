(() => {
  if (window.__openArcWebStore) return;
  window.__openArcWebStore = true;

  // Only the store's controls. Extension names, descriptions and reviews are user content.
  const controls = 'button,[role="button"],iframe[name="callout"][role="presentation"]';
  function update(el) {
    if (el.tagName === 'IFRAME') {
      // The store also creates a floating browser-download promotion.
      const wrapper = el.parentElement;
      if (wrapper?.childElementCount === 1 && wrapper.style.position === 'absolute')
        wrapper.style.setProperty('display', 'none', 'important');
      return;
    }
    const name = el.getAttribute('jsname');
    const label = el.textContent.trim();
    if ((name === 'oGfC5c' && label.includes('Chrome')) ||
        /^(Switch to Chrome|Install Chrome|Установить Chrome|Перейти на Chrome)$/.test(label)) {
      let banner = el;
      while (banner.parentElement?.tagName === 'DIV' &&
             banner.parentElement.querySelectorAll('button,a,[role="button"]').length === 1 &&
             banner.parentElement.textContent.length < 300) banner = banner.parentElement;
      banner.style.setProperty('display', 'none', 'important');
      return;
    }
    if (name !== 'ajZLRd' && name !== 'wQO0od' && !/^(Add to Chrome|Remove from Chrome|Удалить из Chrome|Добавить в Chrome)$/.test(label)) return;
    function brand(text) {
      return text.replace('Add to Chrome', 'Add to OpenArc')
                 .replace('Remove from Chrome', 'Remove from OpenArc')
                 .replace(/\bChrome\b/g, 'OpenArc')
                 .replace(/^(\s*)Установить(\s*)$/, '$1Установить в OpenArc$2');
    }
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    for (let node; (node = walker.nextNode()); ) {
      const value = brand(node.data);
      if (value !== node.data) node.data = value;
    }
    for (const attr of ['aria-label', 'title']) {
      const text = el.getAttribute(attr);
      if (text && text !== brand(text)) el.setAttribute(attr, brand(text));
    }
  }
  function scan(node) {
    const el = node.nodeType === 1 ? node : node.parentElement;
    const control = el?.closest(controls);
    if (control) update(control);
    else node.querySelectorAll?.(controls).forEach(update);
  }
  new MutationObserver(records => {
    for (const record of records) {
      if (record.type === 'childList') record.addedNodes.forEach(scan);
      else scan(record.target);
    }
  }).observe(document, {subtree: true, childList: true, characterData: true, attributeFilter: ['aria-label', 'title', 'jsname']});
  scan(document);
})();
