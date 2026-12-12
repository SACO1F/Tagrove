export type ContentLocation = {
  kind: "word" | "sheet" | "pdf";
  page?: number;
  block?: number;
  paragraph?: number;
  tableRow?: number;
  tableColumn?: number;
  cellParagraph?: number;
  sheet?: number;
  sheetName?: string;
  row?: number;
  column?: number;
  cell?: string;
  label: string;
};
type AnchorFile = {
  id: string;
  revision: string;
  identity: string;
  contentMatch?: {
    source: string;
    anchor?: ContentAnchor | null;
    location?: ContentLocation | null;
  };
};

export type CharacterRange = { start: number; end: number };
export type AnchorSource = {
  fileId: string;
  revision: string;
  identity: string;
  parser: number;
  projection: "extractedText";
  bodyHash: string;
};
export type AnchorTarget =
  | { kind: "text" }
  | { kind: "pdf"; page: number }
  | {
      kind: "word";
      block: number;
      paragraph?: number;
      tableRow?: number;
      tableColumn?: number;
      cellParagraph?: number;
    }
  | {
      kind: "sheet";
      sheet: number;
      sheetName: string;
      row: number;
      column: number;
      cell: string;
    };
export type ContentAnchor = {
  version: 1;
  source: AnchorSource;
  range: CharacterRange;
  unitRange: CharacterRange;
  quote: string;
  target: AnchorTarget;
  normalizedRange?: CharacterRange;
};

const integer = (n: unknown): n is number =>
  Number.isSafeInteger(n) && Number(n) >= 0;
