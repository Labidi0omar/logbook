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
import type { CatchUp } from "../bindings/CatchUp";
import type { ClaudeIn } from "../bindings/ClaudeIn";
import type { Connections } from "../bindings/Connections";
import type { Day } from "../bindings/Day";
import type { Found } from "../bindings/Found";
import type { FoundRepo } from "../bindings/FoundRepo";
import type { Freeze } from "../bindings/Freeze";
import type { GitHistory } from "../bindings/GitHistory";
import type { Goal } from "../bindings/Goal";
import type { GoalEdit } from "../bindings/GoalEdit";
import type { Home } from "../bindings/Home";
import type { HotkeyProblems } from "../bindings/HotkeyProblems";
import type { ImportPreview } from "../bindings/ImportPreview";
import type { Inbox } from "../bindings/Inbox";
import type { ItemEdit } from "../bindings/ItemEdit";
import type { Moment } from "../bindings/Moment";
import type { GitHubStatus } from "../bindings/GitHubStatus";
import type { GitTask } from "../bindings/GitTask";
import type { CommitDetails } from "../bindings/CommitDetails";
import type { Reporters } from "../bindings/Reporters";
import type { Repos } from "../bindings/Repos";
import type { PlanEdit } from "../bindings/PlanEdit";
import type { PlanItem } from "../bindings/PlanItem";
import type { PlanKind } from "../bindings/PlanKind";
import type { PlanStage } from "../bindings/PlanStage";
import type { ProviderId } from "../bindings/ProviderId";
import type { Settings } from "../bindings/Settings";
import type { Story } from "../bindings/Story";
import type { Situation } from "../bindings/Situation";
import type { Tracking } from "../bindings/Tracking";
import type { Week } from "../bindings/Week";
import type { WorkState } from "../bindings/WorkState";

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
  getHome: () => invoke<Home>("get_home"),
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
  finishStep: (cardId: number, done: boolean) => invoke<null>("finish_step", { cardId, done }),
  retryCard: (cardId: number) => invoke<null>("retry_card", { cardId }),

  getPlan: (projectId: number) => invoke<PlanItem[]>("get_plan", { projectId }),
  addPlanItem: (projectId: number, title: string, kind: PlanKind | null, stage: PlanStage) =>
    invoke<null>("add_plan_item", { projectId, title, kind, stage }),
  /** Makes an idea of something in the inbox. */
  planInboxItem: (itemId: number, projectId: number, title: string, kind: PlanKind | null) =>
    invoke<null>("plan_inbox_item", { itemId, projectId, title, kind }),
  /** `title` is the one it has now. Only what is in `edit` changes. */
  editPlanItem: (projectId: number, title: string, edit: Partial<PlanEdit>) =>
    invoke<null>("edit_plan_item", { projectId, title, edit }),
  deletePlanItem: (projectId: number, title: string) =>
    invoke<null>("delete_plan_item", { projectId, title }),

  getInbox: () => invoke<Inbox>("get_inbox"),
  /** Without a project they go to the inbox. Returns what couldn't be added. */
  addFiles: (paths: string[], projectId: number | null) =>
    invoke<string[]>("add_files", { paths, projectId }),
  addPastedFile: async (file: File, projectId: number | null, entryId: number | null = null) => {
    // Every copied picture is called "image.png", which would only mislead.
    const name = file.name === "image.png" ? "Pasted.png" : file.name;
    await invoke<null>("add_pasted_file", await file.arrayBuffer(), {
      headers: {
        "x-pasted-file": asciiJson({
          name,
          project_id: projectId,
          entry_id: entryId,
        }),
      },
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

  /** The latest `days` days with commits, or all commits with `text` unless it
      is empty. Null: all projects. */
  getGitHistory: (projectId: number | null, days: number, text: string) =>
    invoke<GitHistory>("get_git_history", { projectId, days, text }),
  getRepos: () => invoke<Repos>("get_repos"),
  getCommit: (hash: string) => invoke<CommitDetails>("get_commit", { hash }),
  openRepoFolder: (repoId: number) => invoke<null>("open_repo_folder", { repoId }),
  /** Opens it in the browser. */
  openRepoPage: (repoId: number) => invoke<null>("open_repo_page", { repoId }),
  /** Opens the agent in the repo. Nothing is changed before the user agrees there. */
  askGit: (repoId: number, agent: ProviderId, task: GitTask) =>
    invoke<ClaudeIn>("ask_git", { repoId, agent, task }),
  /** The project's sessions and features. */
  getStory: (projectId: number) => invoke<Story>("get_story", { projectId }),
  /** Opens it in the Claude app or a terminal, as chosen in Settings. */
  continueChat: (chatId: number) => invoke<null>("continue_chat", { chatId }),
  /** The agents that can be given a prompt that fills Logbook. */
  getReporters: () => invoke<Reporters>("get_reporters"),
  /** Reads every old chat and returns a prompt about them. Can take a minute. */
  copyFindProjects: () => invoke<string>("copy_find_projects"),
  openFindProjects: (agent: ProviderId) => invoke<ClaudeIn>("open_find_projects", { agent }),
  /** What there is to write a project's past from. */
  getCatchUp: (projectId: number) => invoke<CatchUp>("get_catch_up", { projectId }),
  /** Writes the old chats to files, and returns the prompt that points to them. */
  copyCatchUp: (projectId: number) => invoke<string>("copy_catch_up", { projectId }),
  openCatchUp: (projectId: number, agent: ProviderId) =>
    invoke<ClaudeIn>("open_catch_up", { projectId, agent }),
  /** Sends the conversation to the user's AI. Can take two minutes. */
  summarizeChat: (chatId: number) => invoke<null>("summarize_chat", { chatId }),
  deleteSession: (chatId: number | null, entryIds: number[]) =>
    invoke<null>("delete_session", { chatId, entryIds }),
  /** Returns the new entry's id. */
  addNote: (projectId: number, moment: Moment, note: string) =>
    invoke<number>("add_note", { projectId, moment, note }),
  addFeature: (projectId: number, moment: Moment, name: string, state: WorkState) =>
    invoke<null>("add_feature", { projectId, moment, name, state }),
  setEntryNote: (entryId: number, note: string) =>
    invoke<null>("set_entry_note", { entryId, note }),
  setEntryState: (entryId: number, state: WorkState) =>
    invoke<null>("set_entry_state", { entryId, state }),
  connections: () => invoke<Connections>("connections"),
  /** Lets this AI write to the history. Changes the AI's own settings. */
  connectAgent: (agent: ProviderId) => invoke<null>("connect_agent", { agent }),
  disconnectAgent: (agent: ProviderId) => invoke<null>("disconnect_agent", { agent }),

  search: (query: string) => invoke<Found>("search", { query }),

  /** Without a repo it is about the one with the latest commit. */
  stuckSituation: (projectId: number, repoId: number | null) =>
    invoke<Situation>("stuck_situation", { projectId, repoId }),
  /** Returns the prompt for the clipboard. */
  copyStuck: (projectId: number, repoId: number | null, question: string) =>
    invoke<string>("copy_stuck", { projectId, repoId, question }),
  openStuck: (projectId: number, repoId: number | null, question: string, agent: ProviderId) =>
    invoke<ClaudeIn>("open_stuck", { projectId, repoId, question, agent }),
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
  /** Opens the agent's own sign-in, and ends when the user is done with it. */
  signIn: (provider: ProviderId) => invoke<null>("sign_in", { provider }),
  githubStatus: () => invoke<GitHubStatus>("github_status"),
  /** Returns with a code. The rest goes on in the background, and ends with
      "tracking-changed". */
  githubSignIn: () => invoke<GitHubStatus>("github_sign_in"),
  /** Opens the page where the user types the code. */
  githubOpen: () => invoke<null>("github_open"),
  githubCancel: () => invoke<null>("github_cancel"),
  githubSignOut: () => invoke<null>("github_sign_out"),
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
