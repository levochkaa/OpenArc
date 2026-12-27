import assert from "node:assert/strict";
import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import { createServer as createTCPServer, type Server as TCPServer, type Socket } from "node:net";
import type { AddressInfo } from "node:net";
import { after, before, describe, it } from "node:test";
import { exportJWK, generateKeyPair, SignJWT } from "jose";
import type pg from "pg";
import { integrationEnvironment, type SyncServer } from "./sync-server.js";

// Sign-in methods against stand-ins for Apple, Google, GitHub and a mail server. The
// server under test runs unchanged; only the providers' endpoints point here.

type Context = {
  pool: () => pg.Pool;
  startServer: (extra: NodeJS.ProcessEnv) => Promise<SyncServer>;
};
type Session = {
  accessToken: string; refreshToken?: string; user: { id: string; email: string | null }; device: { id: string };
};
type GithubUser = { id: number; emails: { email: string; primary: boolean; verified: boolean }[] };

const publicBaseURL = "https://api.openarc.test";
const servicesID = `${integrationEnvironment.APPLE_CLIENT_ID}.signin`;

const base64url = (data: Buffer | string) => Buffer.from(data).toString("base64url");
const challengeOf = (verifier: string) => base64url(createHash("sha256").update(verifier).digest());
const newVerifier = () => base64url(randomBytes(32));

async function readBody(request: IncomingMessage): Promise<string> {
  let body = "";
  for await (const chunk of request) body += chunk;
  return body;
}

type Email = { from: string; to: string[]; headers: Map<string, string>; text: string };

/** Just enough SMTP to accept one message per transaction, without TLS or AUTH. */
function startMailServer(received: Email[], sockets: Set<Socket>): TCPServer {
  return createTCPServer((socket: Socket) => {
    // The server under test pools its connection, which a restart resets.
    sockets.add(socket);
    socket.on("error", () => {});
    socket.on("close", () => sockets.delete(socket));
    let buffer = "";
    let data: string[] | undefined;
    let from = "";
    let to: string[] = [];
    const reply = (line: string) => socket.write(`${line}\r\n`);
    reply("220 mock ESMTP");
    socket.on("data", (chunk) => {
      buffer += chunk.toString("utf8");
      let index: number;
      while ((index = buffer.indexOf("\r\n")) >= 0) {
        const line = buffer.slice(0, index);
        buffer = buffer.slice(index + 2);
        if (data) {
          if (line !== ".") {
            data.push(line.startsWith("..") ? line.slice(1) : line);
            continue;
          }
          const blank = data.indexOf("");
          const headers = new Map<string, string>();
          for (const header of data.slice(0, blank)) {
            const colon = header.indexOf(":");
            if (colon > 0) headers.set(header.slice(0, colon).toLowerCase(), header.slice(colon + 1).trim());
          }
          received.push({ from, to, headers, text: data.slice(blank + 1).join("\n") });
          data = undefined;
          reply("250 queued");
          continue;
        }
        const command = line.slice(0, 4).toUpperCase();
        if (command === "EHLO" || command === "HELO") reply("250 mock");
        else if (command === "MAIL") { from = /<([^>]*)>/.exec(line)?.[1] ?? ""; to = []; reply("250 OK"); }
        else if (command === "RCPT") { to.push(/<([^>]*)>/.exec(line)?.[1] ?? ""); reply("250 OK"); }
        else if (command === "DATA") { data = []; reply("354 go ahead"); }
        else if (command === "QUIT") { reply("221 bye"); socket.end(); }
        else if (command === "RSET" || command === "NOOP") reply("250 OK");
        else reply("502 not implemented");
      }
    });
  });
}

function json(response: ServerResponse, status: number, body: unknown) {
  response.writeHead(status, { "content-type": "application/json" });
  response.end(JSON.stringify(body));
}

