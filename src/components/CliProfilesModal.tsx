import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  CliBridgeStatus,
  CliProfile,
  CliUsageBucket,
  CliUsageWindow,
} from "../types";
import { invokeBackend, isTauriRuntime } from "../lib/platform";

interface CliProfilesModalProps {
  onClose: () => void;
  /** Called after a CLI switch rewrites ~/.codex/auth.json. */
  onAuthChanged?: () => void;
}

const USAGE_TIMEOUT_SECS = 25;

function sourceLabel(source: string): string {
  switch (source) {
    case "env":
      return "env override";
    case "path":
      return "PATH";
    case "bundled":
      return "bundled";
    default:
      return source;
  }
}

function formatReset(resetsAt: number | null): string {
  if (resetsAt === null || !Number.isFinite(resetsAt)) return "未知";
  try {
    return new Date(resetsAt * 1000).toLocaleString(undefined, {
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
    });
  } catch {
    return "未知";
  }
}

function windowLabel(window: CliUsageWindow): string {
  if (window.window_minutes === 300) return "5 小时";
  if (window.window_minutes === 10080) return "7 天";
  if (window.window_minutes !== null) return `${window.window_minutes} 分钟`;
  return window.kind === "primary" ? "主窗口" : "第二窗口";
}

function remainingTone(remaining: number | null): string {
  if (remaining === null) return "bg-gray-300 dark:bg-gray-600";
  if (remaining >= 50) return "bg-emerald-500";
  if (remaining >= 20) return "bg-amber-500";
  return "bg-red-500";
}

function formatPercent(value: number | null): string {
  if (value === null || !Number.isFinite(value)) return "未知";
  return `${Math.round(value * 10) / 10}%`;
}

async function pickExportPath(defaultName: string): Promise<string | null> {
  if (isTauriRuntime()) {
    const { save } = await import("@tauri-apps/plugin-dialog");
    const selected = await save({
      title: "Export codex-account profiles",
      defaultPath: defaultName,
      filters: [{ name: "Codex Account Export", extensions: ["json"] }],
    });
    return typeof selected === "string" ? selected : null;
  }
  return window.prompt("导出文件路径（必须在 CODEX_HOME 之外）", defaultName);
}

async function pickImportPath(): Promise<string | null> {
  if (isTauriRuntime()) {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      multiple: false,
      title: "Import codex-account profiles",
      filters: [{ name: "Codex Account Export", extensions: ["json"] }],
    });
    return typeof selected === "string" ? selected : null;
  }
  return window.prompt("要导入的文件路径");
}

function errorMessage(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === "string") return err;
  return String(err);
}

