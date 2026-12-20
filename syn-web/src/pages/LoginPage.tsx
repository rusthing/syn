/**
 * # Syn 同步台登录页
 *
 * 与其余六站共用 adm 账号体系：走 `lib/auth-core.ts` 的 SM3 两段式登录，
 * 成功后把会话写入统一 key，业务请求由 `authHeaders()` 带 Bearer 与真实 X-User-Id。
 * `VITE_AUTH_MODE=disabled`（开发）时内核直接返回系统账号会话，页面仍可正常进入。
 */

import { useNavigate, useSearchParams } from "react-router-dom";
import { useAuth } from "@/auth/AuthContext";
import { LoginShell } from "@/login/LoginShell";
import { resolveSelfLoginReturn } from "@/lib/login-return";

export function LoginPage() {
  const navigate = useNavigate();
  const { login } = useAuth();
  const [params] = useSearchParams();
  const returnUrl = resolveSelfLoginReturn(params.get("returnUrl"));

  async function submit(account: string, password: string) {
    await login(account, password);
    navigate(returnUrl, { replace: true });
  }

  return <LoginShell brand="syn" onSubmit={submit} />;
}
