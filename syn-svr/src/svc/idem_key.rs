//! # 幂等键的事件指纹
//!
//! sink 给的 `X-Idempotency-Key` 是 `topic-partition-offset`，它只在**同一个 topic
//! 生命周期内**唯一。topic 一旦删除重建（换连接器、重置数据、迁移演练都会发生），
//! offset 会从 0 重来，同一把键就指向了另一条事件。
//!
//! 只按 offset 去重时，新事件会撞上旧台账里那条「已成功」的记录，被静默跳过 ——
//! 2026-12-16 懋特 beacon 的 98 条删除就是这样丢的：topic 在 12-15 23:53 重建过，
//! 台账里 offset 859 以后还是上一代 topic 的记录，当天的删除全部判成重复。
//!
//! 这里在键后追加事件内容指纹：偏移被复用时，只有**内容完全相同**的记录才判重，
//! 内容不同就按新记录处理。正常重投（sink 重试、手工重放同一批报文）内容不变，
//! 去重语义不受影响。
//!
//! 指纹用 FNV-1a 64 位，不引新依赖；它只用于「是不是同一条事件」，不做安全用途。

use serde_json::Value;

/// `syn_idem.idem_key` 是 varchar(255)，超长会让插入失败（台账静默丢一行）
const MAX_KEY_LEN: usize = 255;

/// 指纹位数（16 进制字符）
const FINGERPRINT_HEX_LEN: usize = 16;

/// 键前缀被压成摘要时的长度：给 `-{摘要}-{指纹}` 留足空间
const PREFIX_DIGEST_LEN: usize = 24;

/// # 组合幂等键
///
/// `key` 是 sink 给的 `topic-partition-offset`，`record` 是这条记录的值。
/// 结果长度一定不超过 [`MAX_KEY_LEN`]：键本身就超长时，前缀换成它自己的摘要，
/// 仍然保留「同一条事件 → 同一把键」的性质。
pub fn compose(key: &str, record: &Value) -> String {
    let fp = record_fingerprint(record);
    let candidate = format!("{key}-{fp}");
    if candidate.len() <= MAX_KEY_LEN {
        return candidate;
    }
    let prefix = digest(key.as_bytes(), PREFIX_DIGEST_LEN);
    format!("{prefix}-{fp}")
}

/// # 记录内容指纹
///
/// 取 `serde_json` 的规范化序列化结果（对象键有序），所以「同一事件换了空白/键序」
/// 仍算同一条；`null` 值与非对象也各有稳定结果。
pub fn record_fingerprint(record: &Value) -> String {
    let bytes = serde_json::to_vec(record).unwrap_or_default();
    digest(&bytes, FINGERPRINT_HEX_LEN)
}

/// # FNV-1a 64 位摘要（取前 `hex_len` 个 16 进制字符）
fn digest(bytes: &[u8], hex_len: usize) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let hex = format!("{hash:016x}");
    hex[..hex_len.min(hex.len())].to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn same_key_same_record_is_stable() {
        let key = "mt-beacon.beacon.bcon-0-969";
        let record = json!({"op": "d", "before": {"mac": "00:00:61:00:37:50"}});
        assert_eq!(compose(key, &record), compose(key, &record));
    }

    #[test]
    fn same_offset_different_record_gets_another_key() {
        // topic 重建后 offset 复用：删除事件和旧的新增事件必须区分开
        let key = "mt-beacon.beacon.bcon-0-969";
        let deletion = json!({"op": "d", "before": {"mac": "00:00:61:00:37:50"}});
        let insertion = json!({"op": "c", "after": {"mac": "00:00:61:00:37:50"}});
        assert_ne!(compose(key, &deletion), compose(key, &insertion));
    }

    #[test]
    fn field_order_does_not_change_fingerprint() {
        let key = "adm.adm.ADM_USER-0-41";
        let a: Value = serde_json::from_str(r#"{"op":"u","after":{"ID":1,"NAME":"x"}}"#).unwrap();
        let b: Value = serde_json::from_str(r#"{"after":{"NAME":"x","ID":1},"op":"u"}"#).unwrap();
        assert_eq!(compose(key, &a), compose(key, &b));
    }

    #[test]
    fn composed_key_never_exceeds_column_width() {
        let key = format!("{}-0-{}", "t".repeat(249), 123456789);
        let record = json!({"op": "u", "after": {"id": 1}});
        let composed = compose(&key, &record);
        assert!(composed.len() <= MAX_KEY_LEN, "{}", composed.len());
        // 压短之后仍然稳定
        assert_eq!(composed, compose(&key, &record));
    }

    #[test]
    fn fingerprint_length_is_fixed() {
        assert_eq!(record_fingerprint(&json!({})).len(), FINGERPRINT_HEX_LEN);
        assert_eq!(record_fingerprint(&Value::Null).len(), FINGERPRINT_HEX_LEN);
    }
}
