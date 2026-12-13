import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { useEffect, useRef, useState, type FormEvent, type PointerEvent } from "react";
import type { PlanEdit } from "../bindings/PlanEdit";
import type { PlanItem } from "../bindings/PlanItem";
import type { PlanStage } from "../bindings/PlanStage";
import { api } from "../lib/api";
import { STAGES, isBroken } from "../lib/plan";
import { useGlide } from "../lib/useGlide";
import { KindTag } from "./KindTag";
import { StageIcon } from "./StageIcon";
import styles from "./PlanBoard.module.css";

const COLUMNS: { stage: PlanStage; title: string; canAdd: boolean }[] = [
  { stage: "idea", title: "Ideas", canAdd: true },
  { stage: "planned", title: STAGES.planned, canAdd: true },
  { stage: "doing", title: STAGES.doing, canAdd: true },
  { stage: "testing", title: STAGES.testing, canAdd: false },
  { stage: "done", title: STAGES.done, canAdd: false },
];
const DONE_SHOWN = 8;
/** Moving less than this is a click. */
const DRAG_FROM = 5;
const MAX_TILT = 5;

interface Drag {
  item: PlanItem;
  card: HTMLElement;
  /** Where it was picked up. */
  fromX: number;
  fromY: number;
  /** How far it went since. */
  x: number;
  y: number;
  tilt: number;
  moving: boolean;
  frame: number;
}

interface Props {
  items: PlanItem[];
  onOpen: (title: string) => void;
  onEdit: (title: string, change: Partial<PlanEdit>) => void;
  /** Says whether it worked. */
  onAdd: (title: string, stage: PlanStage) => Promise<boolean>;
}

/** The same plan, with a column for each stage. Cards can be dragged. */
export function PlanBoard({ items, onOpen, onEdit, onAdd }: Props) {
  const board = useRef<HTMLDivElement>(null);
  const places = useGlide(board);
  const drag = useRef<Drag | null>(null);
  /** The column a card is held over, and the room it needs there. */
  const [over, setOver] = useState<{ stage: PlanStage; height: number } | null>(null);
  const [, setDropped] = useState(0);
  const [allDone, setAllDone] = useState(false);
  useEffect(() => () => cancelAnimationFrame(drag.current?.frame ?? 0), []);

  const columnAt = (x: number): PlanStage | null => {
    for (const column of board.current?.children ?? []) {
      const { left, right } = column.getBoundingClientRect();
      if (x >= left && x <= right) return (column as HTMLElement).dataset.stage as PlanStage;
    }
    return null;
  };

  /** The card is right under the pointer, and leans the way it goes. */
  const carry = (now: Drag) => {
    const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
    let lastX = now.x;
    const step = () => {
      const speed = now.x - lastX;
      lastX = now.x;
      const lean = Math.max(-MAX_TILT, Math.min(MAX_TILT, speed * 0.7));
      now.tilt = calm ? 0 : now.tilt + (lean - now.tilt) * 0.14;
      now.card.style.transform =
        `translate(${now.x}px, ${now.y}px) rotate(${now.tilt}deg)` + (calm ? "" : " scale(1.03)");
      now.frame = requestAnimationFrame(step);
    };
    step();
  };

  const move = (event: PointerEvent) => {
    const now = drag.current;
    if (!now) return;
    now.x = event.clientX - now.fromX;
    now.y = event.clientY - now.fromY;
    if (!now.moving) {
      if (Math.hypot(now.x, now.y) < DRAG_FROM) return;
      now.moving = true;
      now.card.setPointerCapture(event.pointerId);
      now.card.dataset.dragged = "";
      carry(now);
    }
    const stage = columnAt(event.clientX);
    if (stage === (over?.stage ?? null)) return;
    setOver(stage && { stage, height: now.card.offsetHeight });
  };

  const drop = (event: PointerEvent, cancelled: boolean) => {
    const now = drag.current;
    if (!now?.moving) {
      drag.current = null;
      return;
    }
    const { card, item, x, y, tilt } = now;
    cancelAnimationFrame(now.frame);
    card.style.transform = "";
    delete card.dataset.dragged;
    // From here it glides to its place, the old one or a new one.
    const place = places.current?.get(item.title);
    if (place) places.current?.set(item.title, { x: place.x + x, y: place.y + y, tilt });
    // A new value every time, because the glide starts after a render.
    setOver(null);
    setDropped((count) => count + 1);
    const stage = cancelled ? null : columnAt(event.clientX);
    if (stage !== null && stage !== item.stage) onEdit(item.title, { stage });
    // The click that follows must not open it.
    setTimeout(() => {
      drag.current = null;
    });
  };

  return (
    <div ref={board} className={styles.board}>
      {COLUMNS.map(({ stage, title, canAdd }) => {
        const all = items.filter((item) => item.stage === stage);
        const shown = stage === "done" && !allDone ? all.slice(0, DONE_SHOWN) : all;
        const lands = over?.stage === stage && drag.current?.item.stage !== stage;
        return (
          <section
            key={stage}
            className={styles.column}
            data-stage={stage}
            data-over={lands || undefined}
          >
            <Head stage={stage} title={title} amount={all.length} />
            <ul>
              {lands && <li className={styles.slot} style={{ height: over.height }} aria-hidden />}
              {shown.map((item) => (
                <li key={item.title} data-glide={item.title}>
                  <div
                    className={styles.card}
                    data-title={item.title}
                    onPointerDown={(event) => {
                      // A finger scrolls, and the tag is a field of its own.
                      const onTag = (event.target as Element).closest("select");
                      if (event.button !== 0 || event.pointerType === "touch" || onTag) return;
                      drag.current = {
                        item,
                        card: event.currentTarget,
                        fromX: event.clientX,
                        fromY: event.clientY,
                        x: 0,
                        y: 0,
                        tilt: 0,
                        moving: false,
                        frame: 0,
                      };
                    }}
                    onPointerMove={move}
                    onPointerUp={(event) => drop(event, false)}
                    onPointerCancel={(event) => drop(event, true)}
                  >
                    <Card
                      item={item}
                      onOpen={() => {
                        if (!drag.current?.moving) onOpen(item.title);
                      }}
                      onEdit={(change) => onEdit(item.title, change)}
                    />
                  </div>
                </li>
              ))}
            </ul>
            {canAdd && <AddCard column={title} onAdd={(name) => onAdd(name, stage)} />}
            {all.length > shown.length && (
              <button type="button" className={styles.more} onClick={() => setAllDone(true)}>
                Show {all.length - shown.length} more
              </button>
            )}
          </section>
        );
      })}
    </div>
  );
}

