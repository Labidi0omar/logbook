import type { WorkState } from "../bindings/WorkState";
import styles from "./StateSelect.module.css";

const STATES: Record<WorkState, string> = {
  works: "Works",
  untested: "Not tested",
  unfinished: "Unfinished",
  broken: "Broken",
};

interface Props {
  /** What it is the state of. */
  name: string;
  state: WorkState;
  onChange: (state: WorkState) => void;
}

/** Shows whether a feature works. The user can correct it right there. */
export function StateSelect({ name, state, onChange }: Props) {
  return (
    <select
      className={styles.state}
      data-state={state}
      aria-label={`State of ${name}`}
      value={state}
      onChange={(event) => onChange(event.target.value as WorkState)}
    >
      {Object.entries(STATES).map(([key, label]) => (
        <option key={key} value={key}>
          {label}
        </option>
      ))}
    </select>
  );
}
