import { expect, it } from "vitest";
import { noteProblem, notesProblems } from "./notes";

const english = "Runs `openarc` again.\n\n## Fixed\n\n- Tabs in 46 languages stay open.";
const german = "Startet `openarc` wieder.\n\n## Behoben\n\n- Tabs in 46 Sprachen bleiben offen.";

it("finds what a translation of release notes lost", () => {
  expect(noteProblem(english, german)).toBeNull();
  expect(noteProblem(english, german.replace("\n\n## Behoben", ""))).toContain("lines");
  expect(noteProblem(english, german.replace("## ", ""))).toBe("line 3 is not a ##");
  expect(noteProblem(english, german.replace("`openarc`", "OpenArc"))).toBe("line 1 lost `openarc`");
  expect(noteProblem(english, german.replace("46", "45"))).toBe("line 5 lost the number 46");
  expect(noteProblem(english, english.replace("Runs", "Startet").replace("Fixed", "Behoben"))).toBe(
    "line 5 is still in English",
  );
});

it("asks for a release's notes in every language but regional English", () => {
  const languages = ["en", "en-GB", "de", "fr"];
  expect(notesProblems(languages, { "v1.0-1": { en: english, de: german, "en-GB": english } })).toEqual([
    "notes/v1.0-1/fr.md: missing",
    "notes/v1.0-1/en-GB.md: not needed",
  ]);
});
