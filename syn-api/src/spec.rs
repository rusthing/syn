//! # 五段规则
//!
//! 一条记录的处理被拆成五段，每段都是一张表，段内没有分支：
//!
//! | 段 | 输入 → 输出 | 形态 |
//! |---|---|---|
//! | 匹配 [`Condition`] | 记录 → 是否命中 | 条件表，首命中即停 |
//! | 映射 [`Mapping`] | 记录 → 请求体 | 字段表 + 变换链 |
//! | 动作 [`Action`] | op → 一次 HTTP 调用 | 4 行矩阵 |
//! | 判定 [`Outcome`] | 响应 → 结论 | 有序规则表 |
//! | 校验 [`Guard`] | 请求体 → 放行/拒绝 | 断言表 |
//!
//! 五段之外的东西（传输层失败分类、重试、幂等、并发）**不在这里**，
//! 那些是执行器的固定语义，不可配置。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use utoipa::ToSchema;

use crate::issue::{SpecIssue, SpecIssueKind};

/// # 一个同步任务
///
/// 对应 `syn_task.spec`，整个结构一次性进 jsonb；`topic` / `sort_order` /
/// `enabled` / `exclusive` 另外提成关系列建索引，避免每个请求都反序列化一遍全表。
///
/// `id` / `name` 是**运行态字段**：不落进 `spec`，由快照加载时从 `syn_task` 的列注入。
/// 任务的身份是主键 `id`，人读的名字是 `name` —— 配置里没有第二套编码。
///
/// ## 示例
///
/// ```yaml
/// topic: dtw.dtw_region
/// sort_order: 100
/// enabled: true
/// target: { service: dtw-rs-svr, base: /dtw/region }
/// match:
///   - { field: "$.op", op: in, value: [c, r, u, d] }
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskSpec {
    /// 任务主键，加载时注入；序列化回 `spec` 时丢掉
    #[serde(skip)]
    pub id: i64,
    /// 任务名称，加载时注入，只用于日志与结果回显
    #[serde(skip)]
    pub name: String,
    /// 任务配置版本，加载时注入；0 表示运行上下文缺失，不向 spec JSON 写入
    #[serde(skip, default)]
    pub version: i32,
    /// 来源 topic（sink 侧 `topics` 里的名字）
    pub topic: String,
    /// 同一主题内的排序值，升序；首个命中即停
    ///
    /// 兼容旧配置的 `priority`：同一个语义改成了框架惯用的排序列名。
    #[serde(
        rename = "sort_order",
        alias = "priority",
        default = "default_sort_order"
    )]
    pub sort_order: i32,
    /// 停用后不参与匹配，但保留配置
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 下游地址，只有服务引用与相对路径，host 由服务发现给
    pub target: Target,
    /// 匹配条件（顶层合取，元素可以是分组）。空表示该 topic 的记录全部命中
    #[serde(rename = "match", default)]
    pub match_conds: Vec<Condition>,
    /// 命中本任务后是否停止匹配后续任务
    ///
    /// 默认 `true`（首命中即停）。一个记录要同步到多个下游时，把前面的任务设为
    /// `exclusive: false`，让它执行完继续往下走 —— 这是「一份数据多处同步」的表达方式，
    /// 比在一个任务里堆多个动作清晰：每个下游有自己的映射、判定与死信分类。
    #[serde(default = "default_true")]
    pub exclusive: bool,
    /// 字段映射
    pub mapping: Mapping,
    /// op → 调用
    #[serde(default)]
    pub actions: Vec<Action>,
    /// 发送前守卫
    #[serde(default)]
    pub guards: Vec<Guard>,
    /// 响应判定，有序
    ///
    /// 老形状，只读兼容：加载时若 `rules` 为空则由它映射（见 [`TaskSpec::verdict_rules`]）。
    /// 序列化时为空就不写，避免和 `rules` 同时出现在库里。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outcomes: Vec<Outcome>,
    /// 判定语句树（新形状），优先于 `outcomes`
    ///
    /// 为空时沿用 `outcomes` 的扁平写法；两者都写属于配置错误，校验会拦。
    /// 保存时只写这一项 —— 存两种形状必然漂移，`topic` / `sort_order` 已经吃过一次亏。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
}

/// # 投递方式
///
/// 五段是纯函数，产出「一行要写出去的字段」；**怎么出去**由这里决定。
/// 两种方式的区别只在最后一步，匹配/映射/校验/判定四段完全共用。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetKind {
    /// 调下游 HTTP 接口（默认）
    #[default]
    Http,
    /// 直写下游库表（`insert ... on conflict`）
    Db,
}

/// # 冲突处理（DB 直写）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnConflict {
    /// 冲突时覆盖其余列（等价 upsert）。默认
    #[default]
    Update,
    /// 冲突时什么也不做（已有行原样保留）
    Nothing,
    /// 冲突时报错，交给判定段分类
    Error,
}

/// # 目标不存在时（DB 直写）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnMissing {
    /// 按 `on_conflict` 插入/覆盖（默认，原行为）
    #[default]
    Insert,
    /// 只更新已有行：目标表没有该冲突键时不插入，影响 0 行
    ///
    /// 反向同步用：只把变更回写到下游已有的镜像行，不把源端种子/新建数据补造进下游。
    Skip,
}

/// # 下游目标
///
/// `kind = http` 时只有 `service` / `base`，`service` 只作为服务发现/配置的键，
/// **不拼成 URL**；真正的 host 由执行器按环境解析，这样同一份配置在开发和线上都成立。
///
/// `kind = db` 时只有 `datasource` / `table` / `key` / `on_conflict` / `on_missing` /
/// `version_column`：表名与列名走白名单（启动时从 `information_schema` 读），
/// 值一律绑参数，绝不拼接 SQL 片段。
///
/// 两种形态共用一个结构而不是拆成 enum，是为了让「改投递方式」只改一个 `kind`
/// 字段 —— 拆 enum 会让 `<` 之外的字段全部消失，编辑器的表单也得多一套。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Target {
    /// 投递方式
    #[serde(default)]
    pub kind: TargetKind,
    /// 目标服务名，如 `dtw-rs-svr`（`kind = http` 必填）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub service: String,
    /// 路径前缀，必须以 `/` 开头（`kind = http` 必填）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base: String,
    /// 数据源名，对应 `syn_datasource` 表的 `code`（`kind = db` 必填；
    /// 表里没有时回退 `[syn.datasources.<name>]`，见 `db_sink` 的模块文档）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datasource: Option<String>,
    /// 目标表，`schema.table` 或 `table`（`kind = db` 必填）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    /// 冲突键列（`kind = db` 必填）：`c` / `r` / `u` 走 `on conflict`，`d` 按它删除
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub key: Vec<String>,
    /// 冲突处理方式
    #[serde(default)]
    pub on_conflict: OnConflict,
    /// 目标行不存在时（`kind = db`）：默认 `insert`；`skip` 只更新已有行
    #[serde(default)]
    pub on_missing: OnMissing,
    /// 版本守卫列（`kind = db`）：仅当传入值 > 目标行当前值（NULL 按 0）才更新；
    /// 相等/更旧影响 0 行。用于双向同步把「同版本回环/旧事件重放」静默挡掉。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_column: Option<String>,
}

impl Default for Target {
    fn default() -> Self {
        Self {
            kind: TargetKind::Http,
            service: String::new(),
            base: String::new(),
            datasource: None,
            table: None,
            key: Vec::new(),
            on_conflict: OnConflict::Update,
            on_missing: OnMissing::Insert,
            version_column: None,
        }
    }
}

/// # DB 直写目标（校验过的投影）
///
/// 从 [`Target`] 投影出来，字段保证非空且标识符合法。执行器只认这个结构，
/// 不再从 `Target` 里四处 `unwrap`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbTarget {
    /// 数据源名
    pub datasource: String,
    /// 目标表
    pub table: String,
    /// 冲突键列
    pub key: Vec<String>,
    /// 冲突处理方式
    pub on_conflict: OnConflict,
    /// 目标不存在时：插入或只更新已有行
    pub on_missing: OnMissing,
    /// 版本守卫列
    pub version_column: Option<String>,
}

impl Target {
    /// 是否直写数据库
    pub fn is_db(&self) -> bool {
        self.kind == TargetKind::Db
    }

