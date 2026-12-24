/** Release notes in the page's language. The build puts them in; the browser gets the English ones again from the API and
 * keeps a translation only while it is of that very text. */

/** Tells whether a translation still belongs to the English notes. */
export function fingerprint(notes: string): string {
  let hash = 5381;
  for (const character of notes.replace(/\r\n?/g, "\n").trim()) {
    hash = (Math.imul(hash, 33) ^ character.codePointAt(0)!) >>> 0;
  }
  return hash.toString(36);
}

/** By release tag: the translated notes as HTML and the fingerprint of their English text. */
export type TranslatedNotes = Record<string, { source: string; html: string }>;

/** The translations in the list the build wrote. */
export function translatedNotesIn(list: ParentNode): TranslatedNotes {
  return Object.fromEntries(
    [...list.querySelectorAll<HTMLElement>("[data-source]")].map((notes) => [
      notes.dataset.release!,
      { source: notes.dataset.source!, html: notes.innerHTML },
    ]),
  );
}

/** The latest release's notes in the page's language, for the landing page's card, or null while there are none. */
export function translatedLatestNotes(english: string): string | null {
  const saved = document.getElementById("latest-notes")?.textContent;
  if (!saved) return null;
  const { source, notes } = JSON.parse(saved) as { source: string; notes: string };
  return source === fingerprint(english) ? notes : null;
}
