import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

/** `notes/TAG/LANGUAGE.md`: a stable release's notes. `en.md` is the text on GitHub that the others translate. */
const folder = join(import.meta.dirname, "../notes");

/** By tag, then by language. */
export type Notes = Record<string, Record<string, string>>;

export function readNotes(): Notes {
  const notes: Notes = {};
  for (const tag of existsSync(folder) ? readdirSync(folder) : []) {
    if (tag.startsWith(".")) continue;
    notes[tag] = Object.fromEntries(
      readdirSync(join(folder, tag))
        .filter((file) => file.endsWith(".md"))
        .map((file) => [file.replace(/\.md$/, ""), readFileSync(join(folder, tag, file), "utf8")]),
    );
  }
  return notes;
}

const lines = (text: string) => text.trim().split("\n");
/** A line's place in the notes: a heading, a list item, a paragraph or a gap. */
const kind = (line: string) => /^(#{1,6}|-) /.exec(line)?.[1] ?? (line.trim() ? "text" : "");
const sorted = (text: string, pattern: RegExp) => (text.match(pattern) ?? []).sort().join(" ");

/** What is wrong with a translation of release notes, or nothing. */
export function noteProblem(english: string, translation: string): string | null {
  const [from, to] = [lines(english), lines(translation)];
  if (from.length !== to.length) return `has ${to.length} lines in place of ${from.length}`;
  for (const [index, line] of from.entries()) {
    const at = `line ${index + 1}`;
    if (kind(line) !== kind(to[index])) return `${at} is not a ${kind(line) || "gap"}`;
    for (const pattern of [/`[^`]+`/g, /https?:\/\/[^)\s]+/g]) {
      if (sorted(line, pattern) !== sorted(to[index], pattern)) return `${at} lost ${sorted(line, pattern)}`;
    }
    const numbers: string[] = to[index].match(/\d+/g) ?? [];
    const lost = line.match(/\d+/g)?.find((number) => !numbers.includes(number));
    if (lost) return `${at} lost the number ${lost}`;
    if (to[index].includes("—")) return `${at} has an em dash`;
    if (line.split(" ").length > 3 && line === to[index]) return `${at} is still in English`;
  }
  return null;
}

/** Every release in `notes` has every language; regional English reads `en.md`. */
export function notesProblems(languages: readonly string[], notes = readNotes()): string[] {
  const problems: string[] = [];
  const expected = languages.filter((language) => !language.startsWith("en"));
  for (const [tag, texts] of Object.entries(notes)) {
    if (!texts.en) problems.push(`notes/${tag}/en.md: missing`);
    for (const language of expected) {
      const problem = texts[language] ? noteProblem(texts.en ?? "", texts[language]) : "missing";
      if (problem) problems.push(`notes/${tag}/${language}.md: ${problem}`);
    }
    for (const language of Object.keys(texts)) {
      if (language !== "en" && !expected.includes(language)) problems.push(`notes/${tag}/${language}.md: not needed`);
    }
  }
  return problems;
}
