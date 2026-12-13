import type { PlanEdit } from "../bindings/PlanEdit";
import type { PlanItem } from "../bindings/PlanItem";
import type { PlanKind } from "../bindings/PlanKind";
import { KINDS } from "../lib/plan";
import styles from "./KindTag.module.css";

interface Props {
  item: PlanItem;
  onEdit: (change: Partial<PlanEdit>) => void;
}

/** Says what kind of thing it is. The user can change it right there. */
export function KindTag({ item: { title, kind }, onEdit }: Props) {
  return (
    <select
      className={styles.tag}
      data-kind={kind ?? undefined}
      data-empty={kind === null || undefined}
      aria-label={`Tag of ${title}`}
      value={kind ?? ""}
      onChange={(event) => {
        const next = event.target.value as PlanKind | "";
        onEdit(next === "" ? { no_kind: true } : { kind: next });
      }}
    >
      <option value="">{kind === null ? "Add tag" : "No tag"}</option>
      {Object.entries(KINDS).map(([key, name]) => (
        <option key={key} value={key} data-kind={key}>
          <span className={styles.dot} aria-hidden />
          {name}
        </option>
      ))}
    </select>
  );
}
