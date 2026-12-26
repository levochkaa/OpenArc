import { readdirSync } from "node:fs";
import { join } from "node:path";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import App, { appStoreDevice } from "./App";
import { DownloadPage } from "./download/DownloadPage";
import { fingerprint } from "./releases/translation";
import { Topbar } from "./Topbar";

const releasesApiUrl = "https://api.openarcbrowser.app/v1/releases";

const releaseResponse = {
  releases: [
    {
      id: 101,
      tagName: "v1.4.0",
      name: "OpenArc 1.4",
      channel: "stable",
      publishedAt: "2026-05-20T12:00:00.000Z",
      htmlURL: "https://github.com/levochkaa/OpenArc/releases/tag/v1.4.0",
      notes: "Workspace polish and signed update fixes.\n\n## Tabs\n\n- Typed `localhost:3000` opens.",
      assets: [
        {
          id: 200,
          name: "OpenArc-1.4.0.sha256",
          contentType: "text/plain",
          size: 96,
          downloadCount: 4,
          downloadURL: "https://api.openarcbrowser.app/downloads/OpenArc-1.4.0.sha256",
        },
        {
          id: 201,
          name: "OpenArc-1.4.0.dmg",
          contentType: "application/x-apple-diskimage",
          size: 125_829_120,
          downloadCount: 42,
          downloadURL: "https://api.openarcbrowser.app/downloads/OpenArc-1.4.0.dmg",
        },
      ],
    },
    {
      id: 102,
      tagName: "v1.5.0-beta.1",
      name: "OpenArc 1.5 Beta 1",
      channel: "beta",
      publishedAt: "2026-05-25T12:00:00.000Z",
      htmlURL: "https://github.com/levochkaa/OpenArc/releases/tag/v1.5.0-beta.1",
      notes: "",
      assets: [],
    },
  ],
};

