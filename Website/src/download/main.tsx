import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles.css";
import "./download.css";
import { DownloadPage } from "./DownloadPage";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <DownloadPage />
  </StrictMode>,
);
