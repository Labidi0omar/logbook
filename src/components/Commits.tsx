import { useState } from "react";
import type { CommitDetails } from "../bindings/CommitDetails";
import type { GitCommit } from "../bindings/GitCommit";
import { api, errorMessage } from "../lib/api";
import { count, time } from "../lib/format";
import styles from "./Commits.module.css";

const FILES_SHOWN = 100;

export function Commits({ commits }: { commits: GitCommit[] }) {
  if (commits.length === 0) return null;
  return (
    <details className={styles.commits}>
      <summary>{count(commits.length, "commit")}</summary>
      <CommitRows commits={commits} />
    </details>
  );
}

export function CommitRows({ commits }: { commits: GitCommit[] }) {
  return (
    <ul className={styles.rows}>
      {commits.map((commit) => (
        <CommitRow key={commit.hash} commit={commit} />
      ))}
    </ul>
  );
}

/** How many lines. */
export function Changed({ added, removed }: { added: number; removed: number }) {
  return (
    <code className={styles.code}>
      <span className={styles.added}>+{added.toLocaleString()}</span>{" "}
      <span className={styles.removed}>−{removed.toLocaleString()}</span>
    </code>
  );
}

/** Opens to show the files it changed. */
function CommitRow({ commit }: { commit: GitCommit }) {
  const [open, setOpen] = useState(false);
  const [details, setDetails] = useState<CommitDetails | null>(null);
  const [error, setError] = useState<string | null>(null);

  const toggle = () => {
    setOpen(!open);
    if (open || details) return;
    api.getCommit(commit.hash).then(
      (next) => {
        setDetails(next);
        setError(null);
      },
      (failure: unknown) => setError(errorMessage(failure)),
    );
  };

  return (
    <li>
      <button type="button" className={styles.row} aria-expanded={open} onClick={toggle}>
        <code className={styles.code}>{commit.hash.slice(0, 7)}</code>
        <span className={styles.title} title={commit.title}>
          {commit.title}
        </span>
        <Changed added={commit.insertions} removed={commit.deletions} />
        <span className={styles.at}>{time(commit.at)}</span>
      </button>
      {open && error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
      {open && details && (
        <div className={styles.details}>
          {details.text !== "" && <p>{details.text}</p>}
          <ul>
            {details.files.slice(0, FILES_SHOWN).map((file) => (
              <li key={file.path}>
                <code className={styles.code}>{file.path}</code>
                <Changed added={file.added} removed={file.removed} />
              </li>
            ))}
          </ul>
          {details.files.length > FILES_SHOWN && (
            <p>and {count(details.files.length - FILES_SHOWN, "more file")}</p>
          )}
          {details.files.length === 0 && <p>It changed no files</p>}
          <code className={styles.code}>{commit.hash}</code>
        </div>
      )}
    </li>
  );
}
