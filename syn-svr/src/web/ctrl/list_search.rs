//! `字段-op` / `字段-0…` 列筛选项 → SQL 条件片段。
//!
//! syn 的问题组 / 组内实例 / 实例事件是手写 SQL 聚合（`count_and_page` + `$n`
//! 占位），不能直接用框架的 `build_search_condition`。这里按同一套参数口径翻成
//! SQL 片段，并沿用调用方已有的 `filter: Vec<String>` / `vals: Vec<Value>` 结构，
//! 占位号按 `vals.len()` 连续编号，与 `push_eq` 这些 helper 完全同构。
//!
//! 列名只从白名单取（`alias.column`），运算符只按枚举匹配，值一律走绑定参数。

use std::collections::HashMap;

use sea_orm::Value;

/// 列类型：决定值怎么绑定、以及哪些运算符有意义。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ColKind {
    /// 字符列：支持 like 系列与空值判断
    Text,
    /// 整数列：支持比较、区间、IN
    Int,
    /// 布尔列
    Bool,
    /// 毫秒时间戳（bigint）：支持比较、区间
    Ms,
}

/// 一次列筛选解析出的条件数量，便于调用方日志/测试断言。
pub struct AppliedFilters {
    pub clauses: usize,
}

/// 把扁平查询参数里 DTO 声明过的字段还原成 DTO。
///
/// `search/page` 用 `Query<HashMap<String, String>>` 取参数（`Query<Dto>` 只能有一个
/// 提取器），业务字段会因此丢掉；这里用 `serde_urlencoded` 走与 `Query<Dto>` 完全
/// 相同的反序列化路径，未知键（`字段-op` / `字段-0`）由 serde 忽略。
pub fn dto_from_query<D>(query: &HashMap<String, String>) -> D
where
    D: serde::de::DeserializeOwned + Default,
{
    match serde_urlencoded::to_string(query) {
        Ok(encoded) => serde_urlencoded::from_str(&encoded).unwrap_or_default(),
        Err(_) => D::default(),
    }
}

/// 把扁平查询参数里的列筛选项追加到 `filter` / `vals`。
///
/// - `alias` 与 `whitelist` 都来自本文件的常量，用户输入只参与运算符与值；
/// - 值解析失败（例如给整数列传了字母）时静默跳过该条件，与框架 `to_condition`
///   的「解析不出来就不加条件」保持一致。
pub fn append_column_filters(
    query: &HashMap<String, String>,
    alias: &str,
    whitelist: &[(&str, ColKind)],
    filter: &mut Vec<String>,
    vals: &mut Vec<Value>,
) -> AppliedFilters {
    let before = filter.len();
    for (field, kind) in whitelist {
        append_one(query, alias, field, *kind, filter, vals);
    }
    AppliedFilters {
        clauses: filter.len() - before,
    }
}

