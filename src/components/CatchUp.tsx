import { useEffect, useState } from "react";
import type { CatchUp as Overview } from "../bindings/CatchUp";
import type { Story } from "../bindings/Story";
import { api, errorMessage } from "../lib/api";
import { count, date } from "../lib/format";
import { PromptBox } from "./PromptBox";
import styles from "./AgentLinks.module.css";

interface Props {
  projectId: number;
  /** What was found changes with it. */
  story: Story;
  /** Goes up when an AI was connected or disconnected. */
  links: number;
}

/** Has the user's agent write the history of what came before Logbook. */
export function CatchUp({ projectId, story, links }: Props) {
  const [found, setFound] = useState<Overview | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    api.getCatchUp(projectId).then(
      (next) => current && setFound(next),
      (failure: unknown) => current && setError(errorMessage(failure)),
    );
    return () => {
      current = false;
    };
  }, [projectId, story, links]);

  if (error !== null) {
    return (
      <p className={styles.error} role="alert">
        {error}
      </p>
    );
  }
  if (found === null) return null;
  return (
    <PromptBox
      title="Fill in from the beginning"
      reporters={found.reporters}
      working="Collecting the old chats…"
      copied="Copied. Paste it into a new Claude Code session in this project’s folder."
      onOpen={(agent) => api.openCatchUp(projectId, agent)}
      onCopy={() => api.copyCatchUp(projectId)}
    >
      {describe(found)}
    </PromptBox>
  );
}

function describe({ chats, open, commits, first_at: first }: Overview): string {
  const sources = [
    ...(chats > 0 ? [count(chats, "old chat")] : []),
    ...(commits > 0 ? [count(commits, "commit")] : []),
    "the code",
  ];
  const last = sources.pop();
  const all = sources.length > 0 ? `${sources.join(", ")} and ${last}` : last;
  const since = first === null ? "" : `, back to ${date(first)}`;
  const left = open > 0 && open < chats ? ` ${open} of the chats have no notes yet.` : "";
  return (
    `Your AI reads ${all}${since}, and writes down each feature on the day it was made.${left} ` +
    "It runs under your account, and takes longer the more chats there are."
  );
}
