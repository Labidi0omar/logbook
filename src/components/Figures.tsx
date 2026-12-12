import type { ReactNode } from "react";
import styles from "./Figures.module.css";

export function Figures({ children }: { children: ReactNode }) {
  return <dl className={styles.figures}>{children}</dl>;
}

interface Props {
  label: string;
  value: string;
  /** Extra information in smaller type, after the value. */
  children?: ReactNode;
}

export function Figure({ label, value, children }: Props) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>
        {value}
        {children !== undefined && <span className={styles.note}>{children}</span>}
      </dd>
    </div>
  );
}
