import type { BranchState } from "../bindings/BranchState";
import type { GitState } from "../bindings/GitState";
import type { Mark } from "../bindings/Mark";
import { count, date } from "../lib/format";
import { RepoName, type RepoProps } from "./GitPage";
import styles from "./GitPage.module.css";

/** Repos with nothing but their one branch would only fill the page. */
const isPlain = ({ branches, stashes, tags }: GitState) =>
  branches.length < 2 && stashes.length === 0 && tags.length === 0;

export function GitBranches({ repos, projects }: RepoProps) {
  const read = repos.flatMap((repo) => (repo.state ? [{ repo, state: repo.state }] : []));
  const plain = read.filter(({ state }) => isPlain(state));
  return (
    <div className={styles.list}>
      {read
        .filter(({ state }) => !isPlain(state))
        .map(({ repo, state }) => (
          <section key={repo.id} className={styles.card}>
            <header className={styles.cardHead}>
              <h2>
                <RepoName repo={repo} projects={projects} />
              </h2>
            </header>
            <ul className={styles.rows}>
              {state.branches.map((branch) => (
                <li key={branch.name}>
                  <div className={styles.about}>
                    <div className={styles.line}>
                      <code>{branch.name}</code>
                      <States branch={branch} online={state.online} />
                    </div>
                    <p className={styles.dim}>{branch.title}</p>
                  </div>
                  <span className={styles.when}>{date(branch.at)}</span>
                </li>
              ))}
            </ul>
            <Marks title="Set aside (stashes)" marks={state.stashes} />
            <Marks title="Tags" marks={state.tags} />
          </section>
        ))}
      {plain.length > 0 && (
        <p className={styles.dim}>
          {plain.length === read.length ? "Nothing but one branch" : "Only one branch"} in{" "}
          {plain.map(({ repo }) => repo.name).join(", ")}.
        </p>
      )}
    </div>
  );
}

function States({ branch, online }: { branch: BranchState; online: boolean }) {
  return (
    <>
      {branch.current && <span className={styles.state}>You are here</span>}
      {branch.merged_into !== null && (
        <span className={styles.state} data-kind="ok">
          Already in {branch.merged_into}, safe to delete
        </span>
      )}
      {branch.forgotten && (
        <span className={styles.state} data-kind="warn">
          Forgotten? Its work isn’t in the main branch
        </span>
      )}
      {online && branch.local_only > 0 && (
        <span className={styles.state} data-kind="warn">
          {count(branch.local_only, "commit")} to push
        </span>
      )}
    </>
  );
}

function Marks({ title, marks }: { title: string; marks: Mark[] }) {
  if (marks.length === 0) return null;
  return (
    <>
      <h3>{title}</h3>
      <ul className={styles.rows}>
        {marks.map((mark, index) => (
          // Two stashes can have the same name and time.
          <li key={index}>
            <code>{mark.name}</code>
            <span className={styles.when}>{date(mark.at)}</span>
          </li>
        ))}
      </ul>
    </>
  );
}
