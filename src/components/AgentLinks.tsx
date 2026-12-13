import { useEffect, useState } from "react";
import type { AgentLink } from "../bindings/AgentLink";
import type { Connections } from "../bindings/Connections";
import { api, errorMessage } from "../lib/api";
import { Button } from "./Button";
import styles from "./AgentLinks.module.css";

type Agent = keyof Connections;

const NAMES: Record<Agent, string> = { claude: "Claude Code", codex: "Codex" };

const NEXT: Record<Agent, string> = {
  claude:
    "Connected. It works in sessions you start from now on, in the Claude app and in a terminal. The first time, Claude asks if it may use log_work: choose “don’t ask again”.",
  codex: "Connected. It works in sessions you start from now on.",
};

interface Props {
  /** Show nothing if an AI was connected already. */
  onlyIfNone?: boolean;
  onChange?: () => void;
}

/** Lets the user's AIs write the history. */
export function AgentLinks({ onlyIfNone = false, onChange }: Props) {
  const [links, setLinks] = useState<Connections | null>(null);
  const [needed, setNeeded] = useState(!onlyIfNone);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.connections().then(
      (next) => {
        setLinks(next);
        if (!next.claude.connected && !next.codex.connected) setNeeded(true);
      },
      (failure: unknown) => setError(errorMessage(failure)),
    );
  }, []);

  const change = async (agent: Agent, { connected }: AgentLink) => {
    setBusy(true);
    setMessage(null);
    setError(null);
    try {
      await (connected ? api.disconnectAgent(agent) : api.connectAgent(agent));
      setMessage(connected ? null : NEXT[agent]);
      setLinks(await api.connections());
      onChange?.();
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  };

  if (!needed || (onlyIfNone && links === null && error === null)) return null;
  return (
    <div className={styles.box}>
      <div>
        <p className={styles.title}>Let your AI write the history</p>
        <p className={styles.dim}>
          It gets a tool and a skill from Logbook. After each piece of work it writes down what it
          did, whether it works and what comes next.
        </p>
      </div>
      <div className={styles.agents}>
        {links &&
          (Object.keys(NAMES) as Agent[]).map((agent, index) => {
            const link = links[agent];
            if (!link.found && !link.connected) {
              return (
                <span key={agent} className={styles.dim}>
                  {NAMES[agent]} isn’t installed.
                </span>
              );
            }
            return (
              <Button
                key={agent}
                kind={link.connected || index > 0 ? "normal" : "primary"}
                disabled={busy}
                onClick={() => void change(agent, link)}
              >
                {link.connected ? `Disconnect ${NAMES[agent]}` : `Connect ${NAMES[agent]}`}
              </Button>
            );
          })}
      </div>
      <p role="status">{message}</p>
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
