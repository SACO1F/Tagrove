import type { PointerEvent } from "react";

// 只更新分隔条自身的绘制变量，不引发整个工作区的 React 重渲染。
export function updateResizeGlow(event: PointerEvent<HTMLElement>) {
  const element = event.currentTarget;
  const rect = element.getBoundingClientRect();
  const inset = 12;
  const y = Math.max(inset, Math.min(rect.height - inset, event.clientY - rect.top));
  element.style.setProperty("--resize-glow-y", `${y - inset}px`);
}