interface HeadProps {
  stage: PlanStage;
  title: string;
  amount: number;
}

/** Its icon answers when a card arrives, whoever moved it. */
function Head({ stage, title, amount }: HeadProps) {
  const icon = useRef<HTMLSpanElement>(null);
  const before = useRef(amount);
  useEffect(() => {
    const more = amount > before.current;
    before.current = amount;
    if (!more || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    icon.current?.animate([{}, { transform: "scale(1.35)", offset: 0.35 }, {}], {
      duration: 360,
      delay: 120,
      easing: "cubic-bezier(0.23, 1, 0.32, 1)",
    });
  }, [amount]);
  return (
    <h2>
      <span ref={icon} className={styles.icon}>
        <StageIcon stage={stage} />
      </span>
      {title}
      <span key={amount} className={styles.amount}>
        {amount}
      </span>
    </h2>
  );
}

function AddCard({
  column,
  onAdd,
}: {
  column: string;
  onAdd: (title: string) => Promise<boolean>;
}) {
  const [title, setTitle] = useState<string | null>(null);
  if (title === null) {
    return (
      <button type="button" className={styles.add} onClick={() => setTitle("")}>
        <PlusIcon size={16} aria-hidden />
        New
      </button>
    );
  }
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    // It stays in the field if it couldn't be saved, and open for the next one.
    if (title.trim() !== "" && (await onAdd(title))) setTitle("");
  };
  return (
    <form onSubmit={(event) => void submit(event)}>
      <input
        autoFocus
        className={styles.new}
        aria-label={`New in ${column}`}
        placeholder="Name it"
        value={title}
        onChange={(event) => setTitle(event.target.value)}
        onBlur={() => {
          if (title.trim() === "") setTitle(null);
        }}
        onKeyDown={(event) => {
          if (event.key === "Escape") setTitle(null);
        }}
      />
    </form>
  );
}

interface CardProps {
  item: PlanItem;
  onOpen: () => void;
  onEdit: (change: Partial<PlanEdit>) => void;
}

function Card({ item, onOpen, onEdit }: CardProps) {
  const picture = item.pictures.find(({ kind, path }) => kind === "image" && path !== null);
  const broken = isBroken(item);
  // Not on everything that was ever done.
  const tagged = item.kind !== null || item.stage !== "done";
  return (
    <>
      {picture?.path && <img src={api.fileUrl(picture.path)} alt="" draggable={false} />}
      <button type="button" className={styles.open} onClick={onOpen}>
        <span className={styles.title}>{item.title}</span>
      </button>
      {(tagged || broken) && (
        <span className={styles.facts}>
          {tagged && <KindTag item={item} onEdit={onEdit} />}
          {broken && <span className={styles.broken}>Broken</span>}
        </span>
      )}
    </>
  );
}
