import { useLayoutEffect, useRef, type RefObject } from "react";

interface Spot {
  x: number;
  y: number;
  /** It was let go there, so it comes down with a tilt. */
  tilt?: number;
}

const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const EASE_OUT = "cubic-bezier(0.23, 1, 0.32, 1)";
/** Goes a little past its place, like something that was put down. */
const EASE_LAND = "cubic-bezier(0.3, 1.35, 0.5, 1)";

/**
 * Whatever has `data-glide` in the box moves to its new place instead of
 * jumping there, also from one list to another. The box has to be positioned.
 * Returns the last places, so that something that was dragged can start from
 * where it was let go.
 */
export function useGlide(box: RefObject<HTMLElement | null>) {
  const places = useRef<Map<string, Spot> | null>(null);
  const moving = useRef(new WeakMap<HTMLElement, Animation>());

  useLayoutEffect(() => {
    const root = box.current;
    if (!root) return;
    const before = places.current;
    const now = measure(root);
    places.current = new Map([...now].map(([key, { x, y }]) => [key, { x, y }]));

    // When only the window changes, nothing should move afterwards.
    const observer = new ResizeObserver(() => {
      places.current = new Map([...measure(root)].map(([key, { x, y }]) => [key, { x, y }]));
    });
    observer.observe(root);
    const stop = () => observer.disconnect();
    if (still()) return stop;

    const turns = new Map<Element | null, number>();
    for (const [key, { element, x, y }] of now) {
      const old = before?.get(key);
      if (!old) {
        // The first time they come one after another, later only the new one.
        const turn = turns.get(element.parentElement) ?? 0;
        turns.set(element.parentElement, turn + 1);
        element.animate([{ opacity: 0, transform: "translateY(10px) scale(0.97)" }, {}], {
          duration: 260,
          delay: before ? 0 : Math.min(turn, 8) * 28,
          easing: EASE_OUT,
          fill: "backwards",
        });
        continue;
      }
      if (old.tilt === undefined && Math.hypot(old.x - x, old.y - y) < 1) continue;
      // On its way already: it turns around from where it is seen now.
      const on = new DOMMatrix(getComputedStyle(element).transform);
      moving.current.get(element)?.cancel();
      const from = `translate(${old.x + on.e - x}px, ${old.y + on.f - y}px)`;
      const landing = old.tilt !== undefined;
      const animation = element.animate(
        [{ transform: landing ? `${from} rotate(${old.tilt}deg) scale(1.03)` : from }, {}],
        { duration: landing ? 340 : 280, easing: landing ? EASE_LAND : EASE_OUT },
      );
      element.style.zIndex = landing ? "2" : "1";
      animation.onfinish = animation.oncancel = () => {
        element.style.zIndex = "";
      };
      moving.current.set(element, animation);
    }
    return stop;
  });

  return places;
}

/** Where everything is, without the movement it may be in. */
function measure(root: HTMLElement) {
  const found = new Map<string, Spot & { element: HTMLElement }>();
  for (const element of root.querySelectorAll<HTMLElement>("[data-glide]")) {
    // Not shown at the moment.
    if (element.offsetParent === null) continue;
    let x = 0;
    let y = 0;
    let part: Element | null = element;
    while (part instanceof HTMLElement && part !== root) {
      x += part.offsetLeft;
      y += part.offsetTop;
      part = part.offsetParent;
    }
    found.set(element.dataset.glide ?? "", { element, x, y });
  }
  return found;
}
