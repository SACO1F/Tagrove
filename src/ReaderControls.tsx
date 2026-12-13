import { useLayoutEffect, useRef, type HTMLAttributes } from "react";
import {
  animate,
  motion,
  useMotionValue,
  useReducedMotion,
} from "motion/react";
import "./reader-controls.css";

/** One interruptible thumb shared by all slots. */
export function RubberSegment({
  index,
  children,
  className = "",
  ...props
}: HTMLAttributes<HTMLDivElement> & { index: number }) {
  const host = useRef<HTMLDivElement>(null);
  const initialized = useRef(false);
  const x = useMotionValue(0);
  const width = useMotionValue(0);
  const reduce = useReducedMotion();
  useLayoutEffect(() => {
    const el = host.current;
    if (!el) return;
    let running: { stop: () => void }[] = [];
    const position = (smooth: boolean) => {
      const button =
        el.querySelectorAll<HTMLButtonElement>(":scope > button")[index];
      if (!button) return;
      running.forEach((a) => a.stop());
      const left = button.offsetLeft,
        nextWidth = button.offsetWidth;
      if (!initialized.current || !smooth || reduce) {
        x.set(left);
        width.set(nextWidth);
      } else {
        const oldLeft = x.get(),
          oldWidth = width.get();
        const rightward = left >= oldLeft;
        const reach = Math.abs(left - oldLeft) * 0.32;
        // Dilate toward the destination, then relax. Each new input starts here.
        running = [
          animate(x, [oldLeft, rightward ? oldLeft : left, left], {
            duration: 0.28,
            times: [0, 0.4, 1],
            ease: [0.23, 1, 0.32, 1],
          }),
          animate(
            width,
            [oldWidth, Math.max(oldWidth, nextWidth) + reach, nextWidth],
            {
              duration: 0.28,
              times: [0, 0.4, 1],
              ease: [0.23, 1, 0.32, 1],
            },
          ),
        ];
      }
      initialized.current = true;
    };
    position(true);
    let geometry = [...el.querySelectorAll<HTMLButtonElement>(":scope > button")]
      .map(b => b.offsetLeft + ":" + b.offsetWidth).join("|");
    const observer = new ResizeObserver(() => {
      const next = [...el.querySelectorAll<HTMLButtonElement>(":scope > button")]
        .map(b => b.offsetLeft + ":" + b.offsetWidth).join("|");
      if (next === geometry) return;
      geometry = next;
      position(false);
    });
    observer.observe(el);
    el.querySelectorAll(":scope > button").forEach((button) =>
      observer.observe(button),
    );
    return () => {
      observer.disconnect();
      running.forEach((a) => a.stop());
    };
  }, [index, reduce, x, width]);
  return (
    <div {...props} ref={host} className={`reader-segment ${className}`}>
      <motion.span
        className="reader-segment-thumb"
        style={{ x, width }}
        aria-hidden="true"
      />
      {children}
    </div>
  );
}
