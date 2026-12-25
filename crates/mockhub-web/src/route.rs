//! Bảng route của UI. Ở module riêng vì `#[derive(Routable)]` của Dioxus 0.7 sinh mã sau route
//! bắt-mọi-đường (`/:..segments`) mà rustc coi là không tới được; `allow` chỉ phủ mã macro đó, không
//! phủ component nào. Bỏ được khi macro sửa (dioxus-router-macro, `segment.rs`, nhánh `CatchAll`).
#![allow(unreachable_code)]

use dioxus::prelude::*;

use crate::layouts::MainLayout;
use crate::pages::{DnsPage, HomePage, HttpPage, MailPage, NotFound, SmsPage};

#[derive(Clone, Debug, PartialEq, Routable)]
pub enum Route {
    #[layout(MainLayout)]
    #[route("/")]
    HomePage {},
    #[route("/mail")]
    MailPage {},
    #[route("/dns")]
    DnsPage {},
    #[route("/sms")]
    SmsPage {},
    #[route("/http")]
    HttpPage {},
    #[route("/:..segments")]
    NotFound { segments: Vec<String> },
}