    /// 投影成 DB 目标。字段缺失或标识符非法时返回 `None`（保存时已校验，
    /// 这里再判一次是为了「库里存着老配置」的情况不 panic）
    pub fn db(&self) -> Option<DbTarget> {
        if !self.is_db() {
            return None;
        }
        let datasource = self.datasource.as_deref()?.trim();
        let table = self.table.as_deref()?.trim();
        if !is_qualified_ident(table) || self.key.is_empty() {
            return None;
        }
        if !self.key.iter().all(|k| is_ident(k)) {
            return None;
        }
        let version_column = self
            .version_column
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty());
        if let Some(vc) = version_column
            && !is_ident(vc)
        {
            return None;
        }
        Some(DbTarget {
            datasource: datasource.to_string(),
            table: table.to_string(),
            key: self.key.clone(),
            on_conflict: self.on_conflict,
            on_missing: self.on_missing,
            version_column: version_column.map(str::to_string),
        })
    }
}

/// 目标库标识符（表名 / 冲突键列名）：大小写都收。
///
/// 写库时一律按方言包引号（见 `syn-svr/src/db/dialect.rs`），加了引号大小写原样保留，
/// 所以 `WS_PERSON` / `ID` 这类大写名字能直接落到真实表上；这里只挡引号、分号、空格
/// 这类会破坏语句结构的字符。
fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `table` 或 `schema.table`
fn is_qualified_ident(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    matches!(parts.len(), 1 | 2) && parts.iter().all(|p| is_ident(p))
}

/// # 断言（条件树的叶子）
///
/// 五段里所有条件最终都是这个形状：取值 + 操作符 + 期望值。
/// 组合交给 [`Condition`]，叶子本身不含逻辑连接词 —— 这是「配置」与「脚本」的分界。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Assert {
    /// JSONPath，如 `$.after.polygon_location.wkb`；`None` 表示对 HTTP 状态码断言
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// 操作符
    pub op: Operator,
    /// 期望值。`exists` / `absent` / `present` 不需要
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    /// 取值来源。`None` 表示继承所在规则的作用域（匹配段恒为记录）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
}

/// # 条件节点
///
/// 三段（匹配 / 守卫 / 判定）共用一棵布尔树，**条件数组本身就是根节点 AND**。
/// 叶子沿用老格式的 `Assert`，所以存量配置（一层断言数组）反序列化后完全等价，
/// 一行 JSON 都不用迁移；需要「或」时把若干叶子塞进 `any` 分组。
///
/// 不引入表达式语言：这仍然是数据，保存期能逐节点校验、UI 能逐行编辑，
/// 前后端也能各写一份同构求值。写成 `status == 200 && $.result > 0` 那样的字符串
/// 会把错误从保存期推到运行期，还要沙箱，不是这里要的复杂度。
///
/// ```json
/// [
///   { "op": "eq", "value": 200 },
///   { "any": [
///       { "scope": "body", "field": "$.extra.code", "op": "eq", "value": "OK" },
///       { "scope": "body", "field": "$.extra.code", "op": "absent" }
///   ]}
/// ]
/// ```
/// `all` 分组：子节点全部满足
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AllGroup {
    pub all: Vec<Condition>,
}

/// `any` 分组：任意一条满足
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnyGroup {
    pub any: Vec<Condition>,
}

/// `not` 分组。编辑器固定给一个 `{ "all": [...] }` 当内容，运行时接受任意节点
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotGroup {
    pub not: Box<Condition>,
}

/// 分组结构单独定义并带 `deny_unknown_fields`：`{"any": [...], "op": "eq"}` 这种
/// 半分组半叶子的畸形 JSON 不该被静默吞掉一半字段（serde 不支持把该属性挂在
/// enum variant 上，所以绕一层 newtype）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Condition {
    All(AllGroup),
    Any(AnyGroup),
    Not(NotGroup),
    /// 叶子断言（老格式）
    Assert(Assert),
}

/// 条件树尺寸上限：配置是数据不是脚本，但手改 JSON 也不该能长出把保存与求值
/// 拖垮的树。超过上限在保存期就拦，不让运行期递归。
pub const MAX_CONDITION_DEPTH: usize = 8;
pub const MAX_CONDITION_NODES: usize = 200;

/// 判定语句的嵌套上限。三层已经覆盖「按状态码分流 → 再看 msg → 再看某个业务字段」，
/// 再深就是拿配置写脚本了：读的人已经无法在脑子里展开，不如把外层条件前移。
pub const MAX_RULE_DEPTH: usize = 3;

/// # 操作符
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operator {
    /// 相等（数字按数值比较，`1` 等于 `1.0`）
    Eq,
    /// 不相等
    Ne,
    /// 属于集合
    In,
    /// 不属于集合
    NotIn,
    /// 路径存在且不为 null
    Exists,
    /// 路径不存在或为 null
    Absent,
    /// 存在且非空白字符串
    Present,
    /// 字符串前缀
    StartsWith,
    /// 字符串包含。**只用于分类型判定**，不用于流程控制
    Contains,
    /// 正则。同上，且编译失败按不匹配处理
    Regex,
    /// 数值大于
    Gt,
    /// 数值大于等于
    Gte,
    /// 数值小于
    Lt,
    /// 数值小于等于
    Lte,
}

impl Operator {
    /// 是否需要 `value`
    pub fn needs_value(self) -> bool {
        !matches!(self, Self::Exists | Self::Absent | Self::Present)
    }

    /// 是否是「文本散文匹配」类操作符。编辑器要为此类规则标黄，提示上游补错误码
    pub fn is_textual(self) -> bool {
        matches!(self, Self::Contains | Self::Regex)
    }
}

/// # 取值作用域
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// 原始变更记录（sink 送进来的 payload）
    Record,
    /// 报文体：守卫段是映射后的请求体，判定段是下游返回的响应体
    Body,
    /// HTTP 状态码
    Status,
}

/// # 字段映射
///
/// 「来源为 null 怎么办」是**逐行**决定的，见 [`MappingRow::on_null`]：同一张表里
/// 有的字段缺了就该省略（让下游保留原值），有的字段缺了必须显式写 null。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mapping {
    /// 映射行
    pub rows: Vec<MappingRow>,
}

/// # 一行映射
///
/// `from` 与 `const` 二选一。变换链按顺序执行，前一个的输出是后一个的输入。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MappingRow {
    /// 目标字段名
    pub to: String,
    /// 取值路径
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// 常量
    #[serde(rename = "const", default, skip_serializing_if = "Option::is_none")]
    pub const_value: Option<Value>,
    /// 变换链，元素形如 `trim` 或 `truncate(100)`
    #[serde(rename = "fn", default, skip_serializing_if = "Vec::is_empty")]
    pub transforms: Vec<String>,
    /// 变换后为空时的处理
    #[serde(default)]
    pub on_empty: OnEmpty,
    /// 来源为 null（含路径不存在）时的处理。**不跑变换链**，直接按这里决定
    #[serde(default)]
    pub on_null: OnNull,
    /// 兜底值：`on_null = fallback` 时，来源为 null / 路径不存在就写这个值；
    /// 其它策略下忽略
    #[serde(rename = "default", default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    /// 变换失败时的处理。`None` 表示按 fatal 处理（`TRANSFORM_ERROR`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_error: Option<OnError>,
}

/// # 来源为 null 时怎么处理
///
/// 与 [`OnEmpty`] 分开：空值是「有值但为空」，null 是「根本没有值」。取不到值的
/// 字段往下游发什么，逐字段差异很大，所以这里做成行级策略而不是全局开关。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnNull {
    /// 省略该字段。默认行为：下游收不到这个键，通常等于「保持原值」
    #[default]
    Omit,
    /// 显式写 null。要让下游清空字段时必须选这个
    Keep,
    /// 写入该行 `default` 指定的兜底值。选这一档时 `default` 必填，由校验段保证
    Fallback,
}

/// # 变换结果为空
///
/// 只在「经过变换链之后变成空」时生效；来源本身就是 null 走 [`OnNull`]，
/// 不会再跑变换链。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnEmpty {
    /// 原样写入空值（空串就发空串）。默认行为，与老脚本一致
    #[default]
    Keep,
    /// 回退到变换前的原值（去掉后缀去空了就别去）
    KeepOriginal,
    /// 省略该字段
    Omit,
    /// 写成 null
    Null,
}

/// # 变换失败
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnError {
    /// 结论，通常 `fatal`
    pub verdict: Verdict,
    /// 分类码，进死信
    pub code: String,
}

