import { useState } from "react";
import type { FileState } from "../bindings/FileState";
import type { GitState } from "../bindings/GitState";
import { Button } from "../components/Button";
import { count, date } from "../lib/format";
import { AskButton, RepoName, type RepoProps } from "./GitPage";
import styles from "./GitPage.module.css";

const SHOWN = 8;

const CHANGES: Record<FileState, { label: string; kind: string }> = {
  new: { label: "New", kind: "ok" },
  changed: { label: "Changed", kind: "info" },
  deleted: { label: "Deleted", kind: "bad" },
  conflict: { label: "Conflict", kind: "bad" },
};

/** The work that is easiest to lose: the repos left alone the longest come first. */
export function GitUncommitted({ repos, projects, agent, run }: RepoProps) {
  const waiting = repos
    .flatMap((repo) =>
      repo.state && repo.state.uncommitted > 0 ? [{ repo, state: repo.state }] : [],
    )
    .sort((a, b) => lastChange(a.state) - lastChange(b.state));

  if (waiting.length === 0) return <p className={styles.good}>Everything is committed</p>;
  return (
    <div className={styles.list}>
      {waiting.map(({ repo, state }) => (
        <section key={repo.id} className={styles.card}>
          <header className={styles.cardHead}>
            <div className={styles.about}>
              <h2>
                <RepoName repo={repo} projects={projects} />
              </h2>
              <p className={styles.dim}>
                {count(state.uncommitted, "file")}
                {state.files.some(({ at }) => at !== null) && `, ${since(lastChange(state))}`}
              </p>
            </div>
            <AskButton repo={repo} task="commit" agent={agent} run={run} />
          </header>
          <Files state={state} />
        </section>
      ))}
    </div>
  );
}

/** The files come with the latest change first. */
function lastChange({ files }: GitState): number {
  return files[0]?.at ?? 0;
}

function since(at: number): string {
  const days = Math.floor((Date.now() / 1000 - at) / 86_400);
  return days < 1 ? "changed in the last day" : `waiting for ${count(days, "day")}`;
}

function Files({ state }: { state: GitState }) {
  const [showAll, setShowAll] = useState(false);
  const files = showAll ? state.files : state.files.slice(0, SHOWN);
  return (
    <>
      <ul className={styles.files}>
        {files.map(({ path, change, at }) => (
          <li key={path}>
            <span className={styles.state} data-kind={CHANGES[change].kind}>
              {CHANGES[change].label}
            </span>
            <code>{path}</code>
            <span className={styles.dim}>{at !== null && date(at)}</span>
          </li>
        ))}
      </ul>
      {!showAll && state.files.length > SHOWN && (
        <Button kind="quiet" onClick={() => setShowAll(true)}>
          Show {state.files.length - SHOWN} more
        </Button>
      )}
      {showAll && state.uncommitted > state.files.length && (
        <p className={styles.dim}>
          and {count(state.uncommitted - state.files.length, "older file")}
        </p>
      )}
    </>
  );
}
