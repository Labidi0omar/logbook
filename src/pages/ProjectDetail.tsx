import { useEffect, useRef, useState } from "react";
import type { Activity } from "../bindings/Activity";
import type { Card } from "../bindings/Card";
import type { FoundRepo } from "../bindings/FoundRepo";
import type { Project } from "../bindings/Project";
import type { Tracking } from "../bindings/Tracking";
import { Button } from "../components/Button";
import { FreezeDialog } from "../components/FreezeDialog";
import { InboxItems } from "../components/InboxItems";
import { LeftOffCard } from "../components/LeftOffCard";
import { SessionButton } from "../components/SessionButton";
import { api, errorMessage } from "../lib/api";
import { count, date, duration, time } from "../lib/format";
import { useNow } from "../lib/useNow";
import styles from "./ProjectDetail.module.css";

interface Props {
  project: Project;
  tracking: Tracking;
  onClose: () => void;
  onStuck: () => void;
}

export function ProjectDetail({ project, tracking, onClose, onStuck }: Props) {
  const [activity, setActivity] = useState<Activity | null>(null);
  const [error, setError] = useState<string | null>(null);

  // A new `tracking` object means something changed, so read this again too.
  useEffect(() => {
    let current = true;
    api.getActivity(project.id).then(
      (next) => current && setActivity(next),
      (failure: unknown) => current && setError(errorMessage(failure)),
    );
    return () => {
      current = false;
    };
  }, [project.id, tracking]);

  const run = (action: Promise<unknown>) => {
    action.then(
      () => setError(null),
      (failure: unknown) => setError(errorMessage(failure)),
    );
  };

  return (
    <div className={styles.page}>
      <Button kind="quiet" onClick={onClose}>
        ← Projects
      </Button>
      <Header project={project} tracking={tracking} run={run} onStuck={onStuck} />
      <StatusLine project={project} />
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}

      {activity && <LeftOff project={project} cards={activity.cards} />}

      {activity && (
        <section>
          <h2>Notes &amp; screenshots</h2>
          {activity.items.length === 0 ? (
            <p className={styles.dim}>
              Drop files on this page or paste with Ctrl+V to add them to this project.
            </p>
          ) : (
            <InboxItems items={activity.items} projects={tracking.projects} />
          )}
        </section>
      )}

      <Repos project={project} run={run} />

      <section>
        <h2>Recent work</h2>
        {activity && activity.sessions.length === 0 && (
          <p className={styles.dim}>Work time appears here after your first commit.</p>
        )}
        <ul className={styles.rows}>
          {activity?.sessions.map((session) => (
            <li key={session.start} className={styles.session}>
              <span>{date(session.start)}</span>
              <span className={styles.dim}>
                {time(session.start)}–{time(session.end)}
              </span>
              <span>{duration(session.end - session.start)}</span>
              <span className={styles.dim}>
                {count(session.commits, "commit")}
                {session.timed && ", started by you"}
              </span>
            </li>
          ))}
        </ul>
      </section>

      {activity && activity.commits.length > 0 && (
        <section>
          <h2>Recent commits</h2>
          <ul className={styles.rows}>
            {activity.commits.map((commit) => (
              <li key={commit.hash} className={styles.commit}>
                <code className={styles.dim}>{commit.hash.slice(0, 7)}</code>
                <span className={commit.ignored ? styles.dim : undefined}>
                  {commit.title}
                  {commit.ignored && " (ignored)"}
                </span>
                <code className={styles.dim}>
                  +{commit.insertions} −{commit.deletions}
                </code>
                <span className={styles.dim}>{date(commit.at)}</span>
              </li>
            ))}
          </ul>
        </section>
      )}

      <Manage project={project} tracking={tracking} run={run} />
    </div>
  );
}

type Run = (action: Promise<unknown>) => void;

interface HeaderProps {
  project: Project;
  tracking: Tracking;
  run: Run;
}

