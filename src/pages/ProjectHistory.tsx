import { useState, type FormEvent } from "react";
import type { Project } from "../bindings/Project";
import type { Story } from "../bindings/Story";
import type { WorkEntry } from "../bindings/WorkEntry";
import type { WorkSession } from "../bindings/WorkSession";
import type { WorkState } from "../bindings/WorkState";
import { AgentLinks } from "../components/AgentLinks";
import { Button } from "../components/Button";
import { CatchUp } from "../components/CatchUp";
import { Commits } from "../components/Commits";
import { EntryNote } from "../components/EntryNote";
import { Preview, Text } from "../components/InboxItems";
import { StateSelect } from "../components/StateSelect";
import { api, errorMessage } from "../lib/api";
import { count, dayName, time } from "../lib/format";
import { sessionTitle } from "../lib/sessionTitle";
import styles from "./ProjectHistory.module.css";

const SHOWN = 20;

const WRITERS: Record<string, string> = {
  me: "Your note",
  user: "Added by you",
  claude: "Claude Code",
  codex: "Codex",
};

interface Props {
  project: Project;
  story: Story;
}

export function ProjectHistory({ project, story }: Props) {
  const [writing, setWriting] = useState(false);
  const [links, setLinks] = useState(0);
  const [catching, setCatching] = useState(false);
  const [shown, setShown] = useState(SHOWN);
  const sessions = story.sessions.slice(0, shown);

  return (
    <div className={styles.page}>
      <AgentLinks onlyIfNone onChange={() => setLinks(links + 1)} />
      {project.repos.length > 0 && (catching || story.features.length === 0) && (
        <CatchUp projectId={project.id} story={story} links={links} />
      )}
      {writing ? (
        <EntryNote
          projectId={project.id}
          entryId={null}
          moment={{ session: "", at: null }}
          note=""
          onClose={() => setWriting(false)}
        />
      ) : (
        <div className={styles.top}>
          <button type="button" className={styles.newNote} onClick={() => setWriting(true)}>
            Write a note or paste a screenshot…
          </button>
          {project.repos.length > 0 && story.features.length > 0 && !catching && (
            <Button onClick={() => setCatching(true)}>Fill in from the beginning</Button>
          )}
        </div>
      )}
      {sessions.length === 0 && (
        <p className={styles.dim}>
          {project.repos.length === 0
            ? "Link a repo under Overview. Your Claude Code sessions about it then appear here, also the old ones."
            : "No sessions yet. They appear here when Claude Code works in this project’s repo."}
        </p>
      )}
      <ol className={styles.trail}>
        {sessions.map((session, index) => (
          <li key={session.key} className={styles.stop}>
            <div className={styles.when}>
              {session.day !== sessions[index - 1]?.day && <h2>{dayName(session.day)}</h2>}
              <span className={styles.at}>
                {session.start === session.end
                  ? time(session.end)
                  : `${time(session.start)} to ${time(session.end)}`}
              </span>
            </div>
            <div className={styles.item}>
              <SessionCard projectId={project.id} session={session} />
            </div>
          </li>
        ))}
      </ol>
      {story.sessions.length > shown && (
        <div>
          <Button onClick={() => setShown(shown + SHOWN)}>Show older</Button>
        </div>
      )}
    </div>
  );
}

