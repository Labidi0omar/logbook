import { useEffect, useRef, useState } from "react";
import type { ImportPreview } from "../bindings/ImportPreview";
import { api, errorMessage } from "../lib/api";
import { count, date, time } from "../lib/format";
import { Button } from "./Button";
import styles from "./FreezeDialog.module.css";

interface Props {
  preview: ImportPreview;
  onClose: () => void;
}

/** Render it only while it is open. */
export function ImportDialog({ preview, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [importing, setImporting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    dialog.current?.showModal();
    // The dialog itself would focus the button that replaces everything.
    dialog.current?.querySelector<HTMLButtonElement>("button:last-of-type")?.focus();
  }, []);

  const start = () => {
    setImporting(true);
    setError(null);
    // When it works, Logbook restarts and this window goes away.
    api.importData(preview.path).catch((failure: unknown) => {
      setImporting(false);
      setError(errorMessage(failure));
    });
  };

  const contents = [
    count(preview.projects, "project"),
    count(preview.commits, "commit"),
    count(preview.notes, "left-off note"),
    count(preview.goals, "goal"),
    count(preview.inbox_items, "inbox item"),
  ].join(", ");

  return (
    <dialog
      ref={dialog}
      className={styles.dialog}
      aria-label="Replace everything in Logbook?"
      onCancel={(event) => {
        if (importing) event.preventDefault();
      }}
      onClose={onClose}
    >
      <h2>Replace everything in Logbook?</h2>
      <p>
        This file is from {date(preview.made_at)}, {time(preview.made_at)}. It has {contents}.
      </p>
      <p className={styles.dim}>
        What you have now is replaced, not added to. It is first saved in the backups folder, and
        importing that file brings it back. Your repos aren’t touched.
      </p>
      {!preview.has_files && (
        <p className={styles.dim}>
          A backup doesn’t include inbox files. Items whose file was deleted since come back
          without it.
        </p>
      )}
      <p className={styles.dim}>
        Only import a file you made yourself. It also sets which AI may read your repos.
      </p>
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
      <div className={styles.actions}>
        <Button kind="primary" disabled={importing} onClick={start}>
          {importing ? "Importing, then restarting…" : "Replace and restart"}
        </Button>
        <Button disabled={importing} onClick={onClose}>
          Cancel
        </Button>
      </div>
    </dialog>
  );
}
