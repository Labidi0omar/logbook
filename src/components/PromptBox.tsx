import { useState, type ReactNode } from "react";
import type { ClaudeIn } from "../bindings/ClaudeIn";
import type { ProviderId } from "../bindings/ProviderId";
import type { Reporters } from "../bindings/Reporters";
import { errorMessage } from "../lib/api";
import { openedMessage } from "../lib/opened";
import { Button } from "./Button";
import styles from "./AgentLinks.module.css";

const NAMES: Record<ProviderId, string> = { claude: "Claude Code", codex: "Codex", api: "" };

interface Props {
  title: string;
  children: ReactNode;
  reporters: Reporters;
  /** Shown while the prompt is being made. */
  working: string;
  /** What to do with the copied prompt. */
  copied: string;
  onOpen: (agent: ProviderId) => Promise<ClaudeIn>;
  onCopy: () => Promise<string>;
}

/** A prompt that has the user's agent fill Logbook. */
export function PromptBox(props: Props) {
  const { title, children, reporters, working, copied, onOpen, onCopy } = props;
  const { agents, connected } = reporters;
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const run = async (action: Promise<string>) => {
    setBusy(true);
    setMessage(working);
    setError(null);
    try {
      setMessage(await action);
    } catch (failure) {
      setMessage(null);
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  };
  const copy = async () => {
    await navigator.clipboard.writeText(await onCopy());
    return copied;
  };

  return (
    <div className={styles.box}>
      <div>
        <p className={styles.title}>{title}</p>
        <p className={styles.dim}>
          {children} {!connected && "Press Connect above first."}
        </p>
      </div>
      {connected && (
        <div className={styles.agents}>
          {agents.map((agent, index) => (
            <Button
              key={agent}
              kind={index === 0 ? "primary" : "normal"}
              disabled={busy}
              onClick={() =>
                void run(onOpen(agent).then((opened) => openedMessage(NAMES[agent], opened)))
              }
            >
              Open in {NAMES[agent]}
            </Button>
          ))}
          <Button
            kind={agents.length === 0 ? "primary" : "normal"}
            disabled={busy}
            onClick={() => void run(copy())}
          >
            Copy prompt
          </Button>
        </div>
      )}
      <p role="status">{message}</p>
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
