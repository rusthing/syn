use robotech::macros::api_doc;

/// # 错误分析与抽取运行只读接口文档
#[api_doc(
    overview,
    group_page,
    group_get,
    group_instance_page,
    instance_get,
    instance_event_page,
    event_get,
    source_run_page,
    search_group_page,
    search_group_instance_page,
    search_instance_event_page,
    search_source_run_page
)]
pub struct SynErrorApiDoc;
