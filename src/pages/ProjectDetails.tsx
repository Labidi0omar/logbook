import { useRef, useState } from "react";
import type { Activity } from "../bindings/Activity";
import type { Card } from "../bindings/Card";
import type { FoundRepo } from "../bindings/FoundRepo";
import type { Project } from "../bindings/Project";
import type { Tracking } from "../bindings/Tracking";
import { ActivateButton } from "../components/ActivateButton";
import { Button } from "../components/Button";
import { Changed } from "../components/Commits";
import { FreezeDialog } from "../components/FreezeDialog";
import { InboxItems } from "../components/InboxItems";
import { LeftOffCard } from "../components/LeftOffCard";
import { api, errorMessage } from "../lib/api";
import { count, date, duration, time } from "../lib/format";
import type { Notice } from "../lib/useAdding";
import styles from "./ProjectDetails.module.css";

interface Props {
  project: Project;
  tracking: Tracking;
  /** Null until loaded. */
  activity: Activity | null;
  onCommits: () => void;
  onNotice: (notice: Notice) => void;
}

type Run = (action: Promise<unknown>) => void;

/** What a project is made of, and what can be changed about it. */
export function ProjectDetails({ project, tracking, activity, onCommits, onNotice }: Props) {
  const [error, setError] = useState<string | null>(null);
  const run: Run = (action) => {
    action.then(
      () => setError(null),
      (failure: unknown) => setError(errorMessage(failure)),
    );
  };

  return (
    <div className={styles.page}>
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
      <Identity project={project} tracking={tracking} run={run} />
      <Repos project={project} run={run} />
      {activity && <LeftOff project={project} cards={activity.cards} />}
      {activity && (
        <section>
          <h2>Notes &amp; screenshots</h2>
          {activity.items.length === 0 ? (
            <p className={styles.dim}>
              Drop files here or paste with Ctrl+V to add them to this project
            </p>
          ) : (
            <InboxItems items={activity.items} projects={tracking.projects} onNotice={onNotice} />
          )}
        </section>
      )}
      <section>
        <h2>Recent work</h2>
        {activity?.sessions.length === 0 && (
          <p className={styles.dim}>
            Work time appears here after your first commit or Claude Code session
          </p>
        )}
        <ul className={styles.rows}>
          {activity?.sessions.map((session) => (
            <li key={session.start} className={styles.work}>
              <span>{date(session.start)}</span>
              <span className={styles.at}>
                {time(session.start)} to {time(session.end)}
              </span>
              <span>{duration(session.end - session.start)}</span>
              <span className={styles.dim}>
                {session.commits === 0 && !session.timed
                  ? "With Claude, no commit"
                  : count(session.commits, "commit")}
                {session.timed && ", started by you"}
              </span>
            </li>
          ))}
        </ul>
      </section>
      {activity && activity.commits.length > 0 && (
        <section>
          <h2>Recent commits</h2>
          <div>
            <ul className={styles.rows}>
              {activity.commits.map((commit) => (
                <li key={commit.hash} className={styles.commit}>
                  <span
                    className={styles.commitTitle}
                    data-ignored={commit.ignored}
                    title={commit.title}
                  >
                    {commit.title}
                    {commit.ignored && " (ignored)"}
                  </span>
                  <Changed added={commit.insertions} removed={commit.deletions} />
                  <span className={styles.dim}>{date(commit.at)}</span>
                </li>
              ))}
            </ul>
            <Button onClick={onCommits}>See all commits</Button>
          </div>
        </section>
      )}
    </div>
  );
}

interface ManageProps {
  project: Project;
  tracking: Tracking;
  run: Run;
}

function Identity({ project, tracking, run }: ManageProps) {
  const [name, setName] = useState(project.name);
  return (
    <section>
      <h2>Project</h2>
      <div className={styles.identity}>
        <input
          aria-label="Project name"
          title={name}
          value={name}
          onChange={(event) => setName(event.target.value)}
          onBlur={() => {
            if (name !== project.name) run(api.updateProject(project.id, name, project.color));
          }}
          onKeyDown={(event) => {
            if (event.key === "Enter") event.currentTarget.blur();
          }}
        />
        <div className={styles.colors} role="group" aria-label="Project color">
          {tracking.colors.map((color, index) => (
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
        <StatusLine project={project} />
        <Manage project={project} tracking={tracking} run={run} />
      </div>
    </section>
  );
}

function StatusLine({ project }: { project: Project }) {
  if (project.status === "done") return <p className={styles.dim}>Done</p>;
  if (project.frozen_at === null) return null;
  return (
    <p className={styles.dim}>
      Frozen since {date(project.frozen_at)}
      {project.frozen_reason !== null && `: ${project.frozen_reason}`}
      {project.frozen_work_today && ". You worked on it today"}
    </p>
  );
}

function LeftOff({ project, cards }: { project: Project; cards: Card[] }) {
  const [latest, ...older] = cards;
  return (
    <section>
      <h2>Left-off notes</h2>
      <div>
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
      </div>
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
      <div>
        {project.repos.length === 0 && !found && (
          <p className={styles.dim}>Link a repo to start tracking</p>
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
      </div>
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

function Manage({ project, tracking, run }: ManageProps) {
  const [freezing, setFreezing] = useState(false);
  // The browser's own dialog already handles focus and Esc.
  const dialog = useRef<HTMLDialogElement>(null);
  return (
    <div className={styles.manage}>
      {project.status === "active" ? (
        <Button onClick={() => setFreezing(true)}>Freeze…</Button>
      ) : (
        <ActivateButton project={project} tracking={tracking} run={run} />
      )}
      {project.status !== "done" && (
        <Button onClick={() => run(api.finishProject(project.id))}>Mark as done</Button>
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
          Its tracked time and commits are removed from Logbook, and this can’t be undone. Its notes
          and screenshots go back to the inbox. Your repos and files aren’t touched.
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
    </div>
  );
}