function Header({ project, tracking, run, onStuck }: HeaderProps & { onStuck: () => void }) {
  const { colors, timer } = tracking;
  const running = timer?.project_id === project.id;
  const now = useNow(running);
  const [name, setName] = useState(project.name);

  const rename = () => {
    if (name !== project.name) run(api.updateProject(project.id, name, project.color));
  };

  return (
    <header className={styles.header}>
      <input
        className={styles.name}
        aria-label="Project name"
        value={name}
        onChange={(event) => setName(event.target.value)}
        onBlur={rename}
        onKeyDown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
        }}
      />
      <div className={styles.colors} role="group" aria-label="Project color">
        {colors.map((color, index) => (
          <button
            key={color}
            type="button"
            aria-label={`Color ${index + 1}`}
            aria-pressed={color === project.color}
            style={{ background: color }}
            onClick={() => run(api.updateProject(project.id, project.name, color))}
          />
        ))}
      </div>
      <div className={styles.session}>
        {running && <span className={styles.dim}>{duration(now - timer.start)}</span>}
        {project.status !== "done" && <Button onClick={onStuck}>I’m stuck</Button>}
        {project.status === "active" ? (
          <SessionButton projectId={project.id} projectName={project.name} timer={timer} />
        ) : (
          <ActivateButton project={project} tracking={tracking} run={run} />
        )}
      </div>
    </header>
  );
}

function ActivateButton({ project, tracking, run }: HeaderProps) {
  const [choosing, setChoosing] = useState(false);
  const active = tracking.projects.filter(({ status }) => status === "active");
  const full = active.length >= tracking.active_limit;
  const [first, ...others] = active;
  const toFreeze = first && others.length === 0 ? first.name : "one";
  return (
    <>
      <Button
        kind="primary"
        onClick={() => (full ? setChoosing(true) : run(api.activateProject(project.id, null)))}
      >
        Activate
      </Button>
      {choosing && (
        <FreezeDialog
          title={`Freeze ${toFreeze} to make room`}
          choices={active}
          runningId={tracking.timer?.project_id}
          confirm="Freeze and activate"
          onConfirm={(freeze) => api.activateProject(project.id, freeze)}
          onClose={() => setChoosing(false)}
        />
      )}
    </>
  );
}

function StatusLine({ project }: { project: Project }) {
  if (project.status === "done") return <p className={styles.dim}>Done</p>;
  if (project.frozen_at === null) return null;
  return (
    <p className={styles.dim}>
      Frozen since {date(project.frozen_at)}
      {project.frozen_reason !== null && `: ${project.frozen_reason}`}
      {project.frozen_work_today && " · You worked on it today"}
    </p>
  );
}

function LeftOff({ project, cards }: { project: Project; cards: Card[] }) {
  const [latest, ...older] = cards;
  return (
    <section>
      <h2>Where you left off</h2>
      {latest ? (
        <LeftOffCard key={latest.id} card={latest} allowAi={project.allow_ai} latest />
      ) : (
        <p className={styles.dim}>
          A note appears here after a session: when you press Stop, or a while after your last
          commit.
        </p>
      )}
      {older.length > 0 && (
        <details className={styles.older}>
          <summary>{count(older.length, "older note")}</summary>
          {older.map((card) => (
            <LeftOffCard key={card.id} card={card} allowAi={project.allow_ai} />
          ))}
        </details>
      )}
    </section>
  );
}

