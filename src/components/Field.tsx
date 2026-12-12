import { useEffect, useId, useState, type ReactNode } from "react";
import { errorMessage } from "../lib/api";
import styles from "./Field.module.css";

interface ControlProps {
  id: string;
  "aria-describedby": string;
  "aria-invalid": boolean;
}

interface RowProps {
  label: string;
  hint: string;
  error: string | null;
  children: (control: ControlProps) => ReactNode;
}

export function Row({ label, hint, error, children }: RowProps) {
  const id = useId();
  const hintId = `${id}-hint`;
  return (
    <div className={styles.row}>
      <div>
        <label htmlFor={id}>{label}</label>
        <p id={hintId} className={styles.hint}>
          {hint}
          {error !== null && (
            <span className={styles.error} role="alert">
              {error}
            </span>
          )}
        </p>
      </div>
      {children({ id, "aria-describedby": hintId, "aria-invalid": error !== null })}
    </div>
  );
}

/**
 * Text being edited. It is saved when the field loses focus, and follows the
 * stored value again after that. A rejected edit stays so it can be corrected.
 */
function useDraft(stored: string, commit: (text: string) => Promise<void>) {
  const [draft, setDraft] = useState(stored);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => setDraft(stored), [stored]);

  const save = async () => {
    if (draft === stored) {
      setError(null);
      return;
    }
    try {
      await commit(draft);
      setError(null);
      // The stored value can come back unchanged (say, only a space was added).
      setDraft((current) => (current === draft ? stored : current));
    } catch (failure) {
      setError(errorMessage(failure));
    }
  };

  return { draft, setDraft, error, save };
}

interface NumberFieldProps {
  label: string;
  hint: string;
  unit?: string;
  value: number;
  onSave: (value: number) => Promise<void>;
}

export function NumberField({ label, hint, unit, value, onSave }: NumberFieldProps) {
  const { draft, setDraft, error, save } = useDraft(String(value), async (text) => {
    if (!/^\d{1,4}$/.test(text.trim())) throw new Error("Use a whole number.");
    await onSave(Number(text));
  });
  return (
    <Row label={label} hint={hint} error={error}>
      {(control) => (
        <span className={styles.number}>
          <input
            {...control}
            className={styles.control}
            inputMode="numeric"
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            onBlur={() => void save()}
            onKeyDown={(event) => {
              if (event.key === "Enter") void save();
            }}
          />
          {unit}
        </span>
      )}
    </Row>
  );
}

interface TextFieldProps {
  label: string;
  hint: string;
  placeholder?: string;
  value: string;
  onSave: (value: string) => Promise<void>;
}

export function TextField({ label, hint, placeholder, value, onSave }: TextFieldProps) {
  const { draft, setDraft, error, save } = useDraft(value, onSave);
  return (
    <Row label={label} hint={hint} error={error}>
      {(control) => (
        <input
          {...control}
          className={styles.control}
          spellCheck={false}
          placeholder={placeholder}
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          onBlur={() => void save()}
          onKeyDown={(event) => {
            if (event.key === "Enter") void save();
          }}
        />
      )}
    </Row>
  );
}

interface ListFieldProps {
  label: string;
  hint: string;
  placeholder?: string;
  value: string[];
  onSave: (value: string[]) => Promise<void>;
}

export function ListField({ label, hint, placeholder, value, onSave }: ListFieldProps) {
  const { draft, setDraft, error, save } = useDraft(value.join("\n"), (text) =>
    onSave(text.split("\n")),
  );
  return (
    <Row label={label} hint={hint} error={error}>
      {(control) => (
        <textarea
          {...control}
          className={`${styles.control} ${styles.list}`}
          rows={Math.max(3, draft.split("\n").length)}
          spellCheck={false}
          placeholder={placeholder}
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          onBlur={() => void save()}
        />
      )}
    </Row>
  );
}

interface SelectFieldProps<T extends string> {
  label: string;
  hint: string;
  value: T;
  options: readonly { value: T; label: string }[];
  onSave: (value: T) => Promise<void>;
}

export function SelectField<T extends string>(props: SelectFieldProps<T>) {
  const { label, hint, value, options, onSave } = props;
  const [error, setError] = useState<string | null>(null);

  const select = (text: string) => {
    const option = options.find((candidate) => candidate.value === text);
    if (!option) return;
    onSave(option.value).then(
      () => setError(null),
      (failure: unknown) => setError(errorMessage(failure)),
    );
  };

  return (
    <Row label={label} hint={hint} error={error}>
      {(control) => (
        <select
          {...control}
          className={styles.control}
          value={value}
          onChange={(event) => select(event.target.value)}
        >
          {options.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>
      )}
    </Row>
  );
}
