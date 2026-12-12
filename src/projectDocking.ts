export type Dock =
  | "top-left"
  | "top-right"
  | "bottom-left"
  | "bottom-right"
  | "left"
  | "right"
  | "top"
  | "bottom";
export type Point = { x: number; y: number };
export type Size = { width: number; height: number };
export type Rect = Point & Size;
export const isCorner = (dock: Dock) => dock.includes("-");
const limit = (v: number, max: number, min = 16) =>
  Math.max(min, Math.min(Math.max(min, max), v));
export function clampPanel(point: Point, size: Size, view: Size): Point {
  return {
    x: limit(point.x, view.width - size.width - 16),
    y: limit(point.y, view.height - size.height - 16),
  };
}
// 四角优先。必须同时支持指针热区与面板的对应边/角，使用未钳制的拖动矩形。
export function hitDock(pointer: Point, panel: Rect, view: Size): Dock | null {
  const corners: [Dock, number, number, boolean][] = [
    ["top-left", panel.x, panel.y, pointer.x <= 76 && pointer.y <= 76],
    [
      "top-right",
      view.width - panel.x - panel.width,
      panel.y,
      pointer.x >= view.width - 76 && pointer.y <= 76,
    ],
    [
      "bottom-left",
      panel.x,
      view.height - panel.y - panel.height,
      pointer.x <= 76 && pointer.y >= view.height - 76,
    ],
    [
      "bottom-right",
      view.width - panel.x - panel.width,
      view.height - panel.y - panel.height,
      pointer.x >= view.width - 76 && pointer.y >= view.height - 76,
    ],
  ];
  const corner =
    corners.find(([, , , inside]) => inside) ??
    corners.find(([, x, y]) => Math.abs(x) < 24 && Math.abs(y) < 24);
  if (corner) return corner[0];
  const edges: [Dock, number, number][] = [
    ["left", pointer.x, panel.x],
    ["right", view.width - pointer.x, view.width - panel.x - panel.width],
    ["top", pointer.y, panel.y],
    ["bottom", view.height - pointer.y, view.height - panel.y - panel.height],
  ];
  return (
    edges
      .filter(([, p, b]) => p < 24 || b < -20)
      .sort((a, b) => Math.max(0, a[1]) - Math.max(0, b[1]))[0]?.[0] ?? null
  );
}
export function nearestCorner(panel: Rect, view: Size): Dock {
  const positions: [Dock, number, number][] = [
    ["top-left", panel.x, panel.y],
    ["top-right", view.width - panel.x - panel.width, panel.y],
    ["bottom-left", panel.x, view.height - panel.y - panel.height],
    [
      "bottom-right",
      view.width - panel.x - panel.width,
      view.height - panel.y - panel.height,
    ],
  ];
  return positions.sort(
    (a, b) => a[1] ** 2 + a[2] ** 2 - b[1] ** 2 - b[2] ** 2,
  )[0][0];
}
export function overlaps(a: Rect, b: Rect, gap = 12) {
  return (
    a.x < b.x + b.width + gap &&
    a.x + a.width + gap > b.x &&
    a.y < b.y + b.height + gap &&
    a.y + a.height + gap > b.y
  );
}
export function dockRect(
  dock: Dock,
  view: Size,
  anchor: Point,
  obstacles: Rect[] = [],
): Rect {
  const corner = isCorner(dock),
    vertical = dock === "left" || dock === "right";
  const width =
    corner || !vertical ? Math.min(190, Math.max(80, view.width - 32)) : 42;
  const height = vertical ? Math.min(128, Math.max(42, view.height - 32)) : 42;
  let x = dock.includes("right")
    ? view.width - width - (corner ? 16 : 0)
    : dock.includes("left")
      ? corner
        ? 16
        : 0
      : limit(anchor.x, view.width - width - 16);
  let y = dock.includes("bottom")
    ? view.height - height - (corner ? 16 : 0)
    : dock.includes("top")
      ? corner
        ? 16
        : 0
      : limit(anchor.y, view.height - height - 16);
  if (dock === "bottom-left" && obstacles.length)
    x = limit(54, view.width - width - 16);
  const base = { x, y, width, height };
  const candidates: Rect[] = [base];
  for (const o of obstacles) {
    if (corner || !vertical)
      for (const cx of [o.x - width - 12, o.x + o.width + 12])
        candidates.push({ ...base, x: limit(cx, view.width - width - 16) });
    if (corner || vertical)
      for (const cy of [o.y - height - 12, o.y + o.height + 12])
        candidates.push({ ...base, y: limit(cy, view.height - height - 16) });
  }
  if (corner) {
    const xs = [...new Set(candidates.map((r) => r.x))],
      ys = [...new Set(candidates.map((r) => r.y))];
    for (const cx of xs)
      for (const cy of ys) candidates.push({ ...base, x: cx, y: cy });
  }
  let valid = candidates.filter((r) => obstacles.every((o) => !overlaps(r, o)));
  if (!valid.length && !corner) {
    // 窄窗口下控件可能占满一侧，耳标沿边缘空闲段自适应缩短。
    let segments: [number, number][] = [
      [16, (vertical ? view.height : view.width) - 16],
    ];
    for (const o of obstacles) {
      const crosses = vertical
        ? base.x < o.x + o.width + 12 && base.x + width + 12 > o.x
        : base.y < o.y + o.height + 12 && base.y + height + 12 > o.y;
      if (!crosses) continue;
      const lo = (vertical ? o.y : o.x) - 12,
        hi = (vertical ? o.y + o.height : o.x + o.width) + 12;
      segments = segments.flatMap(([a, b]) =>
        hi <= a || lo >= b
          ? [[a, b] as [number, number]]
          : (
              [
                [a, Math.min(b, lo)],
                [Math.max(a, hi), b],
              ] as [number, number][]
            ).filter(([x, y]) => y > x),
      );
    }
    valid = segments
      .filter(([a, b]) => b - a >= 42)
      .map(([a, b]) => {
        const length = Math.min(vertical ? height : width, b - a),
          point = Math.max(
            a,
            Math.min(b - length, vertical ? anchor.y : anchor.x),
          );
        return vertical
          ? { ...base, y: point, height: length }
          : { ...base, x: point, width: length };
      });
  }
  return (
    valid.sort(
      (a, b) =>
        (a.x - x) ** 2 + (a.y - y) ** 2 - (b.x - x) ** 2 - (b.y - y) ** 2,
    )[0] ?? base
  );
}
export function expandedRect(
  dock: Dock,
  compact: Rect,
  full: Size,
  view: Size,
): Rect {
  const x = dock.includes("right")
    ? compact.x + compact.width - full.width
    : dock === "right"
      ? view.width - full.width - 16
      : compact.x;
  const y = dock.includes("bottom")
    ? compact.y + compact.height - full.height
    : compact.y;
  return { ...clampPanel({ x, y }, full, view), ...full };
}
export function hiddenRect(dock: Dock, full: Rect, view: Size): Rect {
  if (dock === "left") return { ...full, x: -full.width - 28 };
  if (dock === "right") return { ...full, x: view.width + 28 };
  if (dock === "top") return { ...full, y: -full.height - 28 };
  return { ...full, y: view.height + 28 };
}
