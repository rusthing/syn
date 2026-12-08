//! # 变换注册表
//!
//! 映射行上的 `fn` 只能从这个封闭集合里选。**新增变换要改代码发版**，
//! 不允许从配置里演化 —— 变换是数据正确性的最后一道闸，让它在配置里自由生长，
//! 等于把脏数据的责任推给实施人员。
//!
//! 每个变换都遵守两条约定：
//! - **不改变类型语义**：字符串变换遇到非字符串原样返回，不偷偷 `to_string()`；
//! - **失败要抛错**：解析不了就报错，由映射行的 `on_error` 决定后果，绝不返回空值糊过去。

use serde_json::Value;

/// 当前 Unix 毫秒时间戳。抽成函数方便测试里替换口径
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// # 变换失败
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct TransformError {
    /// 变换名
    pub transform: String,
    /// 失败原因
    pub message: String,
}

impl TransformError {
    fn new(transform: &str, message: impl Into<String>) -> Self {
        Self {
            transform: transform.to_string(),
            message: message.into(),
        }
    }
}

/// # 执行一个变换
///
/// `spec` 形如 `trim`、`truncate(100)`、`strip_suffix("电子围栏区")`。
pub fn apply(value: &Value, spec: &str) -> Result<Value, TransformError> {
    let (name, args) = parse(spec);
    match name {
        "trim" => Ok(match value {
            Value::String(s) => Value::String(s.trim().to_string()),
            other => other.clone(),
        }),
        "strip_nul" => Ok(match value {
            Value::String(s) => Value::String(s.replace('\u{0}', "")),
            other => other.clone(),
        }),
        "strip_suffix" => {
            let suffix = arg_str(&args, 0, name)?;
            let Value::String(s) = value else {
                return Ok(value.clone());
            };
            Ok(Value::String(match s.strip_suffix(suffix.as_str()) {
                Some(rest) => rest.to_string(),
                None => s.clone(),
            }))
        }
        "strip_prefix" => {
            let prefix = arg_str(&args, 0, name)?;
            let Value::String(s) = value else {
                return Ok(value.clone());
            };
            Ok(Value::String(match s.strip_prefix(prefix.as_str()) {
                Some(rest) => rest.to_string(),
                None => s.clone(),
            }))
        }
        "truncate" => {
            // 按字符截，不是按字节：中文名按字节截会把字截断成乱码
            let n: usize = arg_num(&args, 0, name)? as usize;
            Ok(match value {
                Value::String(s) => Value::String(s.chars().take(n).collect()),
                other => other.clone(),
            })
        }
        "to_bool_01" => match value {
            Value::Null => Ok(Value::Null),
            Value::Bool(b) => Ok(Value::Bool(*b)),
            Value::Number(n) => match n.as_i64() {
                Some(1) => Ok(Value::Bool(true)),
                Some(0) => Ok(Value::Bool(false)),
                _ => Err(TransformError::new(name, format!("{n} 不是 0/1"))),
            },
            Value::String(s) => match s.trim() {
                "1" | "true" | "TRUE" | "t" => Ok(Value::Bool(true)),
                "0" | "false" | "FALSE" | "f" => Ok(Value::Bool(false)),
                other => Err(TransformError::new(name, format!("{other} 不是 0/1"))),
            },
            other => Err(TransformError::new(name, format!("{other} 不是 0/1"))),
        },
        "to_ms" => {
            let n = value
                .as_f64()
                .ok_or_else(|| TransformError::new(name, "不是数字"))?;
            // 秒级时间戳补成毫秒；已经是毫秒的不动，避免乘两次
            let ms = if n > 0.0 && n < 1e11 { n * 1000.0 } else { n };
            Ok(Value::from(ms as i64))
        }
        // 毫秒时间戳平移。参数是毫秒偏移，可为负。
        //
        // 用在「源库把本地时间存成 DATETIME、CDC 却按 UTC 解释」这类固定偏差上：
        // 懋特 bcon.update_time 是 +08 的本地时间，Debezium 按 UTC 转成 epoch，
        // 出来的毫秒比真实时刻大 8 小时，接一个 shift_ms(-28800000) 对回来。
        // 双路径（全量快照的 JDBC 读、增量流的 binlog 读）偏差一致，所以挂一处就够。
        "shift_ms" => {
            let delta = arg_num(&args, 0, name)?;
            let n = value
                .as_f64()
                .ok_or_else(|| TransformError::new(name, "不是数字"))?;
            // 0 值原样保留：info_update_ms 的 0 表示「从未上报」，不能被平移成负数
            if n == 0.0 {
                return Ok(Value::from(0i64));
            }
            Ok(Value::from((n + delta) as i64))
        }
        // 当前处理时刻。不看输入值，直接覆盖：用于写 createMs / updateMs 这类
        // 服务端时间戳；要保留源时间戳就别挂这个变换。
        "now_ms" => Ok(Value::from(now_ms())),
        "now_sec" => Ok(Value::from(now_ms() / 1000)),
        "upper" | "lower" => Ok(match value {
            Value::String(s) if name == "upper" => Value::String(s.to_uppercase()),
            Value::String(s) => Value::String(s.to_lowercase()),
            other => other.clone(),
        }),
        "map_enum" => {
            // 参数形如 map_enum(1=男,2=女)；未命中就保持原值，不做二次猜测
            let src = scalar_text(value);
            for pair in &args {
                if let Some((from, to)) = pair.split_once('=')
                    && from.trim() == src
                {
                    return Ok(Value::String(to.trim().to_string()));
                }
            }
            Ok(value.clone())
        }
        // 数字 / 布尔转字符串。整数型的浮点（1.0）输出不带小数点，
        // 对齐目标的 VARCHAR 列（楼层 1.0 → "1"）。
        "to_str" => match value {
            Value::Null => Ok(Value::Null),
            Value::String(s) => Ok(Value::String(s.clone())),
            Value::Bool(b) => Ok(Value::String(b.to_string())),
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Ok(Value::String(i.to_string()))
                } else if let Some(u) = n.as_u64() {
                    Ok(Value::String(u.to_string()))
                } else if let Some(f) = n.as_f64() {
                    Ok(Value::String(fmt_number(f, 6)))
                } else {
                    Err(TransformError::new(name, format!("{n} 不能转字符串")))
                }
            }
            other => Err(TransformError::new(
                name,
                format!("{} 不能转字符串", other),
            )),
        },
        // 由对象里的 lon / lat 拼 POINT WKT。
        //
        // 不带参数：原样经纬度 POINT(lon lat)；
        // 带 6 个参数：按仿射变换到 Unity 平面坐标 POINT(x y)，
        //   x = a*lon + b*lat + c, y = d*lon + e*lat + f。
        // 参数是站点标定常数，写在任务 spec 里，标定变了改配置即可。
        "wkt_point" => {
            let obj = value
                .as_object()
                .ok_or_else(|| TransformError::new(name, "输入不是对象（需要 lon / lat）"))?;
            let lon = obj
                .get("lon")
                .and_then(value_as_f64)
                .ok_or_else(|| TransformError::new(name, "缺少数字型 lon"))?;
            let lat = obj
                .get("lat")
                .and_then(value_as_f64)
                .ok_or_else(|| TransformError::new(name, "缺少数字型 lat"))?;
            let (x, y, decimals) = if args.is_empty() {
                (lon, lat, 7)
            } else {
                if args.len() != 6 {
                    return Err(TransformError::new(
                        name,
                        "参数只能是 0 个（经纬度）或 6 个（仿射常数 a,b,c,d,e,f）",
                    ));
                }
                let a = arg_num(&args, 0, name)?;
                let b = arg_num(&args, 1, name)?;
                let c = arg_num(&args, 2, name)?;
                let d = arg_num(&args, 3, name)?;
                let e = arg_num(&args, 4, name)?;
                let f = arg_num(&args, 5, name)?;
                (a * lon + b * lat + c, d * lon + e * lat + f, 3)
            };
            Ok(Value::String(format!(
                "POINT({} {})",
                fmt_number(x, decimals),
                fmt_number(y, decimals)
            )))
        }
        "wkb_to_wkt" => {
            let s = value
                .as_str()
                .ok_or_else(|| TransformError::new(name, "WKB 不是字符串"))?;
            let wkt = wkb_to_wkt(s).map_err(|e| TransformError::new(name, e))?;
            Ok(Value::String(wkt))
        }
        other => Err(TransformError::new(other, "未注册的变换")),
    }
}