export function registerSignInTests(context: Context) {
  describe("sign-in methods", () => {
    let mock: Server;
    let mailServer: TCPServer;
    const mailSockets = new Set<Socket>();
    let mockURL = "";
    let server: SyncServer;
    let appleKey: Awaited<ReturnType<typeof generateKeyPair>>["privateKey"];
    const googleCodes = new Map<string, Record<string, unknown>>();
    const githubCodes = new Map<string, GithubUser>();
    const githubTokens = new Map<string, GithubUser>();
    const emails: Email[] = [];

    before(async () => {
      const pair = await generateKeyPair("RS256");
      appleKey = pair.privateKey;
      const jwk = { ...(await exportJWK(pair.publicKey)), kid: "apple-test-key", alg: "RS256", use: "sig" };
      mock = createServer(async (request, response) => {
        const body = await readBody(request);
        const url = new URL(request.url ?? "/", "http://mock");
        if (request.method === "POST" && url.pathname === "/google/token") {
          const form = new URLSearchParams(body);
          assert.equal(form.get("client_id"), "google-client");
          assert.equal(form.get("client_secret"), "google-secret");
          assert.equal(form.get("grant_type"), "authorization_code");
          assert.equal(form.get("redirect_uri"), `${publicBaseURL}/v1/auth/google/callback`);
          const claims = googleCodes.get(form.get("code") ?? "");
          if (!claims) return json(response, 400, { error: "invalid_grant" });
          // Unsigned, as the server reads claims straight from Google's endpoint.
          return json(response, 200, { id_token: `${base64url("{}")}.${base64url(JSON.stringify(claims))}.x` });
        }
        if (request.method === "POST" && url.pathname === "/github/token") {
          const form = new URLSearchParams(body);
          assert.equal(form.get("client_secret"), "github-secret");
          const user = githubCodes.get(form.get("code") ?? "");
          if (!user) return json(response, 200, { error: "bad_verification_code" });
          const token = `token-${form.get("code")}`;
          githubTokens.set(token, user);
          return json(response, 200, { access_token: token, token_type: "bearer" });
        }
        if (request.method === "GET" && url.pathname.startsWith("/github/api/user")) {
          const user = githubTokens.get((request.headers.authorization ?? "").replace("Bearer ", ""));
          if (!user) return json(response, 401, {});
          return json(response, 200, url.pathname.endsWith("/emails") ? user.emails : { id: user.id, login: `user${user.id}` });
        }
        if (request.method === "GET" && url.pathname === "/apple/keys") return json(response, 200, { keys: [jwk] });
        json(response, 404, {});
      });
      mock.listen(0, "127.0.0.1");
      await once(mock, "listening");
      mockURL = `http://127.0.0.1:${(mock.address() as AddressInfo).port}`;
      mailServer = startMailServer(emails, mailSockets);
      mailServer.listen(0, "127.0.0.1");
      await once(mailServer, "listening");
      server = await context.startServer({
        OPENARC_PUBLIC_BASE_URL: publicBaseURL,
        OPENARC_APPLE_SERVICES_ID: servicesID,
        OPENARC_APPLE_KEYS_URL: `${mockURL}/apple/keys`,
        OPENARC_GOOGLE_CLIENT_ID: "google-client",
        OPENARC_GOOGLE_CLIENT_SECRET: "google-secret",
        OPENARC_GOOGLE_TOKEN_URL: `${mockURL}/google/token`,
        OPENARC_GITHUB_CLIENT_ID: "github-client",
        OPENARC_GITHUB_CLIENT_SECRET: "github-secret",
        OPENARC_GITHUB_TOKEN_URL: `${mockURL}/github/token`,
        OPENARC_GITHUB_API_URL: `${mockURL}/github/api`,
        OPENARC_SMTP_HOST: "127.0.0.1",
        OPENARC_SMTP_PORT: String((mailServer.address() as AddressInfo).port),
        OPENARC_SMTP_SECURITY: "none",
        OPENARC_EMAIL_FROM: "OpenArc <login@openarc.test>"
      });
    });

    after(async () => {
      await server?.stop();
      mock?.close();
      for (const socket of mailSockets) socket.destroy();
      mailServer?.close();
    });

    const call = async (path: string, init: RequestInit = {}) => fetch(`${server.url}${path}`, { redirect: "manual", ...init });
    const postJSON = (path: string, body: unknown) =>
      call(path, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) });

    /** Starts a web sign-in and returns the provider's query plus the verifier. */
    async function start(provider: string, verifier = newVerifier(), extra = "") {
      const response = await call(`/v1/auth/web/${provider}/start?code_challenge=${challengeOf(verifier)}${extra}`);
      assert.equal(response.status, 303);
      assert.equal(response.headers.get("cache-control"), "no-store");
      const location = new URL(response.headers.get("location") ?? "");
      return { query: location.searchParams, location, verifier };
    }

    function appCallback(response: Response): URLSearchParams {
      assert.equal(response.status, 303);
      const location = new URL(response.headers.get("location") ?? "");
      assert.equal(`${location.protocol}//${location.host}`, "openarc-auth://callback");
      return location.searchParams;
    }

    async function exchange(code: string, verifier: string, expected = 201): Promise<Session> {
      const response = await postJSON("/v1/auth/web/exchange", { code, codeVerifier: verifier, deviceName: "Test Mac", devicePlatform: "macOS" });
      assert.equal(response.status, expected, await response.clone().text());
      return response.json() as Promise<Session>;
    }

    async function googleSignIn(code: string, claims: Record<string, unknown>, extra = "") {
      const { query, verifier } = await start("google", newVerifier(), extra);
      googleCodes.set(code, {
        iss: "https://accounts.google.com", aud: "google-client", nonce: query.get("nonce"),
        exp: Math.floor(Date.now() / 1000) + 300, ...claims
      });
      const callback = appCallback(await call(`/v1/auth/google/callback?code=${code}&state=${query.get("state")}`));
      return { code: callback.get("code") ?? "", verifier };
    }

    it("delivers a report only to support, with diagnostics only when supplied", async () => {
      const count = emails.length;
      for (const body of [{ message: " " }, { message: "private", to: "other@example.test" }, { message: "x".repeat(8001) }]) {
        assert.equal((await postJSON("/v1/issues", body)).status, 400);
      }
      assert.equal(emails.length, count);
      const plain = await postJSON("/v1/issues", { message: "Tab froze" });
      assert.equal(plain.status, 202);
      assert.deepEqual(await plain.json(), { accepted: true });
      assert.deepEqual(emails.at(-1)?.to, ["support@openarcbrowser.app"]);
      assert.equal(emails.at(-1)?.headers.get("subject"), "OpenArc issue report");
      assert.match(emails.at(-1)!.text, /Tab froze/);
      assert.doesNotMatch(emails.at(-1)!.text, /attachment/i);
      const attached = await postJSON("/v1/issues", { message: "Video stopped", diagnostics: "renderer-exited" });
      assert.equal(attached.status, 202);
      assert.equal(emails.length, count + 2);
      assert.match(emails.at(-1)!.text, /OpenArc-diagnostics.txt/);
      assert.match(emails.at(-1)!.text, /renderer-exited/);
      assert.equal(emails.at(-1)?.headers.get("reply-to"), undefined);
    });

    it("answers a report to the address in it, and to no other", async () => {
      const count = emails.length;
      for (const email of ["", "nobody", "a@example", "a@example.test\r\nBcc: b@example.test", "a@example.test, b@example.test", 1]) {
        assert.equal((await postJSON("/v1/issues", { message: "Tab froze", email })).status, 400);
      }
      assert.equal(emails.length, count);
      assert.equal((await postJSON("/v1/issues", { message: "Tab froze", email: " Reader@example.test " })).status, 202);
      const form = new FormData();
      form.set("message", "Video stopped");
      form.set("email", "reader@example.test");
      form.set("diagnostics", new Blob(["OpenArc 1.0 (1)\n"]), "session.log");
      assert.equal((await call("/v1/issues", { method: "POST", body: form })).status, 202);
      for (const [index, text] of [[-2, "Tab froze"], [-1, "Video stopped"]] as const) {
        const mail = emails.at(index)!;
        assert.deepEqual(mail.to, ["support@openarcbrowser.app"]);
        assert.equal(mail.headers.get("reply-to"), "reader@example.test");
        assert.match(mail.text, new RegExp(`Reply to: reader@example.test\\s+${text}`));
      }
      form.append("email", "other@example.test");
      assert.equal((await call("/v1/issues", { method: "POST", body: form })).status, 400);
      assert.equal(emails.length, count + 2);
    });

    it("mails the complete 10 MiB session file and rejects malformed or extra parts", async () => {
      const count = emails.length;
      const send = (body: FormData) => call("/v1/issues", { method: "POST", body });
      const form = (file: Blob) => {
        const body = new FormData();
        body.set("message", "Session upload");
        body.set("diagnostics", file, "untrusted.html");
        return body;
      };
      const log = new Blob(["OpenArc 1.0 (1)\n", "W2  +1.234s  LoadStarted chrome\n".repeat(600)]);
      const extra = form(log);
      extra.append("recipient", "other@example.test");
      const duplicate = form(log);
      duplicate.append("diagnostics", log, "extra.log");
      for (const invalid of [extra, duplicate, form(new Blob()), form(new Blob([new Uint8Array([255])]))]) {
        assert.equal((await send(invalid)).status, 400);
      }
      const limit = 10 * 1024 * 1024;
      const full = new Blob([log, "x".repeat(limit - log.size - 5), "end!\n"]);
      assert.equal((await send(form(new Blob([full, "x"])))).status, 413);
      assert.equal(emails.length, count);
      assert.equal((await send(form(full))).status, 202);
      assert.equal(emails.length, count + 1);
      const mail = emails.at(-1)!;
      assert.deepEqual(mail.to, ["support@openarcbrowser.app"]);
      assert.doesNotMatch(mail.text, /untrusted.html/);
      const attachment = mail.text.split("OpenArc-session.log").at(1)!;
      assert.ok(attachment);
      const data = attachment.split("\n\n")[1]!.split("\n--")[0]!;
      assert.ok(Buffer.from(data, "base64").equals(Buffer.from(await full.arrayBuffer())), attachment.slice(0, 115));
    });

    async function emailedCode(address: string): Promise<string> {
      const sent = emails.at(-1);
      assert.equal(sent?.from, "login@openarc.test");
      assert.deepEqual(sent?.to, [address]);
      assert.equal(sent?.headers.get("to"), address);
      const code = /\b(\d{6})\b/.exec(sent?.text ?? "")?.[1];
      assert.ok(code, "the email carries a six-digit code");
      assert.equal(sent?.headers.get("subject"), `${code} is your OpenArc code`);
      return code;
    }

    it("lists the configured methods and keeps existing Apple accounts", async () => {
      const response = await call("/v1/auth/providers");
      assert.deepEqual(await response.json(), { providers: ["apple", "google", "github", "email"] });
      // The suite's legacy account existed before the migration.
      const legacy = await context.pool().query(`
        SELECT count(*)::int AS accounts,
               count(i.subject)::int AS identities
        FROM app_users u
        LEFT JOIN auth_identities i ON i.provider = 'apple' AND i.subject = u.apple_subject AND i.user_id = u.id
        WHERE u.apple_subject LIKE 'legacy-%'`);
      assert.ok(legacy.rows[0].accounts > 0);
      assert.equal(legacy.rows[0].identities, legacy.rows[0].accounts, "earlier Apple accounts keep their Apple identity");
      const unknown = await call(`/v1/auth/web/twitter/start?code_challenge=${challengeOf(newVerifier())}`);
      assert.equal(unknown.status, 404);
      const badChallenge = await call("/v1/auth/web/google/start?code_challenge=short");
      assert.equal(badChallenge.status, 400);
    });

    it("signs in with Google and redeems the code once, only with its verifier", async () => {
      const { query, location } = await start("google");
      assert.equal(`${location.origin}${location.pathname}`, "https://accounts.google.com/o/oauth2/v2/auth");
      assert.equal(query.get("client_id"), "google-client");
      assert.equal(query.get("redirect_uri"), `${publicBaseURL}/v1/auth/google/callback`);
      assert.equal(query.get("scope"), "openid email profile");

      const signIn = await googleSignIn("google-alice", { sub: "google-alice", email: "Alice@Example.test", email_verified: true });
      await exchange(signIn.code, newVerifier(), 401);
      const session = await exchange(signIn.code, signIn.verifier);
      assert.equal(session.user.email, "alice@example.test");
      await exchange(signIn.code, signIn.verifier, 401);

      const again = await googleSignIn("google-alice-2", { sub: "google-alice", email: "alice@example.test", email_verified: true });
      assert.equal((await exchange(again.code, again.verifier)).user.id, session.user.id, "the same Google account");
    });

    it("joins a verified email to its account and keeps unverified ones apart", async () => {
      const google = await googleSignIn("google-carol", { sub: "google-carol", email: "carol@example.test", email_verified: true });
      const carol = await exchange(google.code, google.verifier);

      assert.equal((await postJSON("/v1/auth/email/start", { email: " CAROL@example.test " })).status, 202);
      const code = await emailedCode("carol@example.test");
      const byEmail = await postJSON("/v1/auth/email/verify", { email: "carol@example.test", code, deviceName: "Phone", devicePlatform: "iOS" });
      assert.equal(byEmail.status, 201);
      assert.equal(((await byEmail.json()) as Session).user.id, carol.user.id);

      const { query, verifier } = await start("github");
      assert.equal(query.get("scope"), "read:user user:email");
      githubCodes.set("github-carol", { id: 7001, emails: [{ email: "carol@example.test", primary: true, verified: false }] });
      const callback = appCallback(await call(`/v1/auth/github/callback?code=github-carol&state=${query.get("state")}`));
      const github = await exchange(callback.get("code") ?? "", verifier);
      assert.notEqual(github.user.id, carol.user.id, "an unverified email never joins an account");

      const verified = await start("github");
      githubCodes.set("github-dave", { id: 7002, emails: [{ email: "dave@example.test", primary: true, verified: true }] });
      const daveCallback = appCallback(await call(`/v1/auth/github/callback?code=github-dave&state=${verified.query.get("state")}`));
      assert.equal((await exchange(daveCallback.get("code") ?? "", verified.verifier)).user.email, "dave@example.test");
    });

    it("returns refusals, stale states and provider failures to the app without a code", async () => {
      const denied = await start("google");
      assert.deepEqual(
        [...appCallback(await call(`/v1/auth/google/callback?error=access_denied&state=${denied.query.get("state")}`)).entries()],
        [["error", "access_denied"]]
      );
      assert.equal(appCallback(await call("/v1/auth/google/callback?code=x&state=unknown")).get("error"), "expired");
      const failing = await start("google");
      assert.equal(
        appCallback(await call(`/v1/auth/google/callback?code=never-issued&state=${failing.query.get("state")}`)).get("error"),
        "provider_error"
      );
      const afterFailures = await googleSignIn("google-erin", { sub: "google-erin", email: "erin@example.test", email_verified: true });
      assert.equal((await exchange(afterFailures.code, afterFailures.verifier)).user.email, "erin@example.test");
    });

    it("signs in with Apple on the web and natively into one account", async () => {
      const { query, verifier } = await start("apple");
      assert.equal(query.get("client_id"), servicesID);
      assert.equal(query.get("response_mode"), "form_post");
      const appleToken = (audience: string, nonce?: string) => new SignJWT({ email: "frank@privaterelay.appleid.com", email_verified: "true", ...(nonce ? { nonce } : {}) })
        .setProtectedHeader({ alg: "RS256", kid: "apple-test-key" })
        .setIssuer("https://appleid.apple.com").setAudience(audience).setSubject("apple-frank")
        .setIssuedAt().setExpirationTime("5m").sign(appleKey);

      const wrongNonce = await start("apple");
      const rejected = await call("/v1/auth/apple/callback", {
        method: "POST", headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ state: wrongNonce.query.get("state") ?? "", id_token: await appleToken(servicesID, "other") })
      });
      assert.equal(appCallback(rejected).get("error"), "provider_error");

      const posted = await call("/v1/auth/apple/callback", {
        method: "POST", headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({ state: query.get("state") ?? "", code: "unused", id_token: await appleToken(servicesID, query.get("nonce") ?? "") })
      });
      const web = await exchange(appCallback(posted).get("code") ?? "", verifier);
      assert.equal(web.user.email, "frank@privaterelay.appleid.com");

      const native = await postJSON("/v1/auth/apple", {
        identityToken: await appleToken(integrationEnvironment.APPLE_CLIENT_ID), deviceName: "iPhone", devicePlatform: "iOS"
      });
      assert.equal(native.status, 201);
      assert.equal(((await native.json()) as Session).user.id, web.user.id);
    });

    describe("linking to a signed-in account", () => {
      type Methods = { email: string | null; identities: { provider: string; email: string | null; canUnlink: boolean }[] };
      const appleToken = (audience: string, subject: string, email: string, nonce?: string) =>
        new SignJWT({ email, email_verified: "true", ...(nonce ? { nonce } : {}) })
          .setProtectedHeader({ alg: "RS256", kid: "apple-test-key" })
          .setIssuer("https://appleid.apple.com").setAudience(audience).setSubject(subject)
          .setIssuedAt().setExpirationTime("5m").sign(appleKey);
      async function methods(session: Session, method = "GET", path = "", body?: unknown, expected?: number): Promise<Methods> {
        const response = await call(`/v1/account/identities${path}`, {
          method,
          headers: { authorization: `Bearer ${session.accessToken}`, ...(body ? { "content-type": "application/json" } : {}) },
          ...(body ? { body: JSON.stringify(body) } : {})
        });
        assert.equal(response.status, expected ?? (method === "POST" ? 201 : 200), await response.clone().text());
        return response.json() as Promise<Methods>;
      }
      const linkCode = async (name: string, email: string, verified = true) => {
        const { code, verifier } = await googleSignIn(name, { sub: name, email, email_verified: verified }, "&link=1");
        return { code, codeVerifier: verifier };
      };
      const signInByEmail = async (address: string): Promise<Session> => {
        await context.pool().query("DELETE FROM auth_email_codes WHERE email = $1", [address]);
        assert.equal((await postJSON("/v1/auth/email/start", { email: address })).status, 202);
        const response = await postJSON("/v1/auth/email/verify", {
          email: address, code: await emailedCode(address), deviceName: "Mac", devicePlatform: "macOS"
        });
        assert.equal(response.status, 201);
        return response.json() as Promise<Session>;
      };
      const signInWithGoogle = async (sub: string, email: string) => {
        const signIn = await googleSignIn(`${sub}-${randomBytes(4).toString("hex")}`, { sub, email, email_verified: true });
        return exchange(signIn.code, signIn.verifier);
      };

      it("adds Google and GitHub with other emails, and each then signs in to the account", async () => {
        const session = await signInByEmail("link-a@example.test");
        assert.deepEqual(await methods(session), { email: "link-a@example.test", identities: [] });
        const link = await linkCode("link-google-a", "work-a@example.test");
        // The code neither signs in nor works without its verifier or the session.
        await exchange(link.code, link.codeVerifier, 401);
        await methods(session, "POST", "", { ...link, codeVerifier: newVerifier() }, 410);
        assert.equal((await postJSON("/v1/account/identities", link)).status, 401);
        assert.equal(
          (await context.pool().query("SELECT count(*)::int AS n FROM auth_identities WHERE subject = 'link-google-a'")).rows[0].n, 0,
          "nothing is linked until the app redeems the code"
        );
        assert.deepEqual(await methods(session, "POST", "", link), {
          email: "link-a@example.test", identities: [{ provider: "google", email: "work-a@example.test", canUnlink: true }]
        });
        await methods(session, "POST", "", link, 410);
        const github = await start("github", newVerifier(), "&link=1");
        githubCodes.set("link-github-a", { id: 7101, emails: [{ email: "code-a@example.test", primary: true, verified: true }] });
        const callback = appCallback(await call(`/v1/auth/github/callback?code=link-github-a&state=${github.query.get("state")}`));
        const both = await methods(session, "POST", "", { code: callback.get("code"), codeVerifier: github.verifier });
        assert.deepEqual(both.identities.map((identity) => identity.provider), ["google", "github"]);

        const google = await signInWithGoogle("link-google-a", "work-a@example.test");
        assert.equal(google.user.id, session.user.id);
        assert.equal(google.user.email, "link-a@example.test", "the account keeps its address");
        assert.equal((await signInByEmail("work-a@example.test")).user.id, session.user.id);

        // Another Google account waits until this one is removed.
        await methods(session, "POST", "", await linkCode("link-google-a2", "second-a@example.test"), 409);
        const left = await methods(session, "DELETE", "/google");
        assert.deepEqual(left.identities.map((identity) => identity.provider), ["github"]);
        assert.deepEqual(await methods(session, "DELETE", "/google"), left, "a repeated removal");
        await methods(session, "DELETE", "/email", undefined, 404);
        assert.notEqual((await signInWithGoogle("link-google-a", "work-a@example.test")).user.id, session.user.id);
        assert.equal((await signInByEmail("link-a@example.test")).user.id, session.user.id);
      });

      it("refuses a sign-in code, and what belongs to another account", async () => {
        const owner = await signInWithGoogle("link-owner", "owner@example.test");
        const session = await signInByEmail("link-b@example.test");
        const plain = await googleSignIn("link-plain", { sub: "link-plain", email: "plain@example.test", email_verified: true });
        await methods(session, "POST", "", { code: plain.code, codeVerifier: plain.verifier }, 410);
        const { code, verifier } = await googleSignIn("link-owner-2", { sub: "link-owner", email: "owner@example.test", email_verified: true }, "&link=1");
        await methods(session, "POST", "", { code, codeVerifier: verifier }, 409);
        await methods(session, "POST", "", await linkCode("link-same-email", "Owner@example.test"), 409);
        assert.deepEqual((await methods(session)).identities, []);
        // An unverified email says nothing about who owns the address.
        assert.equal((await methods(session, "POST", "", await linkCode("link-unverified", "owner@example.test", false))).identities.length, 1);
        assert.equal((await signInByEmail("owner@example.test")).user.id, owner.user.id);
      });

      it("keeps the address of a removed provider as the way in", async () => {
        const session = await signInWithGoogle("link-only", "only@example.test");
        assert.deepEqual(await methods(session), {
          email: "only@example.test", identities: [{ provider: "google", email: "only@example.test", canUnlink: true }]
        });
        assert.deepEqual(await methods(session, "DELETE", "/google"), { email: "only@example.test", identities: [] });
        assert.equal((await signInByEmail("only@example.test")).user.id, session.user.id);
        // The same verified email brings the provider back.
        assert.equal((await signInWithGoogle("link-only", "only@example.test")).user.id, session.user.id);
      });

      it("removes Hide My Email only once another way in exists", async () => {
        const audience = integrationEnvironment.APPLE_CLIENT_ID as string;
        const relay = "link-c@privaterelay.appleid.com";
        const response = await postJSON("/v1/auth/apple", {
          identityToken: await appleToken(audience, "link-apple", relay), deviceName: "iPhone", devicePlatform: "iOS"
        });
        const session = (await response.json()) as Session;
        assert.deepEqual(await methods(session), { email: null, identities: [{ provider: "apple", email: relay, canUnlink: false }] });
        await methods(session, "DELETE", "/apple", undefined, 409);
        const linked = await methods(session, "POST", "", await linkCode("link-google-c", "real-c@example.test"));
        assert.equal(linked.email, "real-c@example.test");
        assert.deepEqual(linked.identities.map((identity) => identity.canUnlink), [true, true]);
        assert.deepEqual(await methods(session, "DELETE", "/apple"), {
          email: "real-c@example.test", identities: [{ provider: "google", email: "real-c@example.test", canUnlink: true }]
        });
        assert.equal((await signInByEmail("real-c@example.test")).user.id, session.user.id);
        // Apple comes back natively, on the iPhone.
        const back = await methods(session, "POST", "/apple", { identityToken: await appleToken(audience, "link-apple", relay) });
        assert.deepEqual(back.identities.map((identity) => identity.provider), ["apple", "google"]);
        await methods(session, "DELETE", "/apple");
        const again = await postJSON("/v1/auth/apple", {
          identityToken: await appleToken(audience, "link-apple", relay), deviceName: "iPhone", devicePlatform: "iOS"
        });
        assert.notEqual(((await again.json()) as Session).user.id, session.user.id, "a removed Apple ID starts its own account");
      });

      it("links Apple on the web and ends with the account", async () => {
        const session = await signInByEmail("link-d@example.test");
        const { query, verifier } = await start("apple", newVerifier(), "&link=1");
        const posted = await call("/v1/auth/apple/callback", {
          method: "POST", headers: { "content-type": "application/x-www-form-urlencoded" },
          body: new URLSearchParams({
            state: query.get("state") ?? "", id_token: await appleToken(servicesID, "link-apple-d", "d@icloud.test", query.get("nonce") ?? "")
          })
        });
        const link = { code: appCallback(posted).get("code") ?? "", codeVerifier: verifier };
        assert.deepEqual((await methods(session, "POST", "", link)).identities, [{ provider: "apple", email: "d@icloud.test", canUnlink: true }]);
        const late = await linkCode("link-google-d", "late-d@example.test");
        const deleted = await call("/v1/account", { method: "DELETE", headers: { authorization: `Bearer ${session.accessToken}` } });
        assert.equal(deleted.status, 204);
        await methods(session, "GET", "", undefined, 401);
        await methods(session, "POST", "", late, 401);
      });
    });

    it("deletes expired sign-in records when the server starts and every hour after", async () => {
      const pool = context.pool();
      await pool.query(`
        INSERT INTO auth_email_codes (email, code_hash, sent_at, expires_at, window_started_at)
        VALUES ('stale@example.test', 'x', now() - interval '3 hours', now() - interval '3 hours', now() - interval '3 hours'),
               ('fresh@example.test', 'x', now(), now() + interval '10 minutes', now())`);
      await pool.query(`
        INSERT INTO auth_web_sign_ins (provider, state_hash, nonce, code_challenge, expires_at)
        VALUES ('google', 'stale-state', 'n', 'c', now() - interval '2 hours'),
               ('google', 'fresh-state', 'n', 'c', now() + interval '10 minutes')`);
      const restarted = await context.startServer({});
      try {
        let remaining: string[] = [];
        for (let attempt = 0; attempt < 100; attempt += 1) {
          const rows = await pool.query(`
            SELECT email AS key FROM auth_email_codes WHERE email IN ('stale@example.test', 'fresh@example.test')
            UNION ALL SELECT state_hash FROM auth_web_sign_ins WHERE state_hash IN ('stale-state', 'fresh-state')`);
          remaining = rows.rows.map((row) => row.key).sort();
          if (!remaining.some((key) => key.startsWith("stale"))) break;
          await new Promise((resolve) => setTimeout(resolve, 20));
        }
        assert.deepEqual(remaining, ["fresh-state", "fresh@example.test"]);
      } finally {
        await restarted.stop();
      }
    });

    it("refreshes a session for as long as its device uses it, and starts devices signed in before", async () => {
      const address = "refresh@example.test";
      const signIn = async (extra: Record<string, unknown>) => {
        await context.pool().query("DELETE FROM auth_email_codes WHERE email = $1", [address]);
        assert.equal((await postJSON("/v1/auth/email/start", { email: address })).status, 202);
        const response = await postJSON("/v1/auth/email/verify", {
          email: address, code: await emailedCode(address), deviceName: "Mac", devicePlatform: "macOS", ...extra
        });
        assert.equal(response.status, 201, await response.clone().text());
        return response.json() as Promise<Session>;
      };
      const refresh = async (body: Record<string, unknown>, expected = 201) => {
        const response = await postJSON("/v1/auth/refresh", body);
        assert.equal(response.status, expected, await response.clone().text());
        return expected === 201 ? (response.json() as Promise<Session>) : undefined;
      };
      const pull = (session: Session) => call("/v1/sync/pull", {
        method: "POST",
        headers: { authorization: `Bearer ${session.accessToken}`, "content-type": "application/json" },
        body: JSON.stringify({ deviceID: session.device.id, cursor: 0 })
      });

      // Clients from before refresh tokens get the answer they know.
      const legacy = await signIn({});
      assert.equal(legacy.refreshToken, undefined);
      const current = await signIn({ issueRefreshToken: true });
      assert.ok(current.refreshToken);

      const first = (await refresh({ refreshToken: current.refreshToken }))!;
      assert.equal(first.device.id, current.device.id);
      assert.equal(first.user.id, current.user.id);
      assert.notEqual(first.refreshToken, current.refreshToken);
      assert.equal((await pull(first)).status, 201);
      // The answer was lost: the token sent still works once more, until the new one is used.
      const retried = (await refresh({ refreshToken: current.refreshToken }))!;
      const second = (await refresh({ refreshToken: retried.refreshToken }))!;
      await refresh({ refreshToken: current.refreshToken }, 401);
      await refresh({ refreshToken: first.refreshToken }, 401);
      await refresh({ refreshToken: "not a token" }, 401);
      assert.equal(second.device.id, current.device.id);

      // A device signed in before refresh tokens, its access token long expired.
      const expired = await new SignJWT({})
        .setProtectedHeader({ alg: "HS256" }).setSubject(legacy.user.id)
        .setIssuer(integrationEnvironment.JWT_ISSUER).setAudience(integrationEnvironment.JWT_AUDIENCE)
        .setIssuedAt(Math.floor(Date.now() / 1000) - 40 * 86_400).setExpirationTime(Math.floor(Date.now() / 1000) - 10 * 86_400)
        .sign(new TextEncoder().encode(integrationEnvironment.JWT_SECRET));
      assert.equal((await pull({ ...legacy, accessToken: expired })).status, 401);
      await refresh({ accessToken: expired, deviceID: current.device.id }, 401);
      await refresh({ accessToken: "forged", deviceID: legacy.device.id }, 401);
      await refresh({ accessToken: expired }, 400);
      const started = (await refresh({ accessToken: expired, deviceID: legacy.device.id }))!;
      assert.equal(started.device.id, legacy.device.id);
      assert.ok(started.refreshToken);
      assert.equal((await pull(started)).status, 201);
      // Only once: the device has a refresh token now.
      await refresh({ accessToken: expired, deviceID: legacy.device.id }, 401);
      await refresh({ accessToken: started.accessToken, deviceID: legacy.device.id }, 401);
      await refresh({ refreshToken: started.refreshToken });

      // A refresh token left unused for a year stops working.
      const idle = (await refresh({ refreshToken: second.refreshToken }))!;
      await context.pool().query(
        "UPDATE devices SET refresh_token_used_at = now() - interval '366 days' WHERE id = $1", [current.device.id]
      );
      await refresh({ refreshToken: idle.refreshToken }, 401);
    });

    it("limits email codes: a resend wait, five tries and expiry", async () => {
      const address = "grace@example.test";
      assert.equal((await postJSON("/v1/auth/email/start", { email: address })).status, 202);
      await emailedCode(address);
      assert.equal((await postJSON("/v1/auth/email/start", { email: address })).status, 429);

      const verify = (code: string) => postJSON("/v1/auth/email/verify", { email: address, code, deviceName: "Mac", devicePlatform: "macOS" });
      await context.pool().query("UPDATE auth_email_codes SET sent_at = now() - interval '2 minutes' WHERE email = $1", [address]);
      assert.equal((await postJSON("/v1/auth/email/start", { email: address })).status, 202);
      const code = await emailedCode(address);
      const wrong = code === "000000" ? "111111" : "000000";
      for (let attempt = 0; attempt < 5; attempt += 1) {
        const response = await verify(wrong);
        assert.equal(response.status, 401);
        assert.equal(((await response.json()) as { message: string }).message, "Wrong code");
      }
      const locked = await verify(code);
      assert.equal(locked.status, 401, "five wrong tries end the code");
      assert.equal(((await locked.json()) as { message: string }).message, "The code expired; ask for a new one");
      assert.equal((await postJSON("/v1/auth/email/start", { email: "not an email" })).status, 400);
    });
  });
}