export function CliProfilesModal({ onClose, onAuthChanged }: CliProfilesModalProps) {
  const [status, setStatus] = useState<CliBridgeStatus | null>(null);
  const [profiles, setProfiles] = useState<CliProfile[]>([]);
  const [loading, setLoading] = useState(true);
  const [usageLoading, setUsageLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [newName, setNewName] = useState("");
  const [saveReplace, setSaveReplace] = useState(false);
  const [deleteConfirm, setDeleteConfirm] = useState<string | null>(null);
  const [showImport, setShowImport] = useState(false);
  const [importPath, setImportPath] = useState("");
  const [importName, setImportName] = useState("");
  const [importReplace, setImportReplace] = useState(false);
  const [showExport, setShowExport] = useState(false);
  const [exportReplace, setExportReplace] = useState(false);
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const loadLocal = useCallback(async () => {
    const list = await invokeBackend<CliProfile[]>("cli_profiles_list", {
      withUsage: false,
    });
    if (mountedRef.current) setProfiles(list);
  }, []);

  const loadUsage = useCallback(async () => {
    setUsageLoading(true);
    try {
      const list = await invokeBackend<CliProfile[]>("cli_profiles_list", {
        withUsage: true,
        timeoutSecs: USAGE_TIMEOUT_SECS,
      });
      if (mountedRef.current) setProfiles(list);
    } finally {
      if (mountedRef.current) setUsageLoading(false);
    }
  }, []);

  useEffect(() => {
    let active = true;
    void (async () => {
      try {
        setLoading(true);
        const bridge = await invokeBackend<CliBridgeStatus>("cli_profiles_status");
        if (!active) return;
        setStatus(bridge);
        if (!bridge.available) {
          setError(bridge.error ?? "codex-account CLI 不可用。");
          return;
        }
        await loadLocal();
        if (!active) return;
        // Quota queries can take a few seconds per profile; fetch them in the background.
        loadUsage().catch((err) => {
          if (active) setError(errorMessage(err));
        });
      } catch (err) {
        if (active) setError(errorMessage(err));
      } finally {
        if (active) setLoading(false);
      }
    })();
    return () => {
      active = false;
    };
  }, [loadLocal, loadUsage]);

  const runAction = useCallback(
    async (key: string, action: () => Promise<void>) => {
      setBusy(key);
      setError(null);
      setNotice(null);
      try {
        await action();
      } catch (err) {
        setError(errorMessage(err));
      } finally {
        if (mountedRef.current) setBusy(null);
      }
    },
    []
  );

  const handleSave = () => {
    const name = newName.trim();
    if (!name) {
      setError("请填写账号名称。");
      return;
    }
    void runAction("save", async () => {
      const message = await invokeBackend<string>("cli_profiles_save", {
        name,
        replace: saveReplace,
      });
      setNotice(message || `已保存 ${name}`);
      setNewName("");
      setSaveReplace(false);
      await loadLocal();
      loadUsage().catch((err) => setError(errorMessage(err)));
    });
  };

  const handleUse = (name: string) => {
    void runAction(`use:${name}`, async () => {
      const message = await invokeBackend<string>("cli_profiles_use", { name });
      setNotice(message || `已切换到 ${name}`);
      setDeleteConfirm(null);
      await loadLocal();
      // The CLI replaced ~/.codex/auth.json; let the main window refresh its own accounts.
      onAuthChanged?.();
      loadUsage().catch((err) => setError(errorMessage(err)));
    });
  };

  const handleRemove = (name: string) => {
    if (deleteConfirm !== name) {
      setDeleteConfirm(name);
      return;
    }
    void runAction(`remove:${name}`, async () => {
      const message = await invokeBackend<string>("cli_profiles_remove", { name });
      setNotice(message || `已删除本地存档 ${name}`);
      setDeleteConfirm(null);
      await loadLocal();
      loadUsage().catch((err) => setError(errorMessage(err)));
    });
  };

  const handleExport = (all: boolean, name?: string) => {
    const key = all ? "export:all" : `export:${name ?? "current"}`;
    void runAction(key, async () => {
      const target = await pickExportPath(
        all ? "accounts.codex-accounts.json" : `${name ?? "current"}.codex-account.json`
      );
      if (!target) return;
      const message = await invokeBackend<string>("cli_profiles_export", {
        name: all ? null : (name ?? null),
        all,
        path: target,
        replace: exportReplace,
      });
      setNotice(message || "导出完成");
      setExportReplace(false);
      setShowExport(false);
    });
  };

  const handleImport = () => {
    void runAction("import", async () => {
      let source = importPath.trim();
      if (!source) {
        const picked = await pickImportPath();
        if (!picked) return;
        source = picked;
        setImportPath(picked);
      }
      const message = await invokeBackend<string>("cli_profiles_import", {
        path: source,
        name: importName.trim() || null,
        replace: importReplace,
      });
      setNotice(message || "导入完成");
      setImportPath("");
      setImportName("");
      setImportReplace(false);
      await loadLocal();
      loadUsage().catch((err) => setError(errorMessage(err)));
    });
  };

  const activeCount = useMemo(
    () => profiles.filter((profile) => profile.active).length,
    [profiles]
  );

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="cli-profiles-title"
        className="mx-4 flex max-h-[88vh] w-full max-w-3xl flex-col rounded-2xl border border-gray-200 bg-white shadow-xl dark:border-gray-700 dark:bg-gray-900"
      >
        <div className="flex items-start justify-between gap-3 border-b border-gray-100 p-5 dark:border-gray-800">
          <div className="min-w-0">
            <h2
              id="cli-profiles-title"
              className="text-lg font-semibold text-gray-900 dark:text-gray-100"
            >
              CLI Profiles
            </h2>
            <p className="mt-0.5 text-xs text-gray-500 dark:text-gray-400">
              codex-account-switcher 存档桥接：保存、切换、查额度、导入导出
            </p>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg bg-gray-100 px-3 py-1.5 text-sm font-medium text-gray-700 transition-colors hover:bg-gray-200 disabled:opacity-50 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
          >
            Close
          </button>
        </div>

        <div className="flex-1 space-y-4 overflow-y-auto p-5">
          {/* Bridge status */}
          {status && (
            <div className="rounded-xl border border-gray-200 bg-gray-50 p-3 text-xs text-gray-600 dark:border-gray-800 dark:bg-gray-950/40 dark:text-gray-300">
              {status.available ? (
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                  <span className="inline-flex items-center gap-1.5 font-medium text-emerald-700 dark:text-emerald-300">
                    <span className="inline-block h-1.5 w-1.5 rounded-full bg-emerald-500" />
                    codex-account {status.version ?? ""}
                  </span>
                  <span className="rounded bg-gray-200 px-1.5 py-0.5 dark:bg-gray-800">
                    {sourceLabel(status.source)}
                  </span>
                  <span className="truncate" title={status.cli_path ?? undefined}>
                    {status.cli_path}
                  </span>
                  <span className="truncate" title={status.codex_home}>
                    CODEX_HOME: {status.codex_home || "未知"}
                  </span>
                </div>
              ) : (
                <span className="text-red-600 dark:text-red-300">
                  CLI 不可用
                </span>
              )}
            </div>
          )}

          {status && !status.store_ok && (
            <div className="rounded-xl border border-amber-200 bg-amber-50 p-3 text-xs text-amber-800 dark:border-amber-800 dark:bg-amber-900/20 dark:text-amber-200">
              当前 <code>cli_auth_credentials_store = "{status.store_mode}"</code>，codex-account 只支持
              <code> file</code> 存储。请在 <code>{status.codex_home}/config.toml</code> 中设置{" "}
              <code>cli_auth_credentials_store = "file"</code> 后重新登录。
            </div>
          )}

          {error && (
            <div
              role="alert"
              className="rounded-xl border border-red-200 bg-red-50 p-3 text-xs text-red-700 dark:border-red-900 dark:bg-red-950/30 dark:text-red-300"
            >
              {error}
            </div>
          )}
          {notice && (
            <div className="rounded-xl border border-emerald-200 bg-emerald-50 p-3 text-xs text-emerald-700 dark:border-emerald-900 dark:bg-emerald-950/30 dark:text-emerald-300">
              {notice}
            </div>
          )}

          {status?.available && (
            <>
              {/* Save current login */}
              <div className="rounded-xl border border-gray-200 p-3 dark:border-gray-800">
                <div className="text-xs font-medium text-gray-700 dark:text-gray-200">
                  保存当前 Codex 登录为存档
                </div>
                <div className="mt-2 flex flex-wrap items-center gap-2">
                  <input
                    value={newName}
                    onChange={(event) => setNewName(event.target.value)}
                    placeholder="存档名称，如 work"
                    spellCheck={false}
                    className="h-9 min-w-0 flex-1 rounded-lg border border-gray-200 bg-white px-3 text-sm text-gray-900 outline-none focus:border-gray-400 dark:border-gray-700 dark:bg-gray-950 dark:text-gray-100"
                  />
                  <label className="inline-flex items-center gap-1.5 text-xs text-gray-600 dark:text-gray-300">
                    <input
                      type="checkbox"
                      checked={saveReplace}
                      onChange={(event) => setSaveReplace(event.target.checked)}
                    />
                    Replace
                  </label>
                  <button
                    onClick={handleSave}
                    disabled={busy !== null || !newName.trim()}
                    className="h-9 rounded-lg bg-gray-900 px-3 text-sm font-medium text-white transition-colors hover:bg-gray-800 disabled:opacity-50 dark:bg-black dark:hover:bg-neutral-900"
                  >
                    {busy === "save" ? "Saving..." : "Save Current Login"}
                  </button>
                </div>
              </div>

              {/* Toolbar */}
              <div className="flex flex-wrap items-center gap-2">
                <button
                  onClick={() => {
                    setError(null);
                    loadUsage().catch((err) => setError(errorMessage(err)));
                  }}
                  disabled={busy !== null || usageLoading}
                  className="h-9 rounded-lg bg-gray-100 px-3 text-sm font-medium text-gray-700 transition-colors hover:bg-gray-200 disabled:opacity-50 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
                >
                  {usageLoading ? "查询额度中..." : "Refresh Quota"}
                </button>
                <button
                  onClick={() => setShowExport((prev) => !prev)}
                  disabled={busy !== null}
                  className="h-9 rounded-lg bg-gray-100 px-3 text-sm font-medium text-gray-700 transition-colors hover:bg-gray-200 disabled:opacity-50 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
                >
                  Export ▾
                </button>
                <button
                  onClick={() => setShowImport((prev) => !prev)}
                  disabled={busy !== null}
                  className="h-9 rounded-lg bg-gray-100 px-3 text-sm font-medium text-gray-700 transition-colors hover:bg-gray-200 disabled:opacity-50 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
                >
                  Import ▾
                </button>
                <span className="ml-auto text-xs text-gray-500 dark:text-gray-400">
                  {profiles.length} 个存档{activeCount > 0 ? " · 1 个当前生效" : ""}
                </span>
              </div>

              {showExport && (
                <div className="rounded-xl border border-gray-200 p-3 text-xs dark:border-gray-800">
                  <div className="mb-2 font-medium text-gray-700 dark:text-gray-200">
                    导出为明文 JSON（保存到 CODEX_HOME 之外）
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <button
                      onClick={() => handleExport(true)}
                      disabled={busy !== null}
                      className="h-8 rounded-lg bg-gray-900 px-3 font-medium text-white hover:bg-gray-800 disabled:opacity-50 dark:bg-black"
                    >
                      {busy === "export:all" ? "Exporting..." : "All Profiles"}
                    </button>
                    <button
                      onClick={() => handleExport(false)}
                      disabled={busy !== null}
                      className="h-8 rounded-lg bg-gray-100 px-3 font-medium text-gray-700 hover:bg-gray-200 disabled:opacity-50 dark:bg-gray-800 dark:text-gray-200"
                    >
                      {busy === "export:current" ? "Exporting..." : "Current Login"}
                    </button>
                    {profiles.map((profile) => (
                      <button
                        key={profile.name}
                        onClick={() => handleExport(false, profile.name)}
                        disabled={busy !== null}
                        className="h-8 rounded-lg bg-gray-100 px-3 font-medium text-gray-700 hover:bg-gray-200 disabled:opacity-50 dark:bg-gray-800 dark:text-gray-200"
                      >
                        {busy === `export:${profile.name}` ? "..." : profile.name}
                      </button>
                    ))}
                    <label className="inline-flex items-center gap-1.5 text-gray-600 dark:text-gray-300">
                      <input
                        type="checkbox"
                        checked={exportReplace}
                        onChange={(event) => setExportReplace(event.target.checked)}
                      />
                      允许覆盖已有文件
                    </label>
                  </div>
                </div>
              )}

              {showImport && (
                <div className="space-y-2 rounded-xl border border-gray-200 p-3 text-xs dark:border-gray-800">
                  <div className="font-medium text-gray-700 dark:text-gray-200">
                    导入存档（不改变当前登录）
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <input
                      value={importPath}
                      onChange={(event) => setImportPath(event.target.value)}
                      placeholder="导出文件或 auth.json 的路径（留空则弹窗选择）"
                      spellCheck={false}
                      className="h-9 min-w-0 flex-1 rounded-lg border border-gray-200 bg-white px-3 text-sm text-gray-900 outline-none focus:border-gray-400 dark:border-gray-700 dark:bg-gray-950 dark:text-gray-100"
                    />
                    <input
                      value={importName}
                      onChange={(event) => setImportName(event.target.value)}
                      placeholder="改名（可选）"
                      spellCheck={false}
                      className="h-9 w-36 rounded-lg border border-gray-200 bg-white px-3 text-sm text-gray-900 outline-none focus:border-gray-400 dark:border-gray-700 dark:bg-gray-950 dark:text-gray-100"
                    />
                    <label className="inline-flex items-center gap-1.5 text-gray-600 dark:text-gray-300">
                      <input
                        type="checkbox"
                        checked={importReplace}
                        onChange={(event) => setImportReplace(event.target.checked)}
                      />
                      允许替换同名存档
                    </label>
                    <button
                      onClick={handleImport}
                      disabled={busy !== null}
                      className="h-9 rounded-lg bg-gray-900 px-3 text-sm font-medium text-white hover:bg-gray-800 disabled:opacity-50 dark:bg-black"
                    >
                      {busy === "import" ? "Importing..." : "Import"}
                    </button>
                  </div>
                </div>
              )}

              {/* Profile list */}
              {loading && profiles.length === 0 ? (
                <p className="py-6 text-center text-sm text-gray-500 dark:text-gray-400">
                  Loading profiles...
                </p>
              ) : profiles.length === 0 ? (
                <p className="py-6 text-center text-sm text-gray-500 dark:text-gray-400">
                  还没有 codex-account 存档。先登录 Codex，再在上方保存为存档；或使用 Import 导入。
                </p>
              ) : (
                <div className="space-y-3">
                  {profiles.map((profile) => (
                    <div
                      key={profile.name}
                      className={`rounded-xl border p-4 ${
                        profile.active
                          ? "border-emerald-300 bg-emerald-50/40 dark:border-emerald-800 dark:bg-emerald-950/20"
                          : "border-gray-200 dark:border-gray-800"
                      }`}
                    >
                      <div className="flex items-start justify-between gap-3">
                        <div className="min-w-0">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="truncate text-sm font-semibold text-gray-900 dark:text-gray-100">
                              {profile.name}
                            </span>
                            {profile.active && (
                              <span className="rounded-md bg-emerald-100 px-1.5 py-0.5 text-[11px] font-medium text-emerald-700 dark:bg-emerald-900/40 dark:text-emerald-300">
                                当前
                              </span>
                            )}
                            <span className="rounded-md bg-gray-100 px-1.5 py-0.5 text-[11px] text-gray-600 dark:bg-gray-800 dark:text-gray-300">
                              {profile.type}
                            </span>
                            <span className="rounded-md bg-gray-100 px-1.5 py-0.5 text-[11px] text-gray-600 dark:bg-gray-800 dark:text-gray-300">
                              {profile.plan}
                            </span>
                          </div>
                          <div className="mt-0.5 truncate text-xs text-gray-500 dark:text-gray-400">
                            {profile.email}
                          </div>
                        </div>
                        <div className="flex shrink-0 items-center gap-2">
                          <button
                            onClick={() => handleUse(profile.name)}
                            disabled={busy !== null || profile.active}
                            className="h-8 rounded-lg bg-gray-900 px-3 text-xs font-medium text-white transition-colors hover:bg-gray-800 disabled:opacity-50 dark:bg-black dark:hover:bg-neutral-900"
                          >
                            {busy === `use:${profile.name}`
                              ? "Switching..."
                              : profile.active
                                ? "In Use"
                                : "Use"}
                          </button>
                          <button
                            onClick={() => handleRemove(profile.name)}
                            disabled={busy !== null}
                            className={`h-8 rounded-lg px-3 text-xs font-medium transition-colors disabled:opacity-50 ${
                              deleteConfirm === profile.name
                                ? "bg-red-600 text-white hover:bg-red-700"
                                : "bg-gray-100 text-gray-700 hover:bg-gray-200 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
                            }`}
                          >
                            {busy === `remove:${profile.name}`
                              ? "Removing..."
                              : deleteConfirm === profile.name
                                ? "Confirm delete"
                                : "Delete"}
                          </button>
                        </div>
                      </div>

                      <ProfileUsage profile={profile} usageLoading={usageLoading} />
                    </div>
                  ))}
                </div>
              )}
            </>
          )}

          {status && !status.available && (
            <div className="rounded-xl border border-gray-200 bg-gray-50 p-4 text-xs leading-relaxed text-gray-600 dark:border-gray-800 dark:bg-gray-950/40 dark:text-gray-300">
              <p className="font-medium text-gray-800 dark:text-gray-100">如何启用 CLI 桥接</p>
              <ol className="mt-1 list-decimal space-y-1 pl-4">
                <li>
                  安装 Python 3.11+（应用会内置运行 codex-account-switcher 0.3.0 脚本，无需单独安装 CLI）。
                </li>
                <li>
                  或者执行{" "}
                  <code className="rounded bg-gray-200 px-1 py-0.5 dark:bg-gray-800">
                    pipx install 'git+https://github.com/shx2005/codex-account-switcher.git@v0.3.0'
                  </code>
                  ，让 <code>codex-account</code> 出现在 PATH 中。
                </li>
                <li>
                  也可以用环境变量{" "}
                  <code className="rounded bg-gray-200 px-1 py-0.5 dark:bg-gray-800">
                    CODEX_LOCKER_ACCOUNT_CLI
                  </code>{" "}
                  指向自定义的 codex-account 可执行文件。
                </li>
              </ol>
            </div>
          )}
        </div>

        <div className="border-t border-gray-100 px-5 py-3 text-[11px] leading-relaxed text-gray-500 dark:border-gray-800 dark:text-gray-400">
          切换前请先退出 Codex CLI 和 Codex/ChatGPT 桌面端（运行中会被拒绝）。导出文件是明文登录凭据，只传到自己的可信设备，导入后删除。
        </div>
      </div>
    </div>
  );
}

