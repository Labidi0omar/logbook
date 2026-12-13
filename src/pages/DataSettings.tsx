import { useEffect, useState } from "react";
import type { AppInfo } from "../bindings/AppInfo";
import type { Backups } from "../bindings/Backups";
import type { ImportPreview } from "../bindings/ImportPreview";
import { Button } from "../components/Button";
import { ImportDialog } from "../components/ImportDialog";
import { api, errorMessage } from "../lib/api";
import { count, date, time } from "../lib/format";
import styles from "./SettingsPage.module.css";

/** Also works while the database can't be read, to bring back a backup. */
export function DataSettings() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [backups, setBackups] = useState<Backups | null>(null);
  const [preview, setPreview] = useState<ImportPreview | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const showError = (failure: unknown) => setError(errorMessage(failure));

  useEffect(() => {
    api.appInfo().then(setInfo, showError);
    api.getBackups().then(setBackups, showError);
  }, []);

  const run = (action: Promise<unknown>) => {
    setBusy(true);
    setMessage(null);
    setError(null);
    action.catch(showError).finally(() => setBusy(false));
  };

  return (
    <section className={styles.section}>
      <h2>Your data</h2>
      <p className={styles.note}>
        Everything Logbook stores is in this folder. The only thing that ever leaves your computer
        is what an AI reads, for projects where you allowed it or when you open an agent from
        Logbook yourself.
      </p>
      {info && (
        <div className={styles.folder}>
          <code>{info.data_dir}</code>
          <Button onClick={() => run(api.openDataDir())}>Open folder</Button>
        </div>
      )}

      <div className={styles.folder}>
        <div>
          Export and import
          <p className={styles.note}>
            One zip file with everything, including your inbox files. It isn’t encrypted. An API key
            is never in it.
          </p>
        </div>
        <div className={styles.buttons}>
          <Button disabled={busy} onClick={() => run(api.exportData().then(setMessage))}>
            Export…
          </Button>
          <Button disabled={busy} onClick={() => run(api.pickImport(false).then(setPreview))}>
            Import…
          </Button>
        </div>
      </div>

      <div className={styles.folder}>
        <div>
          Daily backup
          <p className={styles.note}>
            Logbook copies its database once a day and keeps the last 7 copies. Inbox files aren’t
            in them.{" "}
            {backups?.latest_at != null &&
              `${count(backups.count, "copy", "copies")}, the latest from ${date(backups.latest_at)}, ${time(backups.latest_at)}.`}
            {backups?.latest_at === null && "There is none yet."}
          </p>
          {backups?.problem != null && (
            <p className={styles.error}>The last backup failed: {backups.problem}</p>
          )}
        </div>
        <div className={styles.buttons}>
          <Button
            disabled={busy || !backups?.latest_at}
            onClick={() => run(api.pickImport(true).then(setPreview))}
          >
            Restore…
          </Button>
        </div>
      </div>

      <p role="status">{message}</p>
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
      {info && <p className={styles.note}>Logbook {info.version}</p>}
      {preview && <ImportDialog preview={preview} onClose={() => setPreview(null)} />}
    </section>
  );
}
