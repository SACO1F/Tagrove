// Public Q01 wire contract. This preview is not an executable client-side plan.
export interface QueryPlan {
  version: 1;
  rawText: string;
  constraints: {
    scope: string;
    kinds: string[];
    includeTagIds: string[];
    excludeTagIds: string[];
    tagMode: string;
    status: string;
    directory: string;
    recursive: boolean;
    sourceHost: string;
    captureKind: string;
    projectId: string | null;
    date: {
      basis: "modified" | "added" | "viewed";
      from: number | null;
      toExclusive: number | null;
      timezone: string;
    } | null;
  };
  semanticText: string;
  interpretedSpans: { start: number; end: number; rule: string }[];
  unresolved: { text: string; reason: string }[];
  retrieval: "local" | "supplement";
  options: {
    searchMode: string;
    searchScope: string;
    semanticSession: string;
    sort: string;
    direction: string;
    offset: number;
    limit: number;
  };
  interpretation: "legacyQuery" | "legacyRules" | "spanRules";
  remainderStatus: "preserved" | "unavailable";
}
