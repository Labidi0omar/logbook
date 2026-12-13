import { flushSync } from "react-dom";

/** Where the new screen comes from. The styles are in motion.css. */
export type Direction = "left" | "right" | "up" | "down" | "in" | "out";

let finishLast = () => {};

/**
 * Makes a change of screen visible: the old part leaves and the new one follows.
 * `panel` finds the part that changes. The name of the project, if one is given,
 * moves from where it was to where it is then. Only for what the mouse does:
 * a hotkey should be there at once.
 */
export function travel(
  direction: Direction,
  panel: string,
  update: () => void,
  projectId: number | null = null,
) {
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (!("startViewTransition" in document) || still) {
    update();
    return;
  }
  finishLast();

  let finished = false;
  let named: HTMLElement[] = [];
  const name = (element: HTMLElement | null | undefined, as: string) => {
    if (!element) return;
    element.style.viewTransitionName = as;
    named.push(element);
  };
  const nameParts = () => {
    name(document.querySelector<HTMLElement>(panel), "screen");
    if (projectId === null) return;
    const names = document.querySelectorAll<HTMLElement>(`[data-project-name="${projectId}"]`);
    name(
      [...names].find((element) => element.checkVisibility()),
      "project",
    );
  };
  const forget = () => {
    for (const element of named) element.style.viewTransitionName = "";
    named = [];
  };
  const finish = () => {
    if (finished) return;
    finished = true;
    forget();
  };
  finishLast = finish;

  document.documentElement.dataset.travel = direction;
  nameParts();
  const transition = document.startViewTransition(() => {
    forget();
    flushSync(update);
    if (!finished) nameParts();
  });
  // It is skipped when the next one starts or the window is hidden. The change
  // itself still happens.
  transition.ready.catch(() => undefined);
  void transition.finished.catch(() => undefined).then(finish);
}
