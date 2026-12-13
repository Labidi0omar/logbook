import { useState } from "react";
import type { GitState } from "../bindings/GitState";
import type { RepoState } from "../bindings/RepoState";
import { Button } from "../components/Button";
import { api } from "../lib/api";
import { count, date } from "../lib/format";
import { AskButton, RepoName, type RepoProps } from "./GitPage";
import styles from "./GitPage.module.css";

const SHOWN = 3;
const HOSTS: Record<string, string> = {
  "github.com": "GitHub",
  "gitlab.com": "GitLab",
  "bitbucket.org": "Bitbucket",
  "codeberg.org": "Codeberg",
};

export function GitRepos({ repos, projects, agent, run }: RepoProps) {
  const [showAll, setShowAll] = useState(false);
  const commits = ({ state }: RepoState) => state?.commits ?? 0;
  const alone = repos
    .filter((repo) => repo.state && !repo.state.online && commits(repo) > 0)
    .sort((a, b) => commits(b) - commits(a));
  const isSafe = ({ state }: RepoState) =>
    state !== null && state.online && state.local_only === 0 && state.uncommitted === 0;

  return (
    <div className={styles.list}>
      {alone.length > 0 && (
        <section className={styles.card} data-alone>
          <header className={styles.cardHead}>
            <div>
              <h2>Only on this computer</h2>
              <p>If this disk breaks, these are gone</p>
            </div>
          </header>
          <ul className={styles.rows}>
            {alone.slice(0, showAll ? undefined : SHOWN).map((repo) => (
              <li key={repo.id}>
                <div className={styles.line}>
                  <RepoName repo={repo} projects={projects} />
                  <span className={styles.dim}>
                    {count(commits(repo), "commit")}, no online copy
                  </span>
                </div>
                <AskButton repo={repo} task="publish" agent={agent} run={run} />
              </li>
            ))}
          </ul>
          {alone.length > SHOWN && !showAll && (
            <Button kind="quiet" onClick={() => setShowAll(true)}>
              and {alone.length - SHOWN} more
            </Button>
          )}
        </section>
      )}
      {repos.every(isSafe) && (
        <p className={styles.good}>Everything is committed and has an online copy</p>
      )}
      <ul className={styles.rows}>
        {repos.map((repo) => (
          <li key={repo.id} className={styles.repo}>
            <RepoName repo={repo} projects={projects} />
            {repo.state && <States state={repo.state} />}
            <div className={styles.about}>
              {repo.problem !== null ? (
                <p className={styles.error}>{repo.problem}</p>
              ) : (
                repo.state && (
                  <p className={styles.summary}>
                    <Branch name={repo.state.branch ?? "No branch"} />
                    <span>{summary(repo.state)}</span>
                  </p>
                )
              )}
            </div>
            <div className={styles.buttons}>
              {repo.state && repo.state.uncommitted > 0 && (
                <AskButton repo={repo} task="commit" agent={agent} run={run} />
              )}
              {repo.state?.online && repo.state.local_only > 0 && repo.state.uncommitted === 0 && (
                <AskButton repo={repo} task="push" agent={agent} run={run} />
              )}
              {repo.state && repo.state.host !== null && (
                <Button kind="quiet" onClick={() => run(api.openRepoPage(repo.id))}>
                  Open {HOSTS[repo.state.host] ? `on ${HOSTS[repo.state.host]}` : "online"}
                </Button>
              )}
              {repo.state && (
                <Button kind="quiet" onClick={() => run(api.openRepoFolder(repo.id))}>
                  Folder
                </Button>
              )}
            </div>
          </li>
        ))}
      </ul>
      <p className={styles.dim}>
        Logbook doesn’t go online. What is pushed is as of your last push or fetch.
      </p>
    </div>
  );
}

function summary({ commits, last_commit_at: last }: GitState): string {
  if (last === null) return "No commits yet";
  return `${count(commits, "commit")}, last one ${date(last)}`;
}

const END = 8;

/** A long name loses its middle: names often differ only at the end. */
function Branch({ name }: { name: string }) {
  return (
    <span className={styles.branch} title={name}>
      <span>{name.slice(0, -END)}</span>
      <span>{name.slice(-END)}</span>
    </span>
  );
}

/** What is not committed yet, then what is online. */
function States({ state }: { state: GitState }) {
  const { uncommitted, commits, online, local_only: toPush, behind } = state;
  return (
    <p className={styles.states}>
      {uncommitted > 0 && (
        <span className={styles.state} data-kind="warn">
          {count(uncommitted, "file")} not committed
        </span>
      )}
      {!online && (
        <span className={styles.state} data-kind="bad">
          No online copy
        </span>
      )}
      {online && toPush > 0 && (
        <span className={styles.state} data-kind="warn">
          {count(toPush, "commit")} to push
        </span>
      )}
      {online && toPush === 0 && commits > 0 && (
        <span className={styles.state} data-kind="ok">
          Pushed
        </span>
      )}
      {behind > 0 && (
        <span className={styles.state} data-kind="info">
          {count(behind, "commit")} to pull
        </span>
      )}
    </p>
  );
}
