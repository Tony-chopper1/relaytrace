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
    badgeEmphasized?: boolean;
  }> = [
    {
      id: "queue",
      key: "1",
      label: "Approval Queue",
      icon: CheckSquare,
      badge: pendingCount,
      badgeEmphasized: true,
    },
    {
      id: "snapshots",
      key: "2",
      label: "Snapshots & Diffs",
      icon: Camera,
      badge: snapshotCount,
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
    <aside className="flex h-full w-72 shrink-0 flex-col border-r border-[#24242b] bg-[#0a0a0d]">
      <div className="bg-carbon-panel flex items-center gap-3 border-b border-[#24242b] px-4 py-4">
        <div className="flex h-9 w-9 items-center justify-center rounded-lg border border-[#363640] bg-[#16161b]">
          <GitBranch className="h-5 w-5 text-zinc-100" />
        </div>
        <div className="min-w-0">
          <div className="text-sm font-semibold tracking-tight text-zinc-100">RelayTrace</div>
          <div className="text-[11px] text-zinc-400">
            Handoff &amp; Lineage Bridge{appInfo ? ` · v${appInfo.version}` : ""}
          </div>
        </div>
      </div>

      <nav aria-label="Primary views" className="border-b border-[#24242b] px-3 py-3">
        <div className="mb-2 px-2 text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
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
                  className={`flex w-full items-center justify-between rounded-md border px-2.5 py-2 text-left text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-zinc-400 ${
                    active
                      ? "border-[#363640] border-l-2 border-l-zinc-100 bg-zinc-900/90 text-zinc-50"
                      : "border-transparent text-zinc-400 hover:border-[#24242b] hover:bg-[#1d1d24] hover:text-zinc-100"
                  }`}
                >
                  <span className="flex items-center gap-2.5 truncate">
                    <Icon className={`h-4 w-4 shrink-0 ${active ? "text-zinc-100" : "text-zinc-500"}`} />
                    <span className="truncate">{item.label}</span>
                  </span>
                  <span className="flex items-center gap-1.5">
                    {typeof item.badge === "number" && item.badge > 0 && (
                      <span
                        className={`rounded-full px-1.5 py-0.5 text-[10px] font-semibold ${
                          item.badgeEmphasized
                            ? "border border-zinc-200 bg-zinc-100 text-zinc-950"
                            : "border border-zinc-700 bg-zinc-900 text-zinc-300"
                        }`}
                      >
                        {item.badge}
                      </span>
                    )}
                    <kbd className="rounded border border-[#24242b] bg-[#050506] px-1 py-0.5 text-[10px] text-zinc-500">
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
          <span className="text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
            Projects ({projects.length})
          </span>
          <button
            type="button"
            onClick={() => setShowRegister((prev) => !prev)}
            className="inline-flex items-center gap-1 rounded-md border border-zinc-700 bg-zinc-900 px-2 py-1 text-[10px] font-medium text-zinc-100 hover:border-zinc-500 hover:bg-zinc-800 focus-visible:outline-2 focus-visible:outline-zinc-400"
          >
            {showRegister ? <X className="h-3 w-3" /> : <Plus className="h-3 w-3" />}
            {showRegister ? "Cancel" : "Register"}
          </button>
        </div>

        {showRegister && (
          <form
            onSubmit={handleSubmit}
            className="mb-3 space-y-2 rounded-lg border border-[#363640] bg-[#16161b] p-2.5"
          >
            <div>
              <label htmlFor="project-root-path" className="mb-1 block text-[10px] text-zinc-300">
                Root Path
              </label>
              <input
                id="project-root-path"
                type="text"
                required
                placeholder="/path/to/repo"
                value={rootPath}
                onChange={(e) => setRootPath(e.target.value)}
                className="w-full rounded border border-[#24242b] bg-[#050506] px-2 py-1.5 font-mono-code text-[11px] text-zinc-100 placeholder-zinc-600 focus:border-zinc-400 focus:outline-none"
              />
            </div>
            <div>
              <label htmlFor="project-display-name" className="mb-1 block text-[10px] text-zinc-300">
                Name (optional)
              </label>
              <input
                id="project-display-name"
                type="text"
                placeholder="Folder name"
                value={projectName}
                onChange={(e) => setProjectName(e.target.value)}
                className="w-full rounded border border-[#24242b] bg-[#050506] px-2 py-1.5 text-[11px] text-zinc-100 placeholder-zinc-600 focus:border-zinc-400 focus:outline-none"
              />
            </div>
            <button
              type="submit"
              disabled={submitting || busy || !rootPath.trim()}
              className="w-full rounded border border-zinc-200 bg-zinc-100 px-2.5 py-1.5 text-[11px] font-semibold text-zinc-950 hover:bg-white disabled:cursor-not-allowed disabled:opacity-50"
            >
              {submitting ? "Registering..." : "Init Shadow Repo"}
            </button>
          </form>
        )}

        <div className="min-h-0 flex-1 space-y-1 overflow-y-auto pr-0.5">
          {projects.length === 0 ? (
            <div className="bg-carbon-panel rounded-lg border border-dashed border-[#363640] p-3 text-xs text-zinc-400">
              No projects registered yet. Click <span className="text-zinc-100">Register</span> or
              run <code className="font-mono-code text-zinc-200">relaytrace init</code>.
            </div>
          ) : (
            projects.map((project) => {
              const selected = project.id === selectedProjectId;
              return (
                <button
                  key={project.id}
                  type="button"
                  onClick={() => onSelectProject(project.id)}
                  className={`flex w-full items-start gap-2 rounded-md border px-2.5 py-2 text-left transition-colors focus-visible:outline-2 focus-visible:outline-zinc-400 ${
                    selected
                      ? "border-[#363640] border-l-2 border-l-zinc-100 bg-zinc-900/90 text-zinc-50"
                      : "border-transparent text-zinc-400 hover:border-[#24242b] hover:bg-[#1d1d24] hover:text-zinc-100"
                  }`}
                >
                  <FolderGit2
                    className={`mt-0.5 h-4 w-4 shrink-0 ${
                      selected ? "text-zinc-100" : "text-zinc-600"
                    }`}
                  />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-xs font-medium">{project.name}</div>
                    <div className="truncate font-mono-code text-[10px] text-zinc-500">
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
        <div className="border-t border-[#24242b] bg-[#0a0a0d] px-4 py-2.5 font-mono-code text-[10px] text-zinc-500">
          <div className="truncate" title={appInfo.home_dir}>
            HOME {appInfo.home_dir}
          </div>
          <div className="truncate text-zinc-600" title={appInfo.db_path}>
            WAL SQLite · Local-first
          </div>
        </div>
      )}
    </aside>
  );
}
