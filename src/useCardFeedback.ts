import { useEffect, useRef } from "react";

// 定位/开扇缩放属于外层；此处只操作内层按钮与图标，绝不覆盖图谱 transform。
export function useCardFeedback(onActivate?: () => void) {
  const ref = useRef<HTMLButtonElement>(null),
    callback = useRef(onActivate);
  callback.current = onActivate;
  const animations = useRef<Animation[]>([]),
    timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  function cancel() {
    animations.current.forEach((a) => a.cancel());
    animations.current = [];
  }
  useEffect(
    () => () => {
      cancel();
      clearTimeout(timer.current);
    },
    [],
  );
  return {
    ref,
    press() { cancel(); clearTimeout(timer.current); },
    activate() {
      const element = ref.current;
      if (!element) return;
      cancel();
      clearTimeout(timer.current);
      const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
      if (!reduced) {
        const hover = element.matches(":hover") ? -2 : 0;
        animations.current.push(
          element.animate(
            [
              { transform: "translateY(0) scale(0.94)" },
              { transform: `translateY(${hover}px) scale(1.04)`, offset: 0.58 },
              { transform: `translateY(${hover}px) scale(1)` },
            ],
            { duration: 240, easing: "cubic-bezier(0.34,1.56,0.64,1)" },
          ),
        );
        const icon = element.querySelector(".graph-material-art svg");
        if (icon)
          animations.current.push(
            icon.animate(
              [{ transform: "scale(1.18)" }, { transform: "scale(1)" }],
              { duration: 240, easing: "ease-out" },
            ),
          );
        const pulse = element.querySelector(".graph-card-pulse");
        if (pulse)
          animations.current.push(
            pulse.animate(
              [
                { transform: "scale(1)", opacity: 0.6 },
                { transform: "scale(1.1)", opacity: 0 },
              ],
              { duration: 420, easing: "ease-out" },
            ),
          );
      }
      // 完成纸卡按压反馈后再交给详情/打开回调，重复点击取消未执行的旧回调。
      timer.current = setTimeout(
        () => {
          timer.current = undefined;
          callback.current?.();
        },
        reduced ? 0 : 240,
      );
    },
  };
}