function ProfileUsage({
  profile,
  usageLoading,
}: {
  profile: CliProfile;
  usageLoading: boolean;
}) {
  const usage = profile.usage;
  if (!usage) {
    return (
      <div className="mt-3 text-xs text-gray-400 dark:text-gray-500">
        {usageLoading ? "查询额度中..." : "额度未查询，点击 Refresh Quota 获取"}
      </div>
    );
  }
  if (usage.error) {
    return (
      <div className="mt-3 text-xs text-amber-700 dark:text-amber-300">
        额度：{usage.error}
      </div>
    );
  }
  const buckets = usage.buckets ?? [];
  if (buckets.length === 0) {
    return (
      <div className="mt-3 text-xs text-gray-500 dark:text-gray-400">
        额度：服务未返回可用窗口
      </div>
    );
  }
  return (
    <div className="mt-3 space-y-2">
      {buckets.map((bucket) => (
        <BucketUsage key={bucket.id} bucket={bucket} />
      ))}
    </div>
  );
}

function BucketUsage({ bucket }: { bucket: CliUsageBucket }) {
  const credits = bucket.credits;
  const creditLabel =
    credits && (credits.unlimited === true || credits.balance !== null)
      ? credits.unlimited === true
        ? "不限量"
        : String(credits.balance ?? "未知")
      : null;

  return (
    <div>
      <div className="mb-1 flex flex-wrap items-center gap-2 text-[11px] text-gray-500 dark:text-gray-400">
        <span>
          {bucket.id} · 套餐 {bucket.plan}
        </span>
        {creditLabel !== null && <span>Credits：{creditLabel}</span>}
      </div>
      <div className="space-y-1.5">
        {bucket.windows.map((window) => {
          const label = windowLabel(window);
          const remaining = window.remaining_percent;
          const empty =
            window.used_percent === null &&
            window.window_minutes === null &&
            window.resets_at === null;
          if (empty) {
            return (
              <div
                key={window.kind}
                className="text-xs text-gray-400 dark:text-gray-500"
              >
                {label}：服务未提供
              </div>
            );
          }
          return (
            <div key={window.kind} className="flex items-center gap-2 text-xs">
              <span className="w-12 shrink-0 text-gray-600 dark:text-gray-300">
                {label}
              </span>
              <div className="h-1.5 min-w-0 flex-1 overflow-hidden rounded-full bg-gray-100 dark:bg-gray-800">
                <div
                  className={`h-full rounded-full transition-all ${remainingTone(remaining)}`}
                  style={{ width: `${Math.max(0, Math.min(100, remaining ?? 0))}%` }}
                />
              </div>
              <span className="w-20 shrink-0 text-right tabular-nums text-gray-700 dark:text-gray-200">
                剩余 {formatPercent(remaining)}
              </span>
              <span className="w-28 shrink-0 text-right text-gray-500 dark:text-gray-400">
                重置 {formatReset(window.resets_at)}
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
