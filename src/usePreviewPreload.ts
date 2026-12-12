import { useEffect, type RefObject } from "react";
import { api, type LocalFile } from "./api";

let backgroundBusy = false;
const attempted = new Map<string, number>();
function stamp(file: LocalFile) {
  return `${file.id}:${file.revision}:${file.identity}:${file.status}`;
}
function eligible(file: LocalFile) {
  if (
    file.status !== "available" ||
    file.kind === "web" ||
    file.bytes < 0 ||
    /^(\\\\|\/\/)/.test(file.path)
  )
    return false;
  if (file.kind === "image") return file.bytes <= 16 * 1024 * 1024;
  if (file.kind === "pdf") return file.bytes <= 8 * 1024 * 1024;
  if (/^(md|markdown|txt|log)$/i.test(file.extension))
    return file.bytes <= 1024 * 1024;
  if (/^(html|htm)$/i.test(file.extension)) return file.bytes <= 200 * 1024;
  return (
    /^(docx|xlsx|pptx|csv|tsv)$/i.test(file.extension) &&
    file.bytes <= 4 * 1024 * 1024
  );
}

/** Observe existing virtual cards; never mount hidden readers or measure them per frame. */
export function usePreviewPreload(
  root: RefObject<HTMLDivElement | null>,
  files: LocalFile[],
  view: string,
  active: boolean,
) {
  useEffect(() => {
    const element = root.current;
    if (!active || !element || !window.IntersectionObserver) return;
    const byId = new Map(files.filter(eligible).map((f) => [f.id, f]));
    if (!byId.size) return;
    let disposed = false,
      timer: ReturnType<typeof setTimeout> | undefined,
      idle: number | undefined;
    let priority = "";
    const visible = new Set<string>(),
      observed = new Set<Element>();
    const allowed = () =>
      !disposed &&
      document.visibilityState === "visible" &&
      element.clientHeight > 0;
    const candidates = () =>
      [priority, ...visible]
        .filter(
          (id, i, ids) =>
            visible.has(id) && byId.has(id) && ids.indexOf(id) === i,
        )
        .slice(0, 8);
    function cancel() {
      clearTimeout(timer);
      if (idle !== undefined) window.cancelIdleCallback?.(idle);
      idle = undefined;
    }
    function schedule(delay = 650) {
      cancel();
      if (!allowed()) return;
      timer = setTimeout(() => {
        if (!allowed()) return;
        if (window.requestIdleCallback)
          idle = window.requestIdleCallback(() => void next(), {
            timeout: 1500,
          });
        else void next();
      }, delay);
    }
    async function next() {
      idle = undefined;
      if (!allowed()) return;
      const id = candidates().find(
        (id) =>
          Date.now() - (attempted.get(stamp(byId.get(id)!)) ?? 0) > 30_000,
      );
      if (!id) return;
      if (backgroundBusy) {
        schedule();
        return;
      }
      const file = byId.get(id)!;
      backgroundBusy = true;
      attempted.set(stamp(file), Date.now());
      while (attempted.size > 256)
        attempted.delete(attempted.keys().next().value!);
      try {
        const result = await api<{ ready: boolean; reason?: string }>(
          "reader.preload",
          { id, revision: file.revision, identity: file.identity },
        );
        if (result.reason === "busy") attempted.delete(stamp(file));
      } catch {
        // A speculative failure stays quiet; explicit reading keeps its normal errors and retry.
      } finally {
        backgroundBusy = false;
        if (allowed()) schedule();
      }
    }
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          const id = (entry.target as HTMLElement).dataset.fileId!;
          if (entry.isIntersecting && entry.intersectionRatio > 0)
            visible.add(id);
          else visible.delete(id);
        }
        schedule();
      },
      { root: element, threshold: 0.01 },
    );
    function track() {
      const cards = new Set(element!.querySelectorAll("[data-file-id]"));
      for (const card of observed)
        if (!cards.has(card)) {
          observer.unobserve(card);
          observed.delete(card);
          visible.delete((card as HTMLElement).dataset.fileId!);
        }
      for (const card of cards)
        if (
          !observed.has(card) &&
          byId.has((card as HTMLElement).dataset.fileId!)
        ) {
          observed.add(card);
          observer.observe(card);
        }
    }
    const mutations = new MutationObserver(track);
    mutations.observe(element, { childList: true, subtree: true });
    track();
    const settle = () => schedule();
    const intent = (event: Event) => {
      priority =
        (event.target as Element).closest<HTMLElement>("[data-file-id]")
          ?.dataset.fileId ?? "";
      schedule();
    };
    const cleared = () => {
      attempted.clear();
      schedule();
    };
    element.addEventListener("scroll", settle, { passive: true });
    element.addEventListener("pointerover", intent);
    element.addEventListener("focusin", intent);
    element.addEventListener("pointerdown", settle);
    element.addEventListener("keydown", settle);
    document.addEventListener("visibilitychange", settle);
    window.addEventListener("resize", settle);
    window.addEventListener("shiqian-preview-cache-cleared", cleared);
    schedule(900);
    return () => {
      disposed = true;
      cancel();
      observer.disconnect();
      mutations.disconnect();
      element.removeEventListener("scroll", settle);
      element.removeEventListener("pointerover", intent);
      element.removeEventListener("focusin", intent);
      element.removeEventListener("pointerdown", settle);
      element.removeEventListener("keydown", settle);
      document.removeEventListener("visibilitychange", settle);
      window.removeEventListener("resize", settle);
      window.removeEventListener("shiqian-preview-cache-cleared", cleared);
    };
  }, [root, files, view, active]);
}
