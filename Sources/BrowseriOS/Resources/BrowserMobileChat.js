// Runs only in the app's isolated content world. No model-provided node is
// inserted directly. Even a complete HTML document is treated as inert input.
(() => {
  const tags = new Set('p br div span strong b i em s del u small sub sup blockquote hr h1 h2 h3 h4 h5 h6 ul ol li table thead tbody tfoot tr th td caption pre code a mark details summary section article header footer figure figcaption dl dt dd'.split(' '));
  const previewStyles = 'color background-color font-size font-style font-weight text-align border border-radius padding margin width max-width height display gap flex flex-direction justify-content align-items grid-template-columns'.split(' ');
  function element(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text) node.textContent = text;
    return node;
  }
  function fragment(html, preview = false) {
    const template = element('template');
    template.innerHTML = html;
    const out = document.createDocumentFragment();
    function append(parent, node) {
      if (node.nodeType === Node.TEXT_NODE) return parent.append(node.data);
      if (!tags.has(node.localName) || node.namespaceURI !== 'http://www.w3.org/1999/xhtml') return;
      const clean = element(node.localName);
      if (node.localName === 'a' && /^https?:\/\//i.test(node.getAttribute('href'))) clean.href = node.href;
      if (node.localName === 'code') clean.dataset.language = (node.dataset.language || '').slice(0, 30);
      if (preview) {
        for (const key of previewStyles) clean.style.setProperty(key, node.style.getPropertyValue(key));
        clean.style.maxWidth = '100%';
        clean.style.boxSizing = 'border-box';
      }
      for (const child of node.childNodes) append(clean, child);
      parent.append(clean);
    }
    for (const child of template.content.childNodes) append(out, child);
    return out;
  }

  const paths = {
    copy: '<rect x="8" y="8" width="12" height="13" rx="3"/><path d="M5 16a3 3 0 0 1-2-3V6a3 3 0 0 1 3-3h7a3 3 0 0 1 3 2"/>',
    retry: '<path d="M4 10a8 8 0 1 1 1.5 7M4 4v6h6"/>',
    done: '<path d="m4 12 5 5L20 6"/>'
  };
  const icon = name => '<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.8">' + paths[name] + '</svg>';
  function action(name, label, value) {
    const button = element('button');
    button.setAttribute('aria-label', label);
    button.innerHTML = icon(name);
    button.onclick = () => {
      window.webkit.messageHandlers.chatAction.postMessage({name, value});
      if (name === 'copy') {
        button.innerHTML = icon('done');
        setTimeout(() => { button.innerHTML = icon('copy'); }, 1400);
      }
    };
    return button;
  }
  function decorate(article, labels, complete) {
    for (const table of article.querySelectorAll('table')) {
      const box = element('div', 'table');
      table.replaceWith(box);
      box.append(table);
    }
    for (const pre of article.querySelectorAll('pre')) {
      const code = pre.querySelector('code');
      const language = (code?.dataset.language || '').toLowerCase();
      const text = pre.textContent;
      const box = element('div', 'code');
      const bar = element('header');
      const preview = language === 'html-preview';
      bar.append(element('span', '', preview ? 'HTML' : language || labels.code));
      pre.replaceWith(box);
      box.append(bar, pre);
      if (complete && (preview || language === 'html')) {
        const pane = element('div', 'preview');
        pane.append(fragment(text, true));
        if (pane.childElementCount || pane.textContent.trim()) {
          const toggle = element('button');
          const show = visible => {
            pane.hidden = !visible;
            pre.hidden = visible;
            toggle.textContent = visible ? labels.code : labels.preview;
          };
          toggle.onclick = () => show(pane.hidden);
          show(preview);
          bar.append(toggle);
          box.append(pane);
        }
      }
      bar.append(action('copy', labels.copy, text));
    }
  }
  let previousHeight = innerHeight;
  window.addEventListener('resize', () => {
    if (scrollY + previousHeight >= document.documentElement.scrollHeight - 44) {
      scrollTo(0, document.documentElement.scrollHeight);
    }
    previousHeight = innerHeight;
  });
  window.renderTurn = (turn, labels) => {
    let section = document.getElementById('turn-' + turn.id);
    const follow = !section || window.scrollY + window.innerHeight >= document.documentElement.scrollHeight - 44;
    if (!section) {
      document.querySelector('.retry')?.remove();
      section = element('section');
      section.id = 'turn-' + turn.id;
      const question = element('div', 'question', turn.prompt);
      question.dir = 'auto';
      section.append(question, element('article'), element('div', 'note'), element('div', 'actions'));
      document.body.append(section);
    }
    const [question, article, note, actions] = section.children;
    article.dir = 'auto';
    article.classList.toggle('waiting', !turn.complete && !turn.html);
    article.replaceChildren(fragment(turn.html));
    decorate(article, labels, turn.complete);
    note.textContent = turn.note;
    note.hidden = !turn.note;
    actions.replaceChildren();
    if (turn.complete) {
      if (turn.html) actions.append(action('copy', labels.copy, turn.text));
      const retry = action('retry', labels.retry, turn.id);
      retry.className = 'retry';
      if (turn.note) retry.append(labels.retry);
      actions.append(retry);
    }
    // Follow the prompt into view. Leave the opening paragraph on screen
    // when a long response grows beyond the viewport.
    if (follow) window.scrollTo(0, Math.max(scrollY, question.offsetTop - 16));
  };
})();
