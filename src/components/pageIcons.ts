import type { Icon } from "@phosphor-icons/react";
import { ChartBarIcon } from "@phosphor-icons/react/dist/csr/ChartBar";
import { FlagIcon } from "@phosphor-icons/react/dist/csr/Flag";
import { FolderIcon } from "@phosphor-icons/react/dist/csr/Folder";
import { GearSixIcon } from "@phosphor-icons/react/dist/csr/GearSix";
import { GitBranchIcon } from "@phosphor-icons/react/dist/csr/GitBranch";
import { HouseIcon } from "@phosphor-icons/react/dist/csr/House";
import { TrayIcon } from "@phosphor-icons/react/dist/csr/Tray";
import type { PageId } from "../pages";

export const PAGE_ICONS: Record<PageId, Icon> = {
  home: HouseIcon,
  projects: FolderIcon,
  git: GitBranchIcon,
  inbox: TrayIcon,
  goals: FlagIcon,
  week: ChartBarIcon,
  settings: GearSixIcon,
};
