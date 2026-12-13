import { useState } from "react";
import type { Home } from "../bindings/Home";
import type { Project } from "../bindings/Project";
import type { Tracking } from "../bindings/Tracking";
import { Button } from "../components/Button";
import { FindProjects } from "../components/FindProjects";
import { FrozenWork } from "../components/FrozenWork";
import { NewProject } from "../components/NewProject";
import { since } from "../lib/format";
import { projectStatus } from "../lib/projectStatus";
import styles from "./ProjectsPage.module.css";

interface Props {
  tracking: Tracking | null;
  /** The latest one first. */
  projects: Project[];
  home: Home | null;
  onOpen: (id: number) => void;
}

export function ProjectsPage({ tracking, projects, home, onOpen }: Props) {
  const [finding, setFinding] = useState(false);
  if (!tracking) return <h1>Projects</h1>;

  const limit = tracking.active_limit;
  const withStatus = (status: Project["status"]) =>
    projects.filter((project) => project.status === status);
  const active = withStatus("active");
  const list = { home, onOpen };

  return (
    <div className={styles.page}>
      <header className={styles.top}>
        <h1>Projects</h1>
        {!finding && <Button onClick={() => setFinding(true)}>Find my projects</Button>}
      </header>
      {finding && <FindProjects />}
      <FrozenWork projects={projects} onOpen={onOpen} />
      <section>
        <h2>
          Active <span className={styles.amount}>{`${active.length} of ${limit}`}</span>
        </h2>
        {active.length === 0 ? (
          <p className={styles.none}>No project is active. Open one below to activate it.</p>
        ) : (
          <ProjectList projects={active} {...list} />
        )}
      </section>
      <Group title="Frozen" projects={withStatus("frozen")} {...list} />
      <Group title="Done" projects={withStatus("done")} {...list} />
      <section>
        <h2>Add a project</h2>
        {active.length >= limit && (
          <p className={styles.none}>
            No more projects can be active, so a new one starts out frozen
          </p>
        )}
        <div className={styles.create}>
          <NewProject onCreated={onOpen} />
        </div>
      </section>
    </div>
  );
}

interface ListProps {
  projects: Project[];
  home: Home | null;
  onOpen: (id: number) => void;
}

function Group({ title, ...list }: ListProps & { title: string }) {
  if (list.projects.length === 0) return null;
  return (
    <section>
      <h2>
        {title} <span className={styles.amount}>{list.projects.length}</span>
      </h2>
      <ProjectList {...list} />
    </section>
  );
}

function ProjectList({ projects, home, onOpen }: ListProps) {
  return (
    <ul className={styles.list}>
      {projects.map((project) => {
        const place = home?.projects.find(({ project_id: id }) => id === project.id);
        const line = project.frozen_reason || place?.step?.text || projectStatus(project);
        return (
          <li key={project.id}>
            <button type="button" className={styles.project} onClick={() => onOpen(project.id)}>
              <span className={styles.dot} style={{ background: project.color }} />
              <span className={styles.name} title={project.name}>
                <span data-project-name={project.id}>{project.name}</span>
              </span>
              <span className={styles.line} title={line}>
                {line}
              </span>
              <span className={styles.when}>{since(place?.last_at ?? null)}</span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}
