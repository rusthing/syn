import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { idem, type IdemRecord, type Page } from "@/lib/api";
import type { PageQuery } from "@/lib/api-types";

/**
 * 幂等台账分页。
 *
 * 参数就是 `search/page` 的原始口径（`_page` / `_size` / `_keyword` / `字段-op`），
 * 列筛选由页面用 `specColumnFilterParams` 拼好塞进来，hook 不再逐个字段翻译。
 */
export function useIdem(query: PageQuery) {
  return useQuery<Page<IdemRecord>>({
    queryKey: ["idem", query],
    queryFn: () => idem.page(query),
    placeholderData: keepPreviousData,
  });
}
