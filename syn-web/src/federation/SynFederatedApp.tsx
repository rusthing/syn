import { useEffect } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, useLocation, useNavigate } from "react-router-dom";
import { AppRoutes, DataModeBridge } from "@/App";
import "@/app-navigation";
import { AuthProvider, useAuth } from "@/auth/AuthContext";
import { useScopedAppMenus } from "@/components/layout/use-shell-apps";
import { ToastProvider } from "@/components/ui/Toast";
import { ConfirmProvider, ToastProvider as KitToastProvider } from "@/components/ui/overlay";
import { markFederated } from "@/lib/shell";
import { titleOfPath } from "./title";
import "@/styles.css";
import "./federation.css";

markFederated();

export interface SynFederatedProps {
  theme?: "light" | "dark";
  initialPath?: string;
  onRoute?: (path: string, title: string) => void;
  navRef?: { current: { go: (path: string) => void } | null };
}

const queryClient = new QueryClient({
  defaultOptions: { queries: { retry: 1, staleTime: 10_000, refetchOnWindowFocus: false } },
});

function RouteReporter({ onRoute }: { onRoute?: SynFederatedProps["onRoute"] }) {
  const { pathname } = useLocation();
  const { authz } = useAuth();
  const { menus: scopedMenus } = useScopedAppMenus(authz?.menus, authz?.ephemeral === true);
  const title = titleOfPath(pathname, scopedMenus);
  useEffect(() => {
    if (pathname !== "/login") onRoute?.(pathname, title);
  }, [pathname, title, onRoute]);
  return null;
}

function NavBridge({ navRef }: { navRef?: SynFederatedProps["navRef"] }) {
  const navigate = useNavigate();
  useEffect(() => {
    if (!navRef) return;
    navRef.current = { go: (path: string) => navigate(path, { replace: true }) };
    return () => { navRef.current = null; };
  }, [navRef, navigate]);
  return null;
}

export default function SynFederatedApp({ theme = "light", initialPath = "/", onRoute, navRef }: SynFederatedProps) {
  const entry = initialPath.startsWith("/") ? initialPath : "/";
  return (
    <div className="syn-federated" data-theme={theme}>
      <QueryClientProvider client={queryClient}>
        <KitToastProvider>
          <ConfirmProvider>
            <ToastProvider>
              <MemoryRouter initialEntries={[entry]}>
                <AuthProvider>
                  <DataModeBridge />
                  <RouteReporter onRoute={onRoute} />
                  <NavBridge navRef={navRef} />
                  <AppRoutes />
                </AuthProvider>
              </MemoryRouter>
            </ToastProvider>
          </ConfirmProvider>
        </KitToastProvider>
      </QueryClientProvider>
    </div>
  );
}
