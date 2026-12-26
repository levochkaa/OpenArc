import { appStoreDevice, isAndroid } from "./releases/download";

export type ClipPlatform = "mac" | "windows" | "linux" | "ios" | "android";

/** The device whose clips a visitor sees first: the one the download button names. */
export function visitorPlatform(agent: string, maxTouchPoints = 0, touchFirst = false): ClipPlatform {
  if (appStoreDevice({ userAgent: agent, maxTouchPoints })) return "ios";
  if (isAndroid(agent, touchFirst)) return "android";
  if (/Windows/.test(agent)) return "windows";
  return /Linux|CrOS/.test(agent) ? "linux" : "mac";
}

/** The clips and texts of a phone and a tablet differ from a computer's. */
export function isMobile(platform: ClipPlatform) {
  return platform === "ios" || platform === "android";
}

/** Shortcuts are written for the Mac in every language; Windows and Linux press Ctrl. */
export function withShortcuts(platform: ClipPlatform, text: string) {
  return platform === "windows" || platform === "linux" ? text.replace(/⌘(?=\p{L})/gu, "Ctrl+") : text;
}
