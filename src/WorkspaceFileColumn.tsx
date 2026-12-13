import { useLayoutEffect, useRef, type ReactNode } from "react";

export function WorkspaceFileColumn({ children, minimumWidth = 400 }: { children: ReactNode; minimumWidth?: number }) {
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = root.current;
    if (!element) return;
    const update = () => {
      const width = element.clientWidth;
      element.style.setProperty("--workspace-file-width", `${width}px`);
      element.dataset.size =
        width < 360 ? "narrow" : width < 660 ? "compact" : "wide";
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return (
    <div className="workspace-file-column" style={{ minWidth: minimumWidth }} ref={root}>
      {children}
    </div>
  );
}
