import { GitBranch, Globe } from "lucide-react";

interface PlaceholderViewProps {
  kind: "graph" | "export";
}

export function PlaceholderView({ kind }: PlaceholderViewProps) {
  const isGraph = kind === "graph";
  const Icon = isGraph ? GitBranch : Globe;
  const title = isGraph
    ? "Interactive Mermaid Lineage Graph"
    : "Zero-API Web Packet & Trajectories Export";
  const description = isGraph
    ? "Interactive Mermaid Lineage Graph — wiring in Prompt #9."
    : "Zero-API Web Packet & Trajectories Export — wiring in Prompt #9.";

  return (
    <div className="flex h-full items-center justify-center p-8">
      <div className="max-w-lg rounded-xl border border-[#26314d] bg-[#101524] p-8 text-center">
        <div
          className={`mx-auto mb-3 flex h-12 w-12 items-center justify-center rounded-xl border ${
            isGraph
              ? "border-violet-500/40 bg-violet-500/15 text-violet-300"
              : "border-pink-500/40 bg-pink-500/15 text-pink-300"
          }`}
        >
          <Icon className="h-6 w-6" />
        </div>
        <h2 className="text-base font-semibold text-slate-100">{title}</h2>
        <p className="mt-2 text-xs text-slate-400">{description}</p>
      </div>
    </div>
  );
}
