import { useEffect, useRef, useState, type FormEvent } from "react";
import type { Freeze } from "../bindings/Freeze";
import type { Project } from "../bindings/Project";
import { errorMessage } from "../lib/api";
import { Button } from "./Button";
import styles from "./FreezeDialog.module.css";

interface Props {
  title: string;
  /** The projects that can be frozen. If it is only one, name it in the title. */
  choices: Project[];
  /** The project with a session started by hand that is running now. */
  runningId: number | undefined;
  confirm: string;
  onConfirm: (freeze: Freeze) => Promise<unknown>;
  onClose: () => void;
}

/** Render it only while it is open. */
export function FreezeDialog({ title, choices, runningId, confirm, onConfirm, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [only, ...others] = choices;
  const [chosen, setChosen] = useState(only && others.length === 0 ? only.id : null);
  const [reason, setReason] = useState("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => dialog.current?.showModal(), []);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (chosen === null) return;
    onConfirm({ project_id: chosen, reason }).then(onClose, (failure: unknown) =>
      setError(errorMessage(failure)),
    );
  };

  return (
    <dialog ref={dialog} className={styles.dialog} aria-label={title} onClose={onClose}>
      <form onSubmit={submit}>
        <h2>{title}</h2>
        <p className={styles.dim}>
          A frozen project keeps its notes, and its commits are still tracked
        </p>
        {others.length > 0 && (
          <div className={styles.choices} role="radiogroup" aria-label="Project to freeze">
            {choices.map((project) => (
              <label key={project.id}>
                <input
                  type="radio"
                  name="freeze"
                  checked={chosen === project.id}
                  onChange={() => setChosen(project.id)}
                />
                <span className={styles.dot} style={{ background: project.color }} />
                <span className={styles.name} title={project.name}>
                  {project.name}
                </span>
              </label>
            ))}
          </div>
        )}
        {chosen !== null && chosen === runningId && <p>Its running session will be stopped</p>}
        <label className={styles.reason}>
          Why? (optional)
          <input
            maxLength={200}
            value={reason}
            onChange={(event) => setReason(event.target.value)}
          />
        </label>
        {error !== null && (
          <p className={styles.error} role="alert">
            {error}
          </p>
        )}
        <div className={styles.actions}>
          <Button kind="primary" type="submit" disabled={chosen === null}>
            {confirm}
          </Button>
          <Button onClick={onClose}>Cancel</Button>
        </div>
      </form>
    </dialog>
  );
}