fn append_one(
    query: &HashMap<String, String>,
    alias: &str,
    field: &str,
    kind: ColKind,
    filter: &mut Vec<String>,
    vals: &mut Vec<Value>,
) {
    let column = format!("{alias}.{field}");
    let op = query
        .get(&format!("{field}-op"))
        .map(|op| op.trim().to_ascii_lowercase())
        .filter(|op| !op.is_empty());
    let single = query
        .get(field)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty());
    let multiple: Vec<String> = (0..)
        .map_while(|i| query.get(&format!("{field}-{i}")).cloned())
        .filter(|value| !value.is_empty())
        .collect();
    let ignore_case = query
        .get(&format!("{field}-ic"))
        .map(|value| value == "true" || value == "1")
        .unwrap_or(false);

    // 没写运算符时按值的形状推断：单值等值，多值 IN
    let op = match op {
        Some(op) => op,
        None if single.is_some() => "eq".to_string(),
        None if !multiple.is_empty() => "il".to_string(),
        None => return,
    };

    // 无值运算符：空值判断
    if let Some(sql) = valueless_clause(kind, &op, &column) {
        filter.push(sql);
        return;
    }

    // 多值运算符：IN / NOT IN / OR LIKE
    if matches!(op.as_str(), "il" | "in" | "inlist" | "ni" | "ol") {
        let raw: Vec<&str> = if multiple.is_empty() {
            single.into_iter().collect()
        } else {
            multiple.iter().map(String::as_str).collect()
        };
        let Some(bound) = bind_all(raw, kind, vals) else {
            return;
        };
        if bound.is_empty() {
            return;
        }
        if op == "ol" {
            // 多值 OR LIKE：逐个绑值按占位号拼
            let mut parts = Vec::with_capacity(bound.len());
            for expr in &bound {
                parts.push(format!("{column} like {expr}"));
            }
            filter.push(format!("({})", parts.join(" or ")));
            return;
        }
        let list = bound.join(", ");
        if op == "ni" {
            filter.push(format!("{column} not in ({list})"));
        } else {
            filter.push(format!("{column} in ({list})"));
        }
        return;
    }

    // 区间：两个值
    if op == "bt" || op == "nb" {
        let raw: Vec<&str> = if multiple.len() >= 2 {
            vec![multiple[0].as_str(), multiple[1].as_str()]
        } else if let Some(single) = single {
            // 单值退化为单边比较，与框架 bt 的兜底一致
            match bind_one(single, kind, vals) {
                Some(expr) if op == "bt" => {
                    filter.push(format!("{column} >= {expr}"));
                    return;
                }
                Some(expr) => {
                    filter.push(format!("{column} < {expr}"));
                    return;
                }
                None => return,
            }
        } else {
            return;
        };
        let (Some(low), Some(high)) = (bind_one(raw[0], kind, vals), bind_one(raw[1], kind, vals))
        else {
            return;
        };
        if op == "bt" {
            filter.push(format!("{column} between {low} and {high}"));
        } else {
            filter.push(format!("{column} not between {low} and {high}"));
        }
        return;
    }

    // 单值运算符：优先 `字段=值`，没有再退到第一个 `字段-0`
    let single_value = single
        .map(str::to_string)
        .or_else(|| multiple.first().cloned());
    let Some(raw) = single_value else { return };
    let raw = raw.as_str();
    match kind {
        ColKind::Text if matches!(op.as_str(), "ct" | "sw" | "ew") => {
            let pattern = like_pattern(raw, &op);
            let expr = bind_text(pattern, vals);
            if ignore_case {
                filter.push(format!("lower({column}) like lower({expr})"));
            } else {
                filter.push(format!("{column} like {expr}"));
            }
        }
        ColKind::Text if op == "nk" => {
            let expr = bind_text(like_pattern(raw, "ct"), vals);
            filter.push(format!("{column} not like {expr}"));
        }
        _ => {
            let Some(expr) = bind_one(raw, kind, vals) else {
                return;
            };
            let sql_op = match op.as_str() {
                "eq" => "=",
                "ne" => "<>",
                "gt" => ">",
                "ge" => ">=",
                "lt" => "<",
                "le" => "<=",
                _ => return,
            };
            if ignore_case && kind == ColKind::Text {
                filter.push(format!("lower({column}) {sql_op} lower({expr})"));
            } else {
                filter.push(format!("{column} {sql_op} {expr}"));
            }
        }
    }
}

fn like_pattern(raw: &str, op: &str) -> String {
    match op {
        "sw" => format!("{raw}%"),
        "ew" => format!("%{raw}"),
        _ => format!("%{raw}%"),
    }
}

/// 无值运算符（为空 / 不为空）。
fn valueless_clause(kind: ColKind, op: &str, column: &str) -> Option<String> {
    let text_like = kind == ColKind::Text;
    match op {
        // nl / nn：严格 IS NULL
        "nl" => Some(format!("{column} is null")),
        "nn" => Some(format!("{column} is not null")),
        // ey / ny：NULL 或空串，只对字符列成立
        "ey" => Some(if text_like {
            format!("({column} is null or {column} = '')")
        } else {
            format!("{column} is null")
        }),
        "ny" => Some(if text_like {
            format!("({column} is not null and {column} <> '')")
        } else {
            format!("{column} is not null")
        }),
        _ => None,
    }
}

