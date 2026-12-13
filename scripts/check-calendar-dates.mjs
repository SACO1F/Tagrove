import assert from "node:assert/strict";
import {
  dayKey,
  indexDays,
  monthCells,
  monthOf,
} from "../src/calendar/dates.ts";

const local = (year, month, day) =>
  new Date(year, month - 1, day, 12).getTime();
for (const zone of ["Asia/Shanghai", "America/New_York", "Europe/London"]) {
  process.env.TZ = zone;
  const dec = local(2026, 12, 1);
  assert.equal(monthOf(dec, 1), local(2027, 1, 1));
  assert.equal(monthOf(local(2024, 3, 31), -1), local(2024, 2, 1));
  assert.equal(monthCells(dec).length, 35);
  assert.equal(monthCells(dec)[10], local(2026, 12, 10));
  assert.equal(monthCells(local(2024, 2, 1)).filter(Boolean).length, 29);
  assert.equal(monthCells(local(2021, 2, 1)).length, 28);
  assert.equal(monthCells(local(2026, 3, 1)).length, 42);
  for (let i = 0; i < 120; i++) {
    const month = monthOf(dec, i);
    const cells = monthCells(month);
    const dates = cells.filter(Boolean);
    assert.equal(
      dates.length,
      new Date(monthOf(month, 1) - 12 * 3600000 - 1).getDate(),
    );
    for (const [position, stamp] of cells.entries()) {
      if (!stamp) continue;
      assert.equal(new Date(stamp).getDay(), (position + 1) % 7);
      assert.equal(new Date(stamp).getHours(), 12);
    }
  }
  assert.equal(dayKey(new Date(2026, 11, 1, 23, 59, 59).getTime()), dec);
  assert.equal(
    dayKey(new Date(2026, 11, 2, 0, 0, 0).getTime()),
    local(2026, 12, 2),
  );
  for (const invalid of [0, NaN, Infinity]) assert.equal(dayKey(invalid), 0);
  const files = Array.from({ length: 10000 }, (_, i) =>
    Object.freeze({
      id: i,
      added: dec + i,
      modified: i === 0 ? 0 : local(2024, 2, 29),
    }),
  );
  const added = indexDays(files, "added");
  assert.equal(added.days.size, 1);
  assert.deepEqual(added.days.get(dec), files);
  const modified = indexDays(files, "modified");
  assert.equal(modified.days.size, 2);
  assert.equal(modified.days.get(0)[0].id, 0);
  assert.equal(modified.days.get(modified.latest).length, 9999);
  assert.equal(modified.latest, local(2024, 2, 29));
  assert.equal(indexDays([], "added").latest, 0);
  console.log("PASS", zone, "120 months, local midnight, 10,000 files");
}
