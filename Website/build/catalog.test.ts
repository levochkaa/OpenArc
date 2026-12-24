import { expect, it } from "vitest";
import { catalogProblems, readTexts, translationProblem } from "./catalog";

it("has every text in every language of the apps", () => {
  expect(catalogProblems()).toEqual([]);
  expect(readTexts().texts.size).toBeGreaterThan(200);
});

it.each([
  ["no translation", "de", "Copy", undefined],
  ["no translation", "de", "Copy", " "],
  ['has "" in place of "{app}"', "de", "Get {app}", "Laden"],
  ['has "<b>" in place of "</b> <b>"', "de", "<b>Spaces</b>", "<b>Spaces"],
  ["lost the number 30", "de", "within 30 days", "in einem Monat"],
  ["has an em dash", "de", "Fast, open", "Schnell — offen"],
  ["has an arrow that points back; write ←", "ar", "All releases →", "كل الإصدارات →"],
  ["is still in English", "de", "Every command, one bar.", "Every command, one bar."],
] as const)("reports a translation that %s", (problem, language, text, translation) => {
  expect(translationProblem(language, text, translation)).toBe(problem);
});

it("lets a translation reorder, add digits and keep names", () => {
  expect(translationProblem("ko", "Imported in a minute with {name}.", "{name}: 1분")).toBeNull();
  expect(translationProblem("de", "App Store", "App Store")).toBeNull();
});
