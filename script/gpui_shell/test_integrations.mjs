// Exercise the exact page scripts both shells use. No browser, sign-in or network.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";

const read = (name) => readFileSync(new URL(name, import.meta.url), "utf8");
const expression = (file, name) => read("../../Core/openarc-core/src/" + file + ".rs")
    .split('pub const ' + name + ': &str = r#"')[1].split('"#;')[0];
const outlook = expression("mail_feed", "OUTLOOK_MAIL_EXPRESSION");
const language = expression("translation", "LANGUAGE_SAMPLE_SCRIPT");

// A minimal DOM for the three fixture rows. Only unread senders and subjects are bold.
function fixtureRows() {
    return read("fixtures/outlook-mail.html").split('<div role="option"').slice(1).map(html => {
        const attributes = html.slice(0, html.indexOf(">"));
        const spans = [...html.matchAll(/<span([^>]*)>([^<]*)<\/span>/g)].map(([, attr, textContent]) => ({
            textContent, childElementCount: 0, named: attr.includes("@"),
            fontWeight: attributes.includes('class="unread"') && /class="(from|subject)"/.test(attr) ? "600" : "400",
        }));
        return {
            getAttribute: key => attributes.match(new RegExp(key + '="([^"]*)"'))?.[1],
            innerText: spans.map(span => span.textContent).join("\n"),
            querySelector: () => spans.find(span => span.named),
            querySelectorAll: () => spans,
        };
    });
}

function inbox(rows, pathname = "/mail/0/inbox", loaded = true) {
    return runInNewContext(outlook, {
        location: { hostname: "outlook.live.com", origin: "https://outlook.live.com", pathname },
        document: { readyState: "complete", querySelectorAll: () => rows, querySelector: () => loaded ? {} : null },
        getComputedStyle: node => node,
    });
}

test("Outlook keeps the shared mailbox, skips read rows and deduplicates conversations", () => {
    const rows = fixtureRows();
    const { messages } = JSON.parse(inbox([...rows, ...rows], "/mail/team%40example.org/inbox"));
    assert.deepEqual(messages.map(m => [m.sender, m.title]), [["Ann Lee", "Lunch on Friday?"], ["Design Team", "Review notes"]]);
    assert.equal(messages[0].url, "https://outlook.live.com/mail/team%40example.org/inbox/id/AQQkADAwATM0MDAAMS1");
});

test("an empty inbox clears previous mail once the message list has loaded", () => {
    assert.equal(inbox([], "/login"), "SIGNED_OUT");
    assert.equal(inbox([], "/mail/", false), "");
    assert.deepEqual(JSON.parse(inbox([])), { messages: [] });
});

test("a language sample never splits a Unicode character at its limit", () => {
    const document = { documentElement: { getAttribute: () => "de" }, body: { innerText: "a".repeat(2999) + "😀." } };
    const sample = JSON.parse(runInNewContext(language, { document }));
    assert.equal(sample.lang, "de");
    assert.ok(sample.text.endsWith("😀"));
});

test("sign-in checks the first password field even when a later field is editable", () => {
    const script = read("../../Desktop/openarc-shell/src/agent/service/data.rs")
        .split('const SIGN_IN_DOCUMENT: &str = r#"')[1].split('"#;')[0];
    const check = (...fields) => runInNewContext(script, {
        performance: { timeOrigin: 42 },
        document: { querySelector: selector => {
            assert.equal(selector, "input[type=password]");
            return fields[0] ?? null;
        } },
    });
    const field = { matches: selector => selector === ":enabled", autocomplete: "current-password" };
    assert.equal(check(), null);
    assert.equal(check(field), 42);
    assert.equal(check({ ...field, readOnly: true }, field), null);
    assert.equal(check({ ...field, matches: () => false }, field), null);
    assert.equal(check({ ...field, autocomplete: "section-a NEW-PASSWORD" }, field), null);
});
