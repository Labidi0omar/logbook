import type { Settings } from "../bindings/Settings";
import type { Tracking } from "../bindings/Tracking";
import { Button } from "../components/Button";
import { InboxItems } from "../components/InboxItems";
import { api } from "../lib/api";
import { useHistory } from "../lib/useHistory";
import styles from "./InboxPage.module.css";

interface Props {
  tracking: Tracking | null;
  settings: Settings | null;
  onOpenSettings: () => void;
}

export function InboxPage({ tracking, settings, onOpenSettings }: Props) {
  const { data: inbox, error } = useHistory(api.getInbox, tracking);
  if (!tracking || !inbox) {
    return (
      <>
        <h1>Inbox</h1>
        {error !== null && <p role="alert">{error}</p>}
      </>
    );
  }

  const { unsorted, sorted, problem } = inbox;
  const total = tracking.unsorted_items;
  return (
    <div className={styles.page}>
      <h1>Inbox</h1>
      <p className={styles.dim}>
        Drop files anywhere in this window, or paste an image or text with Ctrl+V.
      </p>
      {problem !== null && (
        <p className={styles.problem} role="alert">
          {problem}
        </p>
      )}
      {settings?.inbox_folder === "" && (
        <div className={styles.setup}>
          <p>Logbook can also watch a folder, such as one your phone syncs its screenshots to.</p>
          <Button onClick={onOpenSettings}>Choose a folder</Button>
        </div>
      )}

      <section>
        <h2>
          To sort <span className={styles.dim}>{total}</span>
        </h2>
        {unsorted.length === 0 ? (
          <p className={styles.none}>Nothing to sort.</p>
        ) : (
          <InboxItems items={unsorted} projects={tracking.projects} />
        )}
        {total > unsorted.length && (
          <p className={styles.dim}>
            These are the newest {unsorted.length}. Older ones appear as you sort.
          </p>
        )}
      </section>

      {sorted.length > 0 && (
        <details>
          <summary>In a project</summary>
          <InboxItems items={sorted} projects={tracking.projects} />
        </details>
      )}
    </div>
  );
}
