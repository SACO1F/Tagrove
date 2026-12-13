import type { LocalFile } from "../api";

export type Basis = "added" | "modified";
export type CalendarCursor = { basis: Basis; day?: number };

// Local noon avoids midnight offset changes. Never advance by a fixed 24 hours.
export function dayKey(timestamp: number) {
  const date = new Date(timestamp);
  if (!timestamp || !Number.isFinite(date.getTime())) return 0;
  return date.setHours(12, 0, 0, 0);
}

export function monthOf(day: number, delta = 0) {
  const date = new Date(day);
  return date.setMonth(date.getMonth() + delta, 1);
}

export function monthCells(month: number) {
  const first = new Date(month);
  const start = (first.getDay() + 6) % 7;
  const end = new Date(monthOf(month, 1));
  end.setDate(0);
  const count = end.getDate();
  return Array.from({ length: Math.ceil((start + count) / 7) * 7 }, (_, i) =>
    i < start || i >= start + count
      ? 0
      : new Date(month).setDate(i - start + 1),
  );
}

export function indexDays<T extends Pick<LocalFile, "added" | "modified">>(
  files: T[],
  basis: Basis,
) {
  const days = new Map<number, T[]>();
  const months = new Map<number, number>();
  let latest = -Infinity;
  for (const file of files) {
    const day = dayKey(file[basis]);
    const group = days.get(day);
    if (group) {
      group.push(file);
      continue;
    }
    days.set(day, [file]);
    if (!day) continue;
    const month = monthOf(day);
    months.set(month, Math.max(months.get(month) ?? -Infinity, day));
    latest = Math.max(latest, day);
  }
  return { days, months, latest: Number.isFinite(latest) ? latest : 0 };
}
