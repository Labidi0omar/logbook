import { useEffect, useState } from "react";
import type { GitHubStatus } from "../bindings/GitHubStatus";
import type { Tracking } from "../bindings/Tracking";
import { api, errorMessage } from "../lib/api";
import { Button } from "./Button";
import styles from "./GitHubAccount.module.css";

interface Props {
  /** Changes when the sign-in ends. */
  tracking: Tracking | null;
  /** For someone new: says nothing once they are signed in. */
  invite?: boolean;
}

/** Who the user is on GitHub, and signing in there. */
export function GitHubAccount({ tracking, invite = false }: Props) {
  const [status, setStatus] = useState<GitHubStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);

  const fail = (failure: unknown) => setError(errorMessage(failure));
  useEffect(() => {
    api.githubStatus().then(setStatus, fail);
  }, [tracking]);

  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
      setStatus(await api.githubStatus());
    } catch (failure) {
      fail(failure);
    }
    setBusy(false);
  };
  const open = async (code: string) => {
    await navigator.clipboard.writeText(code);
    setCopied(true);
    await api.githubOpen();
  };

  if (!status) return error === null ? null : <p role="alert">{error}</p>;
  const { available, account, code } = status;
  if (invite && (!available || account)) return null;
  const problem = error ?? status.problem;

  return (
    <div>
      {account ? (
        <div className={styles.row}>
          <div>
            <p>
              Signed in as <strong>{account.login}</strong>
            </p>
            <p className={styles.note}>
              Commits with these emails count as yours: {account.emails.join(", ")}
            </p>
          </div>
          <Button disabled={busy} onClick={() => void run(api.githubSignOut)}>
            Sign out
          </Button>
        </div>
      ) : code !== null ? (
        <>
          <p>Type this code on GitHub</p>
          <p className={styles.code}>{code}</p>
          <div className={styles.buttons}>
            <Button kind="primary" disabled={busy} onClick={() => void run(() => open(code))}>
              Copy code and open GitHub
            </Button>
            <Button
              disabled={busy}
              onClick={() => {
                setCopied(false);
                void run(api.githubCancel);
              }}
            >
              Cancel
            </Button>
          </div>
          <p className={styles.note} role="status">
            {copied
              ? "Copied. Paste it on the page in your browser. This continues by itself afterwards."
              : "Waiting for GitHub…"}
          </p>
        </>
      ) : available ? (
        <div className={styles.row}>
          <p className={styles.note}>
            Sign in, and Logbook knows which commits are yours, whatever email they have. It reads
            your name and emails once, and can’t see your code or change anything on GitHub.
          </p>
          <Button
            disabled={busy}
            onClick={() => {
              setCopied(false);
              void run(api.githubSignIn);
            }}
          >
            {busy ? "Asking GitHub…" : "Sign in with GitHub"}
          </Button>
        </div>
      ) : (
        <p className={styles.note}>
          This build has no GitHub sign-in yet. Your commits are recognized by the email in your git
          config.
        </p>
      )}
      {problem !== null && (
        <p className={styles.problem} role="alert">
          {problem}
        </p>
      )}
    </div>
  );
}
