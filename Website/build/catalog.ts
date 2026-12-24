import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { direction, type Language, languageNames, languages } from "../src/i18n/languages";
import { textKey } from "../src/i18n/site";
import { notesProblems, readNotes } from "./notes";
import type { Translations } from "./pages";

const website = join(import.meta.dirname, "..");
const stringsFolder = join(website, "strings");
/** The folders the apps' languages come from. */
const appResources = ["../Sources/Browser/Resources", "../Sources/BrowseriOS/Resources"];

/** `t("…")` or t(`…`): the text has to stand in the call. */
const call = /(?<![\w.])(?:site\.)?t\((?:\s*("(?:[^"\\\n]|\\.)*"|`(?:[^`\\$]|\\.)*`)\s*[,)])?/g;

function sourceFiles(folder: string): string[] {
  return readdirSync(join(website, folder), { recursive: true, encoding: "utf8" })
    .filter((file) => /\.tsx?$/.test(file) && !/\.test\.tsx?$/.test(file))
    .map((file) => join(folder, file));
}

/** Every English text of the site, in the order of the source, and calls the reader cannot follow. */
export function readTexts() {
  const texts = new Set<string>();
  const scriptedTexts = new Set<string>();
  const problems: string[] = [];
  for (const file of [...sourceFiles("src"), ...sourceFiles("build")]) {
    const code = readFileSync(join(website, file), "utf8").replace(/^\s*(\/\/|\/?\*).*$/gm, "");
    for (const [found, literal] of code.matchAll(call)) {
      if (!literal) {
        problems.push(`${file}: write the text itself into ${found}…)`);
        continue;
      }
      const text = textKey(literal[0] === "`" ? literal.slice(1, -1) : JSON.parse(literal));
      texts.add(text);
      if (file.startsWith("src") && !file.startsWith(join("src", "legal"))) scriptedTexts.add(text);
    }
  }
  return { texts, scriptedTexts, problems };
}

export function readTranslations(): Translations {
  const strings: Translations["strings"] = {};
  for (const file of readdirSync(stringsFolder)) {
    strings[file.replace(/\.json$/, "") as Language] = JSON.parse(readFileSync(join(stringsFolder, file), "utf8"));
  }
  return {
    strings,
    scriptedTexts: readTexts().scriptedTexts,
    notes: readNotes(),
    chooseScript: readFileSync(join(website, "src/i18n/choose.js"), "utf8").replace(/^\s*\/\/.*\n/gm, ""),
  };
}

/** What a translation keeps as it is: values, marks around links and bold words, and addresses. */
const kept = [/\{\w+\}/g, /<\/?\w+>/g, /(?:[\w-]+\.)+(?:app|com|nz|org|to)\b/g];

const found = (text: string, pattern: RegExp) => (text.match(pattern) ?? []).sort().join(" ");

/** What is wrong with one translation, or nothing. */
export function translationProblem(language: Language, text: string, translation: string | undefined): string | null {
  if (!translation?.trim()) return "no translation";
  for (const pattern of kept) {
    if (found(text, pattern) !== found(translation, pattern)) {
      return `has "${found(translation, pattern)}" in place of "${found(text, pattern)}"`;
    }
  }
  // A language may write "ten minutes" with digits, so more numbers are fine.
  const numbers: string[] = translation.match(/\d+/g) ?? [];
  const lost = (text.match(/\d+/g) ?? []).find((number) => !numbers.includes(number));
  if (lost) return `lost the number ${lost}`;
  if (translation.includes("—")) return "has an em dash";
  if (direction(language) === "rtl" && translation.includes("→")) return "has an arrow that points back; write ←";
  if (!language.startsWith("en") && translation === text && text.split(" ").length > 3) return "is still in English";
  return null;
}

/** Everything that keeps a language from being complete; the build and the tests stop on it. */
export function catalogProblems(): string[] {
  const { texts, problems } = readTexts();
  const { strings } = readTranslations();
  const expected = [...languages].sort().join(" ");
  for (const folder of appResources) {
    const apps = readdirSync(join(website, folder)).filter((name) => name.endsWith(".lproj"));
    const codes = apps.map((name) => name.replace(".lproj", "")).sort().join(" ");
    if (codes !== expected) problems.push(`src/i18n/languages.ts: the languages differ from ${folder}: ${codes}`);
  }
  for (const language of new Set([...languages, ...(Object.keys(strings) as Language[])])) {
    if (language === "en") continue;
    const file = `strings/${language}.json`;
    const table = strings[language];
    if (!table || !(language in languageNames)) {
      problems.push(`${file}: ${table ? "not one of the site's languages" : "missing"}`);
      continue;
    }
    for (const text of texts) {
      const problem = translationProblem(language, text, table[text]);
      if (problem) problems.push(`${file}: ${JSON.stringify(text)}: ${problem}`);
    }
    for (const text of Object.keys(table)) {
      if (!texts.has(text)) problems.push(`${file}: ${JSON.stringify(text)}: no longer on the site`);
    }
  }
  return [...problems, ...notesProblems(languages)];
}