function mockFetchResponse(body: unknown, ok = true) {
  const fetchMock = vi.fn().mockResolvedValue({
    ok,
    status: ok ? 200 : 500,
    json: () => Promise.resolve(body),
  });

  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

describe("App", () => {
  beforeEach(() => {
    vi.stubGlobal("fetch", vi.fn());
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("renders the landing hero while releases are loading", () => {
    vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {})));

    render(<App />);

    expect(screen.getByRole("heading", { name: /the browser you loved, still open/i })).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: /primary/i })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /download for macos/i })).toHaveAttribute(
      "href",
      "https://github.com/levochkaa/OpenArc/releases/latest",
    );
    expect(screen.queryByRole("heading", { name: /what’s new/i })).not.toBeInTheDocument();
  });

  it("keeps the same links in the landing page and static release notes navigation", () => {
    vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {})));
    render(<App />);
    const landing = screen.getByRole("navigation", { name: "Primary" });
    const releases = document.createElement("div");
    releases.innerHTML = renderToStaticMarkup(
      <Topbar downloadUrl="https://github.com/levochkaa/OpenArc/releases/latest" onReleases />,
    );
    const links = (root: HTMLElement) =>
      within(root).getAllByRole("link").map((a) => [a.getAttribute("aria-label") ?? a.textContent, a.getAttribute("href")]);
    expect(links(releases)).toEqual(links(landing));
    expect(within(releases).getByRole("link", { name: "OpenArc home" })).toHaveAttribute("href", "/");
    expect(within(releases).getByRole("link", { current: "page" })).toHaveAttribute("href", "/releases/");
    expect(within(landing).queryByRole("link", { current: "page" })).toBeNull();
  });

  it("makes the App Store the main download on iPhone and links every download under it", () => {
    vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {})));
    vi.stubGlobal("navigator", {
      userAgent:
        "Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.1 Mobile/15E148 Safari/604.1",
      maxTouchPoints: 5,
    });

    render(<App />);

    const actions = screen.getByLabelText("Download actions");
    const [primary, all] = within(actions).getAllByRole("link");
    expect(primary).toHaveTextContent("Download for iPhone");
    expect(primary).toHaveClass("button");
    expect(primary).toHaveAttribute("href", "https://apps.apple.com/app/openarc/id6832347016");
    expect(all).toHaveTextContent("All downloads");
    expect(all).not.toHaveClass("button");
    expect(all).toHaveAttribute("href", "/download/");
  });

  it("tells iPhone and iPad from a Mac", () => {
    const mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)";
    expect(appStoreDevice({ userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X)", maxTouchPoints: 5 })).toBe("iPhone");
    expect(appStoreDevice({ userAgent: "Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X)", maxTouchPoints: 5 })).toBe("iPad");
    expect(appStoreDevice({ userAgent: mac, maxTouchPoints: 5 })).toBe("iPad");
    expect(appStoreDevice({ userAgent: mac, maxTouchPoints: 0 })).toBeNull();
  });

  it("links the iPhone and iPad app on the App Store from the hero, the top bar and the footer", () => {
    vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {})));

    render(<App />);

    const appStoreUrl = "https://apps.apple.com/app/openarc/id6832347016";
    expect(screen.getByRole("link", { name: /openarc for iphone and ipad is out now/i })).toHaveAttribute(
      "href",
      appStoreUrl,
    );
    const nav = screen.getByRole("navigation", { name: /primary/i });
    expect(within(nav).getByRole("link", { name: "App Store" })).toHaveAttribute("href", appStoreUrl);
    const footer = screen.getByRole("contentinfo");
    expect(within(footer).getByRole("link", { name: "App Store" })).toHaveAttribute("href", appStoreUrl);
  });

  it("shows Peek, Boosts and Picture in Picture as cards with their own clips", () => {
    vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {})));

    render(<App />);

    const section = screen.getByRole("heading", { name: /stay right where you are/i }).closest("section");
    expect(section).not.toBeNull();
    const cards = within(section as HTMLElement).getAllByRole("listitem");
    expect(cards.map((card) => within(card).getByRole("heading").textContent)).toEqual([
      "Peek",
      "Boosts",
      "Picture in Picture",
    ]);
    expect(
      cards.map((card) => [...card.querySelectorAll("source")].map((source) => source.getAttribute("src"))),
    ).toEqual([
      ["/videos/peek-av1.mp4", "/videos/peek-hevc.mp4"],
      ["/videos/boost-av1.mp4", "/videos/boost-hevc.mp4"],
      ["/videos/pip-av1.mp4", "/videos/pip-hevc.mp4"],
    ]);
  });

  const devices = {
    iPhone: { userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X)", maxTouchPoints: 5 },
    iPad: { userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15", maxTouchPoints: 5 },
    Android: { userAgent: "Mozilla/5.0 (Linux; Android 16; Pixel 10)", maxTouchPoints: 5 },
    Windows: { userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)", maxTouchPoints: 0 },
    Linux: { userAgent: "Mozilla/5.0 (X11; Linux x86_64)", maxTouchPoints: 0 },
    Mac: { userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", maxTouchPoints: 0 },
  };
  const clipFiles = (container: HTMLElement) =>
    [...container.querySelectorAll("video source:first-child")].map((source) => source.getAttribute("src"));
  const computerClips = ["hero", "sidebar", "spaces", "command", "split", "peek", "boost", "pip"];
  const mobileClips = ["hero", "bar", "spaces", "search", "tablet", "cards", "reader"];

  it.each([
    ["iPhone", "iPhone & iPad", "/videos/ios", mobileClips],
    ["iPad", "iPhone & iPad", "/videos/ios", mobileClips],
    ["Android", "Android", "/videos/android", mobileClips],
    ["Windows", "Windows", "/videos/windows", computerClips],
    ["Linux", "Linux", "/videos/linux", computerClips],
    ["Mac", "Mac", "/videos", computerClips],
  ] as const)("shows a visitor on %s the clips of that device", (device, pressed, folder, names) => {
    vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {})));
    vi.stubGlobal("navigator", devices[device]);
    const { container } = render(<App />);
    expect(clipFiles(container)).toEqual(names.map((name) => `${folder}/${name}-av1.mp4`));
    const choice = screen.getByRole("group", { name: "Device in the clips" });
    expect(within(choice).getByRole("button", { pressed: true })).toHaveTextContent(pressed);
  });

  it("shows another device's clips and texts on request, and keeps the download for this one", () => {
    vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {})));
    vi.stubGlobal("navigator", devices.iPhone);
    const { container } = render(<App />);
    expect(screen.getByRole("heading", { name: "Room for every tab." })).toBeInTheDocument();

    const player = container.querySelector("video");
    fireEvent.click(screen.getByRole("button", { name: "Windows" }));
    expect(clipFiles(container)).toEqual(computerClips.map((name) => `/videos/windows/${name}-av1.mp4`));
    // A video element keeps playing its first file when only its sources change.
    expect(container.querySelector("video")).not.toBe(player);
    expect(screen.queryByRole("heading", { name: "Room for every tab." })).toBeNull();
    expect(screen.getByRole("link", { name: "Download for iPhone" })).toBeInTheDocument();
    expect(container).toHaveTextContent("Press Ctrl+T for tabs");
    expect(container).toHaveTextContent("Ctrl+O keeps the tab");
    expect(container).not.toHaveTextContent("⌘");

    fireEvent.click(screen.getByRole("button", { name: "Mac" }));
    expect(container).toHaveTextContent("Press ⌘T for tabs");
  });

  it("names no clip in the built page, which does not know the device", () => {
    const page = document.createElement("div");
    page.innerHTML = renderToStaticMarkup(<App />);
    expect(page.querySelectorAll("video")).toHaveLength(8);
    expect(page.querySelector("source, video[poster]")).toBeNull();
  });

  it("has every file of every clip", () => {
    const folder = join(import.meta.dirname, "../public/videos");
    const files = [["", computerClips], ["windows/", computerClips], ["linux/", computerClips], ["ios/", mobileClips], ["android/", mobileClips]] as const;
    const expected = files.flatMap(([device, names]) =>
      names.flatMap((name) => ["av1.mp4", "hevc.mp4", "poster.webp"].map((end) => `${device}${name}-${end}`)),
    );
    const found = readdirSync(folder, { recursive: true, encoding: "utf8" }).filter((file) => /\.\w+$/.test(file));
    expect(found.sort()).toEqual(expected.sort());
  });

  it("loads a clip a screen ahead and plays it only while it is in view", () => {
    vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {})));
    const watches: { element: Element; report: (isIntersecting: boolean) => void }[] = [];
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(private callback: (entries: { isIntersecting: boolean }[]) => void) {}
        observe(element: Element) {
          watches.push({
            element,
            report: (isIntersecting) => act(() => this.callback([{ isIntersecting }])),
          });
        }
        disconnect() {}
      },
    );
    const play = vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue();
    const pause = vi.spyOn(HTMLMediaElement.prototype, "pause").mockReturnValue();

    const { container } = render(<App />);
    const [hero, ...rest] = container.querySelectorAll("video");
    const pip = rest[6];
    const watch = (element: Element) => watches.filter((candidate) => candidate.element === element).at(-1)!;

    // The first clip loads with the page, the others wait.
    expect(hero).toHaveAttribute("preload", "auto");
    expect(hero).toHaveAttribute("poster", "/videos/hero-poster.webp");
    expect(rest).toHaveLength(7);
    for (const video of rest) {
      expect(video).toHaveAttribute("preload", "none");
      expect(video).not.toHaveAttribute("poster");
    }

    watch(pip).report(true);
    expect(pip).toHaveAttribute("preload", "auto");
    expect(pip).toHaveAttribute("poster", "/videos/pip-poster.webp");
    expect(play).not.toHaveBeenCalled();

    watch(pip).report(true);
    expect(play.mock.contexts).toEqual([pip]);
    watch(pip).report(false);
    expect(pause.mock.contexts).toEqual([pip]);

    const clip = pip.closest(".clip") as HTMLElement;
    const before = watches.length;
    fireEvent.click(within(clip).getByRole("button", { name: "Pause this clip" }));
    expect(watches).toHaveLength(before);
    fireEvent.click(within(clip).getByRole("button", { name: "Play this clip" }));
    expect(watches).toHaveLength(before + 1);
    play.mockRestore();
    pause.mockRestore();
  });

  it("never downloads a beta and hides the release list until a stable release ships", async () => {
    mockFetchResponse({
      releases: [
        {
          ...releaseResponse.releases[1],
          id: 3,
          assets: [
            {
              id: 300,
              name: "OpenArc-0.3.0-3.zip",
              contentType: "application/zip",
              size: 120_000_000,
              downloadCount: 1,
              downloadURL: "https://api.openarcbrowser.app/downloads/OpenArc-0.3.0-3.zip",
            },
          ],
        },
        { ...releaseResponse.releases[1], id: 2 },
      ],
    });

    render(<App />);

    await waitFor(() => {
      expect(fetch).toHaveBeenCalled();
    });
    expect(screen.getByRole("link", { name: /download for macos/i })).toHaveAttribute(
      "href",
      "https://github.com/levochkaa/OpenArc/releases/latest",
    );
    expect(screen.queryByRole("heading", { name: /what’s new/i })).not.toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Releases" })).toHaveAttribute("href", "/releases/");
  });

  it("lists stable releases without betas or downloads and points download actions at the latest stable", async () => {
    const fetchMock = mockFetchResponse(releaseResponse);
    const installerDownloadURL = "https://api.openarcbrowser.app/downloads/OpenArc-1.4.0.dmg";

    render(<App />);

    expect(fetchMock).toHaveBeenCalledWith(releasesApiUrl, expect.objectContaining({ signal: expect.any(AbortSignal) }));

    const releaseCard = (await screen.findByRole("heading", { name: "OpenArc 1.4" })).closest("article");
    expect(releaseCard).not.toBeNull();
    expect(screen.getByRole("link", { name: "Releases" })).toHaveAttribute("href", "/releases/");
    expect(within(releaseCard!).getByText("Latest")).toBeInTheDocument();
    expect(within(releaseCard!).getByText("Workspace polish and signed update fixes.")).toBeInTheDocument();
    expect(within(releaseCard!).queryByRole("heading", { name: "Tabs" })).not.toBeInTheDocument();
    expect(within(releaseCard!).queryByRole("listitem")).not.toBeInTheDocument();

    expect(within(releaseCard!).getByRole("link", { name: "More about OpenArc 1.4" })).toHaveAttribute(
      "href",
      "/releases/#1.4.0",
    );
    expect(screen.queryByRole("heading", { name: "OpenArc 1.5 Beta 1" })).not.toBeInTheDocument();

    expect(screen.getByRole("link", { name: /download for macos/i })).toHaveAttribute("href", installerDownloadURL);
    expect(within(screen.getByRole("navigation", { name: /primary/i })).getByRole("link", { name: "Download" })).toHaveAttribute(
      "href",
      installerDownloadURL,
    );
    expect(screen.getByRole("link", { name: /download latest/i })).toHaveAttribute("href", installerDownloadURL);
  });

  it("shows the latest stable release alone and links to the rest", async () => {
    const stable = releaseResponse.releases[0];
    mockFetchResponse({
      releases: [1, 2, 3, 4, 5].map((minor) => ({
        ...stable,
        id: minor,
        name: `OpenArc 1.${6 - minor}`,
      })),
    });

    render(<App />);

    expect(await screen.findByRole("heading", { name: "OpenArc 1.5" })).toBeInTheDocument();
    expect(screen.getAllByRole("article")).toHaveLength(1);
    expect(screen.queryByRole("button", { name: /more/i })).not.toBeInTheDocument();
    expect(screen.getByRole("link", { name: /all releases/i })).toHaveAttribute("href", "/releases/");
  });

  it("shows the latest notes in the page's language until the English ones change", async () => {
    mockFetchResponse(releaseResponse);
    const saved = document.head.appendChild(document.createElement("script"));
    saved.type = "application/json";
    saved.id = "latest-notes";
    const write = (source: string) => {
      saved.textContent = JSON.stringify({ source: fingerprint(source), notes: "Aufgeräumt.\n\n## Tabs" });
    };
    write(releaseResponse.releases[0].notes);
    const page = render(<App />);
    expect(await screen.findByText("Aufgeräumt.")).not.toHaveAttribute("lang");
    page.unmount();

    write("Older notes.");
    render(<App />);
    expect(await screen.findByText(/Workspace polish/)).toHaveAttribute("lang", "en");
    saved.remove();
  });

  it("points primary download actions at the DMG asset when a non-DMG asset is listed first", async () => {
    mockFetchResponse({
      releases: [
        {
          ...releaseResponse.releases[0],
          assets: [
            {
              id: 202,
              name: "OpenArc-1.4.0-symbols.zip",
              contentType: "application/zip",
              size: 8_388_608,
              downloadCount: 7,
              downloadURL: "https://api.openarcbrowser.app/downloads/OpenArc-1.4.0-symbols.zip",
            },
            {
              id: 203,
              name: "OpenArc-1.4.0.dmg",
              contentType: "application/x-apple-diskimage",
              size: 125_829_120,
              downloadCount: 42,
              downloadURL: "https://api.openarcbrowser.app/downloads/OpenArc-1.4.0.dmg",
            },
          ],
        },
      ],
    });

    render(<App />);

    await waitFor(() => {
      expect(screen.getByRole("link", { name: /download for macos/i })).toHaveAttribute(
        "href",
        "https://api.openarcbrowser.app/downloads/OpenArc-1.4.0.dmg",
      );
    });
    expect(screen.getByRole("link", { name: /download latest/i })).toHaveAttribute(
      "href",
      "https://api.openarcbrowser.app/downloads/OpenArc-1.4.0.dmg",
    );
  });

  const editionAsset = (name: string, id: number, editionName: string) => ({
    id,
    name,
    contentType: "application/x-apple-diskimage",
    size: 125_829_120,
    downloadCount: 1,
    downloadURL: `https://api.openarcbrowser.app/downloads/${name}`,
    edition: editionName,
  });

  it("points primary download actions at the chrome edition's DMG when other editions are listed first", async () => {
    mockFetchResponse({
      releases: [
        {
          ...releaseResponse.releases[0],
          assets: [
            editionAsset("OpenArc-WebKit-1.4.0-9.dmg", 204, "webkit"),
            editionAsset("OpenArc-Ladybird-1.4.0-9.dmg", 205, "ladybird"),
            editionAsset("OpenArc-Full-1.4.0-9.dmg", 206, "full"),
            editionAsset("OpenArc-CEF-1.4.0-9.dmg", 208, "cef"),
            editionAsset("OpenArc-Chrome-1.4.0-9.dmg", 207, "chrome"),
          ],
        },
      ],
    });

    render(<App />);

    await waitFor(() => {
      expect(screen.getByRole("link", { name: /download for macos/i })).toHaveAttribute(
        "href",
        "https://api.openarcbrowser.app/downloads/OpenArc-Chrome-1.4.0-9.dmg",
      );
    });
  });

  it("keeps the last Chrome installer when newer releases only ship other editions", async () => {
    mockFetchResponse({
      releases: [
        {
          ...releaseResponse.releases[0],
          assets: [
            editionAsset("OpenArc-WebKit-1.4.0-9.dmg", 204, "webkit"),
            editionAsset("OpenArc-Full-1.4.0-9.dmg", 206, "full"),
            editionAsset("OpenArc-CEF-1.4.0-9.dmg", 208, "cef"),
          ],
        },
        {
          ...releaseResponse.releases[0],
          id: 100,
          assets: [editionAsset("OpenArc-Chrome-1.3.0-7.dmg", 209, "chrome")],
        },
      ],
    });

    render(<App />);

    await waitFor(() => {
      expect(screen.getByRole("link", { name: /download for macos/i })).toHaveAttribute(
        "href",
        "https://api.openarcbrowser.app/downloads/OpenArc-Chrome-1.3.0-7.dmg",
      );
    });
  });

  it("skips newer stable releases without a Mac download", async () => {
    const stable = releaseResponse.releases[0];
    const installer = {
      ...stable.assets[1],
      name: "OpenArc-Windows-1.5.0-9-arm64-setup.exe",
      platform: "windows",
      contentType: "application/octet-stream",
      downloadURL: "https://example.test/arm64-setup.exe",
    };
    mockFetchResponse({
      releases: [
        { ...stable, id: 500, name: "Windows installer", assets: [installer] },
        {
          ...stable,
          id: 400,
          name: "Linux archive",
          assets: [{ ...installer, platform: "linux", name: "linux.tar.gz", downloadURL: "https://example.test/linux" }],
        },
        { ...stable, id: 300, name: "Checksums", assets: [stable.assets[0]] },
        stable,
      ],
    });

    render(<App />);

    await waitFor(() => {
      expect(screen.getByRole("link", { name: /download for macos/i })).toHaveAttribute(
        "href",
        stable.assets[1].downloadURL,
      );
    });
    expect(screen.getByRole("link", { name: /download latest/i })).toHaveAttribute("href", stable.assets[1].downloadURL);
  });

  it("shows one package manager's command at a time and copies it", async () => {
    vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {})));
    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal("navigator", { userAgent: "Mozilla/5.0 (X11; Linux x86_64)", maxTouchPoints: 0, clipboard: { writeText } });

    render(<DownloadPage />);

    const packages = within(screen.getByRole("region", { name: "Or install from a terminal" }));
    expect(packages.getByRole("button", { pressed: true })).toHaveTextContent("Arch & Omarchy");
    fireEvent.click(packages.getByRole("button", { name: "Homebrew" }));
    expect(packages.getByRole("button", { pressed: true })).toHaveTextContent("Homebrew");
    expect(packages.queryByText(/makepkg/)).not.toBeInTheDocument();
    fireEvent.click(packages.getByRole("button", { name: "Copy" }));
    expect(await packages.findByRole("button", { name: "Copied" })).toBeInTheDocument();
    expect(writeText).toHaveBeenCalledWith("brew install levochkaa/tap/openarc");
    fireEvent.click(packages.getByRole("button", { name: "Nix" }));
    expect(packages.getByRole("button", { name: "Copy" })).toBeInTheDocument();
  });

  it("keeps the download working when the releases API fails", async () => {
    mockFetchResponse({}, false);

    render(<App />);

    await waitFor(() => {
      expect(screen.getByRole("link", { name: /download latest/i })).toHaveAttribute(
        "href",
        "https://github.com/levochkaa/OpenArc/releases/latest",
      );
    });
    expect(screen.queryByRole("heading", { name: /what’s new/i })).not.toBeInTheDocument();
  });
});

