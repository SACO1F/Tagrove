export function readProjectView<T>(key: string, fallback: T): T {
  try { const value = localStorage.getItem(key); return value ? JSON.parse(value) as T : fallback; } catch { return fallback; }
}
export function writeProjectView(key: string, value: unknown) {
  try { localStorage.setItem(key, JSON.stringify(value)); } catch { /* View memory must not block work. */ }
}
