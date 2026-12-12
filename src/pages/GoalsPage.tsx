import { useEffect, useState, type FormEvent } from "react";
import type { Goal } from "../bindings/Goal";
import type { GoalItem } from "../bindings/GoalItem";
import type { Project } from "../bindings/Project";
import type { Tracking } from "../bindings/Tracking";
import { Button } from "../components/Button";
import { GoalProgress } from "../components/GoalProgress";
import { api, errorMessage } from "../lib/api";
import { count, daysLeft, duration } from "../lib/format";
import { useHistory } from "../lib/useHistory";
import styles from "./GoalsPage.module.css";

export function GoalsPage({ tracking }: { tracking: Tracking | null }) {
  const { data: goals, error } = useHistory(api.getGoals, tracking);
  return (
    <div className={styles.page}>
      <h1>Goals</h1>
      {error !== null && (
        <p className={styles.late} role="alert">
          {error}
        </p>
      )}
      {tracking && goals && (
        <>
          {goals.length === 0 && (
            <p className={styles.dim}>
              Add something you work towards, with a deadline and a checklist if you like.
            </p>
          )}
          {goals.map((goal) => (
            <GoalSection key={goal.id} goal={goal} goals={goals} projects={tracking.projects} />
          ))}
          <AddForm label="New goal" button="Add goal" onAdd={api.createGoal} />
        </>
      )}
    </div>
  );
}

/** Runs an action and keeps the message if it fails. */
function useAction() {
  const [error, setError] = useState<string | null>(null);
  const run = (action: Promise<unknown>) => {
    action.then(
      () => setError(null),
      (failure: unknown) => setError(errorMessage(failure)),
    );
  };
  const message = error !== null && (
    <p className={styles.late} role="alert">
      {error}
    </p>
  );
  return { run, message };
}

function GoalSection({ goal, goals, projects }: { goal: Goal; goals: Goal[]; projects: Project[] }) {
  const { run, message } = useAction();
  const [deleting, setDeleting] = useState(false);
  return (
    <section className={styles.goal} aria-label={goal.title}>
      <header className={styles.header}>
        <TextInput
          className={styles.title}
          label="Title"
          value={goal.title}
          onSave={(title) => run(api.updateGoal(goal.id, { title }))}
        />
        <DateInput
          label={`Deadline of ${goal.title}`}
          value={goal.deadline}
          onSave={(deadline) => run(api.updateGoal(goal.id, { deadline }))}
        />
        <span className={goal.overdue ? styles.late : styles.dim}>
          {goal.days_left === null ? "No deadline" : daysLeft(goal.days_left)}
        </span>
      </header>
      {message}

      {goal.items.length > 0 && (
        <>
          <GoalProgress items={goal.items} />
          <ul className={styles.items}>
            {goal.items.map((item) => (
              <Item key={item.id} item={item} />
            ))}
          </ul>
        </>
      )}
      <AddForm
        label={`New checklist item for ${goal.title}`}
        placeholder="Add a checklist item"
        button="Add"
        onAdd={(text) => api.addGoalItem(goal.id, text)}
      />

      <Projects goal={goal} goals={goals} projects={projects} run={run} />

      <footer className={styles.footer}>
        {deleting ? (
          <>
            <span>This also deletes its checklist.</span>
            <Button onClick={() => run(api.deleteGoal(goal.id))}>Delete for good</Button>
            <Button kind="quiet" autoFocus onClick={() => setDeleting(false)}>
              Keep
            </Button>
          </>
        ) : (
          <Button kind="quiet" onClick={() => setDeleting(true)}>
            Delete goal
          </Button>
        )}
      </footer>
    </section>
  );
}

function Item({ item }: { item: GoalItem }) {
  const { run, message } = useAction();
  return (
    <li>
      <div className={styles.item}>
        <input
          type="checkbox"
          aria-label={item.text}
          checked={item.done}
          onChange={(event) => run(api.updateGoalItem(item.id, { done: event.target.checked }))}
        />
        <TextInput
          className={item.done ? styles.done : styles.text}
          label="Checklist item"
          value={item.text}
          onSave={(text) => run(api.updateGoalItem(item.id, { text }))}
        />
        <span className={item.overdue ? styles.late : styles.dim}>
          {item.days_left !== null && !item.done && daysLeft(item.days_left)}
        </span>
        <DateInput
          label={`Due date of ${item.text}`}
          value={item.due}
          onSave={(due) => run(api.updateGoalItem(item.id, { due }))}
        />
        <Button
          kind="quiet"
          aria-label={`Remove ${item.text}`}
          onClick={() => run(api.deleteGoalItem(item.id))}
        >
          Remove
        </Button>
      </div>
      {message}
    </li>
  );
}

