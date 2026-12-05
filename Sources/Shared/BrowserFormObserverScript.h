#ifndef OPENARC_SHARED_BROWSER_FORM_OBSERVER_SCRIPT_H_
#define OPENARC_SHARED_BROWSER_FORM_OBSERVER_SCRIPT_H_

namespace shared {

// Notices password fields and sign-ins in the page's main world. The two
// report functions are closure arguments, so the page cannot reach them. It
// reads a field's value only when its form is being sent, and fills only what the
// browser hands it after the user's click. It returns the fill function.
inline constexpr char kPasswordObserverScript[] = R"JS(
(function (reportForm, reportSubmit, reportAddressForm, reportAddressSubmit, reportCardForm) {
  'use strict';
  const addressKeys = ['name', 'given-name', 'family-name', 'organization', 'email', 'tel', 'street-address',
    'address-line1', 'address-line2', 'address-level1', 'address-level2', 'postal-code', 'country', 'country-name'];
  const addressPlaces = new Set(['street-address', 'address-line1', 'address-level2', 'postal-code']);
  const cardKeys = ['cc-name', 'cc-given-name', 'cc-family-name', 'cc-number', 'cc-exp', 'cc-exp-month', 'cc-exp-year'];
  function fieldsNamed(root, keys) {
    const found = {};
    for (const field of root.querySelectorAll('input,select,textarea')) {
      if (field.type === 'password' || field.type === 'hidden') continue;
      const tokens = String(field.autocomplete || '').toLowerCase().split(/\s+/);
      const key = keys.find((candidate) => tokens.includes(candidate));
      if (key && !found[key]) found[key] = field;
    }
    return found;
  }
  function addressFields(root) {
    const found = fieldsNamed(root, addressKeys);
    return Object.keys(found).some((key) => addressPlaces.has(key)) ? found : null;
  }
  function cardFields(root) {
    const found = fieldsNamed(root, cardKeys);
    return found['cc-number'] && isSecureContext ? found : null;
  }
  function isVisible(field) {
    const box = field.getBoundingClientRect();
    const style = getComputedStyle(field);
    return box.width > 1 && box.height > 1 && box.right > 0 && box.left < document.documentElement.scrollWidth &&
      box.bottom + scrollY > 0 && style.visibility === 'visible' && Number(style.opacity) > 0.05;
  }
  let addressAnnounced = false;
  let cardAnnounced = false;
  const lastSent = new Set();
  function sendFields(fields, minimum) {
    if (!fields) return;
    const values = {};
    for (const key of Object.keys(fields)) {
      const value = String(fields[key].value || '').trim();
      if (value && isVisible(fields[key])) values[key] = value;
    }
    if (Object.keys(values).length < minimum) return;
    const text = JSON.stringify(values);
    if (lastSent.has(text)) return;
    lastSent.add(text);
    reportAddressSubmit(text);
  }
  function sendAddress(root) {
    sendFields(addressFields(root), 3);
    sendFields(cardFields(root), 1);
  }
  const Input = HTMLInputElement;
  const setValue = Object.getOwnPropertyDescriptor(Input.prototype, 'value').set;
  const textTypes = new Set(['text', 'email', 'tel', '']);
  const listen = window.addEventListener.bind(window);
  let announced = false;
  let last = '';
  const passwords = (root) => Array.from(root.querySelectorAll('input[type="password"]'));
  function usernameField(password) {
    const root = password.form || document;
    const inputs = Array.from(root.querySelectorAll('input'));
    const named = inputs.find((i) => /username|email/.test(i.autocomplete || '') && textTypes.has(i.type));
    if (named) return named;
    const index = inputs.indexOf(password);
    for (let i = index - 1; i >= 0; i--) {
      if (textTypes.has(inputs[i].type)) return inputs[i];
    }
    return null;
  }
  function send(root) {
    const password = passwords(root).find((field) => field.value);
    if (!password) return;
    const user = usernameField(password);
    const username = user ? String(user.value) : '';
    const key = username + '\n' + password.value;
    if (key === last) return;
    last = key;
    reportSubmit(username, String(password.value));
  }
  function announce() {
    if (!announced && document.querySelector('input[type="password"]')) {
      announced = true;
      reportForm();
    }
    if (!addressAnnounced && addressFields(document)) {
      addressAnnounced = true;
      reportAddressForm();
    }
    if (!cardAnnounced && cardFields(document)) {
      cardAnnounced = true;
      reportCardForm();
    }
    return announced && addressAnnounced && cardAnnounced;
  }
  function watch() {
    if (announce() || !document.documentElement) return;
    const observer = new MutationObserver(() => {
      if (announce()) observer.disconnect();
    });
    observer.observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['type'] });
  }
  listen('submit', (event) => {
    send(event.target);
    sendAddress(event.target);
  }, true);
  listen('click', (event) => {
    const target = event.target;
    const button = target && target.closest && target.closest('button,input[type="submit"],[role="button"]');
    if (button && (!button.type || button.type === 'submit' || button.getAttribute('role') === 'button')) {
      send(button.form || document);
    }
  }, true);
  listen('keydown', (event) => {
    const target = event.target;
    if (event.key === 'Enter' && target instanceof Input && target.type === 'password') {
      send(target.form || document);
    }
  }, true);
  if (document.readyState === 'loading') {
    listen('DOMContentLoaded', watch, { once: true });
  } else {
    watch();
  }
  function put(field, value) {
    setValue.call(field, value);
    field.dispatchEvent(new Event('input', { bubbles: true }));
    field.dispatchEvent(new Event('change', { bubbles: true }));
  }
  function fillAddress(values) {
    const fields = 'cc-number' in values ? cardFields(document) : addressFields(document);
    if (!fields) return;
    for (const key of Object.keys(fields)) {
      const value = values[key];
      if (typeof value !== 'string' || fields[key].value || !isVisible(fields[key])) continue;
      if (fields[key] instanceof Input) {
        put(fields[key], value);
      } else {
        fields[key].value = value;
        fields[key].dispatchEvent(new Event('input', { bubbles: true }));
        fields[key].dispatchEvent(new Event('change', { bubbles: true }));
      }
    }
  }
  return function fill(username, password) {
    if (password === undefined) {
      fillAddress(JSON.parse(username));
      return;
    }
    const field = passwords(document)[0];
    if (!field) return;
    const user = usernameField(field);
    if (user && username) put(user, username);
    put(field, password);
  };
})
)JS";

}  // namespace shared

#endif  // OPENARC_SHARED_BROWSER_FORM_OBSERVER_SCRIPT_H_