function Repos({ project, run }: { project: Project; run: Run }) {
  const [found, setFound] = useState<FoundRepo[] | null>(null);

  const pick = async () => {
    const folder = await api.pickFolder("Choose a repo, or a folder that contains repos");
    if (folder === null) return;
    const repos = await api.findRepos(folder);
    const [only] = repos;
    if (repos.length === 1 && only) {
      await api.linkRepos(project.id, [only.path]);
    } else {
      setFound(repos);
    }
  };

  return (
    <section>
      <h2>Repos</h2>
      {project.repos.length === 0 && !found && (
        <p className={styles.dim}>Link a repo to start tracking.</p>
      )}
      <ul className={styles.rows}>
        {project.repos.map((repo) => (
          <li key={repo.id} className={styles.repo}>
            <div>
              {repo.name}
              <code className={styles.path}>{repo.path}</code>
              {repo.importing && <span className={styles.dim}>Importing history…</span>}
              {repo.problem !== null && <span className={styles.error}>{repo.problem}</span>}
            </div>
            <Button kind="quiet" onClick={() => run(api.unlinkRepo(repo.id))}>
              Unlink
            </Button>
          </li>
        ))}
      </ul>
      {found ? (
        <ChooseRepos
          found={found}
          onCancel={() => setFound(null)}
          onLink={(paths) => run(api.linkRepos(project.id, paths).then(() => setFound(null)))}
        />
      ) : (
        <Button onClick={() => run(pick())}>Link a repo…</Button>
      )}
      <label className={styles.consent}>
        <input
          type="checkbox"
          checked={project.allow_ai}
          onChange={(event) => run(api.setAllowAi(project.id, event.target.checked))}
        />
        <span>
          Let AI read this repo
          <span className={styles.consentHint}>
            After each session, your AI (Claude Code, Codex or your own endpoint) writes the note.
            It sends code from these folders to that company under your account, and can open any
            file in them. It can’t change anything.
          </span>
        </span>
      </label>
    </section>
  );
}

interface ChooseReposProps {
  found: FoundRepo[];
  onCancel: () => void;
  onLink: (paths: string[]) => void;
}

function ChooseRepos({ found, onCancel, onLink }: ChooseReposProps) {
  const [chosen, setChosen] = useState<string[]>([]);

  const toggle = (path: string) => {
    setChosen((paths) =>
      paths.includes(path) ? paths.filter((other) => other !== path) : [...paths, path],
    );
  };

  return (
    <fieldset className={styles.choose}>
      <legend>Which repos belong to this project?</legend>
      {found.map((repo) => (
        <label key={repo.path}>
          <input
            type="checkbox"
            disabled={repo.linked_to !== null}
            checked={chosen.includes(repo.path)}
            onChange={() => toggle(repo.path)}
          />
          <span>
            {repo.name}
            <code className={styles.path}>{repo.path}</code>
            {repo.linked_to !== null && (
              <span className={styles.dim}>Already linked to {repo.linked_to}</span>
            )}
          </span>
        </label>
      ))}
      <div className={styles.actions}>
        <Button kind="primary" disabled={chosen.length === 0} onClick={() => onLink(chosen)}>
          {chosen.length === 0 ? "Link" : `Link ${count(chosen.length, "repo")}`}
        </Button>
        <Button onClick={onCancel}>Cancel</Button>
      </div>
    </fieldset>
  );
}

function Manage({ project, tracking, run }: HeaderProps) {
  const [freezing, setFreezing] = useState(false);
  // The browser's own dialog already handles focus and Esc.
  const dialog = useRef<HTMLDialogElement>(null);
  return (
    <section className={styles.manage}>
      {project.status === "active" && (
        <Button kind="quiet" onClick={() => setFreezing(true)}>
          Freeze…
        </Button>
      )}
      {project.status !== "done" && (
        <Button kind="quiet" onClick={() => run(api.finishProject(project.id))}>
          Mark as done
        </Button>
      )}
      <Button kind="quiet" onClick={() => dialog.current?.showModal()}>
        Delete project…
      </Button>
      {freezing && (
        <FreezeDialog
          title={`Freeze ${project.name}?`}
          choices={[project]}
          runningId={tracking.timer?.project_id}
          confirm="Freeze"
          onConfirm={api.freezeProject}
          onClose={() => setFreezing(false)}
        />
      )}
      <dialog ref={dialog} className={styles.dialog} aria-labelledby="delete-title">
        <h2 id="delete-title">Delete {project.name}?</h2>
        <p>
          Its tracked time and commits are removed from Logbook, and this can’t be undone. Its
          notes and screenshots go back to the inbox. Your repos and files aren’t touched.
        </p>
        <div className={styles.actions}>
          <Button autoFocus onClick={() => dialog.current?.close()}>
            Keep it
          </Button>
          {project.status === "active" && (
            <Button
              onClick={() => {
                dialog.current?.close();
                setFreezing(true);
              }}
            >
              Freeze instead
            </Button>
          )}
          <Button onClick={() => run(api.deleteProject(project.id))}>Delete project</Button>
        </div>
      </dialog>
    </section>
  );
}
