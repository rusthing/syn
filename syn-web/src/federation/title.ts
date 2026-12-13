import type { AdmMenuContract } from "@/lib/adm-contract";

const STATIC_TITLES: Record<string, string> = {
  "/": "同步总览",
  "/profile": "个人中心",
  "/login": "登录",
};

function normalize(path: string): string {
  return path.length > 1 ? path.replace(/\/+$/, "") : path;
}

export function titleOfPath(pathname: string, menus: AdmMenuContract[] = []): string {
  const path = normalize(pathname || "/");
  if (STATIC_TITLES[path]) return STATIC_TITLES[path];
  let best: AdmMenuContract | undefined;
  let bestLength = -1;
  for (const menu of menus) {
    if (menu.linkType !== 1 || menu.enabled === false) continue;
    const candidate = normalize(menu.path || "");
    if (!candidate || candidate === "/") continue;
    if ((path === candidate || path.startsWith(`${candidate}/`)) && candidate.length > bestLength) {
      best = menu;
      bestLength = candidate.length;
    }
  }
  return best?.name ?? "同步控制台";
}
