import { type ComponentType, StrictMode } from "react";
import { hydrateRoot } from "react-dom/client";
import { SiteProvider, siteFromDocument } from "./i18n/site";

/** Takes over the page the build wrote into `#root`. */
export function hydrate(Page: ComponentType) {
  hydrateRoot(
    document.getElementById("root")!,
    <StrictMode>
      <SiteProvider value={siteFromDocument()}>
        <Page />
      </SiteProvider>
    </StrictMode>,
  );
}
