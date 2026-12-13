import { useState, type FormEvent } from "react";
import { api, errorMessage } from "../lib/api";
import { Button } from "./Button";
import styles from "./NewProject.module.css";

export function NewProject({ onCreated }: { onCreated: (id: number) => void }) {
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);

  const create = (event: FormEvent) => {
    event.preventDefault();
    api.createProject(name).then(onCreated, (failure: unknown) => setError(errorMessage(failure)));
  };

  return (
    <form onSubmit={create}>
      <div className={styles.row}>
        <input
          aria-label="New project name"
          placeholder="New project name"
          value={name}
          onChange={(event) => setName(event.target.value)}
        />
        <Button type="submit" disabled={name.trim() === ""}>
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
