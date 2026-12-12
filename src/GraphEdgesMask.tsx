import type { RouteBox } from "./graphRouting";

// 连线在可见节点轮廓内裁去；节点变淡时也不会透线。
export function GraphEdgesMask({
  id,
  boxes,
  extent = boxes,
}: {
  id: string;
  boxes: RouteBox[];
  extent?: RouteBox[];
}) {
  const left = Math.min(0, ...extent.map((b) => b.x)) - 512;
  const top = Math.min(0, ...extent.map((b) => b.y)) - 512;
  const right = Math.max(0, ...extent.map((b) => b.x + b.width)) + 512;
  const bottom = Math.max(0, ...extent.map((b) => b.y + b.height)) + 512;
  return (
    <svg
      width="0"
      height="0"
      aria-hidden="true"
      focusable="false"
      style={{ position: "absolute" }}
    >
      <defs>
        <mask
          id={id}
          maskUnits="userSpaceOnUse"
          maskContentUnits="userSpaceOnUse"
          x={left}
          y={top}
          width={right - left}
          height={bottom - top}
          style={{ maskType: "luminance" }}
        >
          <rect
            x={left}
            y={top}
            width={right - left}
            height={bottom - top}
            fill="white"
          />
          {boxes.map((box) => (
            <rect
              key={box.id}
              data-mask-node={box.id}
              x={box.x}
              y={box.y}
              width={box.width}
              height={box.height}
              rx={Math.min(box.radius, box.width / 2, box.height / 2)}
              fill="black"
            />
          ))}
        </mask>
      </defs>
    </svg>
  );
}
