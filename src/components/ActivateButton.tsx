import { useState } from "react";
import type { Project } from "../bindings/Project";
import type { Tracking } from "../bindings/Tracking";
import { api } from "../lib/api";
import { Button } from "./Button";
import { FreezeDialog } from "./FreezeDialog";

interface Props {
  project: Project;
  tracking: Tracking;
  run: (action: Promise<unknown>) => void;
}

/** Asks which project to freeze when the limit is reached. */
export function ActivateButton({ project, tracking, run }: Props) {
  const [choosing, setChoosing] = useState(false);
  const active = tracking.projects.filter(({ status }) => status === "active");
  const full = active.length >= tracking.active_limit;
  const [first, ...others] = active;
  const toFreeze = first && others.length === 0 ? first.name : "one";
  return (
    <>
      <Button
        kind="primary"
        onClick={() => (full ? setChoosing(true) : run(api.activateProject(project.id, null)))}
      >
        Activate
      </Button>
      {choosing && (
        <FreezeDialog
          title={`Freeze ${toFreeze} to make room`}
          choices={active}
          runningId={tracking.timer?.project_id}
          confirm="Freeze and activate"
          onConfirm={(freeze) => api.activateProject(project.id, freeze)}
          onClose={() => setChoosing(false)}
        />
      )}
    </>
  );
}