/// # 一次 HTTP 调用
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    /// 对应的变更操作，四种之一，必填
    ///
    /// 这不是「只能处理 CDC」：自拉数据（poll）的每一行本身就是快照读，
    /// 用 `r` 表达。四种之外的差异属于「另一个任务」，用 match 条件区分，
    /// 不要在同一个动作上挂条件 —— 那样同一件事会有两种配法。
    pub op: Op,
    /// 方法
    pub method: Method,
    /// 相对 `target.base` 的路径，可为空。
    ///
    /// 路径里可写 `{name}` 占位符，由 [`Action::path_bindings`] 按绑定取值展开；
    /// 取不到值的占位符保留原样（避免拼出半截 URL），与 query 的「取不到不拼」不同。
    #[serde(default)]
    pub path: String,
    /// 请求体来源
    #[serde(default)]
    pub body: BodyMode,
    /// 路径参数：把 `path` 里的 `{name}` 展开成记录上的取值（用于 `DELETE /{base}/{id}`
    /// 这类 Path 取主键的接口）。取值按路径段编码，不进 query。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path_bindings: Vec<Binding>,
    /// 查询参数
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub query: Vec<Binding>,
    /// 请求头
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<Header>,
}

/// # 变更操作
///
/// `R` 是快照读，**必须显式配置**，不能靠「没写就当 C」：
/// 下游区分不了快照重放时，两者的路径与语义可能不同。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    /// 新增
    C,
    /// 快照读
    R,
    /// 修改
    U,
    /// 删除
    D,
}

impl Op {
    /// 全部操作，用于校验动作矩阵是否完整
    pub const ALL: [Self; 4] = [Self::C, Self::R, Self::U, Self::D];

    /// 单字符表示
    pub fn as_str(self) -> &'static str {
        match self {
            Self::C => "c",
            Self::R => "r",
            Self::U => "u",
            Self::D => "d",
        }
    }
}

/// # HTTP 方法
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    /// POST
    Post,
    /// PUT
    Put,
    /// PATCH
    Patch,
    /// DELETE
    Delete,
    /// GET
    Get,
}

impl Method {
    /// 大写字符串
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Get => "GET",
        }
    }
}

/// # 请求体来源
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyMode {
    /// 发送映射结果
    #[default]
    Mapped,
    /// 不发送
    None,
    /// 原样透传整条记录
    Raw,
}

/// # 字段绑定（query 参数）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Binding {
    /// 参数名
    pub name: String,
    /// 取值路径
    pub from: String,
}

/// # 请求头绑定
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Header {
    /// 头名
    pub name: String,
    /// 取值路径
    pub from: String,
    /// 取不到时的兜底
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

/// # 发送前守卫
///
/// 只回答「这条能不能发」。断言默认对**记录**求值；要检查映射之后的请求体
/// （比如清洗完的姓名是否为空），在断言上写 `scope: body`。
///
/// 「这条要不要同步」属于匹配，「字段带不带」属于映射，都不在这里重复。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Guard {
    /// 适用条件；不满足则整条守卫跳过
    ///
    /// 默认对记录求值，写 `scope: body` 时对本任务的映射后请求体求值（与 `assert` 一致）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Assert>,
    /// 条件（顶层合取，元素可以是分组）
    #[serde(rename = "assert")]
    pub asserts: Vec<Condition>,
    /// 不通过时的结论与文案
    pub on_fail: OnFail,
}

/// # 守卫不通过
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnFail {
    /// 结论，只允许 `fatal` / `skip`
    pub verdict: Verdict,
    /// 分类码
    pub code: String,
    /// 人话消息，`{path}` 会被替换成实际值，直接进死信 detail
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// # 判定规则
///
/// 有序，第一条命中即停。最后一条必须是兜底（只由不带 `field` 的叶子组成，
/// 不含 any / not 分组），否则「响应不认识」会被静默当成功。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Outcome {
    /// 作用域，条件里的叶子断言默认继承
    pub scope: Scope,
    /// 条件（顶层合取，元素可以是分组）
    #[serde(rename = "assert")]
    pub asserts: Vec<Condition>,
    /// 结论
    pub verdict: Verdict,
    /// 分类码，进死信与前端「能否改报文重投」
    #[serde(default)]
    pub code: String,
}

/// # 判定语句
///
/// 判定段是一串按顺序执行的语句，**首个命中即返回**。语句只有三种：`if` 的
/// else-if 链就是 `branches` 里连续的项，`switch` 只是「按一个字段的值分流」的同义写法，
/// `outcome` 是叶子结论。学三个概念就够，不再有第四种语法。
///
/// 分支体（`then` / `default`）里放的还是语句列表，**嵌套因此不需要单独语法**：
/// 块里放块即可。代价是必须内建一条约束：每个分支体都要以「必然给出结论」的语句
/// 收尾（叶子结论 / 带 else 的 if / 带 default 的 switch），否则「命中了一半却没有
/// 结论」会让响应掉进 `UNCLASSIFIED` —— 这正是校验拦的东西。
///
/// 老配置用扁平的 `outcomes`，加载时由 [`TaskSpec::verdict_rules`] 映射成一串 `If`；
/// 保存时只写 `rules`，`outcomes` 从此是只读兼容入口（映射见同一个函数）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Rule {
    /// 条件分支：`branches` 依序求值，最后一项 `assert` 为空的当 else
    If {
        /// 至少一项
        branches: Vec<Branch>,
    },
    /// 按一个字段的值分流
    Switch {
        /// 判别字段（JSON 路径）
        on: String,
        /// 判别字段的作用域，缺省 `body`（判定段的 body 是响应体）
        #[serde(default = "default_body_scope")]
        scope: Scope,
        /// 取值臂，任一枚举值相等即命中
        cases: Vec<CaseArm>,
        /// 兜底臂，必须非空
        #[serde(default)]
        default: Vec<Rule>,
    },
    /// 叶子结论
    Outcome {
        /// 结论
        verdict: Verdict,
        /// 分类码，进死信与前端「能否改报文重投」
        #[serde(default, skip_serializing_if = "String::is_empty")]
        code: String,
    },
}

/// # `if` 的一个分支
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Branch {
    /// 条件（顶层合取，元素可以是分组）；为空表示「其余全部」，只能出现在最后
    #[serde(rename = "assert", default)]
    pub asserts: Vec<Condition>,
    /// 条件里叶子断言的默认作用域，缺省 `body`
    #[serde(default = "default_body_scope")]
    pub scope: Scope,
    /// 命中后执行的语句，必须以「必然给出结论」的语句收尾
    #[serde(default)]
    pub then: Vec<Rule>,
}

/// # `switch` 的一个取值臂
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseArm {
    /// 命中的取值集合（相等即命中），不允许为空
    pub values: Vec<serde_json::Value>,
    /// 命中后执行的语句，必须以「必然给出结论」的语句收尾
    #[serde(default)]
    pub then: Vec<Rule>,
}

fn default_body_scope() -> Scope {
    Scope::Body
}

/// # 结论
///
/// 执行器把结论翻译成给 sink 的 HTTP 状态码，**自己从不重试**：
/// 重试预算只存在于 sink 的 `http.retry.*`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// 成功，提交 offset
    Success,
    /// 跳过（快照重放的重复主键等噪音），提交 offset，记日志
    Skip,
    /// 确定性失败，直接进 DLQ
    Fatal,
    /// 可重试，翻译成 503 交还 sink
    Retriable,
}

impl Verdict {
    /// 返回给 sink 的 HTTP 状态码
    pub fn http_status(self) -> u16 {
        match self {
            Self::Success | Self::Skip => 200,
            Self::Fatal => 400,
            Self::Retriable => 503,
        }
    }

    /// 小写表示
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Skip => "skip",
            Self::Fatal => "fatal",
            Self::Retriable => "retriable",
        }
    }
}

/// # 变换名白名单
///
/// 封闭集合：新增变换要改代码发版，不允许从配置里演化。
/// 这是数据正确性的最后一道闸，配置层只能选、不能写。
pub const TRANSFORMS: [&str; 16] = [
    "trim",
    "strip_nul",
    "strip_suffix",
    "strip_prefix",
    "truncate",
    "to_bool_01",
    "wkb_to_wkt",
    "to_ms",
    "shift_ms",
    "upper",
    "lower",
    "map_enum",
    "to_str",
    "wkt_point",
    "now_ms",
    "now_sec",
];

fn default_true() -> bool {
    true
}

fn default_sort_order() -> i32 {
    100
}

