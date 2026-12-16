//! 错误分析 DAO。
//!
//! `#[dao]` 会在当前模块生成固定名称的注册符号，因此每个实体必须放在独立子模块，
//! 不能像普通手写类型那样平铺在同一文件。

mod group {
    use robotech::macros::dao;

    /// 错误问题组 DAO
    #[dao(
        unique_keys: [("fingerprint", "归并指纹")],
        like_columns: [Column::Code, Column::TaskName, Column::SourceName],
    )]
    pub struct SynErrorGroupDao;
}

mod instance {
    use robotech::macros::dao;

    /// 数据实例 DAO
    #[dao(
        unique_keys: [("task_id, instance_key", "任务与实例键")],
        like_columns: [Column::InstanceKey, Column::RecordKey],
    )]
    pub struct SynErrorInstanceDao;
}

mod group_instance {
    use robotech::macros::dao;

    /// 问题组实例关系 DAO
    #[dao(
        unique_keys: [("group_id, instance_id", "问题组与实例")],
        like_columns: [],
    )]
    pub struct SynErrorGroupInstanceDao;
}

mod source_run {
    use robotech::macros::dao;

    /// 抽取运行 DAO
    #[dao(
        like_columns: [Column::Topic, Column::SourceName, Column::ErrorCode],
    )]
    pub struct SynSourceRunDao;
}

pub use group::SynErrorGroupDao;
pub use group_instance::SynErrorGroupInstanceDao;
pub use instance::SynErrorInstanceDao;
pub use source_run::SynSourceRunDao;