fn bind_text(raw: String, vals: &mut Vec<Value>) -> String {
    vals.push(Value::from(raw));
    format!("${}", vals.len())
}

fn bind_one(raw: &str, kind: ColKind, vals: &mut Vec<Value>) -> Option<String> {
    let value = match kind {
        ColKind::Text => Value::from(raw.to_string()),
        ColKind::Int | ColKind::Ms => Value::from(raw.trim().parse::<i64>().ok()?),
        ColKind::Bool => Value::from(matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "true" | "1"
        )),
    };
    vals.push(value);
    Some(format!("${}", vals.len()))
}

fn bind_all(raw: Vec<&str>, kind: ColKind, vals: &mut Vec<Value>) -> Option<Vec<String>> {
    let mut exprs = Vec::with_capacity(raw.len());
    for item in raw {
        exprs.push(bind_one(item, kind, vals)?);
    }
    Some(exprs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn text_contains_and_empty() {
        let mut filter = vec![];
        let mut vals = vec![];
        append_column_filters(
            &query(&[("code-op", "ct"), ("code-0", "42P01")]),
            "g",
            &[("code", ColKind::Text)],
            &mut filter,
            &mut vals,
        );
        assert_eq!(filter, vec!["g.code like $1".to_string()]);
        assert_eq!(vals.len(), 1);

        let mut filter = vec![];
        let mut vals = vec![];
        append_column_filters(
            &query(&[("code-op", "ey")]),
            "g",
            &[("code", ColKind::Text)],
            &mut filter,
            &mut vals,
        );
        assert_eq!(filter, vec!["(g.code is null or g.code = '')".to_string()]);
        assert!(vals.is_empty());
    }

    #[test]
    fn int_multi_value_is_in_and_continues_placeholder() {
        let mut filter = vec!["g.scope = $1".to_string()];
        let mut vals = vec![Value::from("delivery")];
        append_column_filters(
            &query(&[("event_count-op", "il"), ("event_count-0", "3"), ("event_count-1", "5")]),
            "g",
            &[("event_count", ColKind::Int)],
            &mut filter,
            &mut vals,
        );
        assert_eq!(filter[1], "g.event_count in ($2, $3)");
        assert_eq!(vals.len(), 3);
    }

    #[test]
    fn unknown_operator_and_bad_value_are_skipped() {
        let mut filter = vec![];
        let mut vals = vec![];
        append_column_filters(
            &query(&[("last_seen_ms-op", "zz"), ("last_seen_ms-0", "1")]),
            "g",
            &[("last_seen_ms", ColKind::Ms)],
            &mut filter,
            &mut vals,
        );
        assert!(filter.is_empty());

        let mut filter = vec![];
        let mut vals = vec![];
        append_column_filters(
            &query(&[("last_seen_ms-op", "ge"), ("last_seen_ms-0", "abc")]),
            "g",
            &[("last_seen_ms", ColKind::Ms)],
            &mut filter,
            &mut vals,
        );
        assert!(filter.is_empty());
        assert!(vals.is_empty());
    }

    #[test]
    fn between_uses_two_bounds() {
        let mut filter = vec![];
        let mut vals = vec![];
        append_column_filters(
            &query(&[
                ("last_seen_ms-op", "bt"),
                ("last_seen_ms-0", "100"),
                ("last_seen_ms-1", "200"),
            ]),
            "g",
            &[("last_seen_ms", ColKind::Ms)],
            &mut filter,
            &mut vals,
        );
        assert_eq!(filter, vec!["g.last_seen_ms between $1 and $2".to_string()]);
    }

    #[test]
    fn column_not_in_whitelist_is_ignored() {
        let mut filter = vec![];
        let mut vals = vec![];
        append_column_filters(
            &query(&[("payload", "x")]),
            "g",
            &[("code", ColKind::Text)],
            &mut filter,
            &mut vals,
        );
        assert!(filter.is_empty());
    }
}
