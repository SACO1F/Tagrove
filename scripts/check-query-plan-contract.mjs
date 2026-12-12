// Type-check literal wire fixtures against the frontend contract; Rust tests
// independently deserialize the same fixtures and compare the production adapter.
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import ts from "typescript";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const fixture = JSON.parse(
  fs.readFileSync(
    path.join(root, "scripts/search-eval/query-plan-contract.json"),
    "utf8",
  ),
);
const parserFixture = JSON.parse(
  fs.readFileSync(
    path.join(root, "scripts/search-eval/query-parser-contract.json"),
    "utf8",
  ),
);
fixture.cases.push(...parserFixture.cases);
fixture.cases.push(
  ...JSON.parse(
    fs.readFileSync(
      path.join(root, "scripts/search-eval/query-date-contract.json"),
      "utf8",
    ),
  ).cases,
);
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "shiqian-query-contract-"));
try {
  const file = path.join(dir, "contract.ts");
  const contract = path
    .join(root, "src/search/queryPlan")
    .replaceAll("\\", "/");
  fs.writeFileSync(
    file,
    `import type { QueryPlan } from ${JSON.stringify(contract)};\nconst plans: QueryPlan[] = ${JSON.stringify(fixture.cases.map((c) => c.plan))};\nvoid plans;\n`,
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
  if (diagnostics.length) {
    console.error(
      ts.formatDiagnosticsWithColorAndContext(diagnostics, {
        getCurrentDirectory: () => root,
        getCanonicalFileName: (f) => f,
        getNewLine: () => "\n",
      }),
    );
    process.exitCode = 1;
  } else
    console.log(
      `PASS ${fixture.cases.length} shared QueryPlan wire fixtures satisfy the TypeScript contract.`,
    );
} finally {
  // Only remove the exact file and empty directory this invocation created.
  fs.rmSync(path.join(dir, "contract.ts"), { force: true });
  fs.rmdirSync(dir);
}