function validRange(range: CharacterRange) {
  return integer(range.start) && integer(range.end) && range.start <= range.end;
}
function wellFormed(text: string) {
  for (let i = 0; i < text.length; i++) {
    const value = text.charCodeAt(i);
    if (value >= 0xd800 && value <= 0xdbff) {
      const next = text.charCodeAt(++i);
      if (!(next >= 0xdc00 && next <= 0xdfff))
        throw new RangeError("Unpaired UTF-16 surrogate");
    } else if (value >= 0xdc00 && value <= 0xdfff)
      throw new RangeError("Unpaired UTF-16 surrogate");
  }
}
export function scalarToUtf16(text: string, index: number): number {
  wellFormed(text);
  if (!integer(index)) throw new RangeError("Invalid Unicode scalar position");
  let scalar = 0,
    units = 0;
  for (const char of text) {
    if (scalar === index) return units;
    units += char.length;
    scalar++;
  }
  if (scalar === index) return units;
  throw new RangeError("Unicode scalar position out of range");
}
export function utf16ToScalar(text: string, index: number): number {
  wellFormed(text);
  if (!integer(index) || index > text.length)
    throw new RangeError("UTF-16 position out of range");
  let scalar = 0,
    units = 0;
  for (const char of text) {
    if (units === index) return scalar;
    units += char.length;
    scalar++;
    if (units > index)
      throw new RangeError("UTF-16 position splits a surrogate pair");
  }
  return scalar;
}
export function toUtf16(text: string, range: CharacterRange): CharacterRange {
  if (!validRange(range)) throw new RangeError("Invalid character range");
  return {
    start: scalarToUtf16(text, range.start),
    end: scalarToUtf16(text, range.end),
  };
}
export function fromUtf16(text: string, range: CharacterRange): CharacterRange {
  if (!validRange(range)) throw new RangeError("Invalid character range");
  return {
    start: utf16ToScalar(text, range.start),
    end: utf16ToScalar(text, range.end),
  };
}
export function scalarSlice(text: string, range: CharacterRange): string {
  const utf16 = toUtf16(text, range);
  return text.slice(utf16.start, utf16.end);
}
export function validateSelection(
  text: string,
  range: CharacterRange,
  quote: string,
): boolean {
  try {
    return scalarSlice(text, range) === quote;
  } catch {
    return false;
  }
}
function cellAddress(row: number, column: number) {
  let n = column + 1,
    letters = "";
  while (n > 0) {
    letters = String.fromCharCode(65 + ((n - 1) % 26)) + letters;
    n = Math.floor((n - 1) / 26);
  }
  return letters + row;
}
export function validTarget(target: AnchorTarget): boolean {
  if (!target || typeof target !== "object") return false;
  switch (target.kind) {
    case "text":
      return true;
    case "pdf":
      return integer(target.page) && target.page > 0 && target.page <= 500;
    case "word":
      return (
        integer(target.block) &&
        target.block < 5000 &&
        (target.paragraph === undefined ||
          (integer(target.paragraph) &&
            target.paragraph > 0 &&
            target.paragraph <= 5000)) &&
        (target.tableRow === undefined) ===
          (target.tableColumn === undefined) &&
        (target.tableRow === undefined ||
          (integer(target.tableRow) && target.tableRow < 1000)) &&
        (target.tableColumn === undefined ||
          (integer(target.tableColumn) && target.tableColumn < 100)) &&
        (target.cellParagraph === undefined ||
          (integer(target.cellParagraph) && target.tableRow !== undefined))
      );
    case "sheet":
      return (
        integer(target.sheet) &&
        target.sheet < 1000 &&
        typeof target.sheetName === "string" &&
        target.sheetName.length > 0 &&
        new TextEncoder().encode(target.sheetName).length <= 4096 &&
        integer(target.row) &&
        target.row > 0 &&
        target.row <= 1048576 &&
        integer(target.column) &&
        target.column < 16384 &&
        target.cell === cellAddress(target.row, target.column)
      );
    default:
      return false;
  }
}
export function anchorMatchesFile(
  anchor: ContentAnchor,
  file: Pick<AnchorFile, "id" | "revision" | "identity">,
): boolean {
  try {
    return (
      anchor.version === 1 &&
      anchor.source.fileId === file.id &&
      anchor.source.revision === file.revision &&
      anchor.source.identity === file.identity &&
      anchor.source.projection === "extractedText" &&
      integer(anchor.source.parser) &&
      anchor.source.parser > 0 &&
      typeof anchor.source.bodyHash === "string" &&
      /^[a-f0-9]{64}$/.test(anchor.source.bodyHash) &&
      validRange(anchor.range) &&
      anchor.range.end > anchor.range.start &&
      validRange(anchor.unitRange) &&
      anchor.unitRange.start <= anchor.range.start &&
      anchor.range.end <= anchor.unitRange.end &&
      (anchor.normalizedRange === undefined ||
        (validRange(anchor.normalizedRange) &&
          anchor.normalizedRange.end > anchor.normalizedRange.start)) &&
      Array.from(anchor.quote).length <= 4096 &&
      Array.from(anchor.quote).length ===
        anchor.range.end - anchor.range.start &&
      anchor.quote.length <= 8192 &&
      (wellFormed(anchor.quote), validTarget(anchor.target))
    );
  } catch {
    return false;
  }
}

/** Local source guards; full quote/hash validation belongs to content.anchor.resolve. */
export function readerLocation(file: AnchorFile): ContentLocation | undefined {
  const match = file.contentMatch;
  if (!match) return undefined;
  if ("anchor" in match) {
    const anchor = match.anchor;
    if (
      !anchor ||
      !anchorMatchesFile(anchor, file) ||
      anchor.target.kind === "text"
    )
      return undefined;
    return { ...anchor.target, label: match.source };
  }
  // Older results have no versioned anchor; preserve their structural navigation.
  const location = match.location;
  if (!location) return undefined;
  if (
    location.kind === "pdf" &&
    integer(location.page) &&
    location.page > 0 &&
    location.page <= 500
  )
    return location;
  if (
    location.kind === "word" &&
    integer(location.block) &&
    location.block < 5000
  )
    return location;
  if (
    location.kind === "sheet" &&
    integer(location.sheet) &&
    integer(location.row) &&
    location.row > 0 &&
    integer(location.column)
  )
    return location;
  return undefined;
}
