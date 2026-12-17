import { useCallback, useState } from "react";
import type { CodexProcessInfo } from "../types";
import { invokeBackend } from "../lib/platform";
import { tNow } from "../lib/i18n";

interface KillCodexProcessesResult {
  targeted_count: number;
  killed_pids: number[];
  failed_pids: number[];
  reopen_token?: string | null;
}

interface UseForceCloseCodexProcessesOptions {
  processCount: number;
  checkProcesses: () => Promise<CodexProcessInfo | null>;
  showToast: (message: string, isError?: boolean) => void;
  formatError: (err: unknown) => string;
}

export function useForceCloseCodexProcesses({
  processCount,
  checkProcesses,
  showToast,
  formatError,
}: UseForceCloseCodexProcessesOptions) {
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [isForceClosing, setIsForceClosing] = useState(false);

  const closeCodexProcesses = useCallback(async (reopenDesktop = false, forceClose = false) => {
    try {
      setIsForceClosing(true);

      const result = await invokeBackend<KillCodexProcessesResult>(
        "kill_codex_processes",
        { reopenDesktop, forceClose }
      );
      const latestProcessInfo = await checkProcesses();
      const remainingCount = latestProcessInfo?.count ?? processCount;
      const closedCount = Math.max(0, processCount - remainingCount);

      if (!latestProcessInfo) {
        showToast(tNow("Could not verify that Codex closed. Account switching and reopening were skipped."), true);
      } else if (result.targeted_count === 0) {
        showToast(tNow("No running Codex processes found."));
      } else if (remainingCount === 0) {
        const key = forceClose
          ? processCount === 1
            ? "Force closed {count} Codex session."
            : "Force closed {count} Codex sessions."
          : processCount === 1
            ? "Closed {count} Codex session."
            : "Closed {count} Codex sessions.";
        showToast(tNow(key).replace("{count}", String(processCount)));
      } else if (closedCount > 0) {
        const key = forceClose
          ? "Force closed {closed}/{total} Codex sessions. {remaining} still running."
          : "Closed {closed}/{total} Codex sessions. {remaining} still running.";
        showToast(
          tNow(key)
            .replace("{closed}", String(closedCount))
            .replace("{total}", String(processCount))
            .replace("{remaining}", String(remainingCount)),
          true
        );
      } else {
        const key = forceClose
          ? remainingCount === 1
            ? "Could not force close {count} Codex session."
            : "Could not force close {count} Codex sessions."
          : remainingCount === 1
            ? "Could not gracefully close {count} Codex session."
            : "Could not gracefully close {count} Codex sessions.";
        showToast(tNow(key).replace("{count}", String(remainingCount)), true);
      }

      return { processInfo: latestProcessInfo, reopenToken: result.reopen_token ?? null };
    } catch (err) {
      console.error("Failed to close Codex processes:", err);
      showToast(tNow("Close failed: {message}").replace("{message}", formatError(err)), true);
      return null;
    } finally {
      setConfirmOpen(false);
      setIsForceClosing(false);
    }
  }, [checkProcesses, formatError, processCount, showToast]);

  return {
    forceCloseConfirmOpen: confirmOpen,
    setForceCloseConfirmOpen: setConfirmOpen,
    isForceClosingCodex: isForceClosing,
    closeCodexProcesses,
  };
}
