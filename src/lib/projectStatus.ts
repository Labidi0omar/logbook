import type { Project } from "../bindings/Project";
import { count, date } from "./format";

/** The one line that says how tracking a project is going. */
export function projectStatus(project: Project): string {
  if (project.repos.length === 0) return "Link a repo to start tracking";
  if (project.repos.some((repo) => repo.importing)) return "Importing history…";
  const problems = project.repos.filter((repo) => repo.problem !== null).length;
  if (problems > 0) return `${count(problems, "repo")} can’t be tracked`;
  if (project.last_commit_at === null) return "No commits by you yet";
  return `Last commit ${date(project.last_commit_at)}`;
}
