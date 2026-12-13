import { CheckCircleIcon } from "@phosphor-icons/react/dist/csr/CheckCircle";
import { CircleIcon } from "@phosphor-icons/react/dist/csr/Circle";
import { CircleDashedIcon } from "@phosphor-icons/react/dist/csr/CircleDashed";
import { CircleHalfIcon } from "@phosphor-icons/react/dist/csr/CircleHalf";
import { QuestionIcon } from "@phosphor-icons/react/dist/csr/Question";
import type { PlanStage } from "../bindings/PlanStage";
import styles from "./StageIcon.module.css";

const ICONS = {
  idea: CircleDashedIcon,
  planned: CircleIcon,
  doing: CircleHalfIcon,
  testing: QuestionIcon,
  done: CheckCircleIcon,
};

/** A circle that fills up on the way from an idea to done. */
export function StageIcon({ stage }: { stage: PlanStage }) {
  const Icon = ICONS[stage];
  return (
    <Icon
      className={styles.icon}
      data-stage={stage}
      size={20}
      weight={stage === "doing" || stage === "done" ? "fill" : "regular"}
      aria-hidden
    />
  );
}
