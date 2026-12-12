import type { Project } from "../bindings/Project";
import styles from "./FrozenWork.module.css";

interface Props {
  projects: Project[];
  onOpen: (id: number) => void;
}

/** Says which frozen projects got a commit today. Only information. */
export function FrozenWork({ projects, onOpen }: Props) {
  const worked = projects.filter((project) => project.frozen_work_today);
  if (worked.length === 0) return null;
  return (
    <p className={styles.badge}>
      You worked on a frozen project today:
      {worked.map((project) => (
        <button key={project.id} type="button" onClick={() => onOpen(project.id)}>
          {project.name}
        </button>
      ))}
    </p>
  );
}
