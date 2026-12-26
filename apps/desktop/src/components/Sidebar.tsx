import { useState, type FormEvent } from "react";
import {
  Camera,
  CheckSquare,
  FolderGit2,
  GitBranch,
  Globe,
  Plus,
  X,
} from "lucide-react";
import type { AppInfo, Project } from "../lib/types";

export type NavTab = "queue" | "snapshots" | "graph" | "export";

interface SidebarProps {
  projects: Project[];
  selectedProjectId: string | null;
  onSelectProject: (projectId: string) => void;
  onRegisterProject: (rootPath: string, name?: string) => Promise<void>;
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  pendingCount: number;
  snapshotCount: number;
  appInfo: AppInfo | null;
  busy: boolean;
}

export function Sidebar({
  projects,
  selectedProjectId,
  onSelectProject,
  onRegisterProject,
  activeTab,
  onSelectTab,
  pendingCount,
  snapshotCount,
  appInfo,
  busy,
}: SidebarProps) {
  const [showRegister, setShowRegister] = useState(false);
  const [rootPath, setRootPath] = useState("");
  const [projectName, setProjectName] = useState("");
  const [submitting, setSubmitting] = useState(false);

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (!rootPath.trim() || submitting) return;
    setSubmitting(true);
    try {
      await onRegisterProject(rootPath.trim(), projectName.trim() || undefined);
      setRootPath("");
      setProjectName("");
      setShowRegister(false);
    } finally {
      setSubmitting(false);
    }
  };

  const navItems: Array<{
    id: NavTab;
    key: string;
    label: string;
    icon: typeof CheckSquare;
    badge?: number;
    badgeTone?: "pink" | "blue";
  }> = [
    {
      id: "queue",
      key: "1",
      label: "Approval Queue",
      icon: CheckSquare,
      badge: pendingCount,
      badgeTone: "pink",
    },
    {
      id: "snapshots",
      key: "2",
      label: "Snapshots & Diffs",
      icon: Camera,
      badge: snapshotCount,
      badgeTone: "blue",
    },
    {
      id: "graph",
      key: "3",
      label: "Lineage Graph",
      icon: GitBranch,
    },
    {
      id: "export",
      key: "4",
      label: "Web Handoff & Export",
      icon: Globe,
    },
  ];

  return (
    <aside className="flex h-full w-72 shrink-0 flex-col border-r border-[#26314d] bg-[#101524]">
      <div className="flex items-center gap-3 border-b border-[#26314d] px-4 py-4">
        <div className="flex h-9 w-9 items-center justify-center rounded-lg border border-violet-500/40 bg-gradient-to-br from-blue-600/30 via-violet-600/30 to-pink-600/30">
          <GitBranch className="h-5 w-5 text-blue-300" />
        </div>
        <div className="min-w-0">
          <div className="text-sm font-semibold tracking-tight text-slate-100">RelayTrace</div>
          <div className="text-[11px] text-slate-400">
            Handoff &amp; Lineage Bridge{appInfo ? ` · v${appInfo.version}` : ""}
          </div>
        </div>
      </div>

      <nav aria-label="Primary views" className="border-b border-[#26314d] px-3 py-3">
        <div className="mb-2 px-2 text-[10px] font-semibold tracking-wider text-slate-400 uppercase">
          Workspace
        </div>
        <ul className="space-y-1">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = activeTab === item.id;
            return (
              <li key={item.id}>
                <button
                  type="button"
                  aria-current={active ? "page" : undefined}
                  onClick={() => onSelectTab(item.id)}
                  className={`flex w-full items-center justify-between rounded-lg border px-2.5 py-2 text-left text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-blue-500 ${
                    active
                      ? "border-blue-500/50 bg-blue-500/15 text-blue-100"
                      : "border-transparent text-slate-300 hover:border-[#26314d] hover:bg-[#171e31]"
                  }`}
                >
                  <span className="flex items-center gap-2.5 truncate">
                    <Icon className={`h-4 w-4 shrink-0 ${active ? "text-blue-400" : "text-slate-400"}`} />
                    <span className="truncate">{item.label}</span>
                  </span>
                  <span className="flex items-center gap-1.5">
                    {typeof item.badge === "number" && item.badge > 0 && (
                      <span
                        className={`rounded-full px-1.5 py-0.5 text-[10px] font-semibold ${
                          item.badgeTone === "pink"
                            ? "border border-pink-500/40 bg-pink-500/20 text-pink-200"
                            : "border border-blue-500/40 bg-blue-500/20 text-blue-200"
                        }`}
                      >
                        {item.badge}
                      </span>
                    )}
                    <kbd className="rounded border border-[#26314d] bg-[#080b14] px-1 py-0.5 text-[10px] text-slate-400">
                      {item.key}
                    </kbd>
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      </nav>

      <div className="flex min-h-0 flex-1 flex-col px-3 py-3">
        <div className="mb-2 flex items-center justify-between px-2">
          <span className="text-[10px] font-semibold tracking-wider text-slate-400 uppercase">
            Projects ({projects.length})
          </span>
          <button
            type="button"
            onClick={() => setShowRegister((prev) => !prev)}
            className="inline-flex items-center gap-1 rounded-md border border-[#26314d] bg-[#171e31] px-2 py-1 text-[10px] font-medium text-blue-300 hover:border-blue-500/50 hover:text-blue-200 focus-visible:outline-2 focus-visible:outline-blue-500"
          >
            {showRegister ? <X className="h-3 w-3" /> : <Plus className="h-3 w-3" />}
            {showRegister ? "Cancel" : "Register"}
          </button>
        </div>

        {showRegister && (
          <form
            onSubmit={handleSubmit}
            className="mb-3 space-y-2 rounded-lg border border-[#26314d] bg-[#171e31] p-2.5"
          >
            <div>
              <label htmlFor="project-root-path" className="mb-1 block text-[10px] text-slate-300">
                Root Path
              </label>
              <input
                id="project-root-path"
                type="text"
                required
                placeholder="/path/to/repo"
                value={rootPath}
                onChange={(e) => setRootPath(e.target.value)}
                className="w-full rounded border border-[#26314d] bg-[#080b14] px-2 py-1.5 font-mono-code text-[11px] text-slate-100 placeholder-slate-500 focus:border-blue-500 focus:outline-none"
              />
            </div>
            <div>
              <label htmlFor="project-display-name" className="mb-1 block text-[10px] text-slate-300">
                Name (optional)
              </label>
              <input
                id="project-display-name"
                type="text"
                placeholder="Folder name"
                value={projectName}
                onChange={(e) => setProjectName(e.target.value)}
                className="w-full rounded border border-[#26314d] bg-[#080b14] px-2 py-1.5 text-[11px] text-slate-100 placeholder-slate-500 focus:border-blue-500 focus:outline-none"
              />
            </div>
            <button
              type="submit"
              disabled={submitting || busy || !rootPath.trim()}
              className="w-full rounded border border-violet-500/50 bg-violet-600/25 px-2.5 py-1.5 text-[11px] font-medium text-violet-100 hover:bg-violet-600/35 disabled:cursor-not-allowed disabled:opacity-50"
            >
              {submitting ? "Registering..." : "Init Shadow Repo"}
            </button>
          </form>
        )}

        <div className="min-h-0 flex-1 space-y-1 overflow-y-auto pr-0.5">
          {projects.length === 0 ? (
            <div className="rounded-lg border border-dashed border-[#26314d] bg-[#0c1120] p-3 text-xs text-slate-400">
              No projects registered yet. Click <span className="text-blue-300">Register</span> or
              run <code className="font-mono-code text-violet-300">relaytrace init</code>.
            </div>
          ) : (
            projects.map((project) => {
              const selected = project.id === selectedProjectId;
              return (
                <button
                  key={project.id}
                  type="button"
                  onClick={() => onSelectProject(project.id)}
                  className={`flex w-full items-start gap-2 rounded-lg border px-2.5 py-2 text-left transition-colors focus-visible:outline-2 focus-visible:outline-blue-500 ${
                    selected
                      ? "border-violet-500/50 bg-violet-500/15 text-slate-100"
                      : "border-transparent text-slate-300 hover:border-[#26314d] hover:bg-[#171e31]"
                  }`}
                >
                  <FolderGit2
                    className={`mt-0.5 h-4 w-4 shrink-0 ${
                      selected ? "text-violet-300" : "text-slate-500"
                    }`}
                  />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-xs font-medium">{project.name}</div>
                    <div className="truncate font-mono-code text-[10px] text-slate-400">
                      {project.root_path}
                    </div>
                  </div>
                </button>
              );
            })
          )}
        </div>
      </div>

      {appInfo && (
        <div className="border-t border-[#26314d] px-4 py-2.5 font-mono-code text-[10px] text-slate-400">
          <div className="truncate" title={appInfo.home_dir}>
            HOME {appInfo.home_dir}
          </div>
          <div className="truncate text-slate-500" title={appInfo.db_path}>
            WAL SQLite · Local-first
          </div>
        </div>
      )}
    </aside>
  );
}
