import { useEffect, useRef, useState, type FormEvent } from "react";
import type { Project } from "../bindings/Project";
import type { ProviderId } from "../bindings/ProviderId";
import type { Situation } from "../bindings/Situation";
import { api, errorMessage } from "../lib/api";
import { openedMessage } from "../lib/opened";
import { Button } from "./Button";
import styles from "./StuckDialog.module.css";

const AGENTS: Record<ProviderId, string> = {
  claude: "Claude Code",
  codex: "Codex",
  api: "",
};

interface Props {
  projects: Project[];
  /** The project it starts with. */
  initialId: number;
  /** Kept outside, so closing the dialog doesn't lose what was typed. */
  question: string;
  onQuestion: (question: string) => void;
  onDone: (message: string) => void;
  onClose: () => void;
}

/** Render it only while it is open. */
export function StuckDialog(props: Props) {
  const { projects, initialId, question, onQuestion, onDone, onClose } = props;
  const dialog = useRef<HTMLDialogElement>(null);
  const text = useRef<HTMLTextAreaElement>(null);
  const [projectId, setProjectId] = useState(initialId);
  const [repoId, setRepoId] = useState<number | null>(null);
  const [situation, setSituation] = useState<Situation | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    dialog.current?.showModal();
    // The dialog itself would focus its first field, the project.
    text.current?.focus();
  }, []);

  useEffect(() => {
    let current = true;
    setSituation(null);
    api.stuckSituation(projectId, repoId).then(
      (next) => current && setSituation(next),
      (failure: unknown) => current && setError(errorMessage(failure)),
    );
    return () => {
      current = false;
    };
  }, [projectId, repoId]);

  const repos = projects.find(({ id }) => id === projectId)?.repos ?? [];
  const agents = situation?.agents ?? [];
  const ready = question.trim() !== "" && situation !== null && !busy;
  // The repo that is shown, also when the user didn't pick one.
  const shownRepo = situation?.repo_id ?? repoId;

  const run = (action: Promise<string>) => {
    setBusy(true);
    setError(null);
    action.then(
      (message) => {
        onDone(message);
        dialog.current?.close();
      },
      (failure: unknown) => {
        setBusy(false);
        setError(errorMessage(failure));
      },
    );
  };
  const open = (agent: ProviderId) =>
    run(
      api
        .openStuck(projectId, shownRepo, question, agent)
        .then((opened) => openedMessage(AGENTS[agent], opened)),
    );
  const copy = () =>
    run(
      api
        .copyStuck(projectId, shownRepo, question)
        .then((prompt) => navigator.clipboard.writeText(prompt))
        .then(() => "Copied. Paste it into your chat app."),
    );

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!ready) return;
    const [first] = agents;
    if (first) open(first);
    else copy();
  };

  return (
    <dialog ref={dialog} className={styles.dialog} aria-label="I’m stuck" onClose={onClose}>
      <form onSubmit={submit}>
        <h2>I’m stuck</h2>
        <div className={styles.about}>
          <label>
            Project
            <select
              value={projectId}
              onChange={(event) => {
                setProjectId(Number(event.target.value));
                setRepoId(null);
                setError(null);
              }}
            >
              {projects.map((project) => (
                <option key={project.id} value={project.id}>
                  {project.name}
                </option>
              ))}
            </select>
          </label>
          {repos.length > 1 && (
            <label>
              Repo
              <select
                value={shownRepo ?? ""}
                onChange={(event) => setRepoId(Number(event.target.value))}
              >
                {repos.map((repo) => (
                  <option key={repo.id} value={repo.id}>
                    {repo.name}
                  </option>
                ))}
              </select>
            </label>
          )}
        </div>

        <label className={styles.question}>
          What goes wrong?
          <textarea
            ref={text}
            rows={7}
            spellCheck={false}
            placeholder="Paste the error, or describe the problem"
            value={question}
            onChange={(event) => onQuestion(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && event.ctrlKey) event.currentTarget.form?.requestSubmit();
            }}
          />
        </label>

        <p className={styles.added}>Logbook adds this</p>
        <pre className={styles.context} tabIndex={0}>
          {situation ? situation.context.trim() : "Reading the project…"}
        </pre>
        {situation?.problem != null && <p className={styles.error}>{situation.problem}</p>}
        {situation?.no_agents != null && <p className={styles.dim}>{situation.no_agents}</p>}
        {error !== null && (
          <p className={styles.error} role="alert">
            {error}
          </p>
        )}

        <div className={styles.actions}>
          {agents.map((agent, index) => (
            <Button
              key={agent}
              kind={index === 0 ? "primary" : "normal"}
              disabled={!ready}
              onClick={() => open(agent)}
            >
              Open in {AGENTS[agent]}
            </Button>
          ))}
          <Button
            kind={situation && agents.length === 0 ? "primary" : "normal"}
            disabled={!ready}
            onClick={copy}
          >
            Copy prompt
          </Button>
          <Button kind="quiet" onClick={() => dialog.current?.close()}>
            Close
          </Button>
        </div>
      </form>
    </dialog>
  );
}
