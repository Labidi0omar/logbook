import { useState } from "react";
import type { Timer } from "../bindings/Timer";
import { api, errorMessage } from "../lib/api";
import { Button } from "./Button";
import styles from "./SessionButton.module.css";

interface Props {
  projectId: number;
  projectName: string;
  timer: Timer | null;
}

export function SessionButton({ projectId, projectName, timer }: Props) {
  const [error, setError] = useState<string | null>(null);
  const running = timer?.project_id === projectId;

  const toggle = () => {
    (running ? api.stopSession() : api.startSession(projectId)).then(
      () => setError(null),
      (failure: unknown) => setError(errorMessage(failure)),
    );
  };

  return (
    <>
      <Button
        kind={running ? "primary" : "normal"}
        aria-label={`${running ? "Stop" : "Start"} a session on ${projectName}`}
        onClick={toggle}
      >
        {running ? "Stop" : "Start"}
      </Button>
      {error !== null && (
        <span className={styles.error} role="alert">
          {error}
        </span>
      )}
    </>
  );
}