impl TaskSpec {
    /// # 结构校验
    ///
    /// 只查「配置自相矛盾」，不查业务对错。返回的每条都带 `path`，
    /// 编辑器可以直接定位到单元格。
    pub fn validate(&self) -> Result<(), Vec<SpecIssue>> {
        let mut issues = Vec::new();

        if self.topic.trim().is_empty() {
            issues.push(SpecIssue::new(
                "topic",
                SpecIssueKind::Missing,
                "topic 不能为空",
            ));
        }
        match self.target.kind {
            TargetKind::Http => {
                if self.target.service.trim().is_empty() {
                    issues.push(SpecIssue::new(
                        "target.service",
                        SpecIssueKind::Missing,
                        "目标服务不能为空：host 由服务发现提供，这里只写服务名",
                    ));
                }
                if !self.target.base.starts_with('/') {
                    issues.push(SpecIssue::new(
                        "target.base",
                        SpecIssueKind::Invalid,
                        "路径前缀必须以 / 开头",
                    ));
                }
            }
            TargetKind::Db => {
                if self
                    .target
                    .datasource
                    .as_deref()
                    .unwrap_or("")
                    .trim()
                    .is_empty()
                {
                    issues.push(SpecIssue::new(
                        "target.datasource",
                        SpecIssueKind::Missing,
                        "db 目标必须写数据源名（对应控制台里的数据源编码）",
                    ));
                }
                match self.target.table.as_deref() {
                    None => issues.push(SpecIssue::new(
                        "target.table",
                        SpecIssueKind::Missing,
                        "db 目标必须写目标表",
                    )),
                    Some(t) if !is_qualified_ident(t.trim()) => issues.push(SpecIssue::new(
                        "target.table",
                        SpecIssueKind::Invalid,
                        "表名只能是「表」或「模式.表」，字母（大小写）/数字/下划线",
                    )),
                    Some(_) => {}
                }
                if self.target.key.is_empty() {
                    issues.push(SpecIssue::new(
                        "target.key",
                        SpecIssueKind::Missing,
                        "db 目标必须写冲突键：没有它无法 upsert，也无法删除",
                    ));
                }
                for (i, k) in self.target.key.iter().enumerate() {
                    if !is_ident(k) {
                        issues.push(SpecIssue::new(
                            format!("target.key[{i}]"),
                            SpecIssueKind::Invalid,
                            "键列名只能是字母（大小写）/数字/下划线",
                        ));
                    }
                }
                if self.target.on_missing == OnMissing::Skip
                    && self.target.on_conflict != OnConflict::Update
                {
                    issues.push(SpecIssue::new(
                        "target.on_missing",
                        SpecIssueKind::Conflict,
                        "on_missing=skip（只更新已有行）只支持 on_conflict=update",
                    ));
                }
                if let Some(vc) = self.target.version_column.as_deref() {
                    let vc = vc.trim();
                    if !is_ident(vc) {
                        issues.push(SpecIssue::new(
                            "target.version_column",
                            SpecIssueKind::Invalid,
                            "版本守卫列只能是字母（大小写）/数字/下划线",
                        ));
                    } else {
                        if self.target.on_conflict != OnConflict::Update {
                            issues.push(SpecIssue::new(
                                "target.version_column",
                                SpecIssueKind::Conflict,
                                "版本守卫只支持 on_conflict=update：覆盖时才需要比较新旧版本",
                            ));
                        }
                        if !self.mapping.rows.iter().any(|r| r.to == vc) {
                            issues.push(SpecIssue::new(
                                "target.version_column",
                                SpecIssueKind::Missing,
                                format!("版本守卫列 {vc} 必须出现在映射里（传入值才能与目标比较）"),
                            ));
                        }
                        if self.target.key.iter().any(|k| k == vc) {
                            issues.push(SpecIssue::new(
                                "target.version_column",
                                SpecIssueKind::Conflict,
                                "版本守卫列不能同时是冲突键",
                            ));
                        }
                    }
                }
            }
        }

        self.validate_conditions("match", &self.match_conds, Scope::Record, &mut issues);
        self.validate_mapping(&mut issues);
        self.validate_actions(&mut issues);
        self.validate_guards(&mut issues);
        self.validate_outcomes(&mut issues);
        self.validate_rules(&mut issues);
        self.validate_db_verdict(&mut issues);

        if issues.is_empty() {
            Ok(())
        } else {
            Err(issues)
        }
    }

    /// 顶层条件数组恒为 AND；分组由 `validate_condition` 递归下去
    fn validate_conditions(
        &self,
        path: &str,
        conds: &[Condition],
        default: Scope,
        issues: &mut Vec<SpecIssue>,
    ) {
        let mut count = 0usize;
        for (i, c) in conds.iter().enumerate() {
            validate_condition(&format!("{path}[{i}]"), c, default, 0, &mut count, issues);
        }
    }

    fn validate_mapping(&self, issues: &mut Vec<SpecIssue>) {
        if self.mapping.rows.is_empty() {
            issues.push(SpecIssue::new(
                "mapping.rows",
                SpecIssueKind::Missing,
                "至少要有一行映射，否则请求体恒为空",
            ));
        }
        let mut seen = Vec::new();
        for (i, row) in self.mapping.rows.iter().enumerate() {
            let at = format!("mapping.rows[{i}]");
            if row.to.trim().is_empty() {
                issues.push(SpecIssue::new(
                    &at,
                    SpecIssueKind::Missing,
                    "目标字段不能为空",
                ));
            }
            if seen.contains(&row.to) {
                issues.push(SpecIssue::new(
                    &at,
                    SpecIssueKind::Conflict,
                    format!("目标字段 {} 重复", row.to),
                ));
            }
            seen.push(row.to.clone());

            match (row.from.is_some(), row.const_value.is_some()) {
                (true, true) => issues.push(SpecIssue::new(
                    &at,
                    SpecIssueKind::Conflict,
                    "from 与 const 只能有一个",
                )),
                (false, false) => issues.push(SpecIssue::new(
                    &at,
                    SpecIssueKind::Missing,
                    "from 与 const 必须有一个",
                )),
                _ => {}
            }
            if row.const_value.is_some() && !row.transforms.is_empty() {
                issues.push(SpecIssue::new(
                    &at,
                    SpecIssueKind::Conflict,
                    "常量行不需要变换：变换链会让常量失去「常量」的意义",
                ));
            }
            // 常量是字面量，不解析 JSONPath：把 `$.after.xxx` 填进 const 会被原样发给下游，
            // 数字/布尔字段直接反序列化失败。拦住这种 from/const 串位的配置。
            if let Some(c) = &row.const_value
                && let Some(s) = c.as_str()
                && s.trim_start().starts_with("$.")
            {
                issues.push(SpecIssue::new(
                    &at,
                    SpecIssueKind::Conflict,
                    "常量值写成了取值路径（$.…）：常量是字面量、不会解析路径，请改用 from 取值",
                ));
            }
            if row.on_null == OnNull::Fallback && row.default.is_none() {
                issues.push(SpecIssue::new(
                    &at,
                    SpecIssueKind::Missing,
                    "on_null=fallback 时必须填 default 兜底值",
                ));
            }
            // `default` 是字面量兜底，不走变换链。把变换名（如 now_ms）填进来会被当成
            // 字符串原样下发，数字字段反序列化失败。时间戳兜底传数字 0：下游 DAO 把 0
            // 视同未设置并补当前时间；变换名属于 fn 链，不放在这里。
            if row.on_null == OnNull::Fallback
                && let Some(d) = &row.default
                && let Some(s) = d.as_str()
                && TRANSFORMS.contains(&s.split('(').next().unwrap_or("").trim())
            {
                issues.push(SpecIssue::new(
                    &at,
                    SpecIssueKind::Invalid,
                    "兜底值是字面量，不能填变换名；时间戳兜底传数字 0（下游服务端补当前时间），变换名放到 fn 链",
                ));
            }
            for (k, t) in row.transforms.iter().enumerate() {
                let name = t.split('(').next().unwrap_or("").trim();
                if !TRANSFORMS.contains(&name) {
                    issues.push(SpecIssue::new(
                        format!("{at}.fn[{k}]"),
                        SpecIssueKind::UnknownTransform,
                        format!("未注册的变换 {name}：变换是封闭集合，新增需改代码"),
                    ));
                }
            }
        }
    }

