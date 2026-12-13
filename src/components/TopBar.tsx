import { ListIcon } from "@phosphor-icons/react/dist/csr/List";
import { MagnifyingGlassIcon } from "@phosphor-icons/react/dist/csr/MagnifyingGlass";
import { useId, useRef } from "react";
import { PAGES, type PageId } from "../pages";
import { PAGE_ICONS } from "./pageIcons";
import styles from "./TopBar.module.css";

interface Props {
  title: string;
  /** Of the project in the title. */
  color: string | undefined;
  page: PageId | null;
  onSearch: () => void;
  onPage: (page: PageId) => void;
}

/** Stands in for the sidebar while the window is narrow. */
export function TopBar({ title, color, page, onSearch, onPage }: Props) {
  const id = useId();
  const menu = useRef<HTMLDivElement>(null);
  return (
    <header className={styles.bar}>
      <p className={styles.title} title={title}>
        {color !== undefined && <span className={styles.dot} style={{ background: color }} />}
        <span id="top-title">{title}</span>
      </p>
      <button type="button" className={styles.tool} aria-label="Search" onClick={onSearch}>
        <MagnifyingGlassIcon size={19} aria-hidden />
      </button>
      <button type="button" className={styles.tool} aria-label="Pages" popoverTarget={id}>
        <ListIcon size={19} aria-hidden />
      </button>
      <div ref={menu} id={id} popover="auto" className={styles.menu}>
        {PAGES.map(({ id: target, title: name }) => {
          const PageIcon = PAGE_ICONS[target];
          return (
            <button
              key={target}
              type="button"
              aria-current={target === page ? "page" : undefined}
              onClick={() => {
                menu.current?.hidePopover();
                onPage(target);
              }}
            >
              <PageIcon size={18} aria-hidden />
              {name}
            </button>
          );
        })}
      </div>
    </header>
  );
}
