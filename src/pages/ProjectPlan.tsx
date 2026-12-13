import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import type { PlanEdit } from "../bindings/PlanEdit";
import type { PlanItem } from "../bindings/PlanItem";
import type { PlanKind } from "../bindings/PlanKind";
import type { PlanStage } from "../bindings/PlanStage";
import type { Tracking } from "../bindings/Tracking";
import { KindTag } from "../components/KindTag";
import { PlanBoard } from "../components/PlanBoard";
import { PlanSheet } from "../components/PlanSheet";
import { StageIcon } from "../components/StageIcon";
import { Tabs } from "../components/Tabs";
import { api, errorMessage } from "../lib/api";
import { recentDay } from "../lib/format";
import { STAGES, isBroken } from "../lib/plan";
import { useGlide } from "../lib/useGlide";
import { useHistory } from "../lib/useHistory";
import styles from "./ProjectPlan.module.css";

const VIEWS = { list: "List", board: "Board" };
type View = keyof typeof VIEWS;
/** Remembered on this computer. */
const VIEW_KEY = "plan-view";

const GROUPS: { kind: PlanKind | null; title: string }[] = [
  { kind: "main", title: "Main features" },
  { kind: "cool", title: "Cool to add" },
  { kind: "part", title: "New parts of the app" },
  { kind: "fix", title: "Fixes" },
];
const UNSORTED = { kind: null, title: "No tag yet" };
const TO_DO: PlanStage[] = ["testing", "doing", "planned", "idea"];
const NEW_FIRST: PlanStage[] = ["idea", "planned", "doing", "testing"];

interface Props {
  projectId: number;
  tracking: Tracking;
}

/** Everything the user wants to build, next to what is there already. */
export function ProjectPlan({ projectId, tracking }: Props) {
  const load = useCallback(() => api.getPlan(projectId), [projectId]);
  const { data, error: loadError } = useHistory<PlanItem[]>(load, tracking);
  const [view, setView] = useState<View>(() =>
    localStorage.getItem(VIEW_KEY) === "board" ? "board" : "list",
  );
  /** The name of the open item. While it gets a new name, the old one too. */
  const [open, setOpen] = useState<string[]>([]);
  /** Stages that were just chosen, until the plan is loaded again. */
  const [moved, setMoved] = useState<Record<string, { stage: PlanStage; at: number }>>({});
  const [error, setError] = useState<string | null>(null);
  useEffect(() => setMoved({}), [data]);

  // What was moved last comes first, like after loading.
  const items = data
    ?.map((item) => ({ ...item, ...moved[item.title] }))
    .sort((a, b) => b.at - a.at);

  const run = async (action: Promise<unknown>) => {
    try {
      await action;
      setError(null);
      return true;
    } catch (failure) {
      setError(errorMessage(failure));
      setMoved({});
      return false;
    }
  };
  const edit = (title: string, change: Partial<PlanEdit>) => {
    const { stage, title: newTitle } = change;
    if (stage) setMoved((before) => ({ ...before, [title]: { stage, at: Date.now() / 1000 } }));
    if (newTitle) setOpen((before) => (before.length > 0 ? [newTitle, title] : before));
    void run(api.editPlanItem(projectId, title, change));
  };
  const openItem = (title: string) => {
    setError(null);
    setOpen([title]);
  };
  const opened = items?.find(({ title }) => open.includes(title));
  const problem = error ?? loadError;

  return (
    <div className={styles.page}>
      <div className={styles.top}>
        <AddIdea onAdd={(title) => run(api.addPlanItem(projectId, title, null, "idea"))} />
        <Tabs
          tabs={VIEWS}
          current={view}
          panel="plan-view"
          onSelect={(next) => {
            localStorage.setItem(VIEW_KEY, next);
            setView(next);
          }}
        />
      </div>
      {problem !== null && !opened && (
        <p className={styles.error} role="alert">
          {problem}
        </p>
      )}
      <div id="plan-view" role="tabpanel" aria-label={VIEWS[view]}>
        {items?.length === 0 && (
          <p className={styles.dim}>
            Write down what you want to build one day. When Claude builds it and reports that it
            works, it moves to Done by itself.
          </p>
        )}
        {items &&
          items.length > 0 &&
          (view === "board" ? (
            <PlanBoard
              items={items}
              onOpen={openItem}
              onEdit={edit}
              onAdd={(title, stage) => run(api.addPlanItem(projectId, title, null, stage))}
            />
          ) : (
            <List items={items} onOpen={openItem} onEdit={edit} />
          ))}
      </div>
      {opened && (
        <PlanSheet
          item={opened}
          error={error}
          onEdit={(change) => edit(opened.title, change)}
          onDelete={() => void run(api.deletePlanItem(projectId, opened.title))}
          onClose={() => setOpen([])}
        />
      )}
    </div>
  );
}

