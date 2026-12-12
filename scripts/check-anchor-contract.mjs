import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import assert from "node:assert/strict";
import ts from "typescript";
import { fileURLToPath } from "node:url";
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const fixture = JSON.parse(
  fs.readFileSync(
    path.join(root, "scripts/search-eval/anchor-contract.json"),
    "utf8",
  ),
);
const sourceFile = path.join(root, "src/search/anchors.ts");
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "shiqian-anchor-contract-"));
try {
  const file = path.join(dir, "contract.ts");
  fs.writeFileSync(
    file,
    `import type { ContentAnchor } from ${JSON.stringify(sourceFile.replaceAll("\\", "/"))};\nconst anchors: ContentAnchor[] = ${JSON.stringify(fixture.anchors.map((c) => c.anchor))};\nvoid anchors;\n`,
  );
  const program = ts.createProgram([file], {
    strict: true,
    noEmit: true,
    skipLibCheck: true,
    target: ts.ScriptTarget.ES2022,
    module: ts.ModuleKind.ESNext,
    moduleResolution: ts.ModuleResolutionKind.Bundler,
    types: [],
  });
  const diagnostics = ts.getPreEmitDiagnostics(program);
  if (diagnostics.length)
    throw new Error(
      ts.formatDiagnosticsWithColorAndContext(diagnostics, {
        getCurrentDirectory: () => root,
        getCanonicalFileName: (f) => f,
        getNewLine: () => "\n",
      }),
    );
  const compiled = ts.transpileModule(fs.readFileSync(sourceFile, "utf8"), {
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.ESNext,
    },
  }).outputText;
  const api = await import(
    "data:text/javascript;base64," + Buffer.from(compiled).toString("base64")
  );
  for (const c of fixture.coordinates) {
    assert.deepEqual(api.toUtf16(c.text, c.range), c.utf16Range, c.id);
    assert.deepEqual(api.fromUtf16(c.text, c.utf16Range), c.range, c.id);
    assert.equal(api.scalarSlice(c.text, c.range), c.quote, c.id);
    assert(api.validateSelection(c.text, c.range, c.quote));
  }
  for (const c of fixture.invalidUtf16)
    assert.throws(() => api.fromUtf16(c.text, c.range));
  for (const text of ["\ud800", "\udc00", "中\ud83d"])
    assert.throws(() => api.toUtf16(text, { start: 0, end: 0 }));
  for (const range of [
    { start: -1, end: 0 },
    { start: 0.5, end: 1 },
    { start: 3, end: 2 },
    { start: 0, end: Number.MAX_SAFE_INTEGER + 1 },
  ])
    assert.throws(() => api.toUtf16("abc", range));
  for (const c of fixture.anchors) {
    const file = {
      id: c.anchor.source.fileId,
      revision: "r1",
      identity: "i1",
      contentMatch: {
        anchor: c.anchor,
        location: { kind: "pdf", page: 99, label: "legacy" },
        source: "fixture",
      },
    };
    assert(api.anchorMatchesFile(c.anchor, file), c.id);
    assert.equal(api.scalarSlice(c.body, c.anchor.range), c.anchor.quote);
    const location = api.readerLocation(file);
    assert.equal(
      location?.kind,
      c.anchor.target.kind === "text" ? undefined : c.anchor.target.kind,
    );
    assert.equal(api.readerLocation({ ...file, revision: "r2" }), undefined);
    const bad = structuredClone(c.anchor);
    bad.version = 2;
    assert.equal(
      api.readerLocation({
        ...file,
        contentMatch: { ...file.contentMatch, anchor: bad },
      }),
      undefined,
    );
    assert.equal(
      api.readerLocation({
        ...file,
        contentMatch: { ...file.contentMatch, anchor: null },
      }),
      undefined,
    );
  }
  const old = {
    id: "old",
    revision: "r",
    identity: "i",
    contentMatch: {
      source: "old",
      location: { kind: "pdf", page: 2, label: "page2" },
    },
  };
  assert.equal(api.readerLocation(old).page, 2);
  assert.equal(
    api.readerLocation({
      ...old,
      contentMatch: {
        ...old.contentMatch,
        location: { kind: "pdf", page: 0, label: "bad" },
      },
    }),
    undefined,
  );
  console.log(
    `PASS ${fixture.coordinates.length} shared coordinate fixtures, ${fixture.anchors.length} typed anchor DTOs, invalid-surrogate and reader compatibility guards.`,
  );
} finally {
  fs.rmSync(path.join(dir, "contract.ts"), { force: true });
  fs.rmdirSync(dir);
}
