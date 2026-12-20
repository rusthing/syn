//! # 错误分析与抽取运行路由（只读）

#![allow(unused_imports)]

use robotech::macros::router;

use crate::web::ctrl::syn_error_ctrl;

#[router(routes [
    ("/syn/delivery/error-overview", get(syn_error_ctrl::overview)),
    ("/syn/error-group/page", get(syn_error_ctrl::group_page)),
    ("/syn/error-group/{id}", get(syn_error_ctrl::group_get)),
    ("/syn/error-group/{id}/instance/page", get(syn_error_ctrl::group_instance_page)),
    ("/syn/error-instance/{id}", get(syn_error_ctrl::instance_get)),
    ("/syn/error-instance/{id}/event/page", get(syn_error_ctrl::instance_event_page)),
    ("/syn/delivery/log/{id}", get(syn_error_ctrl::event_get)),
    ("/syn/source-run/page", get(syn_error_ctrl::source_run_page)),
    ("/syn/error-group/search/page", get(syn_error_ctrl::search_group_page)),
    (
        "/syn/error-group/search/{id}/instance/page",
        get(syn_error_ctrl::search_group_instance_page)
    ),
    (
        "/syn/error-instance/search/{id}/event/page",
        get(syn_error_ctrl::search_instance_event_page)
    ),
    ("/syn/source-run/search/page", get(syn_error_ctrl::search_source_run_page)),
])]
struct SynErrorRouter;
