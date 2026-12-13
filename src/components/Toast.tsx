import { useEffect, useState } from "react";
import type { Notice } from "../lib/useAdding";
import styles from "./Toast.module.css";

/** Says what just happened, and can take it back. */
export function Toast({ notice, onClose }: { notice: Notice | null; onClose: () => void }) {
  // It keeps its text while it leaves.
  const [last, setLast] = useState(notice);
  useEffect(() => {
    if (notice) setLast(notice);
  }, [notice]);
  const shown = notice ?? last;
  return (
    <div className={styles.place} role="status">
      <div
        className={styles.toast}
        data-open={notice !== null || undefined}
        data-failed={shown?.failed || undefined}
        inert={notice === null}
      >
        <span>{shown?.text}</span>
        {shown?.undo && (
          <button
            type="button"
            onClick={() => {
              shown.undo?.();
              onClose();
            }}
          >
            Undo
          </button>
        )}
      </div>
    </div>
  );
}
