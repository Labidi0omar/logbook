import { useState } from "react";
import type { Feature } from "../bindings/Feature";
import type { WorkState } from "../bindings/WorkState";
import { Button } from "../components/Button";
import { api, errorMessage } from "../lib/api";
import { count, date } from "../lib/format";
import { AddFeature } from "./ProjectHistory";
import styles from "./ProjectFeatures.module.css";

const GROUPS: { state: WorkState; title: string }[] = [
  { state: "broken", title: "Broken" },
  { state: "unfinished", title: "Unfinished" },
  { state: "untested", title: "Try these yourself" },
  { state: "works", title: "Works" },
];

interface Props {
  projectId: number;
  features: Feature[];
}

export function ProjectFeatures({ projectId, features }: Props) {
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const run = async (action: Promise<unknown>) => {
    try {
      await action;
      setError(null);
    } catch (failure) {
      setError(errorMessage(failure));
    }
  };

  return (
    <div className={styles.page}>
      {features.length === 0 && (
        <p className={styles.dim}>
          Features appear here when your AI logs its work, or when you have it summarize an old
          session under History.
        </p>
      )}
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
      {features.length > 0 && (
        <div className={styles.groups}>
          {GROUPS.map(({ state, title }) => {
            const found = features.filter((feature) => feature.state === state);
            if (found.length === 0) return null;
            return (
              <section key={state} className={styles.group} data-state={state}>
                <div>
                  <h2>{title}</h2>
                  <p className={styles.amount}>{found.length}</p>
                </div>
                <ul>
                  {found.map((feature) => (
                    <Row
                      key={feature.entry_id}
                      feature={feature}
                      onState={(next) => void run(api.setEntryState(feature.entry_id, next))}
                    />
                  ))}
                </ul>
              </section>
            );
          })}
        </div>
      )}
      {adding ? (
        <AddFeature
          onAdd={(name, state) =>
            run(
              api
                .addFeature(projectId, { session: "", at: null }, name, state)
                .then(() => setAdding(false)),
            )
          }
          onClose={() => setAdding(false)}
        />
      ) : (
        <div>
          <Button onClick={() => setAdding(true)}>Add a feature</Button>
        </div>
      )}
    </div>
  );
}

function Row({ feature, onState }: { feature: Feature; onState: (state: WorkState) => void }) {
  const { state, broken, next, did } = feature;
  const detail = {
    broken: broken || did,
    unfinished: next === "" ? did : `Next: ${next}`,
    untested: did,
    works: "",
  }[state];
  return (
    <li>
      <div>
        <p className={styles.name}>{feature.name}</p>
        {detail !== "" && <p>{detail}</p>}
        <p className={styles.dim}>
          {date(feature.at)}
          {feature.sessions > 1 && `, worked on ${count(feature.sessions, "time")}`}
        </p>
      </div>
      <div className={styles.actions}>
        {state !== "works" && (
          <Button onClick={() => onState("works")}>
            {state === "untested" ? "It works" : "It works now"}
          </Button>
        )}
        {state !== "broken" && (
          <Button kind="quiet" onClick={() => onState("broken")}>
            It’s broken
          </Button>
        )}
      </div>
    </li>
  );
}
