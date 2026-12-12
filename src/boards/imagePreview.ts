import type { BoardReference } from "./references";

type ImageReference = BoardReference & {
  body: Extract<BoardReference["body"], { kind: "image" }>;
};
type Request = (action: string, payload: object) => Promise<unknown>;

export function regionStyle(rect: ImageReference["body"]["rect"]) {
  const { x, y, width, height } = rect;
  if (
    ![x, y, width, height].every(Number.isFinite) ||
    x < 0 ||
    y < 0 ||
    width <= 0 ||
    height <= 0 ||
    x + width > 1.00000001 ||
    y + height > 1.00000001
  )
    throw Error("INVALID_REGION");
  return {
    left: `${x * 100}%`,
    top: `${y * 100}%`,
    width: `${width * 100}%`,
    height: `${height * 100}%`,
  };
}

// Validate the real source before and after reading pixels. Never substitute a new revision.
export async function loadReferenceImage(
  reference: BoardReference,
  request: Request,
) {
  if (
    reference.body.kind !== "image" ||
    reference.validity !== "current" ||
    !reference.fileId
  )
    throw Error("REFERENCE_UNAVAILABLE");
  const source = reference.body.source;
  if (
    !source.identity ||
    !source.revision ||
    source.fileId !== reference.fileId
  )
    throw Error("REFERENCE_UNAVAILABLE");
  regionStyle(reference.body.rect);
  async function verify() {
    const doc = (await request("evidence.document", {
      fileId: reference.fileId,
    })) as {
      kind: string;
      source?: { fileId: string; revision: string; identity: string };
    };
    if (
      doc.kind !== "image" ||
      doc.source?.fileId !== source.fileId ||
      doc.source.revision !== source.revision ||
      doc.source.identity !== source.identity
    )
      throw Error("REFERENCE_SOURCE_CHANGED");
  }
  await verify();
  const preview = (await request("preview", {
    id: reference.fileId,
    large: true,
  })) as { data?: string };
  await verify();
  if (
    !preview.data ||
    preview.data.length > 40 * 1024 * 1024 ||
    !/^[A-Za-z0-9+/]+={0,2}$/.test(preview.data)
  )
    throw Error("REFERENCE_PREVIEW_UNAVAILABLE");
  return `data:image/png;base64,${preview.data}`;
}