    fn validate_actions(&self, issues: &mut Vec<SpecIssue>) {
        // db 直写没有动作段：op 由记录自带，写库形状由 target.on_conflict 决定，
        // 动作里的 method / path / query / headers 一个都没有消费者。留着它只会
        // 得到一份永远不读的配置（改半天 path 也不生效），保存期就拒。
        if self.target.is_db() {
            if !self.actions.is_empty() {
                issues.push(SpecIssue::new(
                    "actions",
                    SpecIssueKind::Invalid,
                    "db 直写不读动作：op 由记录自带、写库形状由 target.on_conflict 决定，把动作清空",
                ));
            }
            return;
        }
        if self.actions.is_empty() {
            issues.push(SpecIssue::new(
                "actions",
                SpecIssueKind::Missing,
                "至少要有一个动作，否则任务无法发出任何请求",
            ));
        }
        let mut seen: Vec<Op> = Vec::new();
        for (i, a) in self.actions.iter().enumerate() {
            let at = format!("actions[{i}]");
            if seen.contains(&a.op) {
                issues.push(SpecIssue::new(
                    &at,
                    SpecIssueKind::Conflict,
                    format!("op={} 重复", a.op.as_str()),
                ));
            }
            seen.push(a.op);
            if a.body == BodyMode::Mapped && self.mapping.rows.is_empty() {
                issues.push(SpecIssue::new(
                    &at,
                    SpecIssueKind::Conflict,
                    "body=mapped 但没有任何映射行",
                ));
            }
            if self.target.kind == TargetKind::Http
                && a.method == Method::Get
                && a.body != BodyMode::None
            {
                issues.push(SpecIssue::new(
                    &at,
                    SpecIssueKind::Invalid,
                    "GET 不应带请求体",
                ));
            }
            // 路径占位符必须有同名路径绑定，否则展开时取不到值会把 `{id}` 原样留在 URL 里
            let declared: std::collections::HashSet<&str> =
                a.path_bindings.iter().map(|b| b.name.as_str()).collect();
            for placeholder in extract_path_placeholders(&a.path) {
                if !declared.contains(placeholder) {
                    issues.push(SpecIssue::new(
                        &at,
                        SpecIssueKind::Invalid,
                        format!("路径占位符 {{{placeholder}}} 没有在 path_bindings 里绑定取值"),
                    ));
                }
            }
        }
        // 快照重放是最容易被漏掉的一条：漏了它，历史数据永远补不上，而且不报错
        if !seen.contains(&Op::R) {
            issues.push(SpecIssue::new(
                "actions",
                SpecIssueKind::Invalid,
                "未配置 r（快照读）动作，快照重放的记录会找不到动作",
            ));
        }
    }

    fn validate_guards(&self, issues: &mut Vec<SpecIssue>) {
        for (i, g) in self.guards.iter().enumerate() {
            let at = format!("guards[{i}]");
            if g.asserts.is_empty() {
                issues.push(SpecIssue::new(
                    &at,
                    SpecIssueKind::Missing,
                    "守卫没有断言，等于没写",
                ));
            }
            if !matches!(g.on_fail.verdict, Verdict::Fatal | Verdict::Skip) {
                issues.push(SpecIssue::new(
                    format!("{at}.on_fail.verdict"),
                    SpecIssueKind::Invalid,
                    "守卫的结论只能是 fatal 或 skip",
                ));
            }
            if let Some(w) = &g.when {
                validate_assert(&format!("{at}.when[0]"), w, Scope::Record, issues);
            }
            self.validate_conditions(&format!("{at}.asserts"), &g.asserts, Scope::Record, issues);
        }
    }

    fn validate_outcomes(&self, issues: &mut Vec<SpecIssue>) {
        if !self.rules.is_empty() {
            if !self.outcomes.is_empty() {
                issues.push(SpecIssue::new(
                    "outcomes",
                    SpecIssueKind::Invalid,
                    "判定同时写了 outcomes 与 rules：保存只认 rules，把 outcomes 删掉",
                ));
            }
            return;
        }
        if self.outcomes.is_empty() {
            issues.push(SpecIssue::new(
                "outcomes",
                SpecIssueKind::Missing,
                "没有判定规则：响应将无法分类",
            ));
            return;
        }
        for (i, o) in self.outcomes.iter().enumerate() {
            self.validate_conditions(
                &format!("outcomes[{i}].asserts"),
                &o.asserts,
                o.scope,
                issues,
            );
        }
        let last = self.outcomes.last().expect("已判空");
        let is_fallback = last.asserts.iter().all(is_fallback_condition);
        if !is_fallback {
            issues.push(SpecIssue::new(
                format!("outcomes[{}]", self.outcomes.len() - 1),
                SpecIssueKind::Invalid,
                "最后一条必须是兜底规则（不带 field）：响应不认识时必须失败，不能静默成功",
            ));
        }
    }

    /// 判定语句树的校验。`outcomes` 与 `rules` 只会活下来一个（见 `validate_outcomes`）。
    fn validate_rules(&self, issues: &mut Vec<SpecIssue>) {
        if self.rules.is_empty() {
            return;
        }
        self.validate_rule_block("rules", &self.rules, 0, issues);
    }

    /// # db 直写的判定：输入只有一个合成的数
    ///
    /// 执行器的 `execute_db` 把写库结果包成 `200 + {"affected": n}` 再交给判定段，所以
    /// status 恒为 200、记录恒为空、响应体只有 `affected` 一个字段。在这里写
    /// status / record 作用域，或者盯别的响应字段，得到的都是恒真或恒假的死配置：
    /// 恒假的还会让整串规则不命中，运行时落到 `UNCLASSIFIED` 致命。保存期就拦掉。
    ///
    /// http 目标不受影响：它判的是下游真实响应，什么都可能出现在里面。
    fn validate_db_verdict(&self, issues: &mut Vec<SpecIssue>) {
        if !self.target.is_db() {
            return;
        }
        if !self.rules.is_empty() {
            self.check_db_block("rules", &self.rules, issues);
            return;
        }
        for (i, o) in self.outcomes.iter().enumerate() {
            let at = format!("outcomes[{i}].asserts");
            for (j, c) in o.asserts.iter().enumerate() {
                self.check_db_condition(&format!("{at}[{j}]"), c, o.scope, issues);
            }
        }
    }

    /// 语句块递归：只查作用域，结构校验仍归 [`Self::validate_rule_block`]
    fn check_db_block(&self, at: &str, block: &[Rule], issues: &mut Vec<SpecIssue>) {
        for (i, rule) in block.iter().enumerate() {
            let rat = format!("{at}[{i}]");
            match rule {
                Rule::Outcome { .. } => {}
                Rule::If { branches } => {
                    for (j, b) in branches.iter().enumerate() {
                        let bat = format!("{rat}.branches[{j}]");
                        for (k, c) in b.asserts.iter().enumerate() {
                            self.check_db_condition(
                                &format!("{bat}.assert[{k}]"),
                                c,
                                b.scope,
                                issues,
                            );
                        }
                        self.check_db_block(&format!("{bat}.then"), &b.then, issues);
                    }
                }
                Rule::Switch {
                    on,
                    scope,
                    cases,
                    default,
                } => {
                    self.check_db_scope(&format!("{rat}.on"), on, *scope, issues);
                    for (j, c) in cases.iter().enumerate() {
                        self.check_db_block(&format!("{rat}.cases[{j}].then"), &c.then, issues);
                    }
                    self.check_db_block(&format!("{rat}.default"), default, issues);
                }
            }
        }
    }

    /// 条件树递归：分组只是布尔运算，作用域照样要看
    fn check_db_condition(
        &self,
        at: &str,
        c: &Condition,
        default: Scope,
        issues: &mut Vec<SpecIssue>,
    ) {
        match c {
            Condition::Assert(a) => {
                let scope = a.scope.unwrap_or(default);
                self.check_db_scope(at, a.field.as_deref().unwrap_or(""), scope, issues);
            }
            Condition::All(g) => {
                for (i, c) in g.all.iter().enumerate() {
                    self.check_db_condition(&format!("{at}.all[{i}]"), c, default, issues);
                }
            }
            Condition::Any(g) => {
                for (i, c) in g.any.iter().enumerate() {
                    self.check_db_condition(&format!("{at}.any[{i}]"), c, default, issues);
                }
            }
            Condition::Not(g) => {
                self.check_db_condition(&format!("{at}.not"), &g.not, default, issues);
            }
        }
    }

    /// 一个取值（断言或 switch 的判别字段）在 db 下必须落在 `$.affected` 上
    fn check_db_scope(&self, at: &str, field: &str, scope: Scope, issues: &mut Vec<SpecIssue>) {
        match scope {
            Scope::Status => issues.push(SpecIssue::new(
                at,
                SpecIssueKind::Invalid,
                "db 直写没有真实响应：status 恒为 200，判定只能看 $.affected",
            )),
            Scope::Record => issues.push(SpecIssue::new(
                at,
                SpecIssueKind::Invalid,
                "db 直写的判定看不到记录：能看的只有合成响应里的 $.affected",
            )),
            Scope::Body => {
                if field.trim().trim_start_matches("$.") != "affected" {
                    issues.push(SpecIssue::new(
                        at,
                        SpecIssueKind::Invalid,
                        "db 直写只有合成响应 { affected: n }：判定只能看 $.affected（写进去的行数）",
                    ));
                }
            }
        }
    }

