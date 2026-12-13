import type { PlanItem } from "../bindings/PlanItem";
import type { PlanKind } from "../bindings/PlanKind";
import type { PlanStage } from "../bindings/PlanStage";

/** What one thing in the plan is called. */
export const KINDS: Record<PlanKind, string> = {
  main: "Main feature",
  cool: "Cool to add",
  part: "New part",
  fix: "Fix",
};

export const STAGES: Record<PlanStage, string> = {
  idea: "Idea",
  planned: "Planned",
  doing: "Doing",
  testing: "To test",
  done: "Done",
};

/** The only thing that the stage doesn't say. */
export const isBroken = ({ stage, report }: PlanItem) =>
  stage !== "done" && report?.state === "broken";