function AddIdea({ onAdd }: { onAdd: (title: string) => Promise<boolean> }) {
  const [title, setTitle] = useState("");
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    // It stays in the field if it couldn't be saved.
    if (title.trim() !== "" && (await onAdd(title))) setTitle("");
  };
  return (
    <form className={styles.add} onSubmit={(event) => void submit(event)}>
      <input
        aria-label="New idea"
        placeholder="Write an idea and press Enter"
        value={title}
        onChange={(event) => setTitle(event.target.value)}
      />
    </form>
  );
}

interface ListProps {
  items: PlanItem[];
  onOpen: (title: string) => void;
  onEdit: (title: string, change: Partial<PlanEdit>) => void;
}

function List({ items, onOpen, onEdit }: ListProps) {
  const unsorted = items.some(({ kind, stage }) => kind === null && stage !== "done");
  // New ideas are right below the field they were written in.
  const groups = unsorted ? [UNSORTED, ...GROUPS] : [...GROUPS, UNSORTED];
  const box = useRef<HTMLDivElement>(null);
  useGlide(box);
  const sections = groups.map(({ kind, title }) => {
    const all = items.filter((item) => item.kind === kind);
    if (all.length === 0) return null;
    const todo = (kind === null ? NEW_FIRST : TO_DO).flatMap((stage) =>
      all.filter((item) => item.stage === stage),
    );
    const done = all.filter(({ stage }) => stage === "done");
    const rows = (shown: PlanItem[]) => (
      <ul className={styles.rows}>
        {shown.map((item) => (
          <Row key={item.title} item={item} onOpen={onOpen} onEdit={onEdit} />
        ))}
      </ul>
    );
    return (
      <section key={title} className={styles.group}>
        <h2>
          {kind && <i className={styles.dot} data-kind={kind} aria-hidden />}
          {title} {todo.length > 0 && <span>{todo.length}</span>}
        </h2>
        {todo.length > 0 && rows(todo)}
        {done.length > 0 && (
          <details>
            <summary>{done.length} done</summary>
            {rows(done)}
          </details>
        )}
      </section>
    );
  });
  return (
    <div ref={box} className={styles.list}>
      {sections}
    </div>
  );
}

function Row({ item, onOpen, onEdit }: { item: PlanItem } & Omit<ListProps, "items">) {
  const { title, stage, kind } = item;
  return (
    <li className={styles.row} data-glide={title}>
      <span className={styles.stage} title={STAGES[stage]}>
        <StageIcon stage={stage} />
        <select
          aria-label={`Stage of ${title}`}
          value={stage}
          onChange={(event) => onEdit(title, { stage: event.target.value as PlanStage })}
        >
          {Object.entries(STAGES).map(([key, name]) => (
            <option key={key} value={key}>
              {name}
            </option>
          ))}
        </select>
      </span>
      <button type="button" className={styles.open} onClick={() => onOpen(title)}>
        <span className={styles.title} title={title}>
          {title}
        </span>
        {stage === "testing" && <span data-state="untested">{STAGES.testing}</span>}
        {isBroken(item) && <span data-state="broken">Broken</span>}
      </button>
      <span className={styles.kind} data-empty={kind === null || undefined}>
        <KindTag item={item} onEdit={(change) => onEdit(title, change)} />
      </span>
      <span className={styles.at}>{recentDay(item.at)}</span>
    </li>
  );
}
