import {
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import {
  GripHorizontal,
  Minimize2,
  Maximize2,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  ChevronDown,
} from "lucide-react";
import { t as ui, tf } from "./i18n";
import { integrateSpring } from "./polarSpring";
import { readProjectView, writeProjectView } from "./projectViewState";
import {
  clampPanel,
  dockRect,
  expandedRect,
  hiddenRect,
  hitDock,
  isCorner,
  nearestCorner,
  type Dock,
  type Point,
  type Rect,
  type Size,
} from "./projectDocking";
import "./project-docking.css";
const ease = "cubic-bezier(0.32,0.72,0,1)";
function shortName(name: string, budget: number) {
  const chars = Array.from(name),
    cost = (s: string) => (s.charCodeAt(0) > 255 ? 13 : 8);
  if (chars.reduce((n, c) => n + cost(c), 0) <= budget) return name;
  let result = "",
    units = 13;
  for (const c of chars) {
    if (units + cost(c) > budget) break;
    result += c;
    units += cost(c);
  }
  return result + "…";
}
export type FloatingProjectPanelHandle = { toggle: () => void };

export function FloatingProjectPanel({
  children,
  bounds,
  floating,
  projectName,
  projectState,
  title,
  initialPosition = { x: 16, y: 16 },
  maxHeight,
  panelControl,
  heightStorageKey,
}: {
  heightStorageKey: string;
  panelControl?: RefObject<FloatingProjectPanelHandle | null>;
  title?: string;
  initialPosition?: Point;
  maxHeight?: number;
  children: ReactNode;
  bounds: RefObject<HTMLDivElement | null>;
  floating: boolean;
  projectName?: string;
  projectState?: "active" | "archived";
}) {
  const panel = useRef<HTMLElement>(null),
    body = useRef<HTMLDivElement>(null),
    capsule = useRef<HTMLButtonElement>(null),
    ear = useRef<HTMLButtonElement>(null),
    ghost = useRef<HTMLDivElement>(null),
    grip = useRef<HTMLDivElement>(null),
    resizeGrip = useRef<HTMLDivElement>(null);
  const [initialHeight] = useState(() => readProjectView<number | null>(heightStorageKey, null));
  const savedHeight = useRef(initialHeight);
  const heightDrag = useRef<{ pointer: number; y: number; start: number; previous: number | null } | undefined>(undefined);
  const heightLimit = useRef({ min: 120, max: 480 });
  const [dock, setDock] = useState<Dock | null>(null),
    [busy, setBusy] = useState(false),
    [earBudget, setEarBudget] = useState(76);
  const docked = useRef<Dock | null>(null),
    lastDock = useRef<Dock | null>(null),
    anchor = useRef<Point>({ ...initialPosition });
  const pos = useRef<Point>({ ...initialPosition }),
    target = useRef<Point>({ ...initialPosition }),
    velocity = useRef<Point>({ x: 0, y: 0 });
  const lift = useRef({ value: 1, velocity: 0 }),
    dragStarted = useRef(0);
  const full = useRef<Size>({ width: 298, height: 480 }),
    view = useRef<Size>({ width: 1000, height: 800 }),
    origin = useRef<Point>({ x: 0, y: 0 }),
    obstacles = useRef<Rect[]>([]);
  const drag = useRef<
      { pointer: number; mouse: Point; start: Point; last: Point } | undefined
    >(undefined),
    zone = useRef<Dock | null>(null);
  const frame = useRef<number | undefined>(undefined),
    animations = useRef<Animation[]>([]),
    epoch = useRef(0),
    morphing = useRef(false),
    observer = useRef<ResizeObserver | undefined>(undefined);
  const needsInitialDock = useRef(false);
  const enabled = useRef(floating);
  enabled.current = floating;
  const host = () => bounds.current ?? panel.current?.parentElement;
  const reduced = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
  function stopSpring() {
    if (frame.current !== undefined) cancelAnimationFrame(frame.current);
    frame.current = undefined;
    if (panel.current) {
      panel.current.style.willChange = "";
      panel.current.dataset.moving = "false";
    }
  }
  function cancelMotion() {
    velocity.current = { x: 0, y: 0 };
    epoch.current++;
    animations.current.forEach((a) => a.cancel());
    animations.current = [];
    stopSpring();
  }
  function write(rect: Rect, radius = 16, opacity = 1, scale = 1) {
    const el = panel.current;
    if (!el) return;
    pos.current = { x: rect.x, y: rect.y };
    Object.assign(el.style, {
      transform: `translate3d(${rect.x}px,${rect.y}px,0) scale(${scale})`,
      width: `${rect.width}px`,
      height: `${rect.height}px`,
      borderRadius: `${radius}px`,
      opacity: String(opacity),
    });
  }
  function geometry() {
    const el = panel.current;
    if (!el) return { ...pos.current, ...full.current };
    const r = el.getBoundingClientRect();
    return {
      x: r.left - origin.current.x,
      y: r.top - origin.current.y,
      width: r.width,
      height: r.height,
    };
  }
  function measure() {
    const h = host(),
      b = body.current;
    if (!h || !b || !h.clientWidth || !h.clientHeight) return false;
    const r = h.getBoundingClientRect();
    origin.current = { x: r.left + h.clientLeft, y: r.top + h.clientTop };
    view.current = { width: h.clientWidth, height: h.clientHeight };
    const width = Math.min(298, Math.max(120, h.clientWidth - 32));
    b.style.width = `${width - 2}px`;
    const max = Math.max(42, Math.min(h.clientHeight - 32, maxHeight ?? Infinity));
    const min = Math.min(120, max);
    heightLimit.current = { min, max };
    const preferred = savedHeight.current;
    b.style.maxHeight = `${max - 2}px`;
    b.style.height = typeof preferred === "number" && Number.isFinite(preferred)
      ? `${Math.max(min, Math.min(max, preferred)) - 2}px`
      : "";
    full.current = { width, height: Math.min(max, b.offsetHeight + 2) };
    const grip = resizeGrip.current;
    grip?.setAttribute("aria-valuemin", String(Math.min(min, full.current.height)));
    grip?.setAttribute("aria-valuemax", String(max));
    grip?.setAttribute("aria-valuenow", String(full.current.height));
    // 只在拖动开始/容器或内容尺寸改变时读取固定控件，不逐帧测量。
    const controls = Array.from(
      h.querySelectorAll<HTMLElement>(
        ".react-flow__controls,.graph-force-panel",
      ),
    );
    obstacles.current = controls
      .filter((e) => e.getClientRects().length > 0)
      .map((e) => {
        const q = e.getBoundingClientRect();
        observer.current?.observe(e);
        return {
          x: q.left - origin.current.x,
          y: q.top - origin.current.y,
          width: q.width,
          height: q.height,
        };
      });
    return true;
  }
  function compact(which: Dock) {
    return dockRect(which, view.current, anchor.current, obstacles.current);
  }
  function clearGhost() {
    zone.current = null;
    if (ghost.current) {
      ghost.current.style.opacity = "0";
      ghost.current.dataset.zone = "";
    }
  }
  function preview(which: Dock | null, pointer: Point) {
    zone.current = which;
    const g = ghost.current;
    if (!g) return;
    if (!which) {
      g.style.opacity = "0";
      g.dataset.zone = "";
      return;
    }
    const r = compact(which);
    if (!isCorner(which)) {
      if (which === "left" || which === "right") {
        r.width = 5;
        r.height = Math.min(180, view.current.height - 32);
        r.x = which === "left" ? 0 : view.current.width - 5;
        r.y = Math.max(
          16,
          Math.min(
            view.current.height - r.height - 16,
            pointer.y - r.height / 2,
          ),
        );
      } else {
        r.height = 5;
        r.width = Math.min(210, view.current.width - 32);
        r.y = which === "top" ? 0 : view.current.height - 5;
        r.x = Math.max(
          16,
          Math.min(view.current.width - r.width - 16, pointer.x - r.width / 2),
        );
      }
    }
    g.dataset.zone = which;
    g.dataset.kind = isCorner(which) ? "corner" : "edge";
    Object.assign(g.style, {
      transform: `translate3d(${r.x}px,${r.y}px,0)`,
      width: `${r.width}px`,
      height: `${r.height}px`,
      opacity: "1",
    });
  }
  function styleEar(which: Dock, r: Rect) {
    if (!ear.current) return;
    ear.current.dataset.edge = which;
    setEarBudget(
      Math.max(
        13,
        Math.min(
          which === "left" || which === "right" ? 76 : 128,
          which === "left" || which === "right" ? r.height - 42 : r.width - 100,
        ),
      ),
    );
    Object.assign(ear.current.style, {
      left: `${r.x}px`,
      top: `${r.y}px`,
      width: `${r.width}px`,
      height: `${r.height}px`,
    });
  }
  function showMode(which: Dock | null) {
    docked.current = which;
    setDock(which);
    if (panel.current)
      panel.current.dataset.mode = which
        ? isCorner(which)
          ? "corner"
          : "edge"
        : "floating";
  }
  function restVisibility(which: Dock | null) {
    if (body.current)
      body.current.style.visibility = which ? "hidden" : "visible";
    if (capsule.current)
      capsule.current.style.visibility =
        which && isCorner(which) ? "visible" : "hidden";
    if (ear.current)
      ear.current.style.visibility =
        which && !isCorner(which) ? "visible" : "hidden";
  }
  function run(
    el: HTMLElement,
    keyframes: Keyframe[],
    duration: number,
    delay = 0,
    easing = ease,
  ) {
    const end = keyframes.at(-1)!;
    if (reduced()) {
      Object.assign(el.style, end);
      return Promise.resolve();
    }
    const a = el.animate(keyframes, { duration, delay, easing, fill: "both" });
    animations.current.push(a);
    const ticket = epoch.current;
    return a.finished.then(
      () => {
        if (ticket === epoch.current) {
          Object.assign(el.style, end);
          a.cancel();
        }
      },
      () => {},
    );
  }
  function refresh() {
    if (!enabled.current) return;
    if (!measure()) {
      cancelMotion();
      morphing.current = false;
      setBusy(false);
      return;
    }
    // ResizeObserver 不观察正在变形的外框，固定内容宽度避免动画反馈循环。
    if (morphing.current) {
      cancelMotion();
      morphing.current = false;
      setBusy(false);
    }
    if (needsInitialDock.current) {
      needsInitialDock.current = false;
      const dock = nearestCorner({ ...pos.current, ...full.current }, view.current);
      lastDock.current = dock;
      showMode(dock);
    }
    const which = docked.current;
    restVisibility(which);
    if (body.current) {
      body.current.style.opacity = which ? "0" : "1";
      body.current.style.transform = which
        ? "translateY(-6px) scale(0.97)"
        : "translateY(0) scale(1)";
    }
    if (capsule.current)
      capsule.current.style.opacity = which && isCorner(which) ? "1" : "0";
    if (ear.current) {
      ear.current.style.opacity = which && !isCorner(which) ? "1" : "0";
      ear.current.style.transform = "scale(1)";
    }
    if (which) {
      const r = compact(which);
      if (isCorner(which)) write(r, 999);
      else {
        styleEar(which, r);
        write(
          hiddenRect(
            which,
            expandedRect(which, r, full.current, view.current),
            view.current,
          ),
          16,
          0,
        );
      }
    } else {
      const p = clampPanel(pos.current, full.current, view.current);
      pos.current = p;
      target.current = clampPanel(target.current, full.current, view.current);
      write({ ...p, ...full.current });
      if (drag.current) {
        drag.current.start = p;
        drag.current.mouse = drag.current.last;
      }
    }
  }
  function springTo(next: Point, raw = false) {
    target.current = raw ? next : clampPanel(next, full.current, view.current);
    if (reduced()) {
      stopSpring();
      write({ ...target.current, ...full.current });
      return;
    }
    if (frame.current !== undefined) return;
    let before = performance.now();
    if (panel.current) {
      panel.current.style.willChange = "transform";
      panel.current.dataset.moving = "true";
    }
    const tick = (now: number) => {
      const dt = (now - before) / 1000;
      before = now;
      const x = { value: pos.current.x, velocity: velocity.current.x },
        y = { value: pos.current.y, velocity: velocity.current.y };
      const t = Math.min(1, Math.max(0, (now - dragStarted.current) / 170));
      const stiffness = drag.current
        ? 72 + (185 - 72) * t * t * (3 - 2 * t)
        : 185;
      integrateSpring(x, target.current.x, dt, { stiffness, damping: 31.5 });
      integrateSpring(y, target.current.y, dt, { stiffness, damping: 31.5 });
      integrateSpring(lift.current, drag.current ? 1.015 : 1, dt, {
        stiffness: 260,
        damping: 28,
      });
      velocity.current = { x: x.velocity, y: y.velocity };
      const point = { x: x.value, y: y.value };
      const p = drag.current
        ? point
        : clampPanel(point, full.current, view.current);
      if (p.x !== point.x) velocity.current.x = 0;
      if (p.y !== point.y) velocity.current.y = 0;
      write({ ...p, ...full.current }, 16, 1, lift.current.value);
      const quiet =
        Math.abs(x.value - target.current.x) < 0.15 &&
        Math.abs(y.value - target.current.y) < 0.15 &&
        Math.abs(x.velocity) < 0.8 &&
        Math.abs(y.velocity) < 0.8 &&
        Math.abs(lift.current.value - (drag.current ? 1.015 : 1)) < 0.00015 &&
        Math.abs(lift.current.velocity) < 0.0008;
      if (quiet) {
        write(
          { ...target.current, ...full.current },
          16,
          1,
          drag.current ? 1.015 : 1,
        );
        velocity.current = { x: 0, y: 0 };
        stopSpring();
      } else frame.current = requestAnimationFrame(tick);
    };
    frame.current = requestAnimationFrame(tick);
  }
  async function changeDock(which: Dock | null) {
    const el = panel.current,
      b = body.current,
      c = capsule.current,
      e = ear.current;
    if (!el || !b || !c || !e || !measure()) return;
    const from = geometry(),
      radius = getComputedStyle(el).borderRadius,
      opacity = getComputedStyle(el).opacity;
    const bStyle = getComputedStyle(b),
      bOpacity = bStyle.opacity,
      bTransform = bStyle.transform,
      cOpacity = getComputedStyle(c).opacity,
      eOpacity = getComputedStyle(e).opacity,
      eTransform = getComputedStyle(e).transform;
    cancelMotion();
    lift.current = { value: 1, velocity: 0 };
    const ticket = epoch.current;
    morphing.current = true;
    setBusy(true);
    clearGhost();
    write(from, parseFloat(radius) || 16, Number(opacity));
    Object.assign(b.style, { opacity: bOpacity, transform: bTransform });
    c.style.opacity = cOpacity;
    e.style.opacity = eOpacity;
    b.style.visibility = c.style.visibility = e.style.visibility = "visible";
    const old = docked.current;
    if (which) {
      anchor.current = clampPanel(
        { x: from.x, y: from.y },
        full.current,
        view.current,
      );
      lastDock.current = which;
    }
    const dockLocation = which ?? old ?? lastDock.current ?? "top-left",
      small = compact(dockLocation);
    const retract =
      dockLocation === "left"
        ? "translateX(-16px) scale(0.85)"
        : dockLocation === "right"
          ? "translateX(16px) scale(0.85)"
          : dockLocation === "top"
            ? "translateY(-16px) scale(0.85)"
            : "translateY(16px) scale(0.85)";
    const end = which
      ? isCorner(which)
        ? small
        : hiddenRect(
            which,
            expandedRect(which, small, full.current, view.current),
            view.current,
          )
      : expandedRect(dockLocation, small, full.current, view.current);
    showMode(which);
    const corner = which && isCorner(which),
      duration = which
        ? corner
          ? 380
          : 340
        : old && isCorner(old)
          ? 380
          : 340;
    if (which && !corner) styleEar(which, small);
    const jobs = [
      run(
        el,
        [
          {
            transform: `translate3d(${from.x}px,${from.y}px,0)`,
            width: `${from.width}px`,
            height: `${from.height}px`,
            borderRadius: radius,
            opacity,
          },
          {
            transform: `translate3d(${end.x}px,${end.y}px,0)${which && !corner ? " scale(0.97)" : ""}`,
            width: `${end.width}px`,
            height: `${end.height}px`,
            borderRadius: corner ? "999px" : "16px",
            opacity: which && !corner ? 0 : 1,
          },
        ],
        duration,
      ),
      run(
        b,
        [
          { opacity: bOpacity, transform: bTransform },
          {
            opacity: which ? 0 : 1,
            transform: which
              ? "translateY(-6px) scale(0.97)"
              : "translateY(0) scale(1)",
          },
        ],
        which ? 150 : 220,
        which ? 0 : 120,
      ),
      run(
        c,
        [{ opacity: cOpacity }, { opacity: corner ? 1 : 0 }],
        corner ? 180 : 120,
        corner ? 150 : 0,
      ),
      run(
        e,
        [
          {
            opacity: eOpacity,
            transform: which && !corner ? retract : eTransform,
          },
          {
            opacity: which && !corner ? 1 : 0,
            transform: which && !corner ? "scale(1)" : retract,
          },
        ],
        which && !corner ? 340 : 150,
        which && !corner ? 120 : 0,
        "cubic-bezier(0.34,1.38,0.64,1)",
      ),
    ];
    await Promise.all(jobs);
    if (ticket !== epoch.current) return;
    animations.current = [];
    restVisibility(which);
    morphing.current = false;
    setBusy(false);
    pos.current = { x: end.x, y: end.y };
    if (!which) target.current = { ...pos.current };
    const active = document.activeElement;
    if (
      active === document.body ||
      active === grip.current ||
      el.contains(active) ||
      active === e
    ) {
      (which ? (isCorner(which) ? c : e) : grip.current)?.focus({
        preventScroll: true,
      });
    }
  }
  function finishDrag() {
    drag.current = undefined;
    if(grip.current)grip.current.dataset.tooltip = ui("拖动项目栏；方向键微调，Home 复位");
    if (panel.current) panel.current.dataset.dragging = "false";
  }
  function move(client: Point) {
    const d = drag.current;
    if (!d) return;
    d.last = client;
    const raw = {
      x: d.start.x + client.x - d.mouse.x,
      y: d.start.y + client.y - d.mouse.y,
    };
    // 指针/目标矩形用于吸附预览；外壳由二阶弹簧滞后跟随。
    const pointer = {
      x: client.x - origin.current.x,
      y: client.y - origin.current.y,
    };
    springTo(raw, true);
    anchor.current = raw;
    preview(
      hitDock(pointer, { ...raw, ...full.current }, view.current),
      pointer,
    );
  }
  function resizeHeight(next: number | null, save = false) {
    const { min, max } = heightLimit.current;
    savedHeight.current = next === null ? null : Math.round(Math.max(min, Math.min(max, next)));
    refresh();
    if (save) writeProjectView(heightStorageKey, savedHeight.current);
  }
  function togglePanel() {
    if (!enabled.current || drag.current || heightDrag.current || !measure()) return;
    const dock = docked.current
      ? null
      : nearestCorner({ ...pos.current, ...full.current }, view.current);
    void changeDock(dock);
  }
  useImperativeHandle(panelControl, () => ({ toggle: togglePanel }));
  useLayoutEffect(() => {
    needsInitialDock.current = floating;
    cancelMotion();
    finishDrag();
    clearGhost();
    if (!floating) {
      docked.current = null;
      setDock(null);
      setBusy(false);
      if (panel.current)
        for (const key of [
          "transform",
          "width",
          "height",
          "borderRadius",
          "opacity",
        ] as const)
          panel.current.style[key] = "";
      if (body.current) {
        body.current.style.opacity = "";
        body.current.style.transform = "";
        body.current.style.visibility = "";
      }
      return;
    }
    const h = host();
    if (!h || !body.current) return;
    const o = new ResizeObserver(() => refresh());
    observer.current = o;
    o.observe(h);
    o.observe(body.current);
    refresh();
    const resize = () => refresh();
    window.addEventListener("resize", resize);
    return () => {
      o.disconnect();
      observer.current = undefined;
      window.removeEventListener("resize", resize);
      cancelMotion();
    };
  }, [floating, bounds]);
  const name = projectName || ui("项目"),
    status = projectState
      ? ui(projectState === "archived" ? "已归档" : "进行中")
      : "";
  const corner = !!dock && isCorner(dock),
    edge = !!dock && !corner;
  const Arrow =
    dock === "left"
      ? ChevronRight
      : dock === "right"
        ? ChevronLeft
        : dock === "top"
          ? ChevronDown
          : ChevronUp;
  return (
    <>
      <aside
        ref={panel}
        className={`project-directory ${floating ? "is-floating" : ""} is-dockable`}
        aria-label={title ?? ui("项目列表")}
        data-mode={dock ? (corner ? "corner" : "edge") : "floating"}
        data-dock={dock ?? ""}
        data-busy={busy}
      >
        <div
          ref={body}
          className="project-panel-body"
          inert={floating && (dock !== null || busy)}
          aria-hidden={floating && dock !== null}
        >
          {floating && (
            <div
              ref={grip}
              className="project-float-grip"
              role="button"
              tabIndex={0}
              aria-label={ui("移动项目栏")}
              data-tooltip={ui("拖动项目栏；方向键微调，Home 复位")}
              onPointerDown={(event) => {
                if (event.button !== 0 || !event.isPrimary || morphing.current || heightDrag.current)
                  return;
                event.preventDefault();
                event.currentTarget.removeAttribute("data-tooltip");
                event.currentTarget.focus();
                const matrix = new DOMMatrix(
                  getComputedStyle(panel.current!).transform,
                );
                const residual = { ...velocity.current },
                  scaleVelocity = lift.current.velocity;
                cancelMotion();
                measure();
                const current = { x: matrix.m41, y: matrix.m42 };
                velocity.current = residual;
                lift.current = {
                  value: Math.hypot(matrix.a, matrix.b),
                  velocity: scaleVelocity,
                };
                dragStarted.current = performance.now();
                write(
                  { ...current, ...full.current },
                  16,
                  1,
                  lift.current.value,
                );
                drag.current = {
                  pointer: event.pointerId,
                  mouse: { x: event.clientX, y: event.clientY },
                  last: { x: event.clientX, y: event.clientY },
                  start: { ...current },
                };
                event.currentTarget.setPointerCapture(event.pointerId);
                if (panel.current) panel.current.dataset.dragging = "true";
                springTo(current, true);
              }}
              onPointerMove={(event) => {
                if (drag.current?.pointer === event.pointerId)
                  move({ x: event.clientX, y: event.clientY });
              }}
              onPointerUp={(event) => {
                if (drag.current?.pointer !== event.pointerId) return;
                move({ x: event.clientX, y: event.clientY });
                const hit = zone.current;
                finishDrag();
                clearGhost();
                if (hit) void changeDock(hit);
                else
                  springTo({
                    x: pos.current.x + velocity.current.x * 0.09,
                    y: pos.current.y + velocity.current.y * 0.09,
                  });
                if (event.currentTarget.hasPointerCapture(event.pointerId))
                  event.currentTarget.releasePointerCapture(event.pointerId);
              }}
              onPointerCancel={() => {
                const start = drag.current?.start;
                finishDrag();
                clearGhost();
                if (start) springTo(start);
              }}
              onLostPointerCapture={() => {
                if (drag.current) {
                  finishDrag();
                  clearGhost();
                  springTo({
                    x: pos.current.x + velocity.current.x * 0.09,
                    y: pos.current.y + velocity.current.y * 0.09,
                  });
                }
              }}
              onKeyDown={(event) => {
                if ((event.target as Element).closest("button")) return;
                const steps: Record<string, Point> = {
                  ArrowLeft: { x: -16, y: 0 },
                  ArrowRight: { x: 16, y: 0 },
                  ArrowUp: { x: 0, y: -16 },
                  ArrowDown: { x: 0, y: 16 },
                };
                if (event.key === "Escape" && drag.current) {
                  event.preventDefault();
                  const d = drag.current;
                  finishDrag();
                  clearGhost();
                  springTo(d.start);
                  if (event.currentTarget.hasPointerCapture(d.pointer))
                    event.currentTarget.releasePointerCapture(d.pointer);
                } else if (event.key === "Home" || steps[event.key]) {
                  event.preventDefault();
                  event.stopPropagation();
                  const step = steps[event.key];
                  springTo(
                    event.key === "Home"
                      ? { x: 16, y: 16 }
                      : {
                          x: target.current.x + step.x,
                          y: target.current.y + step.y,
                        },
                  );
                }
              }}
            >
              <GripHorizontal size={16} />
              <span>{title ?? ui("项目")}</span>
              <button
                type="button"
                className="project-panel-collapse"
                aria-label={ui("收起项目栏")}
                data-tooltip={ui("收起项目栏")}
                disabled={busy}
                onPointerDown={(e) => e.stopPropagation()}
                data-tooltip-shortcut="Tab"
                onClick={(e) => {
                  e.stopPropagation();
                  togglePanel();
                }}
              >
                <Minimize2 size={14} />
              </button>
            </div>
          )}
          <div className="project-panel-scroll">
            <div className="project-panel-content">{children}</div>
          </div>
        </div>
        {floating && (
          <div
            ref={resizeGrip}
            className="project-panel-height-handle"
            role="separator"
            aria-orientation="horizontal"
            aria-label={ui("调整浮栏高度")}
            aria-hidden={dock !== null || busy}
            tabIndex={dock === null && !busy ? 0 : -1}
            data-tooltip={ui("拖动调节高度，双击恢复自动高度")}
            onPointerDown={(event) => {
              if (event.button !== 0 || !event.isPrimary || drag.current || morphing.current) return;
              event.preventDefault();
              event.currentTarget.focus({ preventScroll: true });
              stopSpring();
              target.current = { ...pos.current };
              heightDrag.current = {
                pointer: event.pointerId,
                y: event.clientY,
                start: full.current.height,
                previous: savedHeight.current,
              };
              event.currentTarget.setPointerCapture(event.pointerId);
            }}
            onPointerMove={(event) => {
              const drag = heightDrag.current;
              if (drag?.pointer === event.pointerId) resizeHeight(drag.start + event.clientY - drag.y);
            }}
            onPointerUp={(event) => {
              if (heightDrag.current?.pointer !== event.pointerId) return;
              heightDrag.current = undefined;
              writeProjectView(heightStorageKey, savedHeight.current);
            }}
            onLostPointerCapture={() => {
              const drag = heightDrag.current;
              heightDrag.current = undefined;
              if (drag) resizeHeight(drag.previous);
            }}
            onDoubleClick={() => resizeHeight(null, true)}
            onKeyDown={(event) => {
              const key = event.key;
              if (!["ArrowUp", "ArrowDown", "Home", "End", "Escape"].includes(key)) return;
              const drag = heightDrag.current;
              if (key === "Escape" && !drag) return;
              event.preventDefault();
              event.stopPropagation();
              if (key === "Escape" && drag) {
                heightDrag.current = undefined;
                resizeHeight(drag.previous);
                if (event.currentTarget.hasPointerCapture(drag.pointer))
                  event.currentTarget.releasePointerCapture(drag.pointer);
              } else if (key === "Home") resizeHeight(null, true);
              else if (key === "End") resizeHeight(heightLimit.current.max, true);
              else resizeHeight(full.current.height + (key === "ArrowUp" ? -16 : 16), true);
            }}
          />
        )}
        {floating && (
          <button
            ref={capsule}
            type="button"
            className="project-dock-capsule"
            aria-label={tf("展开项目栏：{0}", name)}
            aria-expanded={false}
            aria-hidden={!corner}
            tabIndex={corner ? 0 : -1}
            data-tooltip={tf("展开项目栏：{0}", name)}
            data-tooltip-shortcut="Tab"
            onClick={() => void changeDock(null)}
          >
            <span
              className={`project-dock-dot ${projectState === "archived" ? "is-archived" : ""}`}
            />
            <span className="project-dock-name">
              {shortName(
                name,
                Math.max(32, 128 - Array.from(status).length * 8),
              )}
            </span>
            {status && (
              <span className="project-dock-state">{`· ${status}`}</span>
            )}
            <Maximize2 size={14} />
          </button>
        )}
      </aside>
      {floating && (
        <>
          <div ref={ghost} className="project-dock-ghost" aria-hidden="true" />
          <button
            ref={ear}
            type="button"
            className="project-dock-ear"
            data-active={edge}
            aria-label={tf("展开项目栏：{0}", name)}
            aria-expanded={false}
            aria-hidden={!edge}
            tabIndex={edge ? 0 : -1}
            data-tooltip={tf("展开项目栏：{0}", name)}
            data-tooltip-shortcut="Tab"
            onClick={() => void changeDock(null)}
          >
            <i className="edge-status" aria-hidden="true" />
            <span className="edge-label"><span className="edge-name">{shortName(name, earBudget)}</span><small><i className="edge-separator" aria-hidden="true" />{title ?? ui("项目")}</small></span>
            <Arrow className="edge-arrow" size={12} strokeWidth={1.8} />
          </button>
        </>
      )}
    </>
  );
}
