import { useCallback, useEffect, useState } from "react";
import type { Tracking } from "../bindings/Tracking";
import { Button } from "../components/Button";
import { CommitRows } from "../components/Commits";
import { api } from "../lib/api";
import { dayName } from "../lib/format";
import { useHistory } from "../lib/useHistory";
import styles from "./GitPage.module.css";

const DAYS = 14;
const TYPING_MS = 200;

interface Props {
  tracking: Tracking;
  /** Null: all projects. */
  projectId: number | null;
  onOpenProject: (projectId: number) => void;
}

/** Every commit, day by day. What the sessions were about is with each project. */
export function GitCommits({ tracking, projectId, onOpenProject }: Props) {
  const [days, setDays] = useState(DAYS);
  const [typed, setTyped] = useState("");
  const [text, setText] = useState("");
  useEffect(() => {
    const timeout = setTimeout(() => setText(typed), TYPING_MS);
    return () => clearTimeout(timeout);
  }, [typed]);
  const load = useCallback(() => api.getGitHistory(projectId, days, text), [projectId, days, text]);
  const { data: history, error } = useHistory(load, tracking);
  const byId = new Map(tracking.projects.map((project) => [project.id, project]));

  return (
    <div className={styles.list}>
      <input
        type="search"
        className={styles.find}
        aria-label="Find a commit"
        placeholder="Find a commit"
        value={typed}
        onChange={(event) => setTyped(event.target.value)}
      />
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
      {history?.days.length === 0 && (
        <p className={styles.dim}>
          {text.trim() === ""
            ? "Your commits appear here once a project has a repo"
            : "No commit has that in its title"}
        </p>
      )}
      {history?.days.map((day) => (
        <section key={day.date} className={styles.day}>
          <h2>{dayName(day.date)}</h2>
          <div>
            {day.projects.map(({ project_id: id, commits }) => (
              <div key={id}>
                <button type="button" className={styles.project} onClick={() => onOpenProject(id)}>
                  <span className={styles.dot} style={{ background: byId.get(id)?.color }} />
                  {byId.get(id)?.name}
                </button>
                <CommitRows commits={commits} />
              </div>
            ))}
          </div>
        </section>
      ))}
      {history?.more && (
        <div>
          <Button onClick={() => setDays(days + DAYS)}>Show older days</Button>
        </div>
      )}
    </div>
  );
}
