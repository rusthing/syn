/**
 * 联邦入口：给 uiam 桌面用的页面级模块。
 *
 * 与独立访问的区别只在「外壳」：这里用 MemoryRouter 把路由关在窗口内部，
 * 不碰宿主地址栏，也不渲染浏览器整页壳；页面清单、数据模式和会话门仍复用
 * App.tsx 的同一份实现，避免出现两套页面表。
 *
 * 主题通过 props 传入而不是读宿主 DOM：React 单例后 props 就是最可靠的通道，
 * 宿主从 light 切到 dark 时这里会直接重渲染。
 */
import { useEffect } from 'react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { MemoryRouter, useLocation, useNavigate } from 'react-router-dom';
import { AppRoutes, DataModeBridge } from '../App';
import { NAV } from '../components/layout/Sidebar';
import { ToastProvider } from '../components/ui/Toast';
import '../styles.css';
import './federation.css';

export interface SynFederatedProps {
  theme?: 'light' | 'dark';
  initialPath?: string;
  onRoute?: (path: string, title: string) => void;
  /**
   * 宿主拿到的窗口内导航入口。交了就只换页面（保住窗口内的展开状态和草稿），
   * 不交则宿主退回「改 key 重挂」的老办法。
   */
  navRef?: { current: { go: (path: string) => void } | null };
}

const queryClient = new QueryClient({
  defaultOptions: {
    queries: { retry: 1, staleTime: 5_000, refetchOnWindowFocus: true },
  },
});

function titleOf(pathname: string): string {
  const hit = NAV.find(
    (item) => item.to === pathname || (item.to !== '/' && pathname.startsWith(`${item.to}/`)),
  );
  return hit ? hit.label : '同步控制台';
}

function RouteReporter({ onRoute }: { onRoute?: SynFederatedProps['onRoute'] }) {
  const { pathname } = useLocation();
  useEffect(() => {
    onRoute?.(pathname, titleOf(pathname));
  }, [pathname, onRoute]);
  return null;
}

/**
 * 把窗口内的 navigate 交给宿主。
 *
 * uiam 标题栏的前进 / 后退优先走这里：只换当前页，窗口里的展开状态、表单草稿都留着。
 * 宿主拿不到这个入口（旧版远端模块，或组件还没挂上）时才退回「改 key 重挂远端组件」。
 * 用 replace 是因为历史由宿主统一记，子应用再 push 一条只会长出一份对不上的栈。
 */
function NavBridge({ navRef }: { navRef?: SynFederatedProps["navRef"] }) {
  const navigate = useNavigate();
  useEffect(() => {
    if (!navRef) return;
    navRef.current = { go: (path: string) => navigate(path, { replace: true }) };
    return () => {
      navRef.current = null;
    };
  }, [navRef, navigate]);
  return null;
}

export default function SynFederatedApp({
  theme = 'light',
  initialPath = '/',
  onRoute,
  navRef,
}: SynFederatedProps) {
  const entry = initialPath.startsWith('/') ? initialPath : '/';
  return (
    <div className="syn-federated" data-theme={theme}>
      <QueryClientProvider client={queryClient}>
        <ToastProvider>
          <MemoryRouter initialEntries={[entry]}>
            <DataModeBridge />
            <RouteReporter onRoute={onRoute} />
            <NavBridge navRef={navRef} />
            <AppRoutes />
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>
    </div>
  );
}
