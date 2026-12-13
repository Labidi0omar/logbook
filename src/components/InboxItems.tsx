import { useEffect, useRef, useState, type FormEvent } from "react";
import type { InboxItem } from "../bindings/InboxItem";
import type { PlanKind } from "../bindings/PlanKind";
import type { Project } from "../bindings/Project";
import { api, errorMessage } from "../lib/api";
import { date, time } from "../lib/format";
import { KINDS } from "../lib/plan";
import type { Notice } from "../lib/useAdding";
import { Button } from "./Button";
import styles from "./InboxItems.module.css";

const SOURCES: Record<string, string> = {
  drop: "dropped",
  paste: "added here",
  watch: "from the watched folder",
};

interface Props {
  items: InboxItem[];
  projects: Project[];
  onNotice: (notice: Notice) => void;
}

export function InboxItems({ items, projects, onNotice }: Props) {
  return (
    <ul className={styles.items}>
      {items.map((item) => (
        <Item key={item.id} item={item} projects={projects} onNotice={onNotice} />
      ))}
    </ul>
  );
}

interface ItemProps {
  item: InboxItem;
  projects: Project[];
  onNotice: (notice: Notice) => void;
}

function Item({ item, projects, onNotice }: ItemProps) {
  const [planning, setPlanning] = useState(false);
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
          <span className={styles.at}>
            {date(item.at)}, {time(item.at)}
          </span>{" "}
          {SOURCES[item.source] ?? item.source}
          {item.planned && ", in the plan"}
        </p>
        <NoteField note={item.note} onSave={(note) => run(api.setItemNote(item.id, note))} />
        {planning && (
          <MakeIdea
            item={item}
            projects={projects}
            onNotice={onNotice}
            onClose={() => setPlanning(false)}
          />
        )}
        <div className={styles.actions} hidden={planning}>
          {!item.planned && <Button onClick={() => setPlanning(true)}>Make it an idea</Button>}
          {suggested && (
            <Button
              title={`Add to ${suggested.name}`}
              onClick={() => run(api.setItemProject(item.id, suggested.id))}
            >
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
            <option value="">
              {item.project_id === null ? "Choose a project…" : "No project"}
            </option>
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

interface MakeIdeaProps extends ItemProps {
  onClose: () => void;
}

/** Puts it in the plan of a project. */
function MakeIdea({ item, projects, onNotice, onClose }: MakeIdeaProps) {
  const [title, setTitle] = useState(() =>
    (item.note || item.text?.trim().split("\n")[0] || "").slice(0, 120),
  );
  const [projectId, setProjectId] = useState(item.project_id ?? item.suggested_id);
  const [kind, setKind] = useState<PlanKind | null>(null);
  const [error, setError] = useState<string | null>(null);
  const project = projects.find(({ id }) => id === projectId);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!project) return;
    api.planInboxItem(item.id, project.id, title, kind).then(
      () => {
        onNotice({ text: `Added to the plan of ${project.name}`, failed: false });
        onClose();
      },
      (failure: unknown) => setError(errorMessage(failure)),
    );
  };
  return (
    <form
      className={styles.idea}
      onSubmit={submit}
      onKeyDown={(event) => {
        if (event.key === "Escape") onClose();
      }}
    >
      <input
        autoFocus
        aria-label="Name of the idea"
        placeholder="Name of the idea"
        maxLength={120}
        value={title}
        onChange={(event) => setTitle(event.target.value)}
      />
      <select
        aria-label="Project"
        value={project?.id ?? ""}
        onChange={(event) => setProjectId(Number(event.target.value))}
      >
        {!project && <option value="">Choose a project…</option>}
        {projects.map(({ id, name }) => (
          <option key={id} value={id}>
            {name}
          </option>
        ))}
      </select>
      <select
        aria-label="Kind"
        value={kind ?? ""}
        onChange={(event) => setKind((event.target.value || null) as PlanKind | null)}
      >
        <option value="">Sort it later</option>
        {Object.entries(KINDS).map(([key, name]) => (
          <option key={key} value={key}>
            {name}
          </option>
        ))}
      </select>
      <Button kind="primary" type="submit" disabled={!project || title.trim() === ""}>
        Add to the plan
      </Button>
      <Button kind="quiet" onClick={onClose}>
        Cancel
      </Button>
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
    </form>
  );
}

/** A picture that opens large, or the kind of file. */
export function Preview({ item }: { item: InboxItem }) {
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

export function Text({ text }: { text: string }) {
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
      title={draft || undefined}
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
