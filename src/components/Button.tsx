import type { ButtonHTMLAttributes } from "react";
import styles from "./Button.module.css";

interface Props extends ButtonHTMLAttributes<HTMLButtonElement> {
  kind?: "normal" | "primary" | "quiet";
}

export function Button({ kind = "normal", className = "", ...rest }: Props) {
  return (
    <button type="button" {...rest} className={`${styles.button} ${styles[kind]} ${className}`} />
  );
}
