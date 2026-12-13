import type { Authz as SharedAuthz } from "@/lib/adm-contract";

/** 共享认证内核需要的会话类型；syn 领域模型在 `lib/api/types.ts`。 */
export interface AuthSession {
  token: string;
  tokenType: string;
  expireMs: string;
  userId: string;
  name: string;
  nickName?: string;
  accountAvatar?: string;
  loginPswdDefault: boolean;
  auditPswdSet: boolean;
  loginLogId: string;
}

export type Authz = SharedAuthz;
export type AdmMenuVo = SharedAuthz["menus"][number];
export type AdmMeVo = {
  user: { id: string };
  roles: SharedAuthz["roles"];
  perms: SharedAuthz["perms"];
  menus: SharedAuthz["menus"];
  permUrns: string[];
  scopes: SharedAuthz["scopes"];
  dashboard?: unknown;
};
