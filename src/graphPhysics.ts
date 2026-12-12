export type ForcePoint = {
  id: string;
  x: number;
  y: number;
  vx: number;
  vy: number;
  radius: number;
  halfWidth?: number;
  halfHeight?: number;
  edgeHalfWidth?: number;
  edgeHalfHeight?: number;
  fx?: number;
  fy?: number;
};
export type ForceSettings = {
  center: number;
  repel: number;
  link: number;
  distance: number;
};
export const defaultForces: ForceSettings = {
  center: 0.518713248970312,
  repel: 10,
  link: 1,
  distance: 250,
};
// 自动展开以所属节点为局部坐标系；大量文件可以分层扩展，但不能被避让推到远处。
export const graphExpansionLimit = (distance: number) =>
  Math.max(900, distance * 1.55);
// 四个控件遵循 Obsidian 官方定义；以下冷却/阻尼参考 D3，卡片距离为本应用适配。
export const graphCooling = { decay: 1 - Math.pow(0.001, 1 / 300), retain: 0.6 };
function cardOverlap(a: ForcePoint, b: ForcePoint, predict = false) {
  const avx = predict && a.fx === undefined ? a.vx : 0;
  const avy = predict && a.fy === undefined ? a.vy : 0;
  const bvx = predict && b.fx === undefined ? b.vx : 0;
  const bvy = predict && b.fy === undefined ? b.vy : 0;
  const dx = b.x + bvx - a.x - avx, dy = b.y + bvy - a.y - avy;
  const width = (a.halfWidth ?? a.radius) + (b.halfWidth ?? b.radius) + 24;
  const height = (a.halfHeight ?? a.radius) + (b.halfHeight ?? b.radius) + 24;
  const overlapX = width - Math.abs(dx);
  const overlapY = height - Math.abs(dy);
  if (overlapX <= 0 || overlapY <= 0) return;
  return overlapX <= overlapY
    ? { axis: "x", sign: dx < 0 ? -1 : 1, depth: overlapX } as const
    : { axis: "y", sign: dy < 0 ? -1 : 1, depth: overlapY } as const;
}
export class GraphPhysics {
  visibilityLinks: { source: string; target: string }[] = [];
  layoutParents = new Map<string, string>();
  layoutDistances = new Map<string, number>();
  layoutAngles = new Map<string, number>();
  alpha = 0.8;
  alphaTarget = 0;
  settings = { ...defaultForces };
  constructor(
    public points: ForcePoint[],
    public links: { source: string; target: string }[],
  ) {}
  wake() {
    this.alpha = Math.max(this.alpha, 0.5);
  }
  hasCollisions() {
    return this.points.some((a, i) =>
      this.points.some((b, j) => j > i && cardOverlap(a, b) !== undefined),
    );
  }
  tick() {
    this.alpha += (this.alphaTarget - this.alpha) * graphCooling.decay;
    if (this.alpha < 0.001 && this.alphaTarget === 0) {
      this.alpha = 0;
      return false;
    }
    const byId = new Map(this.points.map((p) => [p.id, p]));
    const center = this.settings.center * 0.004;
    const repel = this.settings.repel * 35;
    const link = this.settings.link * 0.08;
    const distance = this.settings.distance * 1.6;
    const degree = new Map<string, number>();
    for (const edge of this.links) {
      degree.set(edge.source, (degree.get(edge.source) ?? 0) + 1);
      degree.set(edge.target, (degree.get(edge.target) ?? 0) + 1);
    }
    // 弹簧力沿边传递，项目核心和资料遵循相同的力与阻尼规则。
    for (const edge of this.links) {
      const a = byId.get(edge.source),
        b = byId.get(edge.target);
      if (!a || !b) continue;
      const dx = b.x + b.vx - a.x - a.vx,
        dy = b.y + b.vy - a.y - a.vy,
        d = Math.max(1, Math.hypot(dx, dy));
      const restDistance =
        this.layoutParents.get(b.id) === a.id
          ? ((this.layoutDistances.get(b.id) ?? distance) * this.settings.distance) / 250
          : distance;
      // 按连接度分配弹簧冲量，避免高连接度核心被大量叶节点一起拉跑。
      const da = degree.get(a.id) ?? 1, db = degree.get(b.id) ?? 1;
      const bias = da / (da + db);
      const force = (d - restDistance) * link * this.alpha / Math.min(da, db);
      a.vx += (dx / d) * force * (1 - bias);
      a.vy += (dy / d) * force * (1 - bias);
      b.vx -= (dx / d) * force * bias;
      b.vy -= (dy / d) * force * bias;
    }
    // 长程斥力和卡片接触力分别计算。
    for (let i = 0; i < this.points.length; i++)
      for (let j = i + 1; j < this.points.length; j++) {
        const a = this.points[i],
          b = this.points[j];
        let dx = b.x - a.x,
          dy = b.y - a.y;
        if (Math.abs(dx) + Math.abs(dy) < 0.001) {
          dx = 0.1 * (j + 1);
          dy = 0.1;
        }
        const d = Math.max(1, Math.hypot(dx, dy));
        const force = Math.min(20, repel / Math.max(30, d)) * this.alpha;
        a.vx -= (dx / d) * force;
        a.vy -= (dy / d) * force;
        b.vx += (dx / d) * force;
        b.vy += (dy / d) * force;
      }
    const core = byId.get("project");
    if (core)
      for (const [id, parentId] of this.layoutParents) {
        const point = byId.get(id),
          parent = byId.get(parentId);
        if (!point || !parent || point.fx !== undefined) continue;
        const angle =
          Math.atan2(parent.y - core.y, parent.x - core.x) +
          (this.layoutAngles.get(id) ?? 0);
        const rest =
          ((this.layoutDistances.get(id) ?? distance) * this.settings.distance) / 250;
        const dx = point.x - parent.x, dy = point.y - parent.y;
        const length = Math.hypot(dx, dy);
        const excess = length - graphExpansionLimit(rest);
        if (excess > 0) {
          // 父节点被拖远时，文件通过速度回到附近，避免瞬移。
          const pull = Math.min(18, excess * 0.06);
          point.vx -= dx / length * pull;
          point.vy -= dy / length * pull;
        }
        point.vx +=
          (parent.x + Math.cos(angle) * rest - point.x) * 0.004 * this.alpha;
        point.vy +=
          (parent.y + Math.sin(angle) * rest - point.y) * 0.004 * this.alpha;
      }
    for (let i = 0; i < this.points.length; i++) {
      const a = this.points[i];
      for (let j = i + 1; j < this.points.length; j++) {
        const b = this.points[j];
        const movable = Number(a.fx === undefined) + Number(b.fx === undefined);
        if (!movable) continue;
        const contact = cardOverlap(a, b, true);
        if (!contact) continue;
        const { axis, sign, depth } = contact;
        const velocity = axis === "x" ? "vx" : "vy";
        const speedA = a.fx === undefined ? a[velocity] : 0;
        const speedB = b.fx === undefined ? b[velocity] : 0;
        const approach = Math.max(0, (speedA - speedB) * sign);
        // 接触力在降温时仍保持作用，消除重叠并抑制撞击反弹。
        const impulse = Math.min(14, depth * 0.24 + approach * 0.5) / movable;
        if (a.fx === undefined) a[velocity] -= sign * impulse;
        if (b.fx === undefined) b[velocity] += sign * impulse;
      }
    }
    for (const p of this.points) {
      if (p.fx !== undefined && p.fy !== undefined) {
        p.x = p.fx;
        p.y = p.fy;
        p.vx = p.vy = 0;
      } else {
        p.vx = (p.vx - p.x * center * this.alpha) * graphCooling.retain;
        p.vy = (p.vy - p.y * center * this.alpha) * graphCooling.retain;
        const speed = Math.hypot(p.vx, p.vy);
        if (speed > 18) {
          p.vx *= 18 / speed;
          p.vy *= 18 / speed;
        }
        p.x += p.vx;
        p.y += p.vy;
      }
    }
    return true;
  }
}