    /// 一个语句块：非空、逐条校验、末尾必然产出结论
    fn validate_rule_block(
        &self,
        at: &str,
        block: &[Rule],
        depth: usize,
        issues: &mut Vec<SpecIssue>,
    ) {
        if depth > MAX_RULE_DEPTH {
            issues.push(SpecIssue::new(
                at,
                SpecIssueKind::Invalid,
                format!("判定最多嵌套 {MAX_RULE_DEPTH} 层：再深就读不懂了，把外层条件前移"),
            ));
            return;
        }
        if block.is_empty() {
            issues.push(SpecIssue::new(
                at,
                SpecIssueKind::Missing,
                "判定块是空的：命中这里之后拿不到结论",
            ));
            return;
        }
        for (i, rule) in block.iter().enumerate() {
            self.validate_rule(&format!("{at}[{i}]"), rule, depth, issues);
        }
        if !block_concludes(block) {
            issues.push(SpecIssue::new(
                at,
                SpecIssueKind::Invalid,
                "判定块必须以「必然给出结论」的语句收尾（结论 / 带否则的 if / 带 default 的 switch）：\
                 没命中的响应会变成 UNCLASSIFIED 致命",
            ));
        }
    }

    fn validate_rule(&self, at: &str, rule: &Rule, depth: usize, issues: &mut Vec<SpecIssue>) {
        match rule {
            Rule::Outcome { .. } => {}
            Rule::If { branches } => {
                if branches.is_empty() {
                    issues.push(SpecIssue::new(
                        format!("{at}.branches"),
                        SpecIssueKind::Missing,
                        "if 至少要有一个分支",
                    ));
                    return;
                }
                for (i, b) in branches.iter().enumerate() {
                    let bat = format!("{at}.branches[{i}]");
                    if b.asserts.is_empty() && i + 1 != branches.len() {
                        issues.push(SpecIssue::new(
                            &bat,
                            SpecIssueKind::Invalid,
                            "只有最后一个分支可以省条件（否则分支）：中间的省了，后面分支永远进不去",
                        ));
                    }
                    self.validate_conditions(&format!("{bat}.assert"), &b.asserts, b.scope, issues);
                    self.validate_rule_block(&format!("{bat}.then"), &b.then, depth + 1, issues);
                }
            }
            Rule::Switch {
                on, cases, default, ..
            } => {
                if on.trim().is_empty() {
                    issues.push(SpecIssue::new(
                        format!("{at}.on"),
                        SpecIssueKind::Missing,
                        "switch 必须写判别字段",
                    ));
                }
                if cases.is_empty() {
                    issues.push(SpecIssue::new(
                        format!("{at}.cases"),
                        SpecIssueKind::Missing,
                        "switch 至少要有一个 case",
                    ));
                }
                for (i, c) in cases.iter().enumerate() {
                    let cat = format!("{at}.cases[{i}]");
                    if c.values.is_empty() {
                        issues.push(SpecIssue::new(
                            format!("{cat}.values"),
                            SpecIssueKind::Missing,
                            "case 的取值不能为空",
                        ));
                    }
                    self.validate_rule_block(&format!("{cat}.then"), &c.then, depth + 1, issues);
                }
                if default.is_empty() {
                    issues.push(SpecIssue::new(
                        format!("{at}.default"),
                        SpecIssueKind::Missing,
                        "switch 必须有 default：没有臂匹配时不能没有结论",
                    ));
                }
                self.validate_rule_block(&format!("{at}.default"), default, depth + 1, issues);
            }
        }
    }

    /// # 判定段的有效语句树
    ///
    /// `rules` 非空就用它；否则把扁平的 `outcomes` 一条条映射成「单分支 if」。
    /// 映射与旧行为逐位等价：都不命中时仍然落到 `UNCLASSIFIED` 致命，只是换了形状。
    /// 求值器只认这一个入口（`syn-core/src/verdict.rs`），不再各自读 `outcomes`。
    pub fn verdict_rules(&self) -> Vec<Rule> {
        if !self.rules.is_empty() {
            return self.rules.clone();
        }
        self.outcomes
            .iter()
            .map(|o| Rule::If {
                branches: vec![Branch {
                    asserts: o.asserts.clone(),
                    scope: o.scope,
                    then: vec![Rule::Outcome {
                        verdict: o.verdict,
                        code: o.code.clone(),
                    }],
                }],
            })
            .collect()
    }
}

/// 一个语句块是否「必然给出结论」：兜底只能靠最后一条
fn block_concludes(block: &[Rule]) -> bool {
    match block.last() {
        Some(Rule::Outcome { .. }) => true,
        Some(Rule::If { branches }) => branches.last().is_some_and(|b| b.asserts.is_empty()),
        Some(Rule::Switch { default, .. }) => !default.is_empty(),
        None => false,
    }
}

/// 递归校验一个条件节点。`path` 一路带到叶子，编辑器能把问题标在分组内的那一行。
fn validate_condition(
    at: &str,
    cond: &Condition,
    default: Scope,
    depth: usize,
    count: &mut usize,
    issues: &mut Vec<SpecIssue>,
) {
    *count += 1;
    if depth > MAX_CONDITION_DEPTH {
        issues.push(SpecIssue::new(
            at,
            SpecIssueKind::Invalid,
            "条件分组最多嵌套 8 层",
        ));
        return;
    }
    if *count > MAX_CONDITION_NODES {
        issues.push(SpecIssue::new(
            at,
            SpecIssueKind::Invalid,
            "条件节点超过 200 个",
        ));
        return;
    }
    match cond {
        Condition::Assert(a) => validate_assert(at, a, default, issues),
        Condition::All(g) => {
            validate_children(&format!("{at}.all"), &g.all, default, depth, count, issues);
        }
        Condition::Any(g) => {
            validate_children(&format!("{at}.any"), &g.any, default, depth, count, issues);
        }
        Condition::Not(g) => validate_condition(
            &format!("{at}.not"),
            g.not.as_ref(),
            default,
            depth + 1,
            count,
            issues,
        ),
    }
}

fn validate_children(
    path: &str,
    conds: &[Condition],
    default: Scope,
    depth: usize,
    count: &mut usize,
    issues: &mut Vec<SpecIssue>,
) {
    // 空 all 恒真、空 any 恒假，都能绕过「末条兜底」的意图，直接拦掉
    if conds.is_empty() {
        issues.push(SpecIssue::new(
            path,
            SpecIssueKind::Invalid,
            "分组里至少要有一条条件",
        ));
        return;
    }
    for (i, c) in conds.iter().enumerate() {
        validate_condition(
            &format!("{path}[{i}]"),
            c,
            default,
            depth + 1,
            count,
            issues,
        );
    }
}

fn validate_assert(at: &str, a: &Assert, default: Scope, issues: &mut Vec<SpecIssue>) {
    let scope = a.scope.unwrap_or(default);
    // status 作用域断言的是状态码，带 field 一定是配错了
    if scope == Scope::Status && a.field.is_some() {
        issues.push(SpecIssue::new(
            at,
            SpecIssueKind::Conflict,
            "status 作用域的断言不能带 field",
        ));
    }
    if scope != Scope::Status && a.field.as_deref().unwrap_or("").trim().is_empty() {
        issues.push(SpecIssue::new(
            at,
            SpecIssueKind::Missing,
            "该作用域的断言必须写 field",
        ));
    }
    if a.op.needs_value() && a.value.is_none() {
        issues.push(SpecIssue::new(
            at,
            SpecIssueKind::Missing,
            format!("操作符 {} 需要 value", op_name(a.op)),
        ));
    }
    if matches!(a.op, Operator::In | Operator::NotIn)
        && !a.value.as_ref().is_some_and(Value::is_array)
    {
        issues.push(SpecIssue::new(
            at,
            SpecIssueKind::Invalid,
            "in / not_in 的 value 必须是数组",
        ));
    }
}

/// 兜底规则只能由「不带 field 的 eq / in 叶子」与 all 分组组成。
/// any / not 可能恒假，放进末条就等于没有兜底。
fn is_fallback_condition(c: &Condition) -> bool {
    match c {
        Condition::Assert(a) => a.field.is_none() && matches!(a.op, Operator::In | Operator::Eq),
        Condition::All(g) => !g.all.is_empty() && g.all.iter().all(is_fallback_condition),
        Condition::Any(_) | Condition::Not(_) => false,
    }
}

impl Mapping {
    /// 空映射
    pub fn empty() -> Self {
        Self { rows: Vec::new() }
    }
}

/// 请求体类型别名，便于在签名里读
pub type Body = Map<String, Value>;