function SessionCard({ projectId, session }: { projectId: number; session: WorkSession }) {
  const [open, setOpen] = useState<"note" | "feature" | "delete" | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { chat_id: chatId, features, notes, files } = session;
  const alone = session.source === "me";
  const moment = { session: session.session, at: session.end };
  const pictures = [...features, ...notes].flatMap(({ items }) => items);

  const run = async (action: Promise<unknown>) => {
    setBusy(true);
    try {
      await action;
      setError(null);
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  };

  return (
    <article className={styles.card}>
      <header className={styles.head}>
        {!alone && <h3>{sessionTitle(session)}</h3>}
        <span className={alone || session.source === "user" ? styles.person : styles.dim}>
          {WRITERS[session.source] ?? "Your AI"}
        </span>
      </header>

      <Asked session={session} />

      {features.length > 0 && (
        <ul className={styles.features}>
          {features.map((entry) => (
            <FeatureRow key={entry.id} entry={entry} run={run} />
          ))}
        </ul>
      )}
      {open === "feature" && (
        <AddFeature
          onAdd={(name, state) =>
            run(api.addFeature(projectId, moment, name, state).then(() => setOpen(null)))
          }
          onClose={() => setOpen(null)}
        />
      )}

      {notes.map((entry) => (
        <Note key={entry.id} projectId={projectId} entry={entry} plain={alone} />
      ))}
      {open === "note" && (
        <EntryNote
          projectId={projectId}
          entryId={null}
          moment={moment}
          note=""
          onClose={() => setOpen(null)}
        />
      )}
      {pictures.length > 0 && (
        <div className={styles.pictures}>
          {pictures.map((item) => (
            <figure key={item.id}>
              <Preview item={item} />
              {item.kind !== "image" && <figcaption>{item.name}</figcaption>}
            </figure>
          ))}
        </div>
      )}

      <Commits commits={session.commits} />
      {files.length > 0 && (
        <details className={styles.more}>
          <summary>{count(files.length, "changed file")}</summary>
          <ul>
            {files.map((file) => (
              <li key={file}>
                <code>{file}</code>
              </li>
            ))}
          </ul>
        </details>
      )}

      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
      {open === "delete" ? (
        <div className={styles.actions}>
          <span>
            {alone ? "Delete this note?" : "Delete this card?"}
            {pictures.length > 0 && " Its screenshots stay with the project."}
          </span>
          <Button
            autoFocus
            disabled={busy}
            onClick={() =>
              void run(
                api.deleteSession(
                  chatId,
                  [...features, ...notes].map(({ id }) => id),
                ),
              )
            }
          >
            Delete for good
          </Button>
          <Button kind="quiet" onClick={() => setOpen(null)}>
            Keep
          </Button>
        </div>
      ) : (
        <div className={styles.actions}>
          {chatId !== null && features.length === 0 && (
            <Button
              disabled={busy}
              title="Sends this conversation to the AI chosen in Settings, under your account"
              onClick={() => void run(api.summarizeChat(chatId))}
            >
              {busy ? "Reading the session…" : "Write a summary with AI"}
            </Button>
          )}
          {chatId !== null && (
            <Button onClick={() => void run(api.continueChat(chatId))}>
              Continue this session
            </Button>
          )}
          {!alone && (
            <>
              <Button kind="quiet" onClick={() => setOpen("note")}>
                Add a note
              </Button>
              <Button kind="quiet" onClick={() => setOpen("feature")}>
                Add a feature
              </Button>
            </>
          )}
          <Button kind="quiet" onClick={() => setOpen("delete")}>
            Delete
          </Button>
        </div>
      )}
    </article>
  );
}

function Asked({ session }: { session: WorkSession }) {
  const [first, ...more] = session.asked;
  if (!first) return null;
  return (
    <div className={styles.asked}>
      <span className={styles.dim}>You asked</span>
      <Text text={first.text} />
      {more.length > 0 && (
        <details className={styles.more}>
          <summary>and {count(more.length, "more request")}</summary>
          <ol>
            {more.map((request) => (
              <li key={request.at}>
                <span className={styles.at}>{time(request.at)}</span>
                <div>
                  <Text text={request.text} />
                </div>
              </li>
            ))}
          </ol>
        </details>
      )}
    </div>
  );
}

interface FeatureProps {
  entry: WorkEntry;
  run: (action: Promise<unknown>) => Promise<void>;
}

function FeatureRow({ entry, run }: FeatureProps) {
  return (
    <li>
      {entry.state !== null && (
        <StateSelect
          name={entry.feature}
          state={entry.state}
          onChange={(state) => void run(api.setEntryState(entry.id, state))}
        />
      )}
      <div className={styles.feature}>
        <strong>{entry.feature}</strong>
        {entry.did !== "" && <p>{entry.did}</p>}
        {entry.broken !== "" && (
          <p>
            <span className={styles.dim}>Broken: </span>
            {entry.broken}
          </p>
        )}
        {entry.next !== "" && (
          <p>
            <span className={styles.dim}>Next: </span>
            {entry.next}
          </p>
        )}
      </div>
    </li>
  );
}

function Note({
  projectId,
  entry,
  plain,
}: {
  projectId: number;
  entry: WorkEntry;
  plain: boolean;
}) {
  const [editing, setEditing] = useState(false);
  if (editing) {
    return (
      <EntryNote
        projectId={projectId}
        entryId={entry.id}
        note={entry.note}
        onClose={() => setEditing(false)}
      />
    );
  }
  return (
    <div className={plain ? styles.plain : styles.note}>
      <div>{entry.note !== "" && <Text text={entry.note} />}</div>
      <Button kind="quiet" onClick={() => setEditing(true)}>
        Change
      </Button>
    </div>
  );
}

interface AddProps {
  onAdd: (name: string, state: WorkState) => Promise<void>;
  onClose: () => void;
}

/** For work that no AI wrote about. */
export function AddFeature({ onAdd, onClose }: AddProps) {
  const [name, setName] = useState("");
  const [state, setState] = useState<WorkState>("works");
  const submit = (event: FormEvent) => {
    event.preventDefault();
    void onAdd(name, state);
  };
  return (
    <form
      className={styles.add}
      onSubmit={submit}
      onKeyDown={(event) => {
        if (event.key === "Escape") onClose();
      }}
    >
      <input
        autoFocus
        aria-label="Feature"
        placeholder="Feature, like “Dark mode”"
        maxLength={120}
        value={name}
        onChange={(event) => setName(event.target.value)}
      />
      <StateSelect name="the new feature" state={state} onChange={setState} />
      <Button kind="primary" type="submit" disabled={name.trim() === ""}>
        Add
      </Button>
      <Button onClick={onClose}>Cancel</Button>
    </form>
  );
}
