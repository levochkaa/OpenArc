// Run with node --test script/test_chrome_product.cjs after npm ci in Website.
const test = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { JSDOM } = require('../Website/node_modules/jsdom');
const source = name => readFileSync(__dirname + '/../Desktop/openarc-shell/src/engine/' + name + '.js', 'utf8');
const tick = () => new Promise(resolve => setImmediate(resolve));

test('store preserves content and live handlers when an install turns into removal', async () => {
  const { window } = new JSDOM(`
    <main><h1>Add to Chrome</h1>
      <div><span>Перейдите на Chrome</span><div><button jsname="oGfC5c">Установить Chrome</button></div></div>
      <button jsname="wQO0od"><span>Установить</span></button>
      <button title="Add to Chrome">Add to Chrome</button>
      <button>Установить</button>
    </main>`, { runScripts: 'outside-only' });
  const doc = window.document;
  const [ad, install, english, other] = doc.querySelectorAll('button');
  const span = install.firstChild;
  install.onclick = () => { span.firstChild.data = 'Удалить из Chrome'; };
  window.eval(source('web_store'));
  assert.equal(ad.parentElement.parentElement.style.display, 'none');
  assert.equal(install.textContent, 'Установить в OpenArc');
  assert.equal(english.title, 'Add to OpenArc');
  assert.equal(doc.querySelector('h1').textContent, 'Add to Chrome');
  assert.equal(other.textContent, 'Установить');
  install.click();
  await tick();
  assert.equal(install.firstChild, span);
  assert.equal(span.textContent, 'Удалить из OpenArc');
});

test('lazy About page identifies the browser separately from engine version and credits', async () => {
  const { window } = new JSDOM('<title>About Chromium</title>', {
    runScripts: 'outside-only', url: 'chrome://settings/help'
  });
  const doc = window.document;
  window.eval(source('product_logo').replace('__VERSION__', '"0.6.0"').replace('__ICON__', 'data:image/png;base64,AA=='));
  const page = doc.createElement('settings-about-page');
  const root = page.attachShadow({mode: 'open'});
  doc.body.append(page);
  await tick();
  root.innerHTML = `<settings-section page-title="About Chromium"><img id="productLogo" srcset="old">
    <div class="product-title">Chromium</div><div id="updateStatusMessage"></div>
    <div class="secondary">Version 160</div><small>Chromium Authors</small></settings-section>`;
  await tick();
  assert.equal(doc.title, 'About OpenArc');
  assert.equal(root.firstChild.getAttribute('page-title'), 'About OpenArc');
  assert.equal(root.querySelector('.product-title').textContent, 'OpenArc 0.6.0');
  assert.equal(root.querySelector('img').style.height, '40px');
  assert.equal(root.querySelector('img').style.width, '40px');
  assert.equal(root.querySelector('img').src, 'data:image/png;base64,AA==');
  assert.equal(root.querySelector('.secondary').textContent, 'Chromium · Version 160');
  assert.equal(root.querySelector('small').textContent, 'Chromium Authors');
});
