import { createElement, useEffect, useMemo } from "react";
import { BrowserRouter, HashRouter, Link, Navigate, Route, Routes } from "react-router-dom";
import { QueryClient, QueryClientProvider, useQueryClient } from "@tanstack/react-query";
import { AuthProvider, useAuth } from "@/auth/AuthContext";
import { RequireAuth, RequirePerm } from "@/auth/RequireAuth";
import { ToastProvider } from "@/components/ui/Toast";
import { ConfirmProvider, ToastProvider as KitToastProvider } from "@/components/ui/overlay";
import { AppShell } from "@/components/layout/AppShell";
import { useScopedAppMenus } from "@/components/layout/use-shell-apps";
import { LoginPage } from "@/pages/LoginPage";
import { ProfilePage } from "@/pages/ProfilePage";
import { NotFoundPage } from "@/pages/NotFoundPage";
import { subscribeDataMode } from "@/lib/api";
import { PAGE_COMPONENTS, PAGE_PERMS, isRegisteredComponent } from "@/pages/registry";
import { appConfig } from "@/app.config";
import { isCrossShell } from "@/lib/shell";
import { Badge, Button, EmptyState, PageHeader, Panel, Spinner } from "@/components/ui/primitives";
import type { AdmMenuContract } from "@/lib/adm-contract";

const USE_HASH = import.meta.env.VITE_ROUTER === "hash";
const BASENAME = USE_HASH ? "" : import.meta.env.BASE_URL.replace(/\/+$/, "");
const Router = USE_HASH ? HashRouter : BrowserRouter;

const queryClient = new QueryClient({
  defaultOptions: { queries: { retry: 1, staleTime: 10_000, refetchOnWindowFocus: false } },
});

export function DataModeBridge() {
  const client = useQueryClient();
  useEffect(() => subscribeDataMode(() => client.clear()), [client]);
  return null;
}

function UnregisteredPage({ menu }: { menu: AdmMenuContract }) {
  return (
    <div>
      <PageHeader title={menu.name} subtitle="这个页面暂时还打不开。" actions={<Badge tone="warn">未登记页面</Badge>} />
      <Panel title="页面暂不可用" description="请联系管理员核对菜单组件配置，或升级前端版本。">
        <Link to="/" className="text-accent">回到同步总览</Link>
      </Panel>
    </div>
  );
}

function Pending() {
  return <div className="flex flex-col items-center gap-3 py-16"><Spinner /><p className="text-[12.5px] text-muted">正在加载账号菜单与权限…</p></div>;
}

export function AppRoutes() {
  const { authz, authzLoading, authzError, refreshAuthz } = useAuth();
  const {
    menus: scopedMenus,
    pending: appsPending,
    error: appsError,
    retry: retryApps,
  } = useScopedAppMenus(authz?.menus, authz?.ephemeral === true);
  const menuRoutes = useMemo(() => {
    const seen = new Set<string>();
    return [...(scopedMenus)]
      .sort((a, b) => a.treeCode.localeCompare(b.treeCode) || a.id.localeCompare(b.id))
      .flatMap((menu) => {
        if (!menu.component || menu.linkType !== 1 || menu.enabled === false || isCrossShell(menu)) return [];
        const path = menu.path.startsWith("/") ? menu.path.slice(1) : menu.path;
        if (!path || seen.has(path)) return [];
        seen.add(path);
        return [{ path, menu }];
      });
  }, [scopedMenus]);

  const rootMenu = (scopedMenus).find((m) => m.path === "/" && m.component && m.enabled !== false && !isCrossShell(m));
  const defaultPath = menuRoutes.filter(({ menu }) => isRegisteredComponent(menu.component)).map(({ menu }) => menu.path).find(Boolean);
  const pending = (authzLoading && !authz) || appsPending;
  const failed = (Boolean(authzError) && !authz) || Boolean(appsError);
  const scopeErrorMessage = appsError instanceof Error ? appsError.message : authzError;
  const retryScope = () => { if (appsError) retryApps(); else void refreshAuthz(); };

  const renderMenu = (menu: AdmMenuContract) => {
    const component = menu.component ? PAGE_COMPONENTS[menu.component] : undefined;
    if (!component) return <UnregisteredPage menu={menu} />;
    const page = createElement(component);
    const perm = menu.component ? PAGE_PERMS[menu.component] : undefined;
    return perm ? <RequirePerm perm={perm}>{page}</RequirePerm> : page;
  };

  const index = pending ? <Pending /> : failed ? (
    <EmptyState title="账号权限加载失败" description={scopeErrorMessage ?? "请重试或重新登录"} action={<Button variant="secondary" onClick={retryScope}>重新加载</Button>} />
  ) : rootMenu && appConfig.renderRootMenu ? renderMenu(rootMenu) : defaultPath ? <Navigate to={defaultPath} replace /> : (
    <EmptyState title="没有可见菜单" description="当前账号还没有可用的菜单，请联系管理员开通。" />
  );


  // 目录未就绪/失败时，静态业务路由和权限门也不能抢先渲染。
  if (appsPending) return <Pending />;
  if (appsError) return index;
  return (
    <Routes>
      <Route path="/login" element={<LoginPage />} />
      <Route element={<RequireAuth><AppShell /></RequireAuth>}>
        <Route index element={index} />
        <Route path="profile" element={<ProfilePage />} />
        {menuRoutes.map(({ path, menu }) => <Route key={menu.id} path={path} element={renderMenu(menu)} />)}
        <Route path="*" element={pending ? <Pending /> : failed ? index : <NotFoundPage />} />
      </Route>
      <Route path="*" element={<NotFoundPage />} />
    </Routes>
  );
}

export default function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <KitToastProvider><ConfirmProvider><ToastProvider>
        <Router basename={BASENAME || undefined}>
          <AuthProvider><DataModeBridge /><AppRoutes /></AuthProvider>
        </Router>
      </ToastProvider></ConfirmProvider></KitToastProvider>
    </QueryClientProvider>
  );
}