it("uses the Windows ARM download in every primary link and lists every installer on the download page", async () => {
  const release = releaseResponse.releases[0];
  const names = [
    "OpenArc-Windows-0.6.0-40-arm64-setup.exe", "OpenArc-Windows-0.6.0-40-x64-setup.exe",
    "OpenArc-Linux-0.6.0-40-x86_64.AppImage", "openarc_0.6.0.40-1_amd64.deb", "openarc-0.6.0.40-1.x86_64.rpm",
    ...["Chrome", "WebKit", "Full", "Ladybird"].map((edition) => `OpenArc-${edition}-0.6.0-40.dmg`),
  ];
  const assets = names.map((name) => ({
    name, contentType: "application/octet-stream", downloadURL: "/" + name,
    edition: name.endsWith(".dmg") ? name.split("-")[1].toLowerCase() : null,
  }));
  vi.stubGlobal("navigator", {
    userAgent: "Windows NT 10.0; Win64; x64",
    userAgentData: { getHighEntropyValues: async () => ({ architecture: "arm" }) },
  });
  mockFetchResponse({ releases: [{ ...release, assets }] });
  try {
    const landing = render(<App />);
    const primary = await screen.findByRole("link", { name: "Download for Windows ARM64" });
    expect(primary).toHaveAttribute("href", assets[0].downloadURL);
    for (const name of ["Download", "Download latest"]) {
      expect(screen.getByRole("link", { name })).toHaveAttribute("href", assets[0].downloadURL);
    }
    for (const link of screen.getAllByRole("link", { name: "All downloads" })) {
      expect(link).toHaveAttribute("href", "/download/");
    }
    landing.unmount();

    // Of the Mac editions, the page offers Chrome alone.
    render(<DownloadPage />);
    const windows = await screen.findByRole("region", { name: "Windows" });
    expect(await within(windows).findByText("This device")).toBeInTheDocument();
    const links = within(screen.getByRole("main")).getAllByRole("link");
    expect(links.map((a) => a.getAttribute("href")).sort()).toEqual(
      [...assets.slice(0, 6).map((asset) => asset.downloadURL), "https://apps.apple.com/app/openarc/id6832347016"].sort(),
    );
    expect(links.filter((a) => a.classList.contains("is-primary")).map((a) => a.getAttribute("href"))).toEqual([
      assets[0].downloadURL,
    ]);
  } finally {
    vi.unstubAllGlobals();
  }
});

