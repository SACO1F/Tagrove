export type OcrRect = { x: number; y: number; width: number; height: number };
export type OcrToken = {
  fileId: string;
  revision: string;
  identity: string;
  jobId: string;
  generation: number;
  capability: string;
  bodyHash: string;
  line: number;
};
export type OcrLine = {
  page?: number;
  text: string;
  confidence: number;
  lowConfidence: boolean;
  rect: OcrRect;
  rawRect: OcrRect;
  token: OcrToken;
};
export type OcrDocument = { fileId: string; lines: OcrLine[]; empty: boolean };
