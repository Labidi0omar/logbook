import { useEffect, useState } from "react";
import type { Reporters } from "../bindings/Reporters";
import { api, errorMessage } from "../lib/api";
import { AgentLinks } from "./AgentLinks";
import { PromptBox } from "./PromptBox";
import styles from "./FindProjects.module.css";

/** Has the user's agent find their projects and add them, with their history. */
export function FindProjects() {
  const [reporters, setReporters] = useState<Reporters | null>(null);
  const [links, setLinks] = useState(0);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    api.getReporters().then(
      (next) => current && setReporters(next),
      (failure: unknown) => current && setError(errorMessage(failure)),
    );
    return () => {
      current = false;
    };
  }, [links]);

  return (
    <div className={styles.find}>
      <AgentLinks onlyIfNone onChange={() => setLinks(links + 1)} />
      {reporters && (
        <PromptBox
          title="Find my projects"
          reporters={reporters}
          working="Reading your old chats. This can take a minute…"
          copied="Copied. Paste it into a new Claude Code session."
          onOpen={api.openFindProjects}
          onCopy={api.copyFindProjects}
        >
          Your AI goes through all your Claude Code chats, shows you the projects it found, and asks
          which ones to add. Then it adds them here and fills in their history. It runs under your
          account, and takes longer the more chats there are.
        </PromptBox>
      )}
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