/// # WKB / EWKB → WKT
///
/// 解析细节在 [`crate::wkb`]：那是唯一需要逐字节较真的地方，单独放、单独测。
fn wkb_to_wkt(hex: &str) -> Result<String, String> {
    crate::wkb::to_wkt(hex)
}

/// 取用于比较的文本形式：数字不带小数点，便于写 `1=男` 这种映射
/// 定点小数，去掉尾随 0：Unity 坐标 3 位（毫米级），经纬度 7 位
fn fmt_number(v: f64, decimals: usize) -> String {
    let mut s = format!("{v:.decimals$}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".to_string() } else { s }
}

/// 数字或数字字符串转 f64
fn value_as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn scalar_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

fn parse(spec: &str) -> (&str, Vec<String>) {
    let spec = spec.trim();
    match spec.find('(') {
        Some(open) if spec.ends_with(')') => {
            let name = spec[..open].trim();
            let inner = &spec[open + 1..spec.len() - 1];
            let args = if inner.trim().is_empty() {
                Vec::new()
            } else {
                inner
                    .split(',')
                    .map(|a| unquote(a.trim()).to_string())
                    .collect()
            };
            (name, args)
        }
        _ => (spec, Vec::new()),
    }
}

fn unquote(s: &str) -> &str {
    let bytes = s.as_bytes();
    if bytes.len() >= 2 {
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return &s[1..s.len() - 1];
        }
    }
    s
}

