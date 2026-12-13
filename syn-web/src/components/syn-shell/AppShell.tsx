import { Outlet, useLocation } from "react-router-dom";
import { cn } from "@/lib/utils";
import { Sidebar } from "@/components/layout/Sidebar";
import { Topbar } from "@/components/layout/Topbar";

/** syn 专用外壳：控制面板需要无底部留白的满高画布，其它页面保留阅读列。 */
export function AppShell() {
  const { pathname } = useLocation();
  const fullBleed = pathname.replace(/\/+$/, "") === "/topology";

  return (
    <div className="flex h-full min-h-0 bg-canvas">
      <Sidebar />
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <Topbar />
        <main
          className={cn(
            "w-full flex-1 px-4 pt-5 lg:px-8",
            fullBleed
              ? "flex min-h-0 flex-col overflow-hidden pb-0"
              : "mx-auto flex max-w-[1680px] min-h-0 flex-col overflow-y-auto pb-12",
          )}
        >
          <Outlet />
        </main>
      </div>
    </div>
  );
}
