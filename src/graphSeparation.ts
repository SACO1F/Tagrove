import type { Node } from "@xyflow/react";
// Resolve against rendered rectangles. Keep category anchors and noncolliding files in place.
export function separateGraphMaterials(nodes: Node[]): Node[] {
  const size = (n: Node) => ({ w: n.measured?.width ?? (n.id === "project" ? 140 : 190), h: n.measured?.height ?? (n.id === "project" ? 140 : Number(n.data.boxHeight ?? 200)) });
  const placed: Node[] = nodes.filter(n => n.type === "project");
  const anchors = new Map<string, Node>();
  for (const node of nodes.filter(n => n.type === "category")) {
    const s = size(node);
    let x = node.position.x+s.w/2, y = node.position.y+s.h/2;
    const core = placed.find(n => n.type === "project");
    const cs = core && size(core);
    const cx = core ? core.position.x+cs!.w/2 : 0, cy = core ? core.position.y+cs!.h/2 : 0;
    const angle = Math.hypot(x-cx,y-cy)<1 ? 0 : Math.atan2(y-cy,x-cx);
    const ux = Math.cos(angle), uy = Math.sin(angle);
    for (let pass=0;pass<=placed.length;pass++) {
      let hit=false;
      for (const other of placed) {
        const o=size(other), ox=other.position.x+o.w/2, oy=other.position.y+o.h/2;
        const w=(s.w+o.w)/2+24,h=(s.h+o.h)/2+24;
        if(Math.abs(x-ox)>=w || Math.abs(y-oy)>=h)continue;
        const tx=Math.abs(ux)<1e-8?Infinity:(ox+Math.sign(ux)*w-x)/ux;
        const ty=Math.abs(uy)<1e-8?Infinity:(oy+Math.sign(uy)*h-y)/uy;
        const step=Math.max(0,Math.min(tx,ty))+1;
        x+=ux*step;y+=uy*step;hit=true;
      }
      if(!hit)break;
    }
    const resolved={...node,position:{x:x-s.w/2,y:y-s.h/2}};
    anchors.set(node.id,resolved);placed.push(resolved);
  }
  nodes=nodes.map(n=>anchors.get(n.id)??n);
  const byId = new Map(nodes.map(n => [n.id, n]));
  const obstacles = nodes.filter(n => n.type !== "material");
  const result = new Map<string, Node>();
  for (const node of nodes.filter(n => n.type === "material")) {
    if (node.data.presenceExiting) { result.set(node.id, node); continue; }
    const s = size(node), parent = byId.get(String(node.data.layoutParentId));
    const ps = parent && size(parent);
    let x = node.position.x + s.w / 2, y = node.position.y + s.h / 2;
    const px = parent ? parent.position.x + ps!.w / 2 : 0, py = parent ? parent.position.y + ps!.h / 2 : 0;
    const angle = Math.hypot(x-px,y-py) < 1 ? Number(node.data.layoutAngle ?? 0) : Math.atan2(y-py,x-px);
    const ux = Math.cos(angle), uy = Math.sin(angle);
    for (let pass = 0; pass <= obstacles.length; pass++) {
      let hit = false;
      for (const other of obstacles) {
        const o = size(other), ox = other.position.x + o.w/2, oy = other.position.y + o.h/2;
        const w = (s.w+o.w)/2+24, h = (s.h+o.h)/2+24;
        if (Math.abs(x-ox)>=w || Math.abs(y-oy)>=h) continue;
        const tx = Math.abs(ux)<1e-8 ? Infinity : (ox+Math.sign(ux)*w-x)/ux;
        const ty = Math.abs(uy)<1e-8 ? Infinity : (oy+Math.sign(uy)*h-y)/uy;
        const advance = Math.max(0,Math.min(tx,ty))+1;
        x+=ux*advance; y+=uy*advance; hit=true;
      }
      if (!hit) break;
    }
    const resolved = {...node,position:{x:x-s.w/2,y:y-s.h/2}};
    result.set(node.id,resolved); obstacles.push(resolved);
  }
  return nodes.map(n=>result.get(n.id) ?? n);
}
