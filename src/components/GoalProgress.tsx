import type { GoalItem } from "../bindings/GoalItem";
import styles from "./GoalProgress.module.css";

/** How much of a checklist is done. */
export function GoalProgress({ items }: { items: GoalItem[] }) {
  if (items.length === 0) return <span className={styles.progress}>No checklist yet</span>;
  const done = items.filter((item) => item.done).length;
  return (
    <span className={styles.progress}>
      <span className={styles.track} aria-hidden="true">
        <span style={{ width: `${(done / items.length) * 100}%` }} />
      </span>
      {done} of {items.length} done
    </span>
  );
}
