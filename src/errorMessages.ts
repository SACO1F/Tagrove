import { currentLanguage, t } from "./i18n";

// Error codes belong to the application. Raw service/OS details are retained verbatim.
const explanations: Record<string, string> = {
  PREFERENCE_STALE: "The preference source or project has changed. Refresh and check the source before retrying.",
  TRANSFER_PREFERENCE_UNSUPPORTED: "This package format cannot include personal preferences. Use a complete backup, or clear the relevant preferences before sharing.",
  OCR_NOT_INSTALLED: "Install the matching offline OCR capability pack first.",
  OCR_PACK_INVALID: "The capability pack is incomplete, modified, or incompatible. Install the approved pack for this build.",
  OCR_PLATFORM: "This capability pack supports Windows x64 only.",
  OCR_BUSY: "Pause offline tasks and wait for the worker to exit before installing.",
  OCR_PROTOCOL: "The offline worker returned an invalid response. No result was saved.",
  OCR_TIMEOUT: "The offline task timed out. Retry or use a smaller image.",
  OCR_START_FAILED: "The private runtime could not start. Check the capability pack and local permissions.",
  OCR_WORKER_FAILED: "The offline worker failed. Run the self-test or reinstall the matching pack.",
  OCR_CANCELLED: "The offline task was cancelled.",
  OCR_SOURCE: "The source is unavailable or changed. Refresh the source before retrying.",
  OCR_STORAGE: "The offline task cache is unavailable. Check local storage and permissions.",
  OCR_LIMIT: "The offline task or cache exceeds its limit. Use a smaller scope or clear OCR task cache.",
  EVIDENCE_NOT_FOUND: "This reference no longer exists. Refresh the project.",
  OPERATION_NOT_FOUND:
    "This operation no longer exists. Refresh operation history.",
  OPERATION_ALREADY_UNDONE:
    "This operation has already been undone, or is itself a compensation record.",
  OPERATION_INVALID:
    "The operation snapshot cannot be verified. Refresh history; no changes were applied.",
  COLLECTION_VIEWED_UNSUPPORTED:
    "This version cannot save viewing-time filters as a collection. Use the current query instead.",
  PROJECT_NOT_FOUND: "This project no longer exists. Reload the project list.",
  QUESTION_NOT_FOUND: "This saved question is no longer available. Refresh the questions list.",
  QUESTION_SOURCE_STALE: "The finding’s original has changed. Refresh and check the source before opening it.",
  QUESTION_FEEDBACK_CONFLICT: "The question or finding has changed. Refresh and try again.",
  QUESTION_LIMIT: "The library has reached its limit for saved questions.",
  PROJECT_SOURCE_CHANGED:
    "The source or matching items changed. Preview the members again before confirming.",
  PROJECT_IMPORT_LIMIT:
    "Import 1–1,000 items at a time. Narrow the collection or tag before retrying.",
  BOARD_CONFLICT: "The board changed. Reload the board before retrying.",
  METHOD_CONFLICT: "This template or run changed. Copy any unsaved text, cancel editing, and reload before retrying.",
  METHOD_SCOPE: "This project is unavailable.",
  METHOD_ARCHIVED: "Runs in archived projects are read-only.",
  METHOD_NOT_FOUND: "This template version or run is unavailable. Refresh the list.",
  METHOD_LIMIT: "The template or run exceeds its size or item limit.",
  METHOD_INVALID: "Check the method fields and the requirements for completing the step.",
  BRANCH_CONFLICT: "The branch or decision changed. Refresh the branch before retrying.",
  BRANCH_MERGE_CONFLICT: "The branches or choices changed. Compare and preview again before merging.",
  BRANCH_UNDO_CONFLICT: "This merge is already undone or the target branch has later changes.",
  BRANCH_ARCHIVED: "Restore the branch before editing, merging, or undoing.",
  BRANCH_NOT_FOUND: "This branch is unavailable. Refresh the branch list.",
  BRANCH_BASE: "The branches have no verified common baseline.",
  BRANCH_SCOPE: "The project or board scope does not match this branch operation.",
  BRANCH_DEPENDENCY: "This change has a missing dependency. Check the linked material or reference.",
  BRANCH_SELECTION: "The selected changes are no longer valid. Compare branches and choose again.",
  BRANCH_LIMIT: "The branch exceeds its snapshot or record limit.",
  BRANCH_INVALID: "Check the branch fields, IDs, and versions.",
  BRANCH_HISTORY_LIMIT: "This branch has reached its merge history limit.",
  BRANCH_OPERATION_NOT_FOUND: "The saved merge operation is unavailable.",
  PROJECT_ARCHIVED: "Restore the project before changing its branches.",
  TRANSFER_SCOPE: "Choose originals that belong to the selected handoff scope.",
  TRANSFER_BOARD_UNSUPPORTED: "Select cards or scheme branches to hand off the board, or use a full backup.",
  BOARD_EXPORT_PATH: "Choose an unused ZIP filename and save location.",
  BOARD_EXPORT_IO: "The ZIP could not be written. Check the save location and try again.",
  BOARD_EXPORT_IMAGE: "A selected original could not be read as an image. Check the original or deselect it.",
  BOARD_EXPORT_LIMIT: "The selected images exceed 512 MiB. Select fewer originals.",
  TRANSFER_ORIGIN_CONFLICT: "This library already contains objects from the same origin. Receive into an independent library; automatic merging is not supported.",
  TRANSFER_PROJECT_UNSUPPORTED:
    "This package format cannot carry project purposes and decisions. Use a full annotation backup until project packages are available.",
  SHORTCUT_CONFLICT:
    "This shortcut is already in use. Choose another key combination in Preferences.",
  SHORTCUT_ERROR:
    "The global shortcut could not be updated. Try another key combination.",
  TRAY_UNAVAILABLE:
    "The system tray is unavailable. Keep the main window open.",
  TRAY_ERROR: "The system tray could not be created.",
  OFFICE_ENGINE:
    "The installed Office engine could not create this preview. Select another engine, close busy Office windows, or install the optional component.",
  OFFICE_BUSY: "Another document is being converted. Retry after it finishes.",
  OFFICE_TIMEOUT:
    "Preview generation timed out. Check Office for a waiting dialog.",
  OFFICE_LIMIT: "The source or generated preview exceeds the allowed size.",
  BROWSER_ERROR:
    "The isolated website preview could not start. You can use the external browser.",
  INVALID_INPUT: "Invalid input. Check the values and try again.",
  INVALID_FILTER: "The filter is invalid. Review its conditions.",
  COLLECTION_DATE_BASIS:
    "Added-time filters work for the current search but cannot be saved as a collection that older versions would misinterpret.",
  QUERY_PLAN_UNSUPPORTED:
    "This query plan contains conditions that this version cannot execute. Review the preview.",
  NOT_FOUND: "This record no longer exists. Refresh the library.",
  VERSION_CONFLICT:
    "This item changed in another window. Refresh before retrying.",
  TAG_CHANGED: "The tag changed. Refresh before retrying.",
  FILE_CHANGED:
    "The original file changed. Recheck its status before retrying.",
  FILE_UNAVAILABLE:
    "The original file is unavailable. Check its location or relink it.",
  FILE_MISSING:
    "The original file is missing. Check its location or relink it.",
  ACCESS_DENIED: "Access was denied. Check file permissions.",
  NOTHING_TO_UNDO: "There is no operation to undo.",
  SEMANTIC_SERVICE:
    "The vector service rejected the request. Check its URL, embedding model and key.",
  SEMANTIC_NETWORK:
    "Could not reach the vector service. Check the connection and service URL.",
  SEMANTIC_CONFIG:
    "Review the vector service URL and embedding model settings.",
  SEMANTIC_DISABLED: "Enable semantic search in Preferences first.",
  AI_NOT_ENABLED: "Enable AI tagging in Preferences first.",
  AI_CONFIG: "Review the AI service URL, model and key.",
  DATABASE_ERROR:
    "The library database could not complete this operation. Keep your backup and retry.",
};
const families: Record<string, string> = {
  SEMANTIC:
    "Semantic indexing or search could not complete. Review the details below.",
  AI: "AI analysis could not complete. Review its settings and the details below.",
  BACKUP:
    "The annotation backup could not be processed. Keep the original backup file.",
  TRANSFER:
    "The transfer task could not complete. Review the details before retrying.",
  PREVIEW: "This file could not be previewed. You can open the original file.",
  WATCH:
    "Folder monitoring needs attention. Review the directory and its permissions.",
  REPAIR:
    "Path repair could not complete. Review the candidates before confirming.",
};
export function errorMessage(error: unknown): string {
  const raw = String(error).replace(/^Error:\s*/, "");
  const match = /^([A-Z][A-Z_0-9]+):\s*([\s\S]*)$/.exec(raw);
  if (currentLanguage() !== "en") return match ? match[2] : raw;
  if (!match) return t(raw);
  const [, code, detail] = match;
  const explanation =
    explanations[code] ||
    families[code.split("_")[0]] ||
    "This operation could not complete. Review the original details below.";
  return `${explanation} [${code}]\nOriginal detail: ${detail}`;
}
