import { useEffect, useState } from "react";
import type { Found } from "../bindings/Found";
import type { Hit } from "../bindings/Hit";
import type { Tracking } from "../bindings/Tracking";
import { api, errorMessage } from "../lib/api";
import { date } from "../lib/format";
import styles from "./SearchPage.module.css";

interface Props {
  query: string;
  tracking: Tracking | null;
  /** Without a project the hit is in the inbox. */
  onOpen: (projectId: number | null, kind: keyof Found) => void;
}

const GROUPS: { key: keyof Found; title: string }[] = [
  { key: "entries", title: "Features and notes" },
  { key: "plan", title: "Ideas and plans" },
  { key: "chats", title: "What you asked" },
  { key: "cards", title: "Left-off notes" },
  { key: "inbox", title: "Notes and screenshots" },
  { key: "commits", title: "Commits" },
];

export function SearchPage({ query, tracking, onOpen }: Props) {
  const [found, setFound] = useState<Found | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    // Wait for a short pause in typing.
    const timer = setTimeout(() => {
      api.search(query).then(
        (next) => {
          if (!current) return;
          setFound(next);
          setError(null);
        },
        (failure: unknown) => current && setError(errorMessage(failure)),
      );
    }, 120);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [query, tracking]);

  const groups = GROUPS.filter(({ key }) => found && found[key].length > 0);
  return (
    <div className={styles.page}>
      <h1>Search</h1>
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
      {found && groups.length === 0 && (
        <p className={styles.dim}>Nothing found in your history, plans, notes, inbox or commits</p>
      )}
      {found &&
        groups.map(({ key, title }) => (
          <section key={key}>
            <h2>{title}</h2>
            <ul className={styles.hits}>
              {found[key].map((hit) => (
                <li key={hit.id}>
                  <Result
                    hit={hit}
                    tracking={tracking}
                    onOpen={() => onOpen(hit.project_id, key)}
                  />
                </li>
              ))}
            </ul>
          </section>
        ))}
    </div>
  );
}

interface ResultProps {
  hit: Hit;
  tracking: Tracking | null;
  onOpen: () => void;
}

function Result({ hit, tracking, onOpen }: ResultProps) {
  const project = tracking?.projects.find(({ id }) => id === hit.project_id);
  return (
    <button type="button" className={styles.hit} onClick={onOpen}>
      <span className={styles.text}>
        {hit.parts.map((part, index) =>
          index % 2 === 1 ? <mark key={index}>{part}</mark> : <span key={index}>{part}</span>,
        )}
      </span>
      <span className={styles.project} title={project?.name}>
        {project && <span className={styles.dot} style={{ background: project.color }} />}
        {project?.name ?? "Inbox"}
      </span>
      <span className={styles.dim}>{date(hit.at)}</span>
    </button>
  );
}
