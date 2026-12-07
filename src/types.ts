import type { Snapshot } from "./api";
import type { T } from "./i18n";

export interface PageProps {
  snap: Snapshot;
  reload: () => Promise<void>;
  toast: (message: string, tone?: "ok" | "err") => void;
  t: T;
}