fn arg_str(args: &[String], i: usize, name: &str) -> Result<String, TransformError> {
    args.get(i)
        .cloned()
        .ok_or_else(|| TransformError::new(name, format!("缺少第 {} 个参数", i + 1)))
}

fn arg_num(args: &[String], i: usize, name: &str) -> Result<f64, TransformError> {
    let raw = arg_str(args, i, name)?;
    raw.parse::<f64>()
        .map_err(|_| TransformError::new(name, format!("参数 {raw} 不是数字")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 一个真实的 WKB Polygon：北京某处，5 个点闭合
    const WKB_POLYGON: &str = "010300000001000000050000001B2FDD2406195D406ABC749318F44340C520B07268195D406ABC749318F44340C520B07268195D40DBF97E6ABCF443401B2FDD2406195D40DBF97E6ABCF443401B2FDD2406195D406ABC749318F44340";

    #[test]
    fn string_transforms() {
        assert_eq!(apply(&json!("  a "), "trim").unwrap(), json!("a"));
        assert_eq!(
            apply(&json!("ab\u{0}c"), "strip_nul").unwrap(),
            json!("abc")
        );
        assert_eq!(
            apply(&json!("一号电子围栏区"), "strip_suffix(\"电子围栏区\")").unwrap(),
            json!("一号")
        );
        assert_eq!(
            apply(&json!("二号围栏"), "strip_suffix(\"电子围栏区\")").unwrap(),
            json!("二号围栏")
        );
        assert_eq!(
            apply(&json!("abcdef"), "truncate(3)").unwrap(),
            json!("abc")
        );
        assert_eq!(
            apply(&json!("一二三四五"), "truncate(2)").unwrap(),
            json!("一二")
        );
        assert_eq!(apply(&json!("ab"), "upper").unwrap(), json!("AB"));
    }

    #[test]
    fn non_string_passes_through() {
        assert_eq!(apply(&json!(12), "trim").unwrap(), json!(12));
        assert_eq!(apply(&json!(true), "truncate(3)").unwrap(), json!(true));
    }

    #[test]
    fn bool_01() {
        assert_eq!(apply(&json!(1), "to_bool_01").unwrap(), json!(true));
        assert_eq!(apply(&json!(0), "to_bool_01").unwrap(), json!(false));
        assert_eq!(apply(&json!("1"), "to_bool_01").unwrap(), json!(true));
        assert_eq!(apply(&json!(null), "to_bool_01").unwrap(), Value::Null);
        assert!(apply(&json!(2), "to_bool_01").is_err());
    }

    #[test]
    fn milliseconds() {
        assert_eq!(
            apply(&json!(1762900000), "to_ms").unwrap(),
            json!(1762900000000i64)
        );
        assert_eq!(
            apply(&json!(1762900000000i64), "to_ms").unwrap(),
            json!(1762900000000i64)
        );
    }

    #[test]
    fn shift_ms_corrects_epoch_offset() {
        // 懋特 update_time = 2026-12-07 23:45:04（+08 本地），Debezium 按 UTC
        // 解释成 1796687104000，比真实时刻大 8 小时；减回去应等于 1796658304000
        assert_eq!(
            apply(&json!(1796687104000i64), "shift_ms(-28800000)").unwrap(),
            json!(1796658304000i64)
        );
        // 正偏移同样支持
        assert_eq!(
            apply(&json!(1796658304000i64), "shift_ms(28800000)").unwrap(),
            json!(1796687104000i64)
        );
        // 0 表示「从未上报」，不能被平移成负数
        assert_eq!(
            apply(&json!(0), "shift_ms(-28800000)").unwrap(),
            json!(0)
        );
        assert!(apply(&json!("x"), "shift_ms(-28800000)").is_err());
        assert!(apply(&json!(1), "shift_ms").is_err());
    }

    #[test]
    fn now_overrides_input_with_current_timestamp() {        let before_ms = now_ms();
        let ms = apply(&json!("whatever"), "now_ms").unwrap();
        let after_ms = now_ms();
        let ms = ms.as_i64().unwrap();
        assert!(ms >= before_ms && ms <= after_ms, "{ms} 不在当前时刻区间");

        let before_sec = now_ms() / 1000;
        let sec = apply(&json!(123), "now_sec").unwrap();
        let after_sec = now_ms() / 1000;
        let sec = sec.as_i64().unwrap();
        assert!(sec >= before_sec && sec <= after_sec, "{sec} 不在当前时刻区间");
    }

    #[test]
    fn wkb_becomes_wkt() {
        let wkt = apply(&json!(WKB_POLYGON), "wkb_to_wkt").unwrap();
        let s = wkt.as_str().unwrap();
        assert!(s.starts_with("POLYGON"), "{s}");
        assert!(s.contains("116.391"), "{s}");
    }

    #[test]
    fn wkb_accepts_backslash_prefix() {
        let with_prefix = format!("\\x{WKB_POLYGON}");
        assert!(apply(&json!(with_prefix), "wkb_to_wkt").is_ok());
    }

    #[test]
    fn broken_geometry_errors_out() {
        assert!(apply(&json!("BADDATA"), "wkb_to_wkt").is_err());
        assert!(apply(&json!("0103"), "wkb_to_wkt").is_err());
        assert!(apply(&json!(123), "wkb_to_wkt").is_err());
    }

    #[test]
    fn unknown_transform_errors_out() {
        assert!(apply(&json!("x"), "nope").is_err());
    }

    #[test]
    fn to_str_formats_integral_floats_without_decimal() {
        assert_eq!(apply(&json!(1.0), "to_str").unwrap(), json!("1"));
        assert_eq!(apply(&json!(2.5), "to_str").unwrap(), json!("2.5"));
        assert_eq!(apply(&json!(7), "to_str").unwrap(), json!("7"));
        assert_eq!(apply(&json!(true), "to_str").unwrap(), json!("true"));
        assert_eq!(apply(&json!("x"), "to_str").unwrap(), json!("x"));
        assert_eq!(apply(&json!(null), "to_str").unwrap(), Value::Null);
        assert!(apply(&json!({"a": 1}), "to_str").is_err());
    }

    #[test]
    fn wkt_point_keeps_lonlat_without_args() {
        let v = json!({"lon": 109.71458896665276, "lat": 24.465980918812978});
        assert_eq!(
            apply(&v, "wkt_point").unwrap(),
            json!("POINT(109.714589 24.4659809)")
        );
        // 数字字符串也认
        let v = json!({"lon": "109.714", "lat": "24.466"});
        assert_eq!(
            apply(&v, "wkt_point").unwrap(),
            json!("POINT(109.714 24.466)")
        );
        assert!(apply(&json!({"lon": 1}), "wkt_point").is_err());
        assert!(apply(&json!("x"), "wkt_point").is_err());
    }

    #[test]
    fn wkt_point_applies_affine_to_unity() {
        // 老 dtw 同一点：WGS84(109.71458896665276, 24.465980918812978)
        // → Unity(15.567486394840587, 108.76859723729379)
        let v = json!({"lon": 109.71458896665276, "lat": 24.465980918812978});
        let spec = "wkt_point(101358.15402896119,1028.7592569970438,-11145622.244827153,-938.7835384746468,110738.80560385383,-2606226.4877038845)";
        assert_eq!(
            apply(&v, spec).unwrap(),
            json!("POINT(15.567 108.767)")
        );
        assert!(apply(&v, "wkt_point(1,2,3)").is_err());
    }
}
