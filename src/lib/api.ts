// The only file that talks to Rust. Types come from src/bindings, which
// `npm run bindings` generates from the Rust structs.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview, type DragDropEvent } from "@tauri-apps/api/webview";
import type { Activity } from "../bindings/Activity";
import type { AiStatus } from "../bindings/AiStatus";
import type { AppInfo } from "../bindings/AppInfo";
import type { Backups } from "../bindings/Backups";
import type { CardText } from "../bindings/CardText";
import type { Day } from "../bindings/Day";
import type { Found } from "../bindings/Found";
import type { FoundRepo } from "../bindings/FoundRepo";
import type { Freeze } from "../bindings/Freeze";
import type { Goal } from "../bindings/Goal";
import type { GoalEdit } from "../bindings/GoalEdit";
import type { HotkeyProblems } from "../bindings/HotkeyProblems";
import type { ImportPreview } from "../bindings/ImportPreview";
import type { Inbox } from "../bindings/Inbox";
import type { ItemEdit } from "../bindings/ItemEdit";
import type { ProviderId } from "../bindings/ProviderId";
import type { Settings } from "../bindings/Settings";
import type { Situation } from "../bindings/Situation";
import type { Tracking } from "../bindings/Tracking";
import type { Week } from "../bindings/Week";

/** A header can only hold plain ASCII, and a file name can hold anything. */
function asciiJson(value: unknown): string {
  return JSON.stringify(value).replace(
    /[^\x20-\x7e]/g,
    (letter) => `\\u${letter.charCodeAt(0).toString(16).padStart(4, "0")}`,
  );
}

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  openDataDir: () => invoke<null>("open_data_dir"),

  /** What happened during the start, if there is something to say. Only once. */
  startupNotice: () => invoke<string | null>("startup_notice"),
  startsWithSystem: () => invoke<boolean>("starts_with_system"),
  setStartsWithSystem: (on: boolean) => invoke<null>("set_starts_with_system", { on }),

  getBackups: () => invoke<Backups>("get_backups"),
  /** Asks where. Returns what to tell the user, or null when it was cancelled. */
  exportData: () => invoke<string | null>("export_data"),
  /** Asks for a file. Null when that was cancelled. */
  pickImport: (fromBackups: boolean) =>
    invoke<ImportPreview | null>("pick_import", { fromBackups }),
  /** Replaces everything and restarts Logbook. */
  importData: (path: string) => invoke<null>("import_data", { path }),

  getTracking: () => invoke<Tracking>("get_tracking"),
  getActivity: (projectId: number) => invoke<Activity>("get_activity", { projectId }),
  /** The last 26 weeks, from a Monday to today. */
  getHeatmap: () => invoke<Day[]>("get_heatmap"),
  getWeek: () => invoke<Week>("get_week"),
  /** Returns the new project's id. */
  createProject: (name: string) => invoke<number>("create_project", { name }),
  updateProject: (projectId: number, name: string, color: string) =>
    invoke<null>("update_project", { projectId, name, color }),
  deleteProject: (projectId: number) => invoke<null>("delete_project", { projectId }),
  /** `makeRoom` is needed when the limit of active projects is reached. */
  activateProject: (projectId: number, makeRoom: Freeze | null) =>
    invoke<null>("activate_project", { projectId, makeRoom }),
  freezeProject: (freeze: Freeze) => invoke<null>("freeze_project", { freeze }),
  finishProject: (projectId: number) => invoke<null>("finish_project", { projectId }),
  /** Null when the picker was cancelled. */
  pickFolder: (title: string) => invoke<string | null>("pick_folder", { title }),
  findRepos: (folder: string) => invoke<FoundRepo[]>("find_repos", { folder }),
  linkRepos: (projectId: number, paths: string[]) =>
    invoke<null>("link_repos", { projectId, paths }),
  unlinkRepo: (repoId: number) => invoke<null>("unlink_repo", { repoId }),

  /** Also stops the session running on another project. */
  startSession: (projectId: number) => invoke<null>("start_session", { projectId }),
  stopSession: () => invoke<null>("stop_session"),
  editCard: (cardId: number, text: CardText) => invoke<null>("edit_card", { cardId, text }),
  setCardNote: (cardId: number, note: string) => invoke<null>("set_card_note", { cardId, note }),
  retryCard: (cardId: number) => invoke<null>("retry_card", { cardId }),

  getInbox: () => invoke<Inbox>("get_inbox"),
  /** Without a project they go to the inbox. Returns what couldn't be added. */
  addFiles: (paths: string[], projectId: number | null) =>
    invoke<string[]>("add_files", { paths, projectId }),
  addPastedFile: async (file: File, projectId: number | null) => {
    // Every copied picture is called "image.png", which would only mislead.
    const name = file.name === "image.png" ? "Pasted.png" : file.name;
    await invoke<null>("add_pasted_file", await file.arrayBuffer(), {
      headers: { "x-pasted-file": asciiJson({ name, project_id: projectId }) },
    });
  },
  addText: (text: string, projectId: number | null) =>
    invoke<null>("add_text", { text, projectId }),
  /** Null puts it back in the inbox. */
  setItemProject: (itemId: number, projectId: number | null) =>
    invoke<null>("set_item_project", { itemId, projectId }),
  setItemNote: (itemId: number, note: string) => invoke<null>("set_item_note", { itemId, note }),
  deleteItem: (itemId: number) => invoke<null>("delete_item", { itemId }),
  showItemFile: (itemId: number) => invoke<null>("show_item_file", { itemId }),
  /** Only works for files in the inbox folder. */
  fileUrl: (path: string) => convertFileSrc(path),
  onFilesDragged: (callback: (event: DragDropEvent) => void) =>
    getCurrentWebview().onDragDropEvent(({ payload }) => callback(payload)),

  search: (query: string) => invoke<Found>("search", { query }),

  /** Without a repo it is about the one with the latest commit. */
  stuckSituation: (projectId: number, repoId: number | null) =>
    invoke<Situation>("stuck_situation", { projectId, repoId }),
  /** Returns the prompt for the clipboard. */
  copyStuck: (projectId: number, repoId: number | null, question: string) =>
    invoke<string>("copy_stuck", { projectId, repoId, question }),
  openStuck: (projectId: number, repoId: number | null, question: string, agent: ProviderId) =>
    invoke<null>("open_stuck", { projectId, repoId, question, agent }),
  hotkeyProblems: () => invoke<HotkeyProblems>("hotkey_problems"),
  /** Call it with true while the user presses new keys, and then with false. */
  pauseHotkeys: (paused: boolean) => invoke<null>("pause_hotkeys", { paused }),

  /** The nearest deadline first. */
  getGoals: () => invoke<Goal[]>("get_goals"),
  createGoal: (title: string) => invoke<null>("create_goal", { title }),
  /** Only what is given changes. An empty day removes it. */
  updateGoal: (goalId: number, edit: Partial<GoalEdit>) =>
    invoke<null>("update_goal", { goalId, edit }),
  deleteGoal: (goalId: number) => invoke<null>("delete_goal", { goalId }),
  /** A project counts toward one goal at most. Null unlinks it. */
  linkGoal: (projectId: number, goalId: number | null) =>
    invoke<null>("link_goal", { projectId, goalId }),
  addGoalItem: (goalId: number, text: string) => invoke<null>("add_goal_item", { goalId, text }),
  updateGoalItem: (itemId: number, edit: Partial<ItemEdit>) =>
    invoke<null>("update_goal_item", { itemId, edit }),
  deleteGoalItem: (itemId: number) => invoke<null>("delete_goal_item", { itemId }),

  setAllowAi: (projectId: number, allow: boolean) =>
    invoke<null>("set_allow_ai", { projectId, allow }),
  aiStatus: () => invoke<AiStatus>("ai_status"),
  testAi: (provider: ProviderId) => invoke<null>("test_ai", { provider }),
  unblockAi: (provider: ProviderId) => invoke<null>("unblock_ai", { provider }),
  /** An empty key removes the stored one. There is no way to read it back. */
  setApiKey: (key: string) => invoke<null>("set_api_key", { key }),

  /** Calls back whenever projects or tracked time may have changed. */
  onTrackingChanged: (callback: () => void) => listen("tracking-changed", callback),
  /** The hotkey or the tray menu asks for the "I'm stuck" panel. */
  onStuck: (callback: () => void) => listen("stuck", callback),
};

/** Rust errors arrive as a ready-to-show string. */
export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
