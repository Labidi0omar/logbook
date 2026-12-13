import { useState, type FormEvent, type ReactNode } from "react";
import type { Card } from "../bindings/Card";
import type { CardText } from "../bindings/CardText";
import { api, errorMessage } from "../lib/api";
import { date, time } from "../lib/format";
import { Button } from "./Button";
import styles from "./LeftOffCard.module.css";

const WRITERS: Record<string, string> = {
  claude: "Written by Claude Code",
  codex: "Written by Codex",
  api: "Written by your custom AI",
  other: "Written by your AI",
};

const LINES: { key: keyof CardText; label: string }[] = [
  { key: "doing", label: "Doing" },
  { key: "broken", label: "Broken" },
  { key: "next", label: "Next" },
];

interface Props {
  card: Card;
  /** The project's "Let AI read this repo" is on. */
  allowAi: boolean;
  /** The newest card is shown large. */
  latest?: boolean;
}

export function LeftOffCard({ card, allowAi, latest = false }: Props) {
  const [editing, setEditing] = useState<"text" | "note" | null>(null);
  const [error, setError] = useState<string | null>(null);

  const run = (action: Promise<unknown>) => {
    action.then(
      () => {
        setError(null);
        setEditing(null);
      },
      (failure: unknown) => setError(errorMessage(failure)),
    );
  };

  const empty = LINES.every(({ key }) => card.text[key] === "");
  const canAsk = card.source === "commits" && !card.edited && !card.queued;

  return (
    <article className={latest ? styles.latest : styles.card}>
      <header className={styles.when}>
        <span className={styles.at}>
          {date(card.session_start)}, {time(card.session_start)} to {time(card.session_end)}
        </span>
        <span>{origin(card)}</span>
      </header>

      {editing === "text" ? (
        <TextForm
          text={card.text}
          onCancel={() => setEditing(null)}
          onSave={(text) => run(api.editCard(card.id, text))}
        />
      ) : (
        (!empty || card.note !== "") && (
          <dl className={styles.lines}>
            {LINES.map(
              ({ key, label }) =>
                card.text[key] !== "" && (
                  <div key={key} className={styles[key]}>
                    <dt>{label}</dt>
                    <dd>{card.text[key]}</dd>
                  </div>
                ),
            )}
            {card.note !== "" && editing !== "note" && (
              <div className={styles.yours}>
                <dt>Your note</dt>
                <dd>{card.note}</dd>
              </div>
            )}
          </dl>
        )
      )}

      {editing === "note" && (
        <NoteForm
          note={card.note}
          onCancel={() => setEditing(null)}
          onSave={(note) => run(api.setCardNote(card.id, note))}
        />
      )}

      {card.problem !== null && <p className={styles.problem}>{card.problem}</p>}
      {error !== null && (
        <p className={styles.problem} role="alert">
          {error}
        </p>
      )}

      {editing === null && !(card.queued && empty) && (
        <div className={styles.actions}>
          {canAsk && allowAi && (
            <Button onClick={() => run(api.retryCard(card.id))}>
              {card.problem === null ? "Write with AI" : "Try again"}
            </Button>
          )}
          <Button kind="quiet" onClick={() => setEditing("text")}>
            Edit
          </Button>
          <Button kind="quiet" onClick={() => setEditing("note")}>
            {card.note === "" ? "Add a note" : "Change your note"}
          </Button>
        </div>
      )}
    </article>
  );
}

function origin(card: Card): string {
  if (card.queued) return "Writing this note…";
  if (card.edited) return "Edited by you";
  return WRITERS[card.source] ?? "From your commits, without AI";
}

interface FormProps<T> {
  onCancel: () => void;
  onSave: (value: T) => void;
}

function TextForm({ text, onCancel, onSave }: FormProps<CardText> & { text: CardText }) {
  const [draft, setDraft] = useState(text);
  return (
    <Form onCancel={onCancel} onSave={() => onSave(draft)}>
      {LINES.map(({ key, label }, index) => (
        <label key={key}>
          {label}
          <input
            autoFocus={index === 0}
            value={draft[key]}
            onChange={(event) => setDraft({ ...draft, [key]: event.target.value })}
          />
        </label>
      ))}
    </Form>
  );
}

function NoteForm({ note, onCancel, onSave }: FormProps<string> & { note: string }) {
  const [draft, setDraft] = useState(note);
  return (
    <Form onCancel={onCancel} onSave={() => onSave(draft)}>
      <label>
        Your note
        <input autoFocus value={draft} onChange={(event) => setDraft(event.target.value)} />
      </label>
    </Form>
  );
}

interface FrameProps {
  onCancel: () => void;
  onSave: () => void;
  children: ReactNode;
}

function Form({ onCancel, onSave, children }: FrameProps) {
  const submit = (event: FormEvent) => {
    event.preventDefault();
    onSave();
  };
  return (
    <form
      className={styles.form}
      onSubmit={submit}
      onKeyDown={(event) => {
        if (event.key === "Escape") onCancel();
      }}
    >
      {children}
      <div className={styles.actions}>
        <Button kind="primary" type="submit">
          Save
        </Button>
        <Button onClick={onCancel}>Cancel</Button>
      </div>
    </form>
  );
}
