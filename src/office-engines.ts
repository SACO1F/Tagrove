export type OfficeEngine = { engine: string; kind: string };
export const OFFICE_ENGINE_CHANGED = "shiqian:office-engine-changed";
export const officeEngineKey = (kind: string) =>
  "shiqian:office-engine:" + kind;
export const officeEngineNames: Record<string, string> = {
  microsoft: "Microsoft Office",
  wps: "WPS Office",
  libreoffice: "LibreOffice",
};
