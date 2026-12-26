import { useEffect, useRef, useState } from "react";
import { type ClipPlatform, isMobile } from "./clipPlatform";
import { useInBrowser, useSite } from "./i18n/site";

const clipFolders: Record<ClipPlatform, string> = {
  mac: "/videos",
  windows: "/videos/windows",
  linux: "/videos/linux",
  ios: "/videos/ios",
  android: "/videos/android",
};

interface ClipProps {
  name: string;
  label: string;
  platform: ClipPlatform;
  first?: boolean;
}

/** A clip staged from captures of OpenArc itself. It plays only while in view, and not at all for people who ask for less
 * motion. Its poster and film load a screen ahead, so it is ready when the page scrolls to it; `first` loads them at once.
 * The build names no files: it does not know which device's clip to load. */
export function Clip(props: ClipProps) {
  // Another device's film needs a video element of its own: changed sources alone load nothing.
  return <Player key={props.platform} {...props} />;
}

function Player({ name, label, platform, first = false }: ClipProps) {
  const { t } = useSite();
  const inBrowser = useInBrowser();
  const file = `${clipFolders[platform]}/${name}`;
  const reduced = inBrowser && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true;
  const video = useRef<HTMLVideoElement>(null);
  const [stopped, setStopped] = useState(false);
  const [seen, setSeen] = useState(first);
  const near = inBrowser && (seen || typeof IntersectionObserver === "undefined");
  useEffect(() => {
    if (near || !video.current) {
      return;
    }
    const observer = new IntersectionObserver(([entry]) => entry.isIntersecting && setSeen(true), {
      rootMargin: "100% 0px",
    });
    observer.observe(video.current);
    return () => observer.disconnect();
  }, [near]);
  useEffect(() => {
    const element = video.current;
    if (!element || !near || reduced || stopped || typeof IntersectionObserver === "undefined") {
      return;
    }
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (entry.isIntersecting) {
          // Low Power Mode may refuse to play; the poster stays then.
          element.play().catch(() => {});
        } else {
          element.pause();
        }
      },
      { threshold: 0.25 },
    );
    observer.observe(element);
    return () => {
      observer.disconnect();
      element.pause();
    };
  }, [near, reduced, stopped]);

  return (
    <div className={`clip clip-${name}${isMobile(platform) ? " is-mobile" : ""}`}>
      <video
        aria-label={label}
        controls={reduced}
        loop
        muted
        playsInline
        poster={near ? `${file}-poster.webp` : undefined}
        preload={near && !reduced ? "auto" : "none"}
        ref={video}
      >
        {inBrowser && (
          <>
            <source src={`${file}-av1.mp4`} type={'video/mp4; codecs="av01.0.09M.08"'} />
            <source src={`${file}-hevc.mp4`} type={'video/mp4; codecs="hvc1.1.6.L123.B0"'} />
          </>
        )}
      </video>
      {!reduced && (
        <button
          aria-label={stopped ? t("Play this clip") : t("Pause this clip")}
          type="button"
          onClick={() => setStopped(!stopped)}
        >
          <svg aria-hidden="true" viewBox="0 0 16 16">
            <path d={stopped ? "M4 2.5v11l9-5.5z" : "M4 3h3v10H4zM9 3h3v10H9z"} />
          </svg>
        </button>
      )}
    </div>
  );
}
