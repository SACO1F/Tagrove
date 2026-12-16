import { useLayoutEffect, useRef, type ReactNode } from "react";

export function WorkspaceFileColumn({ children, onMinimumChange }: {
  children: ReactNode;
  onMinimumChange: (width: number) => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = root.current;
    if (!element) return;
    const toolbar = element.querySelector<HTMLElement>(".files-toolbar")!;
    const tools = toolbar.querySelector<HTMLElement>(".library-tools")!;
    const count = toolbar.querySelector<HTMLElement>(".result-count")!;
    const add = toolbar.querySelector<HTMLElement>(".add-wrapper")!;
    let previousWidth = 0;
    let minimum = 0;
    const update = () => {
      const width = element.clientWidth;
      if (!width) return;
      // Keep the heading and count anchored while the inspector is resized.
      const style = getComputedStyle(toolbar);
      const gutters = parseFloat(style.paddingInlineStart) + parseFloat(style.paddingInlineEnd);
      const gap = parseFloat(style.columnGap);
      const groups = count.getBoundingClientRect().width + tools.getBoundingClientRect().width;
      const heading = getComputedStyle(toolbar.querySelector("h1")!);
      const title = 4 * (parseFloat(heading.fontSize) + (parseFloat(heading.letterSpacing) || 0));
      const required = groups + add.getBoundingClientRect().width + title;
      const singleRow = Math.ceil(required + gutters + 3 * gap);
      const secondRow = Math.ceil(groups + gutters + gap);
      const compact = width < singleRow;
      if (width !== previousWidth) {
        previousWidth = width;
        element.style.setProperty("--workspace-file-width", width + "px");
        element.dataset.size = width < 360 ? "narrow" : width < 660 ? "compact" : "wide";
      }
      toolbar.classList.toggle("two-rows", compact);
      if (minimum !== secondRow) {
        minimum = secondRow;
        onMinimumChange(minimum);
      }
    };
    const observer = new ResizeObserver(update);
    const body = element.querySelector<HTMLElement>(".content-body")!;
    const bounds = new ResizeObserver(() => {
      const split = element.parentElement;
      if (split && element.clientHeight)
        split.style.setProperty("--files-header-height", element.clientHeight - body.offsetHeight + "px");
    });
    bounds.observe(body);
    bounds.observe(element);
    [element, tools, count, add].forEach(node => observer.observe(node));
    update();
    return () => {
      observer.disconnect();
      bounds.disconnect();
    };
  }, [onMinimumChange]);
  return (
    <div className="workspace-file-column" ref={root}>
      {children}
    </div>
  );
}