interface ProjectsProps {
  goal: Goal;
  goals: Goal[];
  projects: Project[];
  run: (action: Promise<unknown>) => void;
}

function Projects({ goal, goals, projects, run }: ProjectsProps) {
  const linked = projects.filter(({ id }) => goal.project_ids.includes(id));
  const others = projects.filter(({ id }) => !goal.project_ids.includes(id));
  const goalOf = (id: number) => goals.find(({ project_ids }) => project_ids.includes(id));
  return (
    <>
      <div className={styles.projects}>
        {linked.map((project) => (
          <span key={project.id} className={styles.project}>
            <span className={styles.dot} style={{ background: project.color }} />
            <span className={styles.projectName}>{project.name}</span>
            <button
              type="button"
              aria-label={`Unlink ${project.name}`}
              onClick={() => run(api.linkGoal(project.id, null))}
            >
              ×
            </button>
          </span>
        ))}
        {others.length > 0 && (
          <select
            aria-label={`Link a project to ${goal.title}`}
            value=""
            onChange={(event) => run(api.linkGoal(Number(event.target.value), goal.id))}
          >
            <option value="">Link a project…</option>
            {others.map((project) => {
              const current = goalOf(project.id);
              return (
                <option key={project.id} value={project.id}>
                  {project.name}
                  {current && ` (now in ${current.title})`}
                </option>
              );
            })}
          </select>
        )}
      </div>
      <p className={styles.dim}>
        {linked.length === 0
          ? "Link a project to see how much you work on this goal."
          : `This week: ${duration(goal.week_seconds)}, ${count(goal.week_commits, "commit")}`}
      </p>
    </>
  );
}

interface AddFormProps {
  label: string;
  placeholder?: string;
  button: string;
  onAdd: (text: string) => Promise<unknown>;
}

function AddForm({ label, placeholder = label, button, onAdd }: AddFormProps) {
  const [text, setText] = useState("");
  const { run, message } = useAction();
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (text.trim() !== "") run(onAdd(text).then(() => setText("")));
  };
  return (
    <form className={styles.add} onSubmit={submit}>
      <input
        aria-label={label}
        placeholder={placeholder}
        maxLength={200}
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
      <Button type="submit">{button}</Button>
      {message}
    </form>
  );
}

interface TextInputProps {
  className: string | undefined;
  label: string;
  value: string;
  onSave: (value: string) => void;
}

/** Saved when it loses focus. Emptying it brings the old text back. */
function TextInput({ className, label, value, onSave }: TextInputProps) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  return (
    <input
      className={className}
      aria-label={label}
      maxLength={200}
      value={draft}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={() => {
        const text = draft.trim();
        setDraft(text || value);
        if (text !== "" && text !== value) onSave(text);
      }}
      onKeyDown={(event) => {
        if (event.key === "Enter") event.currentTarget.blur();
      }}
    />
  );
}

interface DateInputProps {
  label: string;
  /** YYYY-MM-DD */
  value: string | null;
  /** Gets an empty text when the date was removed. */
  onSave: (value: string) => void;
}

function DateInput({ label, value, onSave }: DateInputProps) {
  const stored = value ?? "";
  const [draft, setDraft] = useState(stored);
  useEffect(() => setDraft(stored), [stored]);
  return (
    <input
      type="date"
      className={stored === "" ? styles.noDate : styles.date}
      aria-label={label}
      value={draft}
      onChange={(event) => {
        const next = event.target.value;
        setDraft(next);
        // While a year is typed it starts out as 0002. An empty value can be a
        // date that is only half typed, so that waits until the field is left.
        if (next >= "2000" && next !== stored) onSave(next);
      }}
      onBlur={(event) => {
        if (event.target.validity.badInput) setDraft(stored);
        else if (draft !== stored) onSave(draft);
      }}
    />
  );
}
