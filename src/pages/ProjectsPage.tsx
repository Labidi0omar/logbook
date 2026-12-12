import { useState, type FormEvent } from "react";
import type { Project } from "../bindings/Project";
import type { Tracking } from "../bindings/Tracking";
import { Button } from "../components/Button";
import { FrozenWork } from "../components/FrozenWork";
import { api, errorMessage } from "../lib/api";
import { duration } from "../lib/format";
import { projectStatus } from "../lib/projectStatus";
import { ProjectDetail } from "./ProjectDetail";
import styles from "./ProjectsPage.module.css";

interface Props {
  tracking: Tracking | null;
  openId: number | null;
  onOpen: (id: number | null) => void;
  onStuck: (id: number) => void;
}

export function ProjectsPage({ tracking, openId, onOpen, onStuck }: Props) {
  if (!tracking) return <h1>Projects</h1>;

  const open = tracking.projects.find((project) => project.id === openId);
  if (open) {
    return (
      <ProjectDetail
        key={open.id}
        project={open}
        tracking={tracking}
        onClose={() => onOpen(null)}
        onStuck={() => onStuck(open.id)}
      />
    );
  }

  const { projects, active_limit: limit } = tracking;
  const withStatus = (status: Project["status"]) =>
    projects.filter((project) => project.status === status);
  const active = withStatus("active");

  return (
    <div className={styles.page}>
      <h1>Projects</h1>
      <FrozenWork projects={projects} onOpen={onOpen} />
      {projects.length > 0 && (
        <section className={styles.active}>
          <h2>
            Active <span className={styles.amount}>{`${active.length} of ${limit}`}</span>
          </h2>
          {active.length === 0 ? (
            <p className={styles.none}>No project is active. Open one below to activate it.</p>
          ) : (
            <ProjectList projects={active} onOpen={onOpen} />
          )}
        </section>
      )}
      <Group title="Frozen" projects={withStatus("frozen")} onOpen={onOpen} />
      <Group title="Done" projects={withStatus("done")} onOpen={onOpen} />
      <NewProject
        first={projects.length === 0}
        full={active.length >= limit}
        onCreated={onOpen}
      />
    </div>
  );
}

interface ListProps {
  projects: Project[];
  onOpen: (id: number) => void;
}

function Group({ title, projects, onOpen }: ListProps & { title: string }) {
  if (projects.length === 0) return null;
  return (
    <details className={styles.group}>
      <summary>
        {title} <span className={styles.amount}>{projects.length}</span>
      </summary>
      <ProjectList projects={projects} onOpen={onOpen} />
    </details>
  );
}

function ProjectList({ projects, onOpen }: ListProps) {
  return (
    <ul className={styles.list}>
      {projects.map((project) => (
        <li key={project.id}>
          <button type="button" className={styles.project} onClick={() => onOpen(project.id)}>
            <span className={styles.dot} style={{ background: project.color }} />
            <span className={styles.name}>{project.name}</span>
            <span className={styles.status}>{project.frozen_reason ?? projectStatus(project)}</span>
            <span className={styles.week}>{duration(project.week_seconds)} this week</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

interface NewProjectProps {
  first: boolean;
  /** The limit of active projects is reached. */
  full: boolean;
  onCreated: (id: number) => void;
}

function NewProject({ first, full, onCreated }: NewProjectProps) {
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);

  const create = (event: FormEvent) => {
    event.preventDefault();
    api.createProject(name).then(onCreated, (failure: unknown) => setError(errorMessage(failure)));
  };

  return (
    <form className={styles.create} onSubmit={create}>
      {first && <p>Add a project, then link its repo. Logbook tracks the rest from your commits.</p>}
      {full && <p>No more projects can be active, so a new one starts out frozen.</p>}
      <div className={styles.createRow}>
        <input
          aria-label="New project name"
          placeholder="New project name"
          value={name}
          onChange={(event) => setName(event.target.value)}
        />
        <Button kind="primary" type="submit" disabled={name.trim() === ""}>
          Add project
        </Button>
      </div>
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
    </form>
  );
}
