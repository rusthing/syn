// `SvcError` 是框架类型（含 anyhow/DAO/校验等大变体），业务层每个 `Result` 都会
// 触发 result_large_err；把错误装箱会改变框架约定的 `?` 转换链，得不偿失。
// ActiveModel 逐个 `Set` 是 SeaORM 的惯用写法，改成结构体初始化式反而看不清哪些列被改。
#![allow(clippy::result_large_err, clippy::field_reassign_with_default)]

//! # syn-svr
//!
//! 执行器进程。只做三件事：
//!
//! 1. 从 `syn_task` 读配置，维护一份不可变快照；
//! 2. 对 `POST /syn/sync/{topic}` 的每条记录选出该由哪个任务处理；
//! 3. 把五段的结论翻译成给 sink 的 HTTP 状态码。
//!
//! 它**不重试、不排队、不管死信**——那些是 sink 的 `http.retry.*` 与 Kafka Connect
//! 的 DLQ。执行器只回答一个问题：这条记录这次算成功、跳过、还是失败。
//!
//! 另有一条自拉链路：`poll` 按 `syn_source` 的间隔查源库，把行包成虚拟 topic 的记录，
//! 再走**同一个** `svc::sync_svc::handle`。自拉与 sink 推送只是「记录从哪来」不同，
//! 五段规则完全一致。

pub mod config;
pub mod dao;
pub mod db;
pub mod db_sink;
pub mod poll;
pub mod registry;
pub mod store;
pub mod svc;
pub mod transport;
pub mod web;
pub mod wkr;

/// 重新导出契约层：控制器与测试写 `crate::spec::TaskSpec`，不写 `syn_api::spec::TaskSpec`
pub use syn_api::*;

/// # 契约门禁：代码注册的路由 vs `data/route.jsonl` 声明
///
/// 判定与报错文案在框架里（`robotech::web::assert_route_declarations`），13 个
/// 服务共用一份实现。放在 `src/` 下的单元测试里：`ROUTE_SPEC_SLICE` 是
/// `distributed_slice` 静态，不随 rlib 链接进集成测试二进制，放 `tests/` 会
/// 让 `collect_route_specs()` 返回空集、门禁永远通过。
#[cfg(test)]
mod contract_gate {
    /// 路由路径前缀；与 `data/meta.jsonl` 里的 `svc`（登记归属）不是一回事
    const SERVICE: &str = "syn";

    #[test]
    fn 路由声明与代码注册双向相等() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/route.jsonl");
        let declared =
            std::fs::read_to_string(path).unwrap_or_else(|error| panic!("读取 {path}：{error}"));
        robotech::web::assert_route_declarations(SERVICE, &declared);
    }
}