it("offers the other editions' installers once someone asks for them", async () => {
  const names = [
    "OpenArc-Chrome-0.6.2-48-arm64.dmg", "OpenArc-Full-0.6.2-48-arm64.dmg", "OpenArc-WebKit-0.6.2-48-arm64.dmg",
    "OpenArc-Windows-Chrome-0.6.2-48-x64-setup.exe", "OpenArc-Windows-WebView2-0.6.2-48-x64-setup.exe",
    "openarc_0.6.2.48-1_amd64.deb", "openarc-webkitgtk_0.6.2.48-1_amd64.deb",
  ];
  const edition = (name: string) => (/Full/.test(name) ? "full" : /Web/i.test(name) ? "webkit" : /^OpenArc/.test(name) ? "chrome" : null);
  const assets = names.map((name) => ({ name, contentType: "", downloadURL: "/" + name, edition: edition(name) }));
  vi.stubGlobal("navigator", { userAgent: "Windows NT 10.0; Win64; x64" });
  mockFetchResponse({ releases: [{ ...releaseResponse.releases[0], assets }] });
  const installers = () =>
    [...document.querySelectorAll(".download-computers a")].map((link) => link.getAttribute("href")?.slice(1));
  try {
    render(<DownloadPage />);
    const toggle = await screen.findByRole("button", { name: "Edition: Chrome" });
    expect(screen.queryByRole("button", { name: "WebKit" })).not.toBeInTheDocument();
    expect(installers()).toEqual([names[0], names[3], names[5]]);

    fireEvent.click(toggle);
    fireEvent.click(screen.getByRole("button", { name: "WebKit" }));
    expect(installers()).toEqual([names[2], names[4], names[6]]);
    expect(document.querySelector(".is-primary")).toHaveAttribute("href", "/" + names[4]);
    expect(screen.getByRole("button", { name: "Edition: WebKit" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Full" }));
    expect(installers()).toEqual([names[1]]);
  } finally {
    vi.unstubAllGlobals();
  }
});

it("points the download page to GitHub when the release list does not load", async () => {
  mockFetchResponse({}, false);
  try {
    render(<DownloadPage />);
    expect(screen.getByRole("status")).toHaveTextContent("Loading");
    expect(await screen.findByRole("link", { name: "GitHub" })).toHaveAttribute(
      "href",
      "https://github.com/levochkaa/OpenArc/releases/latest",
    );
    expect(screen.getByRole("link", { name: "Open App Store" })).toBeInTheDocument();
  } finally {
    vi.unstubAllGlobals();
  }
});

describe("Android", () => {
  const apk = {
    id: 929881339,
    name: "OpenArc-Android-0.6.2-42-arm64.apk",
    contentType: "application/vnd.android.package-archive",
    size: 213_295_736,
    downloadCount: 0,
    downloadURL: "https://api.openarcbrowser.app/v1/releases/assets/929881339/OpenArc-Android-0.6.2-42-arm64.apk",
    platform: "macos",
  };
  const android = {
    ...releaseResponse.releases[0], id: 103, tagName: "v0.6.2-42", name: "OpenArc 0.6.2 (42)",
    publishedAt: "2026-05-26T12:00:00.000Z", assets: [apk],
  };
  const phone = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 Chrome/160.0.0.0 Mobile Safari/537.36";
  const sections = () => within(screen.getByRole("main")).getAllByRole("region").map((region) => region.getAttribute("aria-label"));

  afterEach(() => {
    vi.unstubAllGlobals();
    document.getElementById("download-assets")?.remove();
  });

  it("offers the APK first on an Android phone", async () => {
    vi.stubGlobal("navigator", { userAgent: phone, maxTouchPoints: 5 });
    mockFetchResponse({ releases: [android, releaseResponse.releases[0]] });

    const landing = render(<App />);
    expect(await screen.findByRole("link", { name: "Download for Android" })).toHaveAttribute("href", apk.downloadURL);
    expect(screen.getByRole("link", { name: /openarc for android is out now/i })).toHaveAttribute("href", "/download/");
    landing.unmount();

    render(<DownloadPage />);
    const ticket = within(await screen.findByRole("region", { name: "Android" }));
    expect(sections().slice(0, 3)).toEqual(["Android", "iPhone & iPad", "macOS"]);
    expect(ticket.queryByText(/0\.6\.2/)).not.toBeInTheDocument();
    expect(ticket.getByRole("link", { name: /arm64 APK\s*213 MB/ })).toHaveClass("is-primary");
  });

  it("lists the APK after the other platforms on a computer", async () => {
    mockFetchResponse({ releases: [android, releaseResponse.releases[0]] });

    render(<DownloadPage />);
    const ticket = within(await screen.findByRole("region", { name: "Android" }));
    expect(sections().slice(0, 3)).toEqual(["macOS", "iPhone & iPad", "Android"]);
    expect(ticket.getByRole("link")).toHaveAttribute("href", apk.downloadURL);
    expect(ticket.getByRole("link")).not.toHaveClass("is-primary");
  });

  it("does not take the place of the latest release for computers", async () => {
    mockFetchResponse({ releases: [android, releaseResponse.releases[0]] });

    render(<App />);
    expect(await screen.findByRole("heading", { name: "OpenArc 1.4" })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: android.name })).not.toBeInTheDocument();
  });

  it("offers the APK built into the page when the releases API fails", async () => {
    vi.stubGlobal("navigator", { userAgent: phone, maxTouchPoints: 5 });
    const bundled = document.createElement("script");
    bundled.id = "download-assets";
    bundled.type = "application/json";
    bundled.textContent = JSON.stringify([android]);
    document.head.append(bundled);
    mockFetchResponse({}, false);

    render(<App />);
    expect(screen.getByRole("link", { name: "Download for Android" })).toHaveAttribute("href", apk.downloadURL);
  });
});
