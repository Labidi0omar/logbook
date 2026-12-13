import { useLayoutEffect, useRef } from "react";

/**
 * Follows the element that `selector` finds in the box, so that one marker can
 * move between its parts. It is where --x, --y, --w and --h say.
 */
export function useMarker<T extends HTMLElement>(selector: string) {
  const box = useRef<T>(null);

  // After every render: any of them can move the parts.
  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    const place = () => {
      const part = element.querySelector<HTMLElement>(selector);
      element.toggleAttribute("data-marked", part !== null);
      if (!part) return;
      const { offsetLeft, offsetTop, offsetWidth, offsetHeight } = part;
      for (const [name, value] of [
        ["--x", offsetLeft],
        ["--y", offsetTop],
        ["--w", offsetWidth],
        ["--h", offsetHeight],
      ] as const) {
        element.style.setProperty(name, `${value}px`);
      }
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(element);
    // The first time it is simply there.
    const frame = requestAnimationFrame(() => element.setAttribute("data-moves", ""));
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  });

  return box;
}
