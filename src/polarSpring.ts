export type Spring = { value: number; velocity: number };
export const fanSprings = {
  openR: { stiffness: 275, damping: 20.5 },
  openPhi: { stiffness: 195, damping: 23.5 },
  closeR: { stiffness: 340, damping: 39 },
  closePhi: { stiffness: 520, damping: 46 },
};
// 半隐式积分用小子步保证稳定，避免后台恢复造成大步穿透。
export function integrateSpring(
  s: Spring,
  target: number,
  dt: number,
  config: { stiffness: number; damping: number },
  radial = false,
) {
  // 两次半隐式欧拉子步；限制恢复后台后的时间跨度。
  const h = Math.min(Math.max(dt, 0), 0.032) / 2;
  for (let step = 0; step < 2; step++) {
    s.velocity +=
      ((target - s.value) * config.stiffness - s.velocity * config.damping) * h;
    s.value += s.velocity * h;
    if (radial && s.value <= 0) {
      s.value = 0;
      s.velocity = Math.max(0, s.velocity);
    }
  }
}
export function springQuiet(s: Spring, target: number, angular = false) {
  return (
    Math.abs(s.value - target) < (angular ? 0.0005 : 0.1) &&
    Math.abs(s.velocity) < (angular ? 0.002 : 0.5)
  );
}
export function wrapAngle(angle: number) {
  return Math.atan2(Math.sin(angle), Math.cos(angle));
}

export function fanDelay(
  ring: number,
  phi: number,
  maxPhi: number,
  closing = false,
) {
  const ratio = maxPhi > 0 ? Math.min(1, Math.abs(phi) / maxPhi) : 0;
  return closing ? (1 - ratio) * 28 : ring * 45 + ratio * 32;
}
