import { useState } from "react";
import type { GitTask } from "../bindings/GitTask";
import type { Project } from "../bindings/Project";
import type { ProviderId } from "../bindings/ProviderId";
import type { RepoState } from "../bindings/RepoState";
import type { Tracking } from "../bindings/Tracking";
import { Button } from "../components/Button";
import { Tabs } from "../components/Tabs";
import { api, errorMessage } from "../lib/api";
import { count } from "../lib/format";
import { useRepos } from "../lib/useRepos";
import { GitBranches } from "./GitBranches";
import { GitCommits } from "./GitCommits";
import { GitRepos } from "./GitRepos";
import { GitUncommitted } from "./GitUncommitted";
import styles from "./GitPage.module.css";

const TABS = {
  repos: "Repositories",
  uncommitted: "Not committed",
  commits: "History",
  branches: "Branches",
};
export type GitTab = keyof typeof TABS;

const AGENTS: Record<ProviderId, string> = {
  claude: "Claude",
  codex: "Codex",
  api: "",
};
const TASKS: Record<GitTask, string> = {
  commit: "Commit",
  push: "Push",
  publish: "Put on GitHub",
};

export interface RepoProps {
  repos: RepoState[];
  projects: Map<number, Project>;
  agent: ProviderId | null;
  run: (action: Promise<unknown>) => void;
}

interface Props {
  tracking: Tracking | null;
  tab: GitTab;
  onTab: (tab: GitTab) => void;
  /** Null: all projects. */
  projectId: number | null;
  onFilter: (projectId: number | null) => void;
  onOpenProject: (projectId: number) => void;
}

/** Everything git knows about the linked repos. Logbook only reads them. What
    changes one is done by the user's agent. */
export function GitPage({ tracking, tab, onTab, projectId, onFilter, onOpenProject }: Props) {
  const { data, error: loadError } = useRepos(tracking);
  const [error, setError] = useState<string | null>(null);
  if (!tracking) return <h1>Git</h1>;

  const run = (action: Promise<unknown>) => {
    action.then(
      () => setError(null),
      (failure: unknown) => setError(errorMessage(failure)),
    );
  };
  const projects = new Map(tracking.projects.map((project) => [project.id, project]));
  const all = data?.repos ?? [];
  const repos = projectId === null ? all : all.filter((repo) => repo.project_id === projectId);
  const commits = repos.reduce((sum, { state }) => sum + (state?.commits ?? 0), 0);
  const shared = { repos, projects, agent: data?.agent ?? null, run };

  return (
    <div className={styles.page}>
      <header className={styles.top}>
        <h1>Git</h1>
        {data && (
          <span className={styles.dim}>
            {count(repos.length, "repository", "repositories")}, {count(commits, "commit")}
          </span>
        )}
        <select
          aria-label="Show"
          value={projectId ?? ""}
          onChange={(event) => {
            const id = event.target.value;
            onFilter(id === "" ? null : Number(id));
          }}
        >
          <option value="">All projects</option>
          {tracking.projects.map(({ id, name }) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>
      </header>
      <Tabs tabs={TABS} current={tab} onSelect={onTab} panel="git-tab" />
      {(error ?? loadError) !== null && (
        <p className={styles.error} role="alert">
          {error ?? loadError}
        </p>
      )}
      <div id="git-tab" role="tabpanel" aria-label={TABS[tab]}>
        {tab === "commits" ? (
          <GitCommits tracking={tracking} projectId={projectId} onOpenProject={onOpenProject} />
        ) : !data ? (
          loadError === null && <p className={styles.dim}>Reading your repos…</p>
        ) : repos.length === 0 ? (
          <p className={styles.dim}>
            No repos yet. Open a project and link one under Overview, then it shows up here.
          </p>
        ) : (
          <>
            {tab === "repos" && <GitRepos {...shared} />}
            {tab === "uncommitted" && <GitUncommitted {...shared} />}
            {tab === "branches" && <GitBranches {...shared} />}
          </>
        )}
      </div>
    </div>
  );
}

interface AskProps {
  repo: RepoState;
  task: GitTask;
  agent: ProviderId | null;
  run: RepoProps["run"];
}

/** Opens the user's agent in the repo. Shows nothing if none is installed. */
export function AskButton({ repo, task, agent, run }: AskProps) {
  if (agent === null) return null;
  return (
    <Button
      title={`Opens ${AGENTS[agent]} with the request already written. Nothing is changed before you agree there.`}
      onClick={() => run(api.askGit(repo.id, agent, task))}
    >
      {TASKS[task]} with {AGENTS[agent]}
    </Button>
  );
}

/** “Trail map” and “trail-map” are the same name. */
const plain = (name: string) => name.toLowerCase().replace(/[\s_-]/g, "");

export function RepoName({ repo, projects }: { repo: RepoState; projects: Map<number, Project> }) {
  const project = projects.get(repo.project_id);
  return (
    <span className={styles.name} title={repo.path}>
      <span className={styles.dot} style={{ background: project?.color }} />
      <span>
        <strong>{repo.name}</strong>
        {project && plain(project.name) !== plain(repo.name) && (
          <span className={styles.dim}>{project.name}</span>
        )}
      </span>
    </span>
  );
}
