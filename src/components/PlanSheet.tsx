import { XIcon } from "@phosphor-icons/react/dist/csr/X";
import { useEffect, useRef, useState } from "react";
import type { PlanEdit } from "../bindings/PlanEdit";
import type { PlanItem } from "../bindings/PlanItem";
import type { PlanKind } from "../bindings/PlanKind";
import type { PlanStage } from "../bindings/PlanStage";
import type { WorkState } from "../bindings/WorkState";
import { count, date } from "../lib/format";
import { KINDS, STAGES } from "../lib/plan";
import { Button } from "./Button";
import { Preview } from "./InboxItems";
import { StageIcon } from "./StageIcon";
import styles from "./PlanSheet.module.css";

const SAYS: Record<WorkState, string> = {
  works: "It works",
  untested: "Not tested yet",
  unfinished: "Unfinished",
  broken: "Broken",
};

interface Props {
  item: PlanItem;
  error: string | null;
  onEdit: (change: Partial<PlanEdit>) => void;
  onDelete: () => void;
  onClose: () => void;
}

/** One thing in the plan, as a page beside it. Render it only while it is open. */
export function PlanSheet({ item, error, onEdit, onDelete, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [title, setTitle] = useState(item.title);
  const [note, setNote] = useState(item.note);
  const [deleting, setDeleting] = useState(false);
  const { report, pictures } = item;
  const files = pictures.filter(({ kind }) => kind !== "text");

  useEffect(() => dialog.current?.showModal(), []);
  // If the new name couldn't be used, the old one comes back.
  useEffect(() => setTitle(item.title), [item.title, error]);

  const saveTitle = () => {
    const name = title.trim();
    if (name === "") setTitle(item.title);
    else if (name !== item.title) onEdit({ title: name });
  };
  const saveNote = () => {
    if (note.trim() !== item.note) onEdit({ note });
  };

  return (
    <dialog
      ref={dialog}
      className={styles.sheet}
      aria-label={item.title}
      onCancel={(event) => {
        // Escape. The field that is open gets saved first.
        if (event.target === event.currentTarget) (document.activeElement as HTMLElement).blur();
      }}
      onClose={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) event.currentTarget.close();
      }}
    >
      <div className={styles.body}>
        <button
          type="button"
          className={styles.close}
          aria-label="Close"
          onClick={() => dialog.current?.close()}
        >
          <XIcon size={18} aria-hidden />
        </button>
        {report ? (
          <h2 className={styles.title}>{item.title}</h2>
        ) : (
          <textarea
            className={styles.title}
            aria-label="Name"
            rows={1}
            maxLength={120}
            value={title}
            onChange={(event) => setTitle(event.target.value.replace(/\n/g, " "))}
            onBlur={saveTitle}
            onKeyDown={(event) => {
              if (event.key !== "Enter") return;
              event.preventDefault();
              event.currentTarget.blur();
            }}
          />
        )}
        {error !== null && (
          <p className={styles.error} role="alert">
            {error}
          </p>
        )}

        <div className={styles.chips} role="group" aria-label="Stage">
          {(Object.keys(STAGES) as PlanStage[]).map((stage) => (
            <button
              key={stage}
              type="button"
              aria-pressed={item.stage === stage}
              onClick={() => onEdit({ stage })}
            >
              <StageIcon stage={stage} />
              {STAGES[stage]}
            </button>
          ))}
        </div>
        <div className={styles.chips} role="group" aria-label="Kind">
          {(Object.keys(KINDS) as PlanKind[]).map((kind) => (
            <button
              key={kind}
              type="button"
              data-kind={kind}
              aria-pressed={item.kind === kind}
              onClick={() => onEdit(item.kind === kind ? { no_kind: true } : { kind })}
            >
              <span className={styles.dot} aria-hidden />
              {KINDS[kind]}
            </button>
          ))}
        </div>

        <textarea
          className={styles.note}
          aria-label="Note"
          placeholder="Write down what you have in mind"
          value={note}
          onChange={(event) => setNote(event.target.value)}
          onBlur={saveNote}
        />

        {files.length > 0 && (
          <div className={styles.pictures}>
            {files.map((file) => (
              <Preview key={file.id} item={file} />
            ))}
          </div>
        )}

        {report && (
          <section className={styles.report}>
            <h3 data-state={report.state}>{SAYS[report.state]}</h3>
            {report.did !== "" && <p>{report.did}</p>}
            {report.broken !== "" && <p>Broken: {report.broken}</p>}
            {report.next !== "" && <p>Next: {report.next}</p>}
            <p className={styles.dim}>
              {date(report.at)}
              {report.times > 1 && `, worked on ${count(report.times, "time")}`}
            </p>
          </section>
        )}

        {!report && (
          <div className={styles.actions}>
            {deleting ? (
              <>
                <Button autoFocus onClick={onDelete}>
                  Delete for good
                </Button>
                <Button kind="quiet" onClick={() => setDeleting(false)}>
                  Keep
                </Button>
              </>
            ) : (
              <Button kind="quiet" onClick={() => setDeleting(true)}>
                Delete
              </Button>
            )}
          </div>
        )}
      </div>
    </dialog>
  );
}
