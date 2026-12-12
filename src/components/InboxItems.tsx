import { useEffect, useRef, useState } from "react";
import type { InboxItem } from "../bindings/InboxItem";
import type { Project } from "../bindings/Project";
import { api, errorMessage } from "../lib/api";
import { date, time } from "../lib/format";
import { Button } from "./Button";
import styles from "./InboxItems.module.css";

const SOURCES: Record<string, string> = {
  drop: "dropped",
  paste: "pasted",
  watch: "from the watched folder",
};

interface Props {
  items: InboxItem[];
  projects: Project[];
}

export function InboxItems({ items, projects }: Props) {
  return (
    <ul className={styles.items}>
      {items.map((item) => (
        <Item key={item.id} item={item} projects={projects} />
      ))}
    </ul>
  );
}

function Item({ item, projects }: { item: InboxItem; projects: Project[] }) {
  const [error, setError] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  const suggested = projects.find(({ id }) => id === item.suggested_id);

  const run = (action: Promise<unknown>) => {
    action.then(
      () => setError(null),
      (failure: unknown) => setError(errorMessage(failure)),
    );
  };

  return (
    <li className={styles.item}>
      <Preview item={item} />
      <div className={styles.body}>
        {item.text !== null ? (
          <Text text={item.text} />
        ) : (
          <p className={styles.name}>{item.name}</p>
        )}
        <p className={styles.dim}>
          {date(item.at)}, {time(item.at)} · {SOURCES[item.source] ?? item.source}
        </p>
        <NoteField note={item.note} onSave={(note) => run(api.setItemNote(item.id, note))} />
        <div className={styles.actions}>
          {suggested && (
            <Button onClick={() => run(api.setItemProject(item.id, suggested.id))}>
              Add to {suggested.name}
            </Button>
          )}
          <select
            aria-label="Project"
            value={item.project_id ?? ""}
            onChange={(event) => {
              const id = event.target.value;
              run(api.setItemProject(item.id, id === "" ? null : Number(id)));
            }}
          >
            <option value="">{item.project_id === null ? "Choose a project…" : "No project"}</option>
            {projects.map((project) => (
              <option key={project.id} value={project.id}>
                {project.name}
              </option>
            ))}
          </select>
          {item.path !== null && (
            <Button kind="quiet" onClick={() => run(api.showItemFile(item.id))}>
              Show file
            </Button>
          )}
          {deleting ? (
            <>
              <Button autoFocus onClick={() => run(api.deleteItem(item.id))}>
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
        {error !== null && (
          <p className={styles.error} role="alert">
            {error}
          </p>
        )}
      </div>
    </li>
  );
}

/** A picture that opens large, or the kind of file. */
function Preview({ item }: { item: InboxItem }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [broken, setBroken] = useState(false);

  if (item.kind !== "image" || item.path === null || broken) {
    const extension = item.name.includes(".") ? item.name.split(".").pop() : "file";
    return (
      <div className={styles.kind} aria-hidden="true">
        {item.kind === "text" ? "text" : extension?.slice(0, 5)}
      </div>
    );
  }
  const source = api.fileUrl(item.path);
  return (
    <>
      <button
        type="button"
        className={styles.thumbnail}
        aria-label={`Show ${item.name} large`}
        onClick={() => dialog.current?.showModal()}
      >
        <img src={source} alt="" loading="lazy" decoding="async" onError={() => setBroken(true)} />
      </button>
      <dialog
        ref={dialog}
        className={styles.viewer}
        aria-label={item.name}
        onClick={() => dialog.current?.close()}
      >
        <img src={source} alt={item.name} loading="lazy" />
      </dialog>
    </>
  );
}

const LONG_TEXT = 280;

function Text({ text }: { text: string }) {
  const [open, setOpen] = useState(false);
  const long = text.length > LONG_TEXT || text.split("\n").length > 4;
  return (
    <>
      <p className={long && !open ? styles.clipped : styles.text}>{text}</p>
      {long && (
        <button type="button" className={styles.more} onClick={() => setOpen(!open)}>
          {open ? "Show less" : "Show all"}
        </button>
      )}
    </>
  );
}

function NoteField({ note, onSave }: { note: string; onSave: (note: string) => void }) {
  const [draft, setDraft] = useState(note);
  useEffect(() => setDraft(note), [note]);
  return (
    <input
      className={styles.note}
      aria-label="Note"
      placeholder="Add a note"
      maxLength={300}
      value={draft}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={() => {
        if (draft.trim() !== note) onSave(draft);
      }}
      onKeyDown={(event) => {
        if (event.key === "Enter") event.currentTarget.blur();
      }}
    />
  );
}
