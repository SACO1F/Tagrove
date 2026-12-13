import type { LocalFile, Tag } from "../api";

export type Topic = Readonly<Pick<Tag, "id" | "name">>;
export type PageItem = Readonly<
  Pick<LocalFile, "id" | "name" | "kind" | "extension" | "status" | "added"> & {
    tags: readonly Topic[];
    excerpt: string;
  }
>;
export type Spread = Readonly<{
  left: PageItem;
  right: PageItem;
  topic: Topic;
  count: number;
}>;
export type Pin = { id: string; side: "left" | "right" };

export function projectItem(file: LocalFile): PageItem {
  const { id, name, kind, extension, status, added } = file;
  const tags = file.tags
    .filter(
      (t) =>
        t.createdBy !== "folder" &&
        (t.source === "manual" || (t.source === "ai" && t.ai?.confirmed)),
    )
    .map(({ id, name }) => ({ id, name }));
  const excerpt = (
    file.contentMatch?.snippet ||
    file.webSource?.excerpt ||
    file.note ||
    ""
  )
    .trim()
    .slice(0, 420);
  return { id, name, kind, extension, status, added, tags, excerpt };
}

export function indexTopics(items: readonly PageItem[]) {
  const groups = new Map<string, { topic: Topic; items: PageItem[] }>();
  for (const item of items) {
    for (const topic of item.tags) {
      let group = groups.get(topic.id);
      if (!group) {
        group = { topic, items: [] };
        groups.set(topic.id, group);
      }
      group.items.push(item);
    }
  }
  for (const [key, group] of groups)
    if (group.items.length < 2) groups.delete(key);
  return groups;
}

// A sparse tour, bounded by the number of tag assignments. Never enumerate n² pairs.
// Pinning exposes every matching neighbour of the anchor, including same-format files.
export function makeSpreads(
  groups: ReturnType<typeof indexTopics>,
  preferred: readonly string[],
  focus?: string,
  pin?: Pin,
): Spread[] {
  const seen = new Set<string>();
  const pairs: Spread[] = [];
  const topics = new Set([...preferred, ...groups.keys()]);
  for (const id of topics) {
    const group = groups.get(id);
    if (!group) continue;
    const { topic, items } = group;
    const anchor = items.find((item) => item.id === (pin?.id ?? focus));
    if (pin && !anchor) continue;
    const add = (a: PageItem, b: PageItem) => {
      if (a.id === b.id) return;
      const key = JSON.stringify(a.id < b.id ? [a.id, b.id] : [b.id, a.id]);
      if (seen.has(key)) return;
      seen.add(key);
      const [left, right] = pin?.side === "right" ? [b, a] : [a, b];
      pairs.push({ left, right, topic, count: items.length });
    };
    if (anchor) {
      for (const item of items)
        if (anchor.kind !== item.kind) add(anchor, item);
      for (const item of items)
        if (anchor.kind === item.kind) add(anchor, item);
    }
    if (pin) continue;
    // Interleave photos, text and documents while preserving order within each format.
    const buckets = new Map<string, PageItem[]>();
    for (const item of items) {
      if (!buckets.has(item.kind)) buckets.set(item.kind, []);
      buckets.get(item.kind)!.push(item);
    }
    const ordered: PageItem[] = [];
    for (let i = 0; ordered.length < items.length; i++) {
      for (const [kind, bucket] of buckets) {
        ordered.push(bucket[i]);
        if (i + 1 === bucket.length) buckets.delete(kind);
      }
    }
    ordered.forEach((a, i) => add(a, ordered[(i + 1) % ordered.length]));
  }
  return pairs;
}
