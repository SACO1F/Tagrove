import type { Bootstrap } from "./api";
import { configureLanguage } from "./i18n";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { accentColors, DEFAULT_ACCENT_COLOR } from "./design/accents";

export { accentColors, DEFAULT_ACCENT_COLOR };

export function applyAppearance(settings: Bootstrap["settings"]) {
  configureLanguage(settings.language);
  const english = settings.language === "en";
  const floating = new URLSearchParams(location.search).has("floating");
  const title = english
    ? floating
      ? "Tagrove · Tags"
      : "Tagrove"
    : floating
      ? "拾签 · 标签浮窗"
      : "拾签";
  if (document.title !== title) {
    document.title = title;
    if ("__TAURI_INTERNALS__" in window)
      void getCurrentWindow().setTitle(title).catch(console.error);
  }
  const root = document.documentElement;
  const size = settings.uiFontSize;
  const fontSize =
    typeof size === "number" &&
    Number.isInteger(size) &&
    size >= 12 &&
    size <= 16
      ? size
      : 13;
  root.style.setProperty("--ui-font-scale", String(fontSize / 13));
  const accent =
    settings.accentColor && settings.accentColor in accentColors
      ? settings.accentColor
      : DEFAULT_ACCENT_COLOR;
  root.dataset.accent = accent;
  root.style.setProperty("--accent-light", accentColors[accent].light);
  root.style.setProperty("--accent-dark", accentColors[accent].dark);
}
