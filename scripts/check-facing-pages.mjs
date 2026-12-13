import assert from "node:assert/strict";
import {
  indexTopics,
  makeSpreads,
  projectItem,
} from "../src/facing-pages/pairing.ts";

const tag = (id, source = "manual", confirmed = false) => ({
  id,
  name: "Shared name",
  createdBy: source,
  source,
  ai: { confirmed },
});
const item = (id, kind, ...tags) =>
  projectItem({
    id,
    name: id,
    kind,
    tags: Object.freeze(tags),
    note: "",
    path: "private",
    version: 3,
  });
const a = tag("a"),
  b = tag("b");
const file = item(
  "x",
  "image",
  a,
  tag("unapproved", "ai"),
  tag("folder", "folder"),
  tag("accepted", "ai", true),
);
assert.deepEqual(
  file.tags.map((t) => t.id),
  ["a", "accepted"],
);
assert(!("path" in file) && !("version" in file));
assert.equal(
  indexTopics([item("1", "image", a), item("2", "text", b)]).size,
  0,
);
assert.equal(makeSpreads(new Map(), []).length, 0);
const pool = Object.freeze([
  file,
  item("y", "image", a, b),
  item("z", "text", a, b),
  item("w", "office", b),
]);
const groups = indexTopics(pool);
const initial = makeSpreads(groups, ["a"], "x");
assert.equal(initial[0].left.id, "x");
assert.equal(initial[0].right.id, "z");
const pinned = makeSpreads(groups, ["b"], "y", { id: "y", side: "right" });
assert.equal(pinned.length, 3);
assert(pinned.every((p) => p.right.id === "y"));
assert.equal(pinned[0].topic.id, "b");
assert.equal(
  makeSpreads(groups, [], undefined, { id: "gone", side: "left" }).length,
  0,
);
for (const pairs of [initial, pinned]) {
  const ids = new Set();
  for (const { left, right, topic } of pairs) {
    assert.notEqual(left.id, right.id);
    assert([left, right].every((it) => it.tags.some((t) => t.id === topic.id)));
    ids.add([left.id, right.id].sort().join(","));
  }
  assert.equal(ids.size, pairs.length);
}
const many = Array.from({ length: 10000 }, (_, i) =>
  item(String(i), i % 2 ? "image" : "pdf", a, b),
);
const tour = makeSpreads(indexTopics(many), ["a"]);
assert.equal(tour.length, many.length);
assert.equal(
  new Set(tour.flatMap((p) => [p.left.id, p.right.id])).size,
  many.length,
);
console.log(
  "PASS: tag provenance, same-name isolation, projection, empty, pinning, stale pins, deduplication, cross-format order, 10,000 files.",
);
