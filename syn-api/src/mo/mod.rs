//! `SeaORM` Entity（表结构映射）
//!
//! 实体与 `model/create-table-pgsql.sql` 对齐，列名、类型、可空性以模型和迁移为准。
//! 改表先改 LDM → PDM → DDL → 独立迁移，再回来改这里。

pub mod prelude;

pub mod syn_canvas_layout;
pub mod syn_cursor;
pub mod syn_datasource;
pub mod syn_delivery_log;
pub mod syn_error_group;
pub mod syn_error_group_instance;
pub mod syn_error_instance;
pub mod syn_idem;
pub mod syn_source;
pub mod syn_source_run;
pub mod syn_task;
pub mod syn_task_version;
