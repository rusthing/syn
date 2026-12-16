import type { ComponentType } from "react";
import type { Authz } from "@/lib/adm-contract";
import { getDataMode } from "@/lib/api";
import { BUILTIN_MENUS, BUILTIN_PERM_URNS } from "@/components/layout/builtin-menus";
type AuthzFallback = (userId: string, reason: string) => Authz | null;

/** syn 应用外壳差异；菜单接入前保留现有 Sidebar/Topbar。 */
export const appConfig: {
  code: string;
  scopeClass: string;
  customShell?: boolean;
  brandName: string;
  brandSubtitle: string;
  footerName: string;
  footerDescription: string;
  commandBrand: string;
  shellPrefsKey: string;
  renderRootMenu: boolean;
  homePath: string | null;
  authzFallback: AuthzFallback | null;
  authzNotice: ((authz: Authz) => string | null) | null;
  headerAccessory: ComponentType | null;
  fullBleed: ((pathname: string) => boolean) | null;
} = {
  code: "syn",
  scopeClass: "syn-federated",
  customShell: false,
  brandName: "同步控制台",
  brandSubtitle: "任务 · 抽取 · 投递",
  footerName: "syn",
  footerDescription: "数据同步 · 试跑 · 投递记录",
  commandBrand: "syn-web",
  shellPrefsKey: "syn.shell.collapsed",
  renderRootMenu: true,
  homePath: null as string | null,
  authzFallback: ((userId: string, reason: string) => {
    if (getDataMode() !== "mock" && !import.meta.env.DEV) return null;
    return {
      userId, roles: [], perms: [], menus: BUILTIN_MENUS, permUrns: BUILTIN_PERM_URNS,
      scopes: [], loadedAt: String(Date.now()), ephemeral: true, reason,
    } as Authz;
  }) as AuthzFallback,
  authzNotice: ((authz: Authz) => authz.ephemeral ? "adm 暂不可用，当前以开发内置菜单与演示数据运行。" : null),
  headerAccessory: null,
  fullBleed: (pathname: string) => ["/topology", "/errors"].includes(pathname.replace(/\/+$/, "")),
};
