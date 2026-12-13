import type { Tracking } from "../bindings/Tracking";
import { FindProjects } from "../components/FindProjects";
import { GitHubAccount } from "../components/GitHubAccount";
import { NewProject } from "../components/NewProject";
import styles from "./FirstRun.module.css";

interface Props {
  tracking: Tracking;
  onCreated: (id: number) => void;
}

/** The first page before there is a project on it. */
export function FirstRun({ tracking, onCreated }: Props) {
  return (
    <div className={styles.page}>
      <h1>Find out where you left off</h1>
      <p className={styles.lead}>
        Logbook keeps the history of what you build with AI, and the next step of every project. Add
        your projects first.
      </p>
      <FindProjects />
      <GitHubAccount tracking={tracking} invite />
      <section>
        <h2>Add one yourself</h2>
        <p>Link its repo afterwards. Logbook tracks the rest from your commits.</p>
        <NewProject onCreated={onCreated} />
      </section>
    </div>
  );
}
