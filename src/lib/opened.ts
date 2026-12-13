import type { ClaudeIn } from "../bindings/ClaudeIn";

/** What to tell the user after an agent was opened. */
export function openedMessage(agent: string, opened: ClaudeIn): string {
  return opened === "app"
    ? "The Claude app opens with the prompt filled in. Confirm the folder, then press send."
    : `Opened ${agent} in a new window.`;
}
