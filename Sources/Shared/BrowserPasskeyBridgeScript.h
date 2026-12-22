#ifndef OPENARC_SHARED_BROWSER_PASSKEY_BRIDGE_SCRIPT_H_
#define OPENARC_SHARED_BROWSER_PASSKEY_BRIDGE_SCRIPT_H_

namespace shared {

// Hands a page's passkey requests to the browser, which asks through Google
// Chrome (Sources/Browser/GPUIShell/BrowserGPUIPasskeys.swift). It runs in the
// page's main world before the page's scripts, in main frames, while the
// bridge is on.
//
// - `navigator.credentials.create` and `get` with `publicKey` post
//   `{op: "ask", id, kind, options}`, the options in WebAuthn's JSON form, and
//   an aborted signal posts `{op: "cancel", id}`.
// - The browser answers `{id, tag: "credential", json}`, `{id, tag: "error",
//   name, message}`, or `{id, tag: "unavailable"}` when it asked nobody; the
//   request then goes to the engine's own passkeys.
// - `{id, tag: "own"}` sends it there too: the engine holds a passkey for the
//   site, and its sheet offers other ones. After the engine's no, the script
//   posts `{op: "other", id, kind, options}`, which the browser answers as an
//   ask when the person chose those, and with "unavailable" when they did not.
//   `{op: "settled"}` says the engine answered.
// - Requests a person would not expect a window for stay with the engine:
//   passkeys offered through autofill, silent ones, a page without focus or
//   one nobody has touched. So do requests for a security key.
//
// `send` takes one JSON string; the function it returns takes the answers.
inline constexpr char kPasskeyBridgeScript[] = R"JS(
(function (send) {
  'use strict';
  if (!window.isSecureContext || !window.PublicKeyCredential || !window.CredentialsContainer) return;
  const apply = Reflect.apply;
  const { create: createObject, defineProperty, getOwnPropertyDescriptors, entries } = Object;
  const { parse, stringify } = JSON;
  const { isView } = ArrayBuffer;
  const isArray = Array.isArray;
  const NativeBuffer = ArrayBuffer;
  const Bytes = Uint8Array;
  const NativePromise = Promise;
  const NativeException = DOMException;
  const NativeTypeError = TypeError;
  const btoa = window.btoa.bind(window);
  const atob = window.atob.bind(window);
  const randomID = crypto.randomUUID.bind(crypto);
  const activation = navigator.userActivation;
  const container = CredentialsContainer.prototype;
  const engineCreate = container.create;
  const engineGet = container.get;
  const credentialPrototype = PublicKeyCredential.prototype;
  const attestationPrototype = AuthenticatorAttestationResponse.prototype;
  const assertionPrototype = AuthenticatorAssertionResponse.prototype;
  const waiting = new Map();
  let refused = false;

  const encode = (value) => {
    const bytes = isView(value) ? new Bytes(value.buffer, value.byteOffset, value.byteLength) : new Bytes(value);
    let text = '';
    for (let i = 0; i < bytes.length; i++) text += String.fromCharCode(bytes[i]);
    return btoa(text).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
  };
  const decode = (text) => {
    if (typeof text !== 'string') return null;
    const binary = atob(text.replace(/-/g, '+').replace(/_/g, '/'));
    const bytes = new Bytes(binary.length);
    for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    return bytes.buffer;
  };
  // WebAuthn's JSON form writes every buffer as base64url, the extensions' too.
  const plain = (value) => {
    if (value instanceof NativeBuffer || isView(value)) return encode(value);
    if (isArray(value)) return value.map(plain);
    if (value === null || typeof value !== 'object') return value;
    const copy = {};
    for (const key in value) copy[key] = plain(value[key]);
    return copy;
  };

  // A script cannot make a PublicKeyCredential: this is an object of its class
  // with values of its own over the class's getters.
  const instance = (prototype, values) => {
    const object = createObject(prototype);
    for (const [key, value] of entries(values)) {
      defineProperty(object, key, { value, enumerable: true, configurable: true });
    }
    return object;
  };
  const extensionResults = (json) => {
    const results = { ...json };
    if (results.prf && results.prf.results) {
      const { first, second } = results.prf.results;
      results.prf = { ...results.prf, results: { first: decode(first) } };
      if (second !== undefined) results.prf.results.second = decode(second);
    }
    if (results.largeBlob && results.largeBlob.blob !== undefined) {
      results.largeBlob = { ...results.largeBlob, blob: decode(results.largeBlob.blob) };
    }
    return results;
  };
  const credential = (text) => {
    const json = parse(text);
    const from = json.response;
    const authenticatorData = decode(from.authenticatorData);
    const publicKey = decode(from.publicKey);
    const transports = from.transports || [];
    const algorithm = from.publicKeyAlgorithm;
    const response = from.attestationObject === undefined
      ? instance(assertionPrototype, {
          clientDataJSON: decode(from.clientDataJSON),
          authenticatorData,
          signature: decode(from.signature),
          userHandle: decode(from.userHandle),
        })
      : instance(attestationPrototype, {
          clientDataJSON: decode(from.clientDataJSON),
          attestationObject: decode(from.attestationObject),
          getAuthenticatorData: () => authenticatorData,
          getPublicKey: () => publicKey,
          getPublicKeyAlgorithm: () => algorithm,
          getTransports: () => [...transports],
        });
    const extensions = extensionResults(json.clientExtensionResults);
    return instance(credentialPrototype, {
      id: json.id,
      rawId: decode(json.rawId),
      type: json.type,
      authenticatorAttachment: json.authenticatorAttachment ?? null,
      response,
      getClientExtensionResults: () => extensions,
      toJSON: () => parse(text),
    });
  };

  const ask = (kind, options, signal, op = 'ask') => new NativePromise((resolve, reject) => {
    const id = randomID();
    const abort = () => {
      waiting.delete(id);
      send(stringify({ op: 'cancel', id }));
      reject(signal.reason);
    };
    waiting.set(id, (answer) => {
      if (signal) signal.removeEventListener('abort', abort);
      resolve(answer);
    });
    if (signal) signal.addEventListener('abort', abort, { once: true });
    send(stringify({ op, id, kind, options: stringify(plain(options)) }));
  });

  // A request only a security key can answer, which the engine asks for itself.
  const wantsKey = (publicKey) => {
    const selection = publicKey.authenticatorSelection;
    const allowed = [...(publicKey.allowCredentials || [])];
    return !!(selection && selection.authenticatorAttachment === 'cross-platform') ||
      allowed.length > 0 && allowed.every(({ transports }) => transports && transports.length > 0 &&
        !transports.includes('internal') && !transports.includes('hybrid'));
  };

  // After a no, the page needs another click before a window opens again.
  const takes = (options) => {
    const mediation = options && options.mediation;
    return !!(options && options.publicKey) && !wantsKey(options.publicKey) &&
      (mediation === undefined || mediation === 'optional' || mediation === 'required') &&
      document.visibilityState === 'visible' && document.hasFocus() &&
      (refused ? activation.isActive : activation.hasBeenActive);
  };
  const settled = (answer) => {
    if (answer.tag === 'credential') {
      refused = false;
      return credential(answer.json);
    }
    refused = answer.name === 'NotAllowedError';
    throw answer.name === 'TypeError' ? new NativeTypeError(answer.message)
                                      : new NativeException(answer.message, answer.name);
  };
  const request = async (self, kind, engine, options) => {
    if (!takes(options)) return apply(engine, self, [options]);
    if (options.signal) options.signal.throwIfAborted();
    const answer = await ask(kind, options.publicKey, options.signal);
    if (answer.tag === 'unavailable') return apply(engine, self, [options]);
    if (answer.tag !== 'own') return settled(answer);
    try {
      const result = await apply(engine, self, [options]);
      send(stringify({ op: 'settled' }));
      return result;
    } catch (error) {
      if (!(error instanceof NativeException) || error.name !== 'NotAllowedError') {
        send(stringify({ op: 'settled' }));
        throw error;
      }
      const other = await ask(kind, options.publicKey, options.signal, 'other');
      if (other.tag === 'unavailable') throw error;
      return settled(other);
    }
  };
  const replace = (target, name, method) =>
    defineProperty(target, name, { ...getOwnPropertyDescriptors(target)[name], value: method });

  replace(container, 'create', { create(options) { return request(this, 'create', engineCreate, options); } }.create);
  replace(container, 'get', { get(options) { return request(this, 'get', engineGet, options); } }.get);
  // Sites hide their passkey buttons when these say no.
  replace(PublicKeyCredential, 'isUserVerifyingPlatformAuthenticatorAvailable', {
    async isUserVerifyingPlatformAuthenticatorAvailable() { return true; },
  }.isUserVerifyingPlatformAuthenticatorAvailable);
  const capabilities = PublicKeyCredential.getClientCapabilities;
  if (capabilities) {
    replace(PublicKeyCredential, 'getClientCapabilities', {
      async getClientCapabilities() {
        return {
          ...(await apply(capabilities, PublicKeyCredential, [])),
          passkeyPlatformAuthenticator: true,
          userVerifyingPlatformAuthenticator: true,
        };
      },
    }.getClientCapabilities);
  }

  return (text) => {
    const answer = parse(text);
    const settle = waiting.get(answer.id);
    waiting.delete(answer.id);
    if (settle) settle(answer);
  };
})
)JS";

}  // namespace shared

#endif  // OPENARC_SHARED_BROWSER_PASSKEY_BRIDGE_SCRIPT_H_