fn op_name(op: Operator) -> &'static str {
    match op {
        Operator::Eq => "eq",
        Operator::Ne => "ne",
        Operator::In => "in",
        Operator::NotIn => "not_in",
        Operator::Exists => "exists",
        Operator::Absent => "absent",
        Operator::Present => "present",
        Operator::StartsWith => "starts_with",
        Operator::Contains => "contains",
        Operator::Regex => "regex",
        Operator::Gt => "gt",
        Operator::Gte => "gte",
        Operator::Lt => "lt",
        Operator::Lte => "lte",
    }
}

/// 提取路径里的 `{name}` 占位符名（去重、保持出现顺序）。
fn extract_path_placeholders(path: &str) -> Vec<&str> {
    let mut placeholders = Vec::new();
    let mut rest = path;
    while let Some(open) = rest.find('{') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            break;
        };
        let name = &after_open[..close];
        if !name.is_empty() && !placeholders.contains(&name) {
            placeholders.push(name);
        }
        rest = &after_open[close + 1..];
    }
    placeholders
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn base_spec() -> Value {
        json!({
            "topic": "tp", "sort_order": 1,
            "target": {"service": "s", "base": "/b"},
            "mapping": {"rows": [{"to": "id", "from": "$.id"}]},
            "actions": [{"op": "c", "method": "POST"}, {"op": "r", "method": "POST"}],
            "outcomes": []
        })
    }

    #[test]
    fn legacy_priority_still_loads_as_sort_order() {
        let mut v = base_spec();
        let sort_order = v.as_object_mut().unwrap().remove("sort_order").unwrap();
        v["priority"] = sort_order;
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        assert_eq!(spec.sort_order, 1);
        let back = serde_json::to_value(&spec).unwrap();
        assert_eq!(back["sort_order"], 1);
        assert!(back.get("priority").is_none());
    }

    #[test]
    fn legacy_outcomes_map_to_if_statements_verbatim() {
        let mut v = base_spec();
        v["outcomes"] = json!([
            {"scope": "body", "assert": [{"field": "$.code", "op": "eq", "value": 500}], "verdict": "retriable", "code": "UPSTREAM_500"},
            {"scope": "status", "assert": [{"op": "in", "value": [200]}], "verdict": "success"}
        ]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        let rules = spec.verdict_rules();
        assert_eq!(rules.len(), 2, "一条 outcome 映射成一条 if");
        let Rule::If { branches } = &rules[0] else {
            panic!("映射结果必须是 if");
        };
        assert_eq!(branches.len(), 1);
        assert_eq!(branches[0].asserts.len(), 1);
        assert!(matches!(branches[0].then[0], Rule::Outcome { .. }));
        assert!(spec.validate().is_ok());
    }

    #[test]
    fn rules_block_must_end_with_something_that_concludes() {
        let mut v = base_spec();
        v["outcomes"] = json!([]);
        v["rules"] = json!([
            {"kind": "if", "branches": [
                {"assert": [{"op": "eq", "value": 500}], "then": [{"kind": "outcome", "verdict": "retriable"}]}
            ]}
        ]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        let err = spec.validate().unwrap_err();
        assert!(
            err.iter().any(|i| i.message.contains("必然给出结论")),
            "顶层块没有否则时必须报错：{err:?}"
        );
    }

    #[test]
    fn nested_block_needs_its_own_fallback() {
        let mut v = base_spec();
        v["outcomes"] = json!([]);
        v["rules"] = json!([
            {"kind": "if", "branches": [
                {"assert": [{"op": "eq", "value": 500}], "then": [
                    {"kind": "if", "branches": [
                        {"assert": [{"field": "$.msg", "op": "contains", "value": "timeout"}],
                         "then": [{"kind": "outcome", "verdict": "retriable"}]}
                    ]}
                ]},
                {"assert": [], "then": [{"kind": "outcome", "verdict": "success"}]}
            ]}
        ]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        let err = spec.validate().unwrap_err();
        assert!(
            err.iter().any(
                |i| i.path == "rules[0].branches[0].then" && i.message.contains("必然给出结论")
            ),
            "嵌套块缺兜底要定位到 then：{err:?}"
        );
    }

    #[test]
    fn switch_requires_cases_and_default() {
        let mut v = base_spec();
        v["outcomes"] = json!([]);
        v["rules"] = json!([
            {"kind": "switch", "on": "$.code", "cases": [{"values": []}], "default": []}
        ]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        let err = spec.validate().unwrap_err();
        let paths: Vec<&str> = err.iter().map(|i| i.path.as_str()).collect();
        assert!(paths.contains(&"rules[0].cases[0].values"), "{paths:?}");
        assert!(paths.contains(&"rules[0].default"), "{paths:?}");
    }

    #[test]
    fn rules_win_and_outcomes_must_be_removed() {
        let mut v = base_spec();
        v["outcomes"] = json!([{"scope": "status", "assert": [], "verdict": "success"}]);
        v["rules"] = json!([{"kind": "outcome", "verdict": "success"}]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        let err = spec.validate().unwrap_err();
        assert!(
            err.iter().any(|i| i.path == "outcomes"),
            "两处都写必须报错，否则保存后行为由 order 决定：{err:?}"
        );
    }

    #[test]
    fn rules_round_trip_without_outcomes() {
        let mut v = base_spec();
        v["outcomes"] = json!([]);
        v["rules"] = json!([
            {"kind": "switch", "on": "$.code", "scope": "body",
             "cases": [{"values": [200, 204], "then": [{"kind": "outcome", "verdict": "skip", "code": "dup"}]}],
             "default": [{"kind": "outcome", "verdict": "success"}]}
        ]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        assert!(
            spec.validate().is_ok(),
            "{:?}",
            spec.validate().unwrap_err()
        );
        let back = serde_json::to_value(&spec).unwrap();
        assert_eq!(back["rules"][0]["kind"], "switch");
        assert!(
            back.get("outcomes").is_none(),
            "保存只写 rules，outcomes 不能跟着一起落库"
        );
    }

    #[test]
    fn rule_depth_is_capped() {
        let mut v = base_spec();
        v["outcomes"] = json!([]);
        let mut block = json!([{"kind": "outcome", "verdict": "success"}]);
        for _ in 0..MAX_RULE_DEPTH + 1 {
            block = json!([{"kind": "if", "branches": [{"assert": [], "then": block}]}]);
        }
        v["rules"] = block;
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        let err = spec.validate().unwrap_err();
        assert!(
            err.iter().any(|i| i.message.contains("最多嵌套")),
            "{err:?}"
        );
    }

    #[test]
    fn runtime_identity_is_not_persisted_into_spec() {
        let mut spec: TaskSpec = serde_json::from_value(base_spec()).unwrap();
        spec.id = 42;
        spec.name = "人员同步".to_string();
        let back = serde_json::to_value(&spec).unwrap();
        assert!(back.get("id").is_none());
        assert!(back.get("name").is_none());
    }

    #[test]
    fn legacy_assert_array_is_still_an_and_tree() {
        let conds: Vec<Condition> = serde_json::from_value(json!([
            {"op": "eq", "value": 200},
            {"scope": "body", "field": "$.result", "op": "gt", "value": 0}
        ]))
        .unwrap();
        assert_eq!(conds.len(), 2);
        assert!(matches!(conds[0], Condition::Assert(_)));
        assert!(matches!(conds[1], Condition::Assert(_)));
    }

    #[test]
    fn nested_groups_round_trip() {
        let conds: Vec<Condition> = serde_json::from_value(json!([
            {"op": "eq", "value": 200},
            {"any": [
                {"scope": "body", "field": "$.extra.code", "op": "eq", "value": "OK"},
                {"not": {"all": [{"scope": "body", "field": "$.extra.code", "op": "exists"}]}}
            ]}
        ]))
        .unwrap();
        assert!(matches!(conds[1], Condition::Any(_)));
        let back = serde_json::to_value(&conds).unwrap();
        assert_eq!(back[1]["any"][1]["not"]["all"][0]["op"], "exists");
    }

    #[test]
    fn fallback_rejects_any_group() {
        let mut v = base_spec();
        v["outcomes"] = json!([
            {"scope": "status", "assert": [{"op": "eq", "value": 200}], "verdict": "success"},
            {"scope": "status", "assert": [{"any": [{"op": "eq", "value": 200}, {"op": "eq", "value": 201}]}],
             "verdict": "fatal", "code": "unexpected"}
        ]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        let issues = spec.validate().unwrap_err();
        assert!(issues.iter().any(|i| i.message.contains("兜底")));
    }

    #[test]
    fn fallback_accepts_all_group_of_status_leaves() {
        let mut v = base_spec();
        v["outcomes"] = json!([
            {"scope": "status", "assert": [{"all": [{"op": "eq", "value": 200}]}], "verdict": "fatal"}
        ]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        assert!(spec.validate().is_ok());
    }

    #[test]
    fn empty_group_and_deep_nesting_are_rejected() {
        let mut v = base_spec();
        v["outcomes"] = json!([{
            "scope": "status", "assert": [{"any": []}], "verdict": "fatal"
        }]);
        let spec: TaskSpec = serde_json::from_value(v.clone()).unwrap();
        assert!(
            spec.validate()
                .unwrap_err()
                .iter()
                .any(|i| i.message.contains("至少要有一条"))
        );

        let mut nested = json!({"op": "eq", "value": 200});
        for _ in 0..MAX_CONDITION_DEPTH + 2 {
            nested = json!({"all": [nested]});
        }
        v["outcomes"] = json!([{"scope": "status", "assert": [nested], "verdict": "fatal"}]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        assert!(
            spec.validate()
                .unwrap_err()
                .iter()
                .any(|i| i.message.contains("8 层"))
        );
    }

    /* ------------------------------ db 直写 ------------------------------ */

    /// db 任务的标准形状：没有动作，判定只看合成响应里的 affected
    fn db_spec() -> Value {
        json!({
            "topic": "tp", "sort_order": 1,
            "target": {"kind": "db", "datasource": "dtw", "table": "public.dtw_person", "key": ["id"]},
            "mapping": {"rows": [{"to": "id", "from": "$.id"}]},
            "actions": [],
            "outcomes": [
                {"scope": "body", "assert": [{"field": "$.affected", "op": "gte", "value": 1}], "verdict": "success"},
                {"scope": "body", "assert": [], "verdict": "fatal", "code": "no_row"}
            ]
        })
    }

    #[test]
    fn db_target_accepts_no_actions_and_affected_verdict() {
        let spec: TaskSpec = serde_json::from_value(db_spec()).unwrap();
        assert!(
            spec.validate().is_ok(),
            "{:?}",
            spec.validate().unwrap_err()
        );
    }

    #[test]
    fn db_target_accepts_uppercase_table_and_keys() {
        // 目标库的表名 / 列名是别的系统建的，全大写：按真实名字填必须能保存
        let mut v = db_spec();
        v["target"] = json!({
            "kind": "db", "datasource": "dtw",
            "table": "CRM.WS_PERSON", "key": ["ID", "TENANT_ID"]
        });
        v["mapping"] = json!({"rows": [
            {"to": "ID", "from": "$.id"},
            {"to": "TENANT_ID", "from": "$.tenantId"},
            {"to": "NAME", "from": "$.name"}
        ]});
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        assert!(
            spec.validate().is_ok(),
            "{:?}",
            spec.validate().unwrap_err()
        );
        // 放松大小写不等于放松字符集
        let mut bad = db_spec();
        bad["target"] = json!({
            "kind": "db", "datasource": "dtw",
            "table": "WS_PERSON; drop table x", "key": ["ID"]
        });
        let spec: TaskSpec = serde_json::from_value(bad).unwrap();
        let err = spec.validate().unwrap_err();
        assert!(err.iter().any(|i| i.path == "target.table"), "{err:?}");
    }

    #[test]
    fn db_target_rejects_actions() {
        // 动作在 db 下没有任何消费者：留着就是一份永不读取的配置
        let mut v = db_spec();
        v["actions"] = json!([{"op": "r", "method": "POST"}]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        let err = spec.validate().unwrap_err();
        assert!(
            err.iter()
                .any(|i| i.path == "actions" && i.message.contains("db 直写不读动作")),
            "{err:?}"
        );
    }

    #[test]
    fn db_verdict_cannot_look_at_status() {
        let mut v = db_spec();
        v["outcomes"] = json!([
            {"scope": "body", "assert": [{"field": "$.affected", "op": "gte", "value": 1}], "verdict": "success"},
            {"scope": "status", "assert": [{"op": "in", "value": [200]}], "verdict": "fatal", "code": "no_row"}
        ]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        let err = spec.validate().unwrap_err();
        assert!(
            err.iter().any(
                |i| i.path == "outcomes[1].asserts[0]" && i.message.contains("status 恒为 200")
            ),
            "status 在 db 下是常量 200，写它就是死配置：{err:?}"
        );
    }

    #[test]
    fn db_verdict_only_reads_affected() {
        let mut v = db_spec();
        v["outcomes"] = json!([
            {"scope": "body", "assert": [{"field": "$.msg", "op": "eq", "value": "ok"}], "verdict": "success"},
            {"scope": "body", "assert": [], "verdict": "fatal"}
        ]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        let err = spec.validate().unwrap_err();
        assert!(
            err.iter().any(|i| i.message.contains("只能看 $.affected")),
            "合成响应里没有 msg，这种规则运行时必然落 UNCLASSIFIED：{err:?}"
        );
    }

    #[test]
    fn db_verdict_cannot_read_record() {
        let mut v = db_spec();
        v["outcomes"] = json!([
            {"scope": "record", "assert": [{"field": "$.op", "op": "eq", "value": "c"}], "verdict": "success"},
            {"scope": "body", "assert": [], "verdict": "fatal"}
        ]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        assert!(
            spec.validate()
                .unwrap_err()
                .iter()
                .any(|i| i.message.contains("看不到记录"))
        );
    }

    #[test]
    fn db_switch_on_must_be_affected() {
        let mut v = db_spec();
        v["outcomes"] = json!([]);
        v["rules"] = json!([
            {"kind": "switch", "on": "$.code", "scope": "body",
             "cases": [{"values": [0], "then": [{"kind": "outcome", "verdict": "skip"}]}],
             "default": [{"kind": "outcome", "verdict": "success"}]}
        ]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        let err = spec.validate().unwrap_err();
        assert!(
            err.iter().any(|i| i.path == "rules[0].on"),
            "switch 的判别字段也要落在 affected 上：{err:?}"
        );
    }

    #[test]
    fn const_path_string_is_rejected_as_misplaced_from() {
        // createrId 行误把 `$.after.CREATOR_ID` 填进 const：常量不解析路径，
        // 路径串会被原样发给数字字段，下游 U64 反序列化 422。
        let mut v = base_spec();
        v["mapping"] = json!({"rows": [
            {"to": "createrId", "const": "$.after.CREATOR_ID"}
        ]});
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        let err = spec.validate().unwrap_err();
        assert!(
            err.iter().any(|i| i.message.contains("取值路径")),
            "const 误填路径串必须被拦下：{err:?}"
        );
    }

    #[test]
    fn fallback_default_transform_name_is_rejected() {
        // 时间戳兜底把变换名 now_ms 填进 default：default 是字面量、不走变换链，
        // 字符串 "now_ms" 下发给 U64 字段同样 422；正确做法是兜底数字 0。
        let mut v = base_spec();
        v["mapping"] = json!({"rows": [
            {"to": "createMs", "from": "$.after.CREATE_TIMESTAMP",
             "default": "now_ms", "on_null": "fallback"}
        ]});
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        let err = spec.validate().unwrap_err();
        assert!(
            err.iter().any(|i| i.message.contains("变换名")),
            "default 误用变换名必须被拦下：{err:?}"
        );
    }

    #[test]
    fn fallback_zero_literal_is_accepted() {
        let mut v = base_spec();
        v["mapping"] = json!({"rows": [
            {"to": "createMs", "from": "$.after.CREATE_TIMESTAMP",
             "default": 0, "on_null": "fallback"}
        ]});
        v["outcomes"] = json!([
            {"scope": "status", "assert": [{"op": "in", "value": [200]}], "verdict": "success"}
        ]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        assert!(
            spec.validate().is_ok(),
            "{:?}",
            spec.validate().unwrap_err()
        );
    }

    #[test]
    fn http_verdict_still_reads_status_and_body() {
        // 收紧只针对 db：http 判的是真实响应，原有写法一条都不能被误伤
        let mut v = base_spec();
        v["outcomes"] = json!([
            {"scope": "body", "assert": [{"field": "$.msg", "op": "eq", "value": "ok"}], "verdict": "success"},
            {"scope": "status", "assert": [{"op": "in", "value": [200, 201]}], "verdict": "success"},
            {"scope": "status", "assert": [], "verdict": "fatal"}
        ]);
        let spec: TaskSpec = serde_json::from_value(v).unwrap();
        assert!(
            spec.validate().is_ok(),
            "{:?}",
            spec.validate().unwrap_err()
        );
    }
}
