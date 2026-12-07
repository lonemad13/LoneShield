import type { Snapshot } from "./api";

export interface PageProps {
  snap: Snapshot;
  reload: () => Promise<void>;
  toast: (message: string, tone?: "ok" | "err") => void;
}
